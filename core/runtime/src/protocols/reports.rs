//! Raporty HID urządzenia, które dzieli je między kilka kolekcji.
//!
//! Windows pokazuje każdą kolekcję jako osobne urządzenie, często z tą samą
//! stroną i funkcją HID. Właściwą wybieramy więc po numerze raportu, który
//! kolekcja sama deklaruje. Do urządzenia nic przy tym nie trafia.

use std::{
    thread::sleep,
    time::{Duration, Instant},
};

use crate::{
    adapters::UsbInstance,
    device::Error,
    hid::{self, DeviceInfo, HidDevice},
};

/// Rozmowa z urządzeniem. Pierwszy bajt raportu to zawsze jego numer, a zero
/// oznacza raport bez numeru. Testy podstawiają urządzenie w pamięci.
pub trait Port {
    /// Length of one Feature report in HIDAPI's buffer, including the
    /// mandatory leading zero for an unnumbered report. The collection's
    /// maximum length alone cannot distinguish multiple protocol generations.
    fn feature_size(&self, _id: u8) -> Option<usize> {
        None
    }
    fn send_feature(&mut self, report: &[u8]) -> Result<(), Error>;
    /// Czyta raport o podanym numerze i długości razem z numerem.
    fn feature(&mut self, id: u8, length: usize) -> Result<Vec<u8>, Error>;
    fn send_output(&mut self, report: &[u8]) -> Result<(), Error>;
    /// `None` oznacza, że w podanym czasie nic nie przyszło.
    fn input(&mut self, id: u8, wait: Duration) -> Result<Option<Vec<u8>>, Error>;
    /// Raport wejściowy pobrany na żądanie, razem z numerem. Potrzebują go
    /// urządzenia, które odpowiedzi same nie wysyłają.
    fn fetch_input(&mut self, _id: u8, _length: usize) -> Result<Vec<u8>, Error> {
        Err(Error::Unavailable)
    }
    /// Najnowszy ze stanów wysyłanych bez pytania, spośród podanych raportów.
    /// Starsze przepadają, a dziennik ich nie widzi. Pusta lista to dowolny.
    fn stream(&mut self, _ids: &[u8], _wait: Duration) -> Result<Option<Vec<u8>>, Error> {
        Err(Error::Unavailable)
    }
    /// Pierwszy raport o tym numerze, który pasuje. Reszta przepada i nie trafia
    /// do dziennika, bo kontroler wysyła swój stan nawet tysiąc razy na sekundę.
    fn matching(
        &mut self,
        id: u8,
        wait: Duration,
        accept: &dyn Fn(&[u8]) -> bool,
    ) -> Result<Option<Vec<u8>>, Error> {
        let deadline = Instant::now() + wait;
        while let Some(report) = self.input(id, wait)? {
            if accept(&report) {
                return Ok(Some(report));
            }
            if Instant::now() >= deadline {
                break;
            }
        }
        Ok(None)
    }
    fn pause(&mut self, time: Duration);
}

/// Kolekcje, które wolno otworzyć. Zwykłej myszy ani klawiatury nie ruszamy,
/// jeśli protokół ich nie potrzebuje.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Place {
    /// `None`, gdy źródło nie podaje numeru interfejsu.
    pub interface: Option<i32>,
    /// Strona HID i funkcja. `None` w miejscu funkcji, gdy źródło jej nie podaje.
    /// Pusta lista to cały interfejs bez zwykłej myszy i klawiatury.
    pub usages: &'static [(u16, Option<u16>)],
}

impl Place {
    fn contains(&self, info: &DeviceInfo) -> bool {
        self.interface
            .is_none_or(|number| number == info.interface_number())
            && self.has_usage(info.usage_page(), info.usage())
    }

    fn has_usage(&self, page: u16, usage: u16) -> bool {
        if self.usages.is_empty() {
            const MOUSE: (u16, u16) = (1, 2);
            const KEYBOARD: (u16, u16) = (1, 6);
            return self.interface.is_some() && ![MOUSE, KEYBOARD].contains(&(page, usage));
        }
        self.usages
            .iter()
            .any(|&(known, number)| known == page && number.is_none_or(|number| number == usage))
    }

    /// Otwiera kolekcje dokładnie tego egzemplarza USB.
    pub fn open(&self, usb: &UsbInstance) -> Result<HidPort, Error> {
        let mut collections = hid::instance_collections(usb.vid, usb.pid, &usb.id)?;
        collections.retain(|info| self.contains(info));
        if collections.is_empty() {
            return Err(Error::Unavailable);
        }
        // Na Linuksie kilka kolekcji z jednego deskryptora wskazuje ten
        // sam hidraw. Dwa uchwyty zdublowałyby wszystkie numery raportów.
        #[cfg(target_os = "linux")]
        {
            let mut paths = std::collections::HashSet::new();
            collections.retain(|info| paths.insert(info.path().to_owned()));
        }
        let opened: Option<Vec<_>> = collections
            .iter()
            .map(|info| Collection::open(info, &usb.id))
            .collect();
        opened.map(HidPort).ok_or(Error::Unavailable)
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Kind {
    Input,
    Output,
    Feature,
}

struct Collection {
    device: HidDevice,
    reports: Vec<(Kind, u8)>,
    #[cfg(windows)]
    path: String,
    #[cfg(windows)]
    instance: String,
    /// Drugi uchwyt, otwierany dopiero przy pierwszym `fetch_input`.
    #[cfg(windows)]
    requests: Option<hid::Requests>,
}

impl Collection {
    fn open(info: &DeviceInfo, instance: &str) -> Option<Self> {
        let path = info.path().to_str().ok()?;
        let device = hid::open_instance_path(path, instance).ok()?;
        let mut descriptor = [0; hid::MAX_REPORT_DESCRIPTOR_SIZE];
        let length = device.get_report_descriptor(&mut descriptor).ok()?;
        Some(Self {
            device,
            reports: declared_reports(&descriptor[..length]),
            #[cfg(windows)]
            path: path.into(),
            #[cfg(windows)]
            instance: instance.into(),
            #[cfg(windows)]
            requests: None,
        })
    }

    #[cfg(windows)]
    fn fetch_input(&mut self, report: &mut [u8]) -> Option<usize> {
        if self.requests.is_none() {
            self.requests = hid::Requests::open_checked(&self.path, Some(&self.instance)).ok();
        }
        self.requests.as_ref()?.input(report).ok()?;
        Some(report.len())
    }

    #[cfg(target_os = "linux")]
    fn fetch_input(&mut self, report: &mut [u8]) -> Option<usize> {
        self.device.get_input_report(report).ok()
    }
}

/// Czyta z opisu HID rodzaje i numery raportów. Resztę opisu pomija.
fn declared_reports(descriptor: &[u8]) -> Vec<(Kind, u8)> {
    const REPORT_ID: u8 = 0x84;
    const INPUT: u8 = 0x80;
    const OUTPUT: u8 = 0x90;
    const FEATURE: u8 = 0xb0;
    let mut reports = Vec::new();
    let mut id = 0;
    let mut rest = descriptor;
    while let Some((&prefix, data)) = rest.split_first() {
        // Dwa najniższe bity podają liczbę bajtów danych: 0, 1, 2 albo 4.
        let size = [0, 1, 2, 4][usize::from(prefix & 0x03)];
        let Some((value, next)) = data.split_at_checked(size) else {
            break;
        };
        let kind = match prefix & 0xfc {
            REPORT_ID => {
                id = value.first().copied().unwrap_or_default();
                None
            }
            INPUT => Some(Kind::Input),
            OUTPUT => Some(Kind::Output),
            FEATURE => Some(Kind::Feature),
            _ => None,
        };
        if let Some(kind) = kind
            && !reports.contains(&(kind, id))
        {
            reports.push((kind, id));
        }
        rest = next;
    }
    reports
}

/// Rodzaj raportu literą i jego numer, do spisu urządzeń.
#[cfg(target_os = "linux")]
pub(crate) fn numbers(descriptor: &[u8]) -> Vec<(char, u8)> {
    let mark = |kind| match kind {
        Kind::Input => 'i',
        Kind::Output => 'o',
        Kind::Feature => 'f',
    };
    let reports = declared_reports(descriptor);
    reports
        .into_iter()
        .map(|(kind, id)| (mark(kind), id))
        .collect()
}

pub struct HidPort(Vec<Collection>);

impl HidPort {
    /// Raport zadeklarowany w dwóch kolekcjach mógłby trafić nie tam, gdzie
    /// trzeba, dlatego wtedy niczego nie wysyłamy.
    fn position(&self, kind: Kind, id: u8) -> Result<usize, Error> {
        let declares = |collection: &Collection| collection.reports.contains(&(kind, id));
        let first = self.0.iter().position(declares).ok_or(Error::Unavailable)?;
        match self.0[first + 1..].iter().any(declares) {
            true => Err(Error::Ambiguous),
            false => Ok(first),
        }
    }

    fn collection(&self, kind: Kind, id: u8) -> Result<&HidDevice, Error> {
        Ok(&self.0[self.position(kind, id)?].device)
    }
}

impl Port for HidPort {
    fn feature_size(&self, id: u8) -> Option<usize> {
        let device = self.collection(Kind::Feature, id).ok()?;
        let mut descriptor = [0; hid::MAX_REPORT_DESCRIPTOR_SIZE];
        let length = device.get_report_descriptor(&mut descriptor).ok()?;
        feature_size(&descriptor[..length], id)
    }

    fn send_feature(&mut self, report: &[u8]) -> Result<(), Error> {
        let device = self.collection(Kind::Feature, report[0])?;
        hid::send(device, report, true).map_err(|_| Error::Unavailable)
    }

    fn feature(&mut self, id: u8, length: usize) -> Result<Vec<u8>, Error> {
        let device = self.collection(Kind::Feature, id)?;
        let mut report = vec![0; length];
        report[0] = id;
        let received = device
            .get_feature_report(&mut report)
            .map_err(|_| Error::Unavailable)?;
        report.truncate(received);
        Ok(report)
    }

    fn send_output(&mut self, report: &[u8]) -> Result<(), Error> {
        let device = self.collection(Kind::Output, report[0])?;
        hid::send(device, report, false).map_err(|_| Error::Unavailable)
    }

    fn input(&mut self, id: u8, wait: Duration) -> Result<Option<Vec<u8>>, Error> {
        let device = self.collection(Kind::Input, id)?;
        // GearHub przez Bluetooth daje 66 bajtów, a EPOS 107.
        let mut report = [0; 128];
        let received = device
            .read_timeout(&mut report, wait.as_millis() as i32)
            .map_err(|_| Error::Unavailable)?;
        Ok((received > 0).then(|| report[..received].to_vec()))
    }

    fn fetch_input(&mut self, id: u8, length: usize) -> Result<Vec<u8>, Error> {
        let index = self.position(Kind::Input, id)?;
        let mut report = vec![0; length];
        report[0] = id;
        let received = self.0[index]
            .fetch_input(&mut report)
            .ok_or(Error::Unavailable)?;
        report.truncate(received);
        Ok(report)
    }

    fn stream(&mut self, ids: &[u8], wait: Duration) -> Result<Option<Vec<u8>>, Error> {
        /// Tyle raportów mieści kolejka systemu. Szybszy kontroler nie może
        /// zatrzymać odczytu na zawsze.
        const QUEUED: usize = 128;
        let sends = |collection: &&Collection| {
            let mut reports = collection.reports.iter();
            reports.any(|(kind, id)| *kind == Kind::Input && (ids.is_empty() || ids.contains(id)))
        };
        let mut matching = self.0.iter().filter(sends);
        let device = &matching.next().ok_or(Error::Unavailable)?.device;
        if matching.next().is_some() {
            return Err(Error::Ambiguous);
        }
        let deadline = Instant::now() + wait;
        let mut newest = None;
        for _ in 0..QUEUED {
            let patience = match newest {
                None => deadline.saturating_duration_since(Instant::now()),
                Some(_) => Duration::ZERO,
            };
            let mut report = [0; 128];
            let received = device
                .read_pad(&mut report, patience.as_millis() as i32)
                .map_err(|_| Error::Unavailable)?;
            if received == 0 {
                if newest.is_some() || Instant::now() >= deadline {
                    break;
                }
            } else if ids.is_empty() || ids.contains(&report[0]) {
                newest = Some(report[..received].to_vec());
            }
        }
        Ok(newest)
    }

    fn matching(
        &mut self,
        id: u8,
        wait: Duration,
        accept: &dyn Fn(&[u8]) -> bool,
    ) -> Result<Option<Vec<u8>>, Error> {
        let device = self.collection(Kind::Input, id)?;
        let deadline = Instant::now() + wait;
        loop {
            let left = deadline.saturating_duration_since(Instant::now());
            let mut report = [0; 128];
            let received = device
                .read_pad(&mut report, left.as_millis() as i32)
                .map_err(|_| Error::Unavailable)?;
            if received > 0 && accept(&report[..received]) {
                return Ok(Some(report[..received].to_vec()));
            }
            if left.is_zero() {
                return Ok(None);
            }
        }
    }

    fn pause(&mut self, time: Duration) {
        sleep(time);
    }
}

pub fn feature_size(mut bytes: &[u8], wanted: u8) -> Option<usize> {
    let (mut id, mut size, mut count) = (0u8, 0usize, 0usize);
    let mut stack = Vec::new();
    let mut bits = 0usize;
    while let Some((&tag, rest)) = bytes.split_first() {
        if tag == 0xfe {
            return None;
        }
        let n = [0, 1, 2, 4][(tag & 3) as usize];
        let (raw, next) = rest.split_at_checked(n)?;
        bytes = next;
        let mut data = [0; 4];
        data[..n].copy_from_slice(raw);
        let value = u32::from_le_bytes(data) as usize;
        match tag & 0xfc {
            0x74 => size = value,
            0x84 => id = value.try_into().ok()?,
            0x94 => count = value,
            0xa4 => stack.push((id, size, count)),
            0xb4 => (id, size, count) = stack.pop()?,
            0xb0 if id == wanted => {
                if size == 0 || count == 0 {
                    return None;
                }
                bits = bits.checked_add(size.checked_mul(count)?)?;
            }
            _ => {}
        }
    }
    (bits > 0 && stack.is_empty()).then(|| bits.div_ceil(8) + 1)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn report_lengths_count_padding_and_keep_ids_and_directions_independent() {
        let descriptor = [
            0x75, 8, 0x95, 63, 0x85, 0xa1, 0xb1, 2, 0xa4, 0x85, 0xa0, 0x96, 0x10, 0x04, 0xb1, 2,
            0xb4, 0x91, 2,
        ];
        assert_eq!(feature_size(&descriptor, 0xa0), Some(1041));
        assert_eq!(feature_size(&descriptor, 0xa1), Some(64));
        assert_eq!(feature_size(&descriptor, 0), None);
        assert_eq!(
            feature_size(&[0x75, 1, 0x95, 3, 0xb1, 2, 0x95, 6, 0xb1, 1], 0),
            Some(3)
        );
        assert_eq!(feature_size(&descriptor[..14], 0xa0), None);
    }

    #[test]
    fn an_interface_without_named_usages_leaves_the_plain_mouse_and_keyboard_alone() {
        let place = |interface, usages| Place { interface, usages };
        let whole = place(Some(2), &[]);
        assert!(whole.has_usage(1, 0) && whole.has_usage(0xff00, 1));
        assert!(!whole.has_usage(1, 2) && !whole.has_usage(1, 6));
        // Bez numeru interfejsu pusta lista objęłaby całe urządzenie.
        assert!(!place(None, &[]).has_usage(0xff00, 1));
        let named = place(None, &[(0xff00, None), (1, Some(0))]);
        assert!(named.has_usage(0xff00, 7) && named.has_usage(1, 0));
        assert!(!named.has_usage(1, 2));
    }

    #[test]
    fn reports_are_found_by_kind_and_number() {
        #[rustfmt::skip]
        let descriptor = [
            0x06, 0x00, 0xff, 0x09, 0x01, 0xa1, 0x01, // kolekcja producenta
            0x85, 0x04, 0x75, 0x08, 0x96, 0x07, 0x02, 0xb1, 0x02,
            0x85, 0x05, 0x95, 0x05, 0xb1, 0x02, 0x81, 0x02, 0x81, 0x02,
            0xc0,
        ];
        let expected = [(Kind::Feature, 4), (Kind::Feature, 5), (Kind::Input, 5)];
        assert_eq!(declared_reports(&descriptor), expected);
    }

    #[test]
    fn a_report_without_a_number_counts_as_zero_and_a_cut_descriptor_is_safe() {
        assert_eq!(declared_reports(&[0xb1, 0x02]), [(Kind::Feature, 0)]);
        assert_eq!(declared_reports(&[0x91, 0x02, 0x85]), [(Kind::Output, 0)]);
    }
}
