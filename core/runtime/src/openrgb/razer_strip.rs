//! Razer Chroma Addressable RGB Controller, USB 1532:0F1F.
//! OpenRGB 1.1 rozpoczyna od sześciu pustych kanałów. Długości należą do
//! konkretnego kontrolera, a nie do jego zmiennego indeksu w sesji.
use super::{Client, Controller, Details, invalid};
use crate::adapters::{UsbInstance, usb_instance_for_hid, usb_instances, usb_model_id};
use serde::{Deserialize, Serialize};
use std::fs::{self, File};
use std::io::{self, ErrorKind, Read};
use std::path::{Path, PathBuf};

pub const NAME: &str = "Chroma Addressable RGB Controller";
pub(super) const DETECTOR: &str = "Razer Chroma Addressable RGB Controller";
pub const MAX_CHANNEL: u8 = 80;
pub const MAX_TOTAL: u16 = 240;
const USB: (u16, u16) = (0x1532, 0x0f1f);
pub const CHANNELS: [&str; 6] = [
    "Channel 1",
    "Channel 2",
    "Channel 3",
    "Channel 4",
    "Channel 5",
    "Channel 6",
];

pub(super) fn is_argb(device: &Controller) -> bool {
    device.kind == 4
        && device.vendor.eq_ignore_ascii_case("Razer")
        && (device.name.eq_ignore_ascii_case(DETECTOR) || device.name.eq_ignore_ascii_case(NAME))
}

pub(super) fn unique_id(usb: &[UsbInstance]) -> Option<&str> {
    let mut matching = usb.iter().filter(|d| (d.vid, d.pid) == USB);
    let id = matching.next()?.id.as_str();
    (!id.is_empty() && matching.next().is_none()).then_some(id)
}

/// OpenRGB 1.1 dobiera drugi interfejs według VID i PID. Przy dwóch kontrolerach
/// ścieżka pierwszego interfejsu nie potwierdza, do którego trafi ramka LED.
pub fn instance(
    device: &Controller,
    usb: &[UsbInstance],
    resolve: impl FnOnce(&str) -> Option<String>,
) -> Option<String> {
    if !is_argb(device) {
        return None;
    }
    let id = unique_id(usb)?;
    let (source, path) = device.location.trim().split_once(':')?;
    let path = path.trim();
    #[cfg(target_os = "linux")]
    if path.starts_with("/dev/hidraw") {
        if !(source.eq_ignore_ascii_case("HID") || source.eq_ignore_ascii_case("HIDRAW"))
            || crate::adapters::usb_interface_for_hid(path)? != 0
        {
            return None;
        }
        return resolve(path).filter(|actual| actual == id);
    }
    let (bus, hid) = path.split_once('#')?;
    let (model, _) = hid.split_once('#')?;
    if !source.eq_ignore_ascii_case("HID")
        || !bus.eq_ignore_ascii_case(r"\\?\hid")
        || usb_model_id(model)? != USB
        || !model.split('&').nth(2)?.eq_ignore_ascii_case("MI_00")
    {
        return None;
    }
    resolve(path).filter(|actual| actual == id)
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Lengths {
    pub channels: [u8; 6],
}

impl Lengths {
    pub fn total(self) -> u16 {
        self.channels.into_iter().map(u16::from).sum()
    }

    pub fn valid(self) -> bool {
        self.total() <= MAX_TOTAL && self.channels.iter().all(|&count| count <= MAX_CHANNEL)
    }

    pub fn load(instance: &str) -> io::Result<Option<Self>> {
        Self::read(&path(instance)?)
    }

    /// Compare the snapshot and replace under one stable lock. An absent
    /// file is distinct from an explicitly saved empty controller.
    pub fn save_if_current(self, instance: &str, expected: Option<Self>) -> io::Result<bool> {
        self.write_if_current(&path(instance)?, expected)
    }

    fn read(path: &Path) -> io::Result<Option<Self>> {
        let file = match File::open(path) {
            Err(error) if error.kind() == ErrorKind::NotFound => return Ok(None),
            result => result?,
        };
        let mut bytes = Vec::new();
        file.take(1025).read_to_end(&mut bytes)?;
        if bytes.len() > 1024 {
            return Err(invalid());
        }
        let lengths: Self = serde_json::from_slice(&bytes).map_err(|_| invalid())?;
        if !lengths.valid() {
            return Err(invalid());
        }
        Ok(Some(lengths))
    }

    fn write_if_current(self, path: &Path, expected: Option<Self>) -> io::Result<bool> {
        if !self.valid() {
            return Err(ErrorKind::InvalidInput.into());
        }
        let directory = path.parent().ok_or(ErrorKind::InvalidInput)?;
        fs::create_dir_all(directory)?;
        let _guard = crate::lights::lock(path)?;
        if Self::read(path)? != expected {
            return Ok(false);
        }
        let mut file = tempfile::NamedTempFile::new_in(directory)?;
        serde_json::to_writer(&mut file, &self)?;
        file.as_file().sync_all()?;
        file.persist(path).map_err(|err| err.error)?;
        Ok(true)
    }

    pub(super) fn from_details(info: &Details) -> io::Result<Self> {
        if info.zones.len() != CHANNELS.len() {
            return Err(invalid());
        }
        let mut lengths = Self::default();
        for (index, zone) in info.zones.iter().enumerate() {
            if zone.name != CHANNELS[index]
                || zone.kind != 1
                || zone.min != 0
                || zone.max != u32::from(MAX_CHANNEL)
                || zone.count > zone.max
            {
                return Err(invalid());
            }
            lengths.channels[index] = zone.count as u8;
        }
        if !lengths.valid() || usize::from(lengths.total()) != info.device.leds {
            return Err(invalid());
        }
        Ok(lengths)
    }
}

fn path(instance: &str) -> io::Result<PathBuf> {
    if instance.len() != 32 || !instance.bytes().all(|ch| ch.is_ascii_hexdigit()) {
        return Err(ErrorKind::InvalidInput.into());
    }
    Ok(ngine_platform::data_dir()?
        .join("razer-strips")
        .join(format!("{instance}.json")))
}

/// Przy każdym skanie prywatnej sesji porównujemy układ z zapisem użytkownika.
/// Nie wysyłamy poleceń, gdy plik nie istnieje lub nie można przypisać go do USB.
pub(super) fn restore(client: &mut Client, devices: &mut [Details]) -> io::Result<()> {
    let mut controllers = devices
        .iter_mut()
        .enumerate()
        .filter(|(_, d)| is_argb(&d.device));
    let Some((index, info)) = controllers.next() else {
        return Ok(());
    };
    if controllers.next().is_some() {
        return Ok(());
    }
    let Some(key) = instance(&info.device, &usb_instances(), usb_instance_for_hid) else {
        return Ok(());
    };
    let Ok(Some(wanted)) = Lengths::load(&key) else {
        return Ok(());
    };
    let initial = Lengths::from_details(info)?;
    if initial == wanted {
        return Ok(());
    }
    // Po odczycie USB i dysku indeks kontrolera mógł się zmienić.
    let id = index as u32;
    let current = client.details(id)?;
    if current.device != info.device || Lengths::from_details(&current)? != initial {
        return Err(ErrorKind::Interrupted.into());
    }
    apply(info, wanted, |zone, count| {
        client.resize_zone(id, zone, count)
    })
}

fn apply(
    info: &mut Details,
    wanted: Lengths,
    mut resize: impl FnMut(usize, u32) -> io::Result<Details>,
) -> io::Result<()> {
    if !wanted.valid() || !is_argb(&info.device) {
        return Err(invalid());
    }
    let mut active = Lengths::from_details(info)?;
    let mut expected = info.device.clone();
    // Najpierw zwolnij diody. Nawet przy przenoszeniu między skrajnymi
    // złączami żaden pośredni stan nie przekroczy 240 LED.
    for shrinking in [true, false] {
        for (index, count) in wanted.channels.into_iter().enumerate() {
            let previous = active.channels[index];
            if previous == count || (count < previous) != shrinking {
                continue;
            }
            active.channels[index] = count;
            expected.leds = usize::from(active.total());
            let next = resize(index, u32::from(count))?;
            if next.device != expected || Lengths::from_details(&next)? != active {
                return Err(invalid());
            }
            *info = next;
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::openrgb::zones::Zone;

    fn fixture(channels: [u8; 6]) -> Details {
        let leds = usize::from(Lengths { channels }.total());
        Details {
            device: Controller {
                vendor: "Razer".into(),
                name: format!("Razer {NAME}"),
                kind: 4,
                location: r"HID: \\?\hid#vid_1532&pid_0f1f&mi_00#board".into(),
                leds,
            },
            direct: true,
            colors: vec![0; leds * 4],
            zones: channels
                .into_iter()
                .enumerate()
                .map(|(i, count)| Zone {
                    name: format!("Channel {}", i + 1),
                    kind: 1,
                    min: 0,
                    max: 80,
                    count: u32::from(count),
                    segmented: false,
                })
                .collect(),
            ..Details::default()
        }
    }

    #[test]
    fn only_a_confirmed_primary_hid_interface_can_address_argb() {
        let usb = [UsbInstance {
            vid: USB.0,
            pid: USB.1,
            id: "board".into(),
        }];
        let mut device = fixture([0; 6]).device;
        assert_eq!(
            instance(&device, &usb, |_| Some("board".into())).as_deref(),
            Some("board")
        );
        for location in [
            "",
            "USB: VID_1532&PID_0F1F",
            r"HID: \\?\hid#vid_1532&pid_0f1f&mi_01#board",
            r"HID: \\?\hid#vid_1532&pid_0f09&mi_00#board",
            r"HID: \\?\hid#vid_1234&pid_0f1f&mi_00#board",
        ] {
            device.location = location.into();
            assert!(instance(&device, &usb, |_| panic!()).is_none());
        }
    }

    #[test]
    fn saved_counts_are_bounded_and_reset_survives_reload() {
        let dir = tempfile::tempdir().unwrap();
        let file = dir.path().join("board.json");
        assert_eq!(Lengths::read(&file).unwrap(), None);
        let full = Lengths {
            channels: [80, 80, 80, 0, 0, 0],
        };
        assert!(full.write_if_current(&file, None).unwrap());
        for channels in [[81, 0, 0, 0, 0, 0], [80, 80, 80, 0, 0, 1]] {
            assert!(
                Lengths { channels }
                    .write_if_current(&file, Some(full))
                    .is_err()
            );
        }
        assert_eq!(Lengths::read(&file).unwrap(), Some(full));
        assert!(
            Lengths::default()
                .write_if_current(&file, Some(full))
                .unwrap()
        );
        assert!(!full.write_if_current(&file, None).unwrap());
        assert_eq!(Lengths::read(&file).unwrap(), Some(Lengths::default()));
        for invalid in [
            r#"{"channels":[0,1]}"#,
            r#"{"channels":[80,80,80,80,0,0]}"#,
            r#"{"channels":[81,0,0,0,0,0]}"#,
            r#"{"channels":[1,1,1,1,1,1],"extra":1}"#,
        ] {
            fs::write(&file, invalid).unwrap();
            assert!(Lengths::read(&file).is_err());
            assert!(full.write_if_current(&file, None).is_err());
            assert_eq!(fs::read_to_string(&file).unwrap(), invalid);
        }
        fs::write(&file, [b' '; 1025]).unwrap();
        assert!(Lengths::read(&file).is_err());
        assert!(path("../board").is_err());
    }

    #[test]
    fn two_strip_editors_never_overwrite_the_first_commit() {
        let dir = tempfile::tempdir().unwrap();
        let file = dir.path().join("unit.json");
        let lengths = |n| Lengths {
            channels: [n, 0, 0, 0, 0, 0],
        };
        let base = lengths(60);
        assert!(base.write_if_current(&file, None).unwrap());
        let start = std::sync::Barrier::new(2);
        let results = std::thread::scope(|scope| {
            let workers = [66, 72].map(|n| {
                let (start, file) = (&start, &file);
                scope.spawn(move || {
                    start.wait();
                    lengths(n).write_if_current(file, Some(base)).unwrap()
                })
            });
            workers.map(|worker| worker.join().unwrap())
        });
        assert_ne!(results[0], results[1]);
        let winner = lengths(if results[0] { 66 } else { 72 });
        assert_eq!(Lengths::read(&file).unwrap(), Some(winner));
        assert!(!base.write_if_current(&file, Some(base)).unwrap());
    }

    #[test]
    fn moves_leds_before_growing_and_skips_unchanged_channels() {
        let mut active = [0, 80, 80, 0, 0, 80];
        let mut info = fixture(active);
        let wanted = Lengths {
            channels: [80, 80, 80, 0, 0, 0],
        };
        let mut writes = Vec::new();
        apply(&mut info, wanted, |i, size| {
            writes.push((i, size));
            active[i] = size as u8;
            assert!(Lengths { channels: active }.valid());
            Ok(fixture(active))
        })
        .unwrap();
        assert_eq!(writes, [(5, 0), (0, 80)]);
        assert_eq!(Lengths::from_details(&info).unwrap(), wanted);
        apply(&mut info, wanted, |_, _| panic!()).unwrap();
    }

    #[test]
    fn first_configuration_preserves_offsets_for_sparse_channels() {
        let mut active = [0; 6];
        let mut info = fixture(active);
        let wanted = Lengths {
            channels: [0, 12, 0, 0, 5, 32],
        };
        apply(&mut info, wanted, |i, size| {
            active[i] = size as u8;
            Ok(fixture(active))
        })
        .unwrap();
        let zones = info.led_zones();
        assert_eq!(zones.len(), 3);
        assert_eq!(
            (zones[0].name.as_str(), zones[0].start, zones[0].count),
            ("Channel 2", 0, 12)
        );
        assert_eq!(
            (zones[2].name.as_str(), zones[2].start, zones[2].count),
            ("Channel 6", 17, 32)
        );
        apply(&mut info, Lengths::default(), |i, size| {
            active[i] = size as u8;
            Ok(fixture(active))
        })
        .unwrap();
        assert_eq!(info.device.leds, 0);
        assert!(info.led_zones().is_empty());
    }

    #[test]
    fn rejects_invalid_layout_and_stops_on_an_unconfirmed_write() {
        let mut wrong = fixture([0; 6]);
        let wanted = Lengths {
            channels: [5, 5, 0, 0, 0, 0],
        };
        wrong.zones[1].name = "Channel 1".into();
        assert!(apply(&mut wrong, wanted, |_, _| panic!()).is_err());
        let mut wrong = fixture([0; 6]);
        wrong.zones[2].max = 81;
        assert!(apply(&mut wrong, wanted, |_, _| panic!()).is_err());
        let mut wrong = fixture([0; 6]);
        wrong.device.name = "Razer Chroma HDK".into();
        assert!(apply(&mut wrong, wanted, |_, _| panic!()).is_err());
        let mut info = fixture([0; 6]);
        for mut unexpected in [
            fixture([0; 6]),
            fixture([0, 5, 0, 0, 0, 0]),
            fixture([5, 0, 0, 0, 0, 0]),
        ] {
            if unexpected.zones[0].count == 5 {
                unexpected.device.location.push('2');
            }
            let mut once = Some(unexpected);
            assert!(apply(&mut info, wanted, |_, _| Ok(once.take().unwrap())).is_err());
            assert_eq!(info.device.leds, 0);
        }
    }
}
