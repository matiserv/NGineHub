//! Raporty HID urządzenia, które dzieli je między kilka kolekcji.
//!
//! Windows pokazuje każdą kolekcję jako osobne urządzenie, często z tą samą
//! stroną i funkcją HID. Właściwą wybieramy więc po numerze raportu, który
//! kolekcja sama deklaruje. Do urządzenia nic przy tym nie trafia.

use std::{thread::sleep, time::Duration};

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
    fn pause(&mut self, time: Duration);
}

/// Kolekcje, które wolno otworzyć. Zwykłej myszy ani klawiatury nie ruszamy,
/// jeśli protokół ich nie potrzebuje.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Place {
    /// `None`, gdy źródło nie podaje numeru interfejsu.
    pub interface: Option<i32>,
    /// Strona HID i funkcja. `None` w miejscu funkcji, gdy źródło jej nie podaje.
    pub usages: &'static [(u16, Option<u16>)],
}

impl Place {
    fn contains(&self, info: &DeviceInfo) -> bool {
        self.interface
            .is_none_or(|number| number == info.interface_number())
            && self.usages.iter().any(|&(page, usage)| {
                page == info.usage_page() && usage.is_none_or(|usage| usage == info.usage())
            })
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
}

impl Collection {
    fn open(info: &DeviceInfo, instance: &str) -> Option<Self> {
        let device = hid::open_instance_path(info.path().to_str().ok()?, instance).ok()?;
        let mut descriptor = [0; hid::MAX_REPORT_DESCRIPTOR_SIZE];
        let length = device.get_report_descriptor(&mut descriptor).ok()?;
        Some(Self {
            device,
            reports: declared_reports(&descriptor[..length]),
        })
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
    fn collection(&self, kind: Kind, id: u8) -> Result<&HidDevice, Error> {
        let mut matching = self
            .0
            .iter()
            .filter(|collection| collection.reports.contains(&(kind, id)));
        let found = matching.next().ok_or(Error::Unavailable)?;
        match matching.next() {
            Some(_) => Err(Error::Ambiguous),
            None => Ok(&found.device),
        }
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
        // GearHub Bluetooth adds a report ID and envelope to its 64-byte block.
        let mut report = [0; 66];
        let received = device
            .read_timeout(&mut report, wait.as_millis() as i32)
            .map_err(|_| Error::Unavailable)?;
        Ok((received > 0).then(|| report[..received].to_vec()))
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
