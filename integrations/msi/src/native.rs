//! USB Mystic Light 761. Only explicitly sized 5 V headers. No flash,
//! firmware, fan, Super I/O or polling commands. See docs/msi-761.md.
use ngine_core::{
    adapters::HardwareSnapshot,
    config::Rgb,
    device::Error,
    hid,
    layout::Element,
    lights::{self, Output, Shape, Spot, argb},
    live::Frame,
    openrgb, t,
};
use ngine_ui::{DeviceKind, DirectLights, device_panel::Device};
use std::time::{Duration, Instant};

const HEADERS: [&str; 4] = ["JARGB1", "JARGB2", "JARGB3", "JAF"];
const LIMIT: usize = 240;
const GAP: Duration = Duration::from_millis(100);
const REARM: Duration = Duration::from_secs(5);

fn old_key(id: &str, model: &str, looks: &lights::Looks) -> Option<String> {
    if looks.contains_key(&lights::key(Element::Motherboard, id)) {
        return None;
    }
    let name = model.split(" (MS-").next()?.trim().to_lowercase();
    if name.is_empty() {
        return None;
    }
    let mut keys = looks.keys().filter(|key| {
        let Some(old) = key.strip_prefix("motherboard/msi:") else {
            return false;
        };
        let Some((device, location)) = old.split_once('@') else {
            return false;
        };
        device.contains(&name) || location.contains(&id.to_lowercase())
    });
    let first = keys.next()?.clone();
    if keys.next().is_some() {
        None
    } else {
        Some(first)
    }
}
pub fn adopt_look(id: &str, model: &str) {
    let mut cache = lights::LooksCache::default();
    let looks = cache.current();
    if let Some(key) = old_key(id, model, looks) {
        let _ = lights::adopt(&lights::key(Element::Motherboard, id), &looks[&key]);
    }
}
const HID: hid::Collection = hid::Collection {
    vid: 0x0db0,
    pid: 0x0076,
    interface: None,
    usage_page: 0xff00,
    usage: 1,
};

pub fn ports() -> Vec<argb::Port> {
    HEADERS
        .map(|label| argb::Port::new(format!("output/{label}"), label, 0, 0, LIMIT))
        .into()
}

fn shape(counts: &[usize]) -> Shape {
    Shape::zones(counts.iter().enumerate().flat_map(|(i, &n)| {
        (0..n).map(move |j| Spot::new((j as f32 + 0.5) / n as f32, (i as f32 + 0.5) / 4.))
    }))
}

pub fn devices() -> Vec<Device> {
    let scan = HardwareSnapshot::default();
    let Some(usb) = scan
        .base_board()
        .and_then(|b| openrgb::msi_761(b, scan.usb()))
    else {
        return Vec::new();
    };
    let counts = argb::lengths(&usb.id, &ports());
    vec![Device {
        kind: DeviceKind::Motherboard,
        instance: usb.id.clone(),
        name: "MSI Mystic Light 761".into(),
        connection: None,
        lights: Some(shape(&counts).into()),
        note: t!("msi.761").into(),
    }]
}

/// Działający program, który też steruje światłami MSI. Błąd oznacza, że nie
/// udało się tego sprawdzić.
pub fn rival() -> Result<Option<&'static str>, Error> {
    #[cfg(windows)]
    {
        let list = ngine_core::process::list().map_err(|_| Error::Unavailable)?;
        Ok(list
            .iter()
            .find_map(|(_, name)| match name.to_ascii_lowercase().as_str() {
                "ledkeeper2.exe"
                | "ledkeeper.exe"
                | "mystic_light_service.exe"
                | "lightkeeperservice.exe"
                | "linkmystic.exe" => Some("Mystic Light"),
                "signalrgb.exe" | "signalrgbcore.exe" => Some("SignalRGB"),
                _ => None,
            }))
    }
    #[cfg(not(windows))]
    Ok(None)
}

fn busy() -> bool {
    openrgb::external_active() || rival() != Ok(None)
}

pub fn open(id: &str) -> Option<DirectLights> {
    let scan = HardwareSnapshot::default();
    let usb = openrgb::msi_761(scan.base_board()?, scan.usb())?;
    if usb.id != id {
        return None;
    }
    let counts: [usize; 4] = argb::lengths(id, &ports()).try_into().ok()?;
    let shape = shape(&counts);
    if counts == [0; 4] || busy() {
        return None;
    }
    let device = Some(HID.open(id).ok()?);
    Some(DirectLights {
        element: Element::Motherboard,
        shape,
        output: Box::new(Board {
            id: id.to_owned(),
            counts,
            device,
            saved: None,
            checked: std::cell::Cell::new(Instant::now()),
            last: None,
        }),
    })
}

type Setup = [u8; 290];
fn read_setup(device: &hid::HidDevice) -> Result<Setup, Error> {
    let mut data = [0; 727];
    data[0] = 0x50;
    let n = device
        .get_feature_report(&mut data)
        .map_err(|_| Error::Unavailable)?;
    if !(n == 290 || (n == 727 && data[290..].iter().all(|v| *v == 0)))
        || data[0] != 0x50
        || data[1..289].iter().all(|v| *v == 255)
    {
        return Err(Error::UnexpectedReply);
    }
    let mut saved: Setup = data[..290].try_into().unwrap();
    saved[289] = 0;
    Ok(saved)
}
fn setup(mut report: Setup, counts: &[usize; 4]) -> Setup {
    report[289] = 0;
    for (i, row) in report[1..289]
        .as_chunks_mut::<16>()
        .0
        .iter_mut()
        .enumerate()
    {
        if let Some(&n) = counts.get(i).filter(|&&n| n > 0) {
            row.fill(0);
            row[0] = 9;
            for k in [1, 5, 9, 10, 11, 12] {
                row[k] = 255;
            }
            row[13] = 3;
            row[14] = 0x15;
            row[15] = n as u8;
        }
    }
    report
}

// Restore only owned rows, retaining unrelated BIOS or utility changes.
fn restored(mut current: Setup, saved: Setup, counts: &[usize; 4]) -> Setup {
    let ours = setup(saved, counts);
    for (i, n) in counts.iter().enumerate() {
        let row = 1 + 16 * i..17 + 16 * i;
        if *n > 0 && current[row.clone()] == ours[row.clone()] {
            current[row.clone()].copy_from_slice(&saved[row]);
        }
    }
    current[289] = 0;
    current
}

fn direct(index: usize, colors: &[Rgb]) -> Result<[u8; 727], Error> {
    if index >= 4 || !(1..=LIMIT).contains(&colors.len()) {
        return Err(Error::UnexpectedReply);
    }
    let mut report = [0; 727];
    report[..2].copy_from_slice(&[0x51, 9]);
    if index < 3 {
        report[2] = 4;
        report[3] = index as u8;
    } else {
        report[2] = 8;
    }
    report[6] = colors.len() as u8;
    for (out, &Rgb(r, g, b)) in report[7..].as_chunks_mut::<3>().0.iter_mut().zip(colors) {
        out.copy_from_slice(&[r, g, b]);
    }
    Ok(report)
}

struct Board {
    id: String,
    counts: [usize; 4],
    device: Option<hid::HidDevice>,
    saved: Option<Setup>,
    checked: std::cell::Cell<Instant>,
    last: Option<Instant>,
}

impl Output for Board {
    fn send(&mut self, frame: &Frame) -> Result<(), Error> {
        if frame.zones.len() != self.counts.iter().sum::<usize>()
            || self.counts.iter().any(|&n| n > LIMIT)
        {
            return Err(Error::UnexpectedReply);
        }
        if self.device.is_none() && !self.id.is_empty() {
            let scan = HardwareSnapshot::default();
            let usb = scan
                .base_board()
                .and_then(|b| openrgb::msi_761(b, scan.usb()))
                .ok_or(Error::Unavailable)?;
            if usb.id != self.id || busy() || argb::lengths(&self.id, &ports()) != self.counts {
                return Err(Error::Unavailable);
            }
            self.device = Some(HID.open(&self.id).map_err(|_| Error::Unavailable)?);
            self.checked.set(Instant::now());
        }
        let Some(device) = &self.device else {
            return Err(Error::Unavailable);
        };
        if self.checked.get().elapsed() >= Duration::from_secs(1) {
            if busy() {
                return Err(Error::Unavailable);
            }
            self.checked.set(Instant::now());
        }
        if self.saved.is_none() || self.last.is_none_or(|t| t.elapsed() >= REARM) {
            let current = read_setup(device)?;
            let desired = setup(current, &self.counts);
            self.saved.get_or_insert(current);
            device
                .send_feature_report(&desired)
                .map_err(|_| Error::Unavailable)?;
            self.last = Some(Instant::now());
        }
        let mut start = 0;
        for (i, &n) in self.counts.iter().enumerate().filter(|(_, n)| **n != 0) {
            let data = direct(i, &frame.zones[start..start + n])?;
            if let Some(last) = self.last {
                std::thread::sleep(GAP.saturating_sub(last.elapsed()));
            }
            device
                .send_feature_report(&data)
                .map_err(|_| Error::Unavailable)?;
            self.last = Some(Instant::now());
            start += n;
        }
        Ok(())
    }
    fn pause(&self) -> Duration {
        GAP * self.counts.iter().filter(|&&n| n != 0).count().max(1) as u32
    }
    fn refresh_at(&self) -> Option<Instant> {
        self.saved
            .is_some()
            .then(|| self.checked.get() + Duration::from_secs(2))
    }
    fn refresh(&self) -> bool {
        self.last.is_some_and(|t| t.elapsed() >= REARM)
    }
    fn status(&self) -> Result<(), Error> {
        if self.saved.is_some() && self.checked.get().elapsed() >= Duration::from_secs(1) {
            if busy() {
                return Err(Error::Unavailable);
            }
            self.checked.set(Instant::now());
        }
        Ok(())
    }
    fn release(&mut self) -> Result<(), Error> {
        self.last = None;
        let Some(device) = self.device.take() else {
            return Ok(());
        };
        if let Some(saved) = self.saved.take()
            && !busy()
        {
            let current = read_setup(&device)?;
            let prior = restored(current, saved, &self.counts);
            if prior != current {
                device
                    .send_feature_report(&prior)
                    .map_err(|_| Error::Unavailable)?;
            }
        }
        Ok(())
    }
}
impl Drop for Board {
    fn drop(&mut self) {
        let _ = self.release();
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn exact_identity_and_one_controller_before_open() {
        let model = "MAG X870E TOMAHAWK WIFI (MS-7E59)";
        let usb = ngine_core::adapters::UsbInstance {
            vid: HID.vid,
            pid: HID.pid,
            id: "unit".into(),
        };
        let one = std::slice::from_ref(&usb);
        assert!(openrgb::msi_761(("MSI", model), one).is_some());
        assert!(openrgb::msi_761(("ASUS", model), one).is_none());
        assert!(openrgb::msi_761(("MSI", "OTHER (MS-7E59)"), one).is_none());
        assert!(openrgb::msi_761(("MSI", model), &[usb.clone(), usb]).is_none());
    }
    #[test]
    fn explicit_only_and_no_persistence() {
        assert_eq!(
            argb::validate(&ports(), &Default::default()).unwrap(),
            [0; 4]
        );
        let mut saved = [33; 290];
        saved[0] = 0x50;
        saved[289] = 0;
        let setup = setup(saved, &[0, 240, 0, 12]);
        assert_eq!(setup[0], 0x50);
        assert_eq!(setup[1], 33);
        assert_eq!(&setup[65..], &saved[65..]);
        assert_eq!(restored(setup, saved, &[0, 240, 0, 12]), saved);
        let mut concurrent = setup;
        concurrent[17] = 1;
        concurrent[104] = 10;
        let returned = restored(concurrent, saved, &[0, 240, 0, 12]);
        assert_eq!((returned[17], returned[104], returned[49]), (1, 10, 33));
        assert_eq!(setup[17], 9);
        assert_eq!(setup[32], 240);
        assert_eq!(setup[64], 12);
        assert_eq!(setup[289], 0);
        assert_eq!(shape(&[0, 240, 0, 12]).spots().len(), 252);
    }
    #[test]
    fn no_success_after_release_and_no_ambiguous_migration() {
        let mut board = Board {
            id: String::new(),
            counts: [1, 0, 0, 0],
            device: None,
            saved: None,
            checked: std::cell::Cell::new(Instant::now()),
            last: None,
        };
        assert_eq!(
            board.send(&Frame {
                zones: vec![Rgb(2, 3, 4)],
                keys: vec![]
            }),
            Err(Error::Unavailable)
        );
        let mut looks = lights::Looks::new();
        let first = "motherboard/msi:msi mag x870e tomahawk wifi@a";
        looks.insert(first.into(), Default::default());
        let model = "MAG X870E TOMAHAWK WIFI (MS-7E59)";
        assert_eq!(old_key("unit", model, &looks).as_deref(), Some(first));
        looks.insert(first.replace("@a", "@b"), Default::default());
        assert_eq!(old_key("unit", model, &looks), None);
    }
    #[test]
    fn full_size_rgb_including_jaf_and_last_pixel() {
        for (i, addr) in [[4, 0], [4, 1], [4, 2], [8, 0]].into_iter().enumerate() {
            let report = direct(i, &[Rgb(1, 2, 3); 240]).unwrap();
            assert_eq!(report[..7], [0x51, 9, addr[0], addr[1], 0, 0, 240]);
            assert_eq!(report[724..], [1, 2, 3]);
        }
        assert!(direct(4, &[Rgb(0, 0, 0)]).is_err());
        assert!(direct(0, &[Rgb(0, 0, 0); 241]).is_err());
    }
}
