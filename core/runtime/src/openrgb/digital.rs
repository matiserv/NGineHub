//! Długości wyjść ARGB. W zwykłym łańcuchu dane biegną tylko do diod.
//! Nie da się wywnioskować ich liczby z modelu płyty ani z limitu złącza.
//! https://openrgb.org/resize.html
use super::{Client, Controller, Details, MAX_LEDS, Session, invalid, zones};
use super::{Endpoint, discover_at};
use sha2::{Digest, Sha256};
use std::{collections::BTreeMap, fs, io, path::PathBuf};

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Port {
    pub name: &'static str,
    pub start: usize,
    pub count: u32,
    pub min: u32,
    pub max: u32,
    pub detected: bool,
    index: usize,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Digital {
    device: Controller,
    zones: Vec<zones::Zone>,
    ports: Vec<Port>,
}

/// Opaque edit base. A reconnected HID node may now point to another board.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SavedLengths {
    path: PathBuf,
    values: BTreeMap<String, u32>,
}

impl SavedLengths {
    pub fn same_device(&self, other: &Self) -> bool {
        self.path == other.path
    }
}

// OpenRGB 1.1: GigabyteRGBFusion2USBController.cpp::SupportsGen2.
// Sam PID nie potwierdza obsługi. Flagi firmware, strip_detect i dostępne
// złącza sprawdza sterownik przed skanowaniem.
fn gen2(device: &Controller) -> bool {
    device.kind == 0
        && device.vendor.eq_ignore_ascii_case("Gigabyte")
        && matches!(
            zones::usb_id(&device.location),
            Some((0x048d, 0x5702 | 0x5711 | 0x8950))
        )
}

impl Digital {
    pub fn ports(&self) -> &[Port] {
        &self.ports
    }

    pub fn counts(&self) -> Vec<u32> {
        self.ports.iter().map(|p| p.count).collect()
    }

    /// Nazwa fizycznego złącza pozostaje stała nawet po zmianie liczby LED
    /// na wcześniejszym wyjściu.
    pub fn zones(&self) -> impl Iterator<Item = (&str, usize, usize)> + '_ {
        self.zones
            .iter()
            .enumerate()
            .scan(0usize, |start, (index, zone)| {
                let count = zone.count as usize;
                let name = self
                    .ports
                    .iter()
                    .find(|p| p.index == index)
                    .map_or(zone.name.as_str(), |p| p.name);
                let entry = (name, *start, count);
                *start += count;
                Some(entry)
            })
    }

    pub(super) fn read(info: &Details) -> Option<Self> {
        if info.device.name.is_empty() || !matches!(info.device.kind, 0 | 4) {
            return None;
        }
        let mut start = 0usize;
        let mut ports = Vec::<Port>::new();
        for (index, zone) in info.zones.iter().enumerate() {
            if let Some(name) = zones::connector(&info.device, zone) {
                if ports.iter().any(|p| p.name == name)
                    || zone.min > zone.count
                    || zone.count > zone.max
                    || zone.max > 1024
                    || zone.max == 0
                {
                    return None;
                }
                // OpenRGB 1.1 SetupZones: Gen2 tworzy segmenty i blokuje
                // min=max=liczba LED. SDK v5 opisuje taką strefę jako linię.
                let detected =
                    zone.min == zone.max && (zone.segmented || name.contains("Gen2 Subport"));
                if zone.kind == 1 && (zone.min < zone.max || detected) {
                    ports.push(Port {
                        name,
                        index,
                        start,
                        count: zone.count,
                        min: zone.min,
                        max: zone.max,
                        detected,
                    });
                }
            }
            start = start.checked_add(zone.count as usize)?;
            if start > MAX_LEDS {
                return None;
            }
        }
        if start != info.device.leds || ports.is_empty() {
            return None;
        }
        Some(Self {
            device: info.device.clone(),
            zones: info.zones.clone(),
            ports,
        })
    }

    pub(super) fn matches(&self, info: &Details) -> bool {
        self.device == info.device && self.zones == info.zones
    }

    fn path(&self) -> io::Result<PathBuf> {
        let d = &self.device;
        #[cfg(windows)]
        let location = &d.location;
        // Linux assigns /dev/hidrawN numbers anew after a reconnect. Only
        // restore a saved length for the same USB device on the same port.
        #[cfg(target_os = "linux")]
        let location = match d.location.split_once(':') {
            Some((_, node)) if node.trim().starts_with("/dev/hidraw") => {
                crate::adapters::usb_instance_for_hid(node.trim()).ok_or_else(invalid)?
            }
            _ => d.location.clone(),
        };
        let identity = format!("{}\0{}\0{}\0{}", d.kind, d.vendor, d.name, location);
        let id: String = Sha256::digest(identity.to_ascii_lowercase())
            .iter()
            .map(|b| format!("{b:02x}"))
            .collect();
        Ok(ngine_platform::data_dir()?
            .join("argb")
            .join(format!("{id}.json")))
    }

    /// Zmiana jednego złącza nie może zapamiętać rozmiaru innego jako wyniku
    /// pomiaru ani nadpisać ustawienia, gdy Gen2 akurat działa.
    pub fn snapshot(&self) -> io::Result<SavedLengths> {
        let path = self.path()?;
        let values = Self::saved(&path)?;
        Ok(SavedLengths { path, values })
    }

    fn saved(path: &std::path::Path) -> io::Result<BTreeMap<String, u32>> {
        use io::Read;
        let file = match fs::File::open(path) {
            Err(error) if error.kind() == io::ErrorKind::NotFound => return Ok(BTreeMap::new()),
            other => other?,
        };
        let mut bytes = vec![];
        file.take(4097).read_to_end(&mut bytes)?;
        // An invalid cache has no trustworthy sizes to replay. It is
        // replaced only on the next explicit edit, never during discovery.
        if bytes.len() > 4096 {
            return Ok(BTreeMap::new());
        }
        Ok(serde_json::from_slice(&bytes).unwrap_or_default())
    }

    fn remember_defaults(&self, values: &mut BTreeMap<String, u32>) -> bool {
        let mut changed = false;
        for p in &self.ports {
            if !p.detected && values.contains_key(p.name) {
                values
                    .entry(format!("initial/{}", p.name))
                    .or_insert_with(|| {
                        changed = true;
                        p.count
                    });
            }
        }
        changed
    }

    fn remember_edits(&self, counts: &[u32], values: &mut BTreeMap<String, u32>) {
        for (port, &count) in self.ports.iter().zip(counts) {
            if !port.detected && port.count != count {
                values
                    .entry(format!("initial/{}", port.name))
                    .or_insert(port.count);
                values.insert(port.name.to_owned(), count);
            }
        }
    }

    fn stage(
        path: &std::path::Path,
        values: &BTreeMap<String, u32>,
    ) -> io::Result<tempfile::NamedTempFile> {
        let bytes = serde_json::to_vec(values).map_err(|_| invalid())?;
        if bytes.len() > 4096 {
            return Err(invalid());
        }
        let mut file = tempfile::NamedTempFile::new_in(path.parent().ok_or_else(invalid)?)?;
        std::io::Write::write_all(&mut file, &bytes)?;
        file.as_file().sync_all()?;
        Ok(file)
    }

    /// The initial Gen1 size is the correct reset target, even on a
    /// device whose firmware remembers a previous manual resize.
    pub fn defaults(&self, saved: &SavedLengths) -> Vec<u32> {
        self.ports
            .iter()
            .map(|p| {
                saved
                    .values
                    .get(&format!("initial/{}", p.name))
                    .copied()
                    .filter(|n| !p.detected && (p.min..=p.max).contains(n))
                    .unwrap_or(p.count)
            })
            .collect()
    }
    fn wanted(&self, saved: &BTreeMap<String, u32>) -> Vec<u32> {
        self.ports
            .iter()
            .map(|p| {
                saved
                    .get(p.name)
                    .copied()
                    .filter(|n| !p.detected && (p.min..=p.max).contains(n))
                    .unwrap_or(p.count)
            })
            .collect()
    }

    fn apply(
        &self,
        counts: &[u32],
        mut resize: impl FnMut(usize, u32) -> io::Result<Details>,
    ) -> io::Result<Self> {
        if counts.len() != self.ports.len() {
            return Err(invalid());
        }
        let mut total = self.device.leds;
        for (port, &n) in self.ports.iter().zip(counts) {
            if !(port.min..=port.max).contains(&n) || (port.detected && n != port.count) {
                return Err(invalid());
            }
            total = total - port.count as usize + n as usize;
        }
        if total > MAX_LEDS {
            return Err(invalid());
        }
        let mut current = self.clone();
        // Najpierw skróć. Po każdym poleceniu sprawdź odczyt zwrotny całego
        // kontrolera, łącznie z pozostałymi strefami i ścieżką USB.
        for shrink in [true, false] {
            for (p, &n) in self.ports.iter().zip(counts) {
                if n == p.count || (n < p.count) != shrink {
                    continue;
                }
                let next = resize(p.index, n)?;
                current.device.leds = current.device.leds - p.count as usize + n as usize;
                current.zones[p.index].count = n;
                if !current.matches(&next) {
                    return Err(invalid());
                }
                current = Self::read(&next).ok_or_else(invalid)?;
            }
        }
        Ok(current)
    }

    fn update(&self, client: &mut Client, counts: &[u32]) -> io::Result<Self> {
        let (id, info) = client.locate(&self.device)?;
        if !self.matches(&info) {
            return Err(io::ErrorKind::Interrupted.into());
        }
        self.apply(counts, |index, count| client.resize_zone(id, index, count))
    }
}

impl Session {
    /// Only an explicit user edit or replay of that exact choice may resize
    /// a private controller. The A1 Gen1 driver can also change the device.
    pub fn resize_digital(
        &self,
        before: &Digital,
        expected: &SavedLengths,
        counts: &[u32],
    ) -> io::Result<Digital> {
        if self.attached() || !self.family.has_digital_ports() {
            return Err(io::ErrorKind::PermissionDenied.into());
        }
        let _guard = self.lock.lock().unwrap();
        let path = before.path()?;
        if expected.path != path {
            return Err(io::ErrorKind::Interrupted.into());
        }
        let root = path.parent().ok_or_else(invalid)?;
        fs::create_dir_all(root)?;
        let _file_lock = crate::lights::lock(&path)?;
        let mut saved = Digital::saved(&path)?;
        if expected.values != saved {
            return Err(io::ErrorKind::AlreadyExists.into());
        }
        before.remember_edits(counts, &mut saved);
        if counts.len() != before.ports.len() {
            return Err(invalid());
        }
        let staged = Digital::stage(&path, &saved)?;
        let after = before.update(&mut Client::connect(self.endpoint)?, counts)?;
        staged.persist(&path).map_err(|e| e.error)?;
        Ok(after)
    }
}

/// OpenRGB 1.1 NetworkProtocol.h: SetDeviceSpecificConfiguration (1130).
/// W tej wersji wbudowanego serwera NetworkServer.cpp obsługuje 1130
/// także w sesji v5 (index_from_id używa indeksu, COPY_STRING_FIELD
/// czyta cały pakiet JSON z NUL). Dopiero klient OpenRGB wymaga v6.
/// Przy wymianie serwera trzeba ponownie sprawdzić tę zgodność.
/// Sterownik dopuszcza tylko klucze występujące w jego własnym schemacie.
/// Żadnych flag zapisu w pamięci, kalibracji ani poleceń bezpośrednio do HID.
pub(super) fn scan_gen2(endpoint: Endpoint) -> io::Result<()> {
    if endpoint.foreign {
        return Err(io::ErrorKind::PermissionDenied.into());
    }
    let devices = discover_at(endpoint)?;
    let mut candidates = devices.iter().filter(|d| gen2(d));
    let Some(device) = candidates.next() else {
        return Ok(());
    };
    if candidates.next().is_some() {
        return Ok(());
    }
    request_gen2(&mut Client::connect(endpoint)?, device)
}

fn request_gen2(client: &mut Client, device: &Controller) -> io::Result<()> {
    let (id, before) = client.locate(device)?;
    if !gen2(device) || Digital::read(&before).is_none() {
        return Ok(());
    }
    // Po 700 ms na port. Skan tylko przy starcie prywatnej sesji.
    client.deadline = std::time::Instant::now() + std::time::Duration::from_secs(8);
    client.send(
        id,
        1130,
        b"{\"gen2_d_led1\":true,\"gen2_d_led2\":true,\"gen2_d_led3\":true,\"gen2_d_led4\":true}\0",
    )?;
    let after = client.details(id)?;
    let mut expected = device.clone();
    expected.leds = after.device.leds;
    if after.device != expected || Digital::read(&after).is_none() {
        return Err(invalid());
    }
    Ok(())
}

pub(super) fn restore(endpoint: Endpoint) -> io::Result<()> {
    if endpoint.foreign {
        return Err(io::ErrorKind::PermissionDenied.into());
    }
    for device in discover_at(endpoint)? {
        if !matches!(device.kind, 0 | 4) {
            continue;
        }
        let mut client = Client::connect(endpoint)?;
        let (_, info) = client.locate(&device)?;
        let Some(board) = Digital::read(&info) else {
            continue;
        };
        let Ok(saved) = board.snapshot() else {
            continue;
        };
        if saved.values.is_empty() {
            continue;
        }
        let _file_lock = crate::lights::lock(&saved.path)?;
        let mut values = Digital::saved(&saved.path)?;
        // 0.4.1 files have no initial/ entry. Capture the actual starting
        // count before replaying the old manual choice, not after.
        if board.remember_defaults(&mut values) {
            Digital::stage(&saved.path, &values)?
                .persist(&saved.path)
                .map_err(|e| e.error)?;
        }
        let counts = board.wanted(&values);
        if counts != board.counts() {
            board.update(&mut client, &counts)?;
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::super::{Family, zones::Zone};
    use super::*;

    fn board(counts: [u32; 2]) -> Details {
        let mut zones = ["D_LED1", "D_LED2"]
            .into_iter()
            .zip(counts)
            .map(|(name, count)| Zone {
                name: name.into(),
                kind: 1,
                min: 0,
                max: 1024,
                count,
                segmented: false,
            })
            .collect::<Vec<_>>();
        zones.extend(
            ["IO Cover", "LED_C1", "LED_CPU", "PCI-E Accent", "LED_C2"].map(|name| Zone {
                name: name.into(),
                kind: 0,
                min: 1,
                max: 1,
                count: 1,
                segmented: false,
            }),
        );
        Details {
            device: Controller {
                name: "B550 AORUS ELITE V2".into(),
                vendor: "Gigabyte".into(),
                kind: 0,
                location: r"HID: \\?\hid#vid_048d&pid_5702&col02#test".into(),
                leds: 5 + counts.iter().sum::<u32>() as usize,
            },
            zones,
            ..Details::default()
        }
    }

    #[test]
    fn two_empty_headers_are_visible_without_creating_phantom_pixels() {
        let info = board([0, 0]);
        let map = Digital::read(&info).unwrap();
        assert_eq!(map.counts(), [0, 0]);
        assert_eq!(
            map.zones().take(3).collect::<Vec<_>>(),
            [("D_LED1", 0, 0), ("D_LED2", 0, 0), ("IO Cover", 0, 1)]
        );
        assert_eq!(map.zones().count(), 7);
        assert_eq!(info.led_zones().len(), 5);
        assert!(map.ports.iter().all(|p| !p.detected && p.max == 1024));
    }

    #[test]
    fn scan_over_sdk_only_enables_gen2_and_checks_the_reply() {
        use super::super::{
            COUNT,
            tests::{describe, expect, frame, report_data, server},
        };
        use std::io::Write;
        // Dwa przykładowe wyjścia i jedna stała dioda.
        let mut controller = board([0, 0]).device;
        controller.leds = 1;
        let describe_board = |n: u32| {
            let mut device = controller.clone();
            device.leds += n as usize;
            describe(
                &device,
                &[],
                0,
                &[
                    ("D_LED1", 1, n, &[]),
                    ("D_LED2", 1, 0, &[]),
                    ("LED_C1", 0, 1, &[]),
                ],
            )
        };
        let start = describe_board(0);
        let detected = describe_board(24);
        let (mut client, job) = server(move |socket| {
            expect(socket, 0, COUNT, &[]);
            socket
                .write_all(&frame(0, COUNT, &1u32.to_le_bytes()))
                .unwrap();
            report_data(socket, 0, &start);
            expect(socket,0,1130,b"{\"gen2_d_led1\":true,\"gen2_d_led2\":true,\"gen2_d_led3\":true,\"gen2_d_led4\":true}\0");
            report_data(socket, 0, &detected);
        });
        request_gen2(&mut client, &controller).unwrap();
        job.join().unwrap();
    }

    #[test]
    fn scan_and_restore_refuse_an_external_server_before_connecting() {
        let endpoint = Endpoint {
            address: ([127, 0, 0, 1], 6742).into(),
            pid: 0,
            foreign: true,
        };
        for result in [scan_gen2(endpoint), restore(endpoint)] {
            assert_eq!(result.unwrap_err().kind(), io::ErrorKind::PermissionDenied);
        }
    }

    #[test]
    fn gen2_result_has_priority_over_a_saved_length_and_is_never_resized() {
        let mut info = board([18, 0]);
        info.zones[0].min = 18;
        info.zones[0].max = 18;
        info.zones[0].segmented = true;
        let map = Digital::read(&info).unwrap();
        assert!(map.ports()[0].detected);
        let saved = BTreeMap::from([("D_LED1".into(), 8), ("D_LED2".into(), 12)]);
        assert_eq!(map.wanted(&saved), [18, 12]);
        assert!(map.apply(&[17, 12], |_, _| panic!()).is_err());
        info.zones[0].segmented = false;
        assert_eq!(Digital::read(&info).unwrap().counts(), [0]);
    }

    #[test]
    fn aliases_and_order_do_not_move_saved_counts_between_connectors() {
        let mut info = board([0, 14]);
        info.zones[0].name = "D_LED1 Bottom".into();
        info.zones[1].name = "D_LED2 Top".into();
        info.zones.swap(0, 1);
        let map = Digital::read(&info).unwrap();
        assert_eq!(map.zones().next(), Some(("D_LED2", 0, 14)));
        assert_eq!(
            map.wanted(&BTreeMap::from([("D_LED1".into(), 17)])),
            [14, 17]
        );
        assert!(!map.ports[0].detected);
        info.zones[1].name = "D_LED2".into();
        assert!(Digital::read(&info).is_none());
    }

    #[test]
    fn old_manual_size_survives_roundtrip_and_reset_uses_the_pre_restore_count() {
        for family in [
            Family::Asus,
            Family::Msi,
            Family::Gigabyte,
            Family::CoolerMaster,
        ] {
            assert!(family.has_digital_ports());
        }
        let startup = Digital::read(&board([0, 14])).unwrap();
        let mut values = BTreeMap::from([("D_LED1".into(), 60)]);
        assert!(startup.remember_defaults(&mut values));
        for (from, to) in [(60, 80), (80, 60)] {
            let map = Digital::read(&board([from, 14])).unwrap();
            map.remember_edits(&[to, 14], &mut values);
        }
        assert_eq!(startup.wanted(&values), [60, 14]);
        assert_eq!(values["initial/D_LED1"], 0);
        assert!(!values.contains_key("initial/D_LED2"));
    }

    #[test]
    fn explicit_edit_recovers_a_broken_cache() {
        let home = tempfile::tempdir().unwrap();
        let file = home.path().join("size.json");
        for bad in [vec![b'{'], vec![0; 4097]] {
            fs::write(&file, &bad).unwrap();
            let mut values = Digital::saved(&file).unwrap();
            assert!(values.is_empty());
            assert_eq!(fs::read(&file).unwrap(), bad);
            let d = Digital::read(&board([0, 14])).unwrap();
            d.remember_edits(&[60, 14], &mut values);
            Digital::stage(&file, &values)
                .unwrap()
                .persist(&file)
                .unwrap();
            assert_eq!(d.wanted(&Digital::saved(&file).unwrap()), [60, 14]);
        }
    }

    #[test]
    fn shrinking_precedes_growth_and_each_reply_must_confirm_the_physical_board() {
        let map = Digital::read(&board([0, 14])).unwrap();
        let mut requests = Vec::new();
        let after = map
            .apply(&[14, 0], |index, count| {
                requests.push((index, count));
                Ok(if index == 1 {
                    board([0, 0])
                } else {
                    board([14, 0])
                })
            })
            .unwrap();
        assert_eq!(requests, [(1, 0), (0, 14)]);
        assert_eq!(after.counts(), [14, 0]);
        assert!(!map.matches(&board([14, 0])));
        assert!(map.apply(&[12, 14], |_, _| Ok(board([0, 14]))).is_err());
        assert!(
            map.apply(&[12, 14], |_, _| {
                let mut other = board([12, 14]);
                other.device.location.push('2');
                Ok(other)
            })
            .is_err()
        );
        assert!(map.apply(&[0, 1025], |_, _| panic!()).is_err());
    }

    #[test]
    fn aura_and_a1_headers_respect_usb_generation_and_physical_port_count() {
        let mut info = board([6, 14]);
        info.device.vendor = "CoolerMaster".into();
        info.device.kind = 4;
        info.zones[0].name = "Port 1 (Gen1)".into();
        info.zones[0].min = 6;
        info.zones[0].max = 60;
        info.zones[1].name = "Port 3, Gen2 Subport 5".into();
        info.zones[1].min = 14;
        info.zones[1].max = 14;
        for (pid, n) in [("0173", 2), ("01c9", 2), ("01cb", 1)] {
            info.device.location = format!(r"HID: \\?\hid#vid_2516&pid_{pid}#test");
            let digital = Digital::read(&info).unwrap();
            assert_eq!(digital.ports().len(), n);
            assert_eq!((digital.ports()[0].min, digital.ports()[0].max), (6, 60));
            if n == 2 {
                assert!(digital.ports()[1].detected);
                assert!(digital.apply(&[60, 15], |_, _| panic!()).is_err());
                assert!(digital.apply(&[5, 14], |_, _| panic!()).is_err());
            }
        }
        let mut info = board([0, 24]);
        info.device.vendor = "ASUS".into();
        info.device.location = r"HID: \\?\hid#vid_0b05&pid_1939#test".into();
        info.zones[0].name = "Addressable RGB Header 1".into();
        info.zones[0].max = 500;
        assert_eq!(Digital::read(&info).unwrap().counts(), [0]);
        info.zones[0].max = 501;
        assert!(Digital::read(&info).is_none());
    }

    #[test]
    fn only_supported_devices_and_verified_connectors_are_resizable() {
        let mut info = board([0, 0]);
        info.device.vendor = "MSI".into();
        assert!(Digital::read(&info).is_none());
        info.device.location = r"HID: \\?\hid#vid_1462&pid_9999#test".into();
        info.zones[0].name = "JRAINBOW2".into();
        info.zones[1].name = "JARGB 1".into();
        assert_eq!(Digital::read(&info).unwrap().counts(), [0, 0]);
        assert!(!gen2(&info.device));
        info.device.leds += 1;
        assert!(Digital::read(&info).is_none());
    }
}
