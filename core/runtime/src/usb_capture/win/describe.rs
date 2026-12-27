//! Opisy urządzenia na początek nagrania. Podłączone wcześniej urządzenie nie
//! przedstawia się już samo, a bez opisów parser nie wie, czyj to adres i które
//! raporty mogą być klawiszami.
//!
//! Składamy je z tego, co Windows wie od podłączenia. Czego nie jesteśmy pewni,
//! tego nie opisujemy. Parser ukryje wtedy treść, zamiast wziąć klawisze za dane
//! producenta.

use std::os::windows::io::AsRawHandle;

use windows::Win32::Devices::HumanInterfaceDevice::{
    HIDP_CAPS, HIDP_STATUS_SUCCESS, HidD_FreePreparsedData, HidD_GetPreparsedData, HidP_GetCaps,
    PHIDP_PREPARSED_DATA,
};
use windows::Win32::Devices::Properties::DEVPKEY_Device_Stack;
use windows::Win32::Foundation::HANDLE;

use super::super::pcap::record_header;
use super::super::{Endpoint, Interface, Moment, Place};
use super::{children, functions, id_of, leads_to, node_of, open_quietly, property, texts};
use crate::usb_record::{self, Way};
use crate::{hid, privacy};

const HID: u8 = 3;

/// Opis punktu końcowego, taki jak w opisie konfiguracji.
pub(super) type Pipe = [u8; 7];

/// Urządzenie bez podziału na funkcje ma jeden czynny interfejs, więc każdy
/// punkt końcowy jest jego. W złożonym lista potoków huba nie mówi, czyj jest
/// punkt, a kolejność, numery i liczba niczego nie dowodzą. Zostają wtedy bez
/// właściciela, a ustala go z samych raportów `usb_record::endpoints`.
pub(super) fn endpoints(
    interfaces: &[Interface],
    functions: usize,
    pipes: &[Pipe],
) -> Vec<Endpoint> {
    let (0, [only]) = (functions, interfaces) else {
        return Vec::new();
    };
    let own = |pipe: &Pipe| Endpoint {
        interface: only.number,
        address: pipe[2],
        transfer: pipe[3] & 3,
    };
    pipes.iter().map(own).collect()
}

/// Sterowniki, które podają opis raportów takim, jaki przysłało urządzenie.
/// Filtr producenta mógłby go zmienić, np. ukryć klawiaturę.
const PLAIN: [&str; 6] = ["HidUsb", "usbccgp", "USBHUB3", "usbhub", "ACPI", "USBPcap"];

fn is_plain(node: u32) -> bool {
    property(node, &DEVPKEY_Device_Stack).is_some_and(|stack| are_plain(texts(&stack)))
}

fn are_plain(mut drivers: impl Iterator<Item = String>) -> bool {
    let known = |driver: String| {
        let name = driver.rsplit('\\').next().unwrap_or_default();
        PLAIN.iter().any(|plain| plain.eq_ignore_ascii_case(name))
    };
    drivers.next().is_some_and(known) && drivers.all(known)
}

/// Opisy raportów interfejsów HID. Interfejsu bez kompletu kolekcji nie ma na
/// liście, bo brakująca mogłaby być klawiaturą.
pub(super) fn reports(place: &Place) -> Vec<(u8, Vec<u8>)> {
    let Some((node, id)) = node_of(&place.instance).filter(|(node, _)| is_plain(*node)) else {
        return Vec::new();
    };
    let mut parts = functions(node, &id);
    if parts.is_empty() {
        parts.push((0, node));
    }
    let paths = hid::paths().unwrap_or_default();
    let is_hid = |number: u8| {
        let mut all = place.interfaces.iter();
        all.any(|one| (one.number, one.class) == (number, HID))
    };
    let parts = parts.into_iter();
    parts
        .filter(|&(number, node)| is_hid(number) && is_plain(node))
        .filter_map(|(number, node)| {
            let mut collections = Vec::new();
            for id in children(node).into_iter().map(id_of) {
                let id = id?;
                if !id.get(..4)?.eq_ignore_ascii_case("HID\\") {
                    continue;
                }
                collections.push(hid::Interface {
                    path: paths.iter().find(|path| leads_to(path, &id))?.clone(),
                    instance: Some(place.instance.clone()),
                    ..hid::Interface::default()
                });
            }
            hid::describe(&mut collections);
            let read = |one: hid::Interface| Some((one.descriptor, lengths(&one.path)?));
            let read: Option<Vec<_>> = collections.into_iter().map(read).collect();
            Some((number, joined(&read?)?))
        })
        .collect()
}

/// Najdłuższy raport do komputera, do urządzenia i ustawień, z numerem.
type Lengths = [u16; 3];

/// Odpowiada sterownik HID z własnej pamięci. Uchwyt bez praw dostępu niczego
/// do urządzenia nie wysyła.
fn lengths(path: &str) -> Option<Lengths> {
    let file = open_quietly(path)?;
    let mut description = PHIDP_PREPARSED_DATA::default();
    let mut caps = HIDP_CAPS::default();
    // SAFETY: opis zwalniamy raz, po ostatnim użyciu.
    let is_known = unsafe {
        if !HidD_GetPreparsedData(HANDLE(file.as_raw_handle()), &mut description) {
            return None;
        }
        let status = HidP_GetCaps(description, &mut caps);
        HidD_FreePreparsedData(description);
        status == HIDP_STATUS_SUCCESS
    };
    is_known.then_some([
        caps.InputReportByteLength,
        caps.OutputReportByteLength,
        caps.FeatureReportByteLength,
    ])
}

/// Jeden opis interfejsu z opisów jego kolekcji.
fn joined(collections: &[(Vec<u8>, Lengths)]) -> Option<Vec<u8>> {
    let mut all = Vec::new();
    for (descriptor, lengths) in collections {
        let found = privacy::collections(descriptor)?;
        // Kolekcje jednego interfejsu odróżnia tylko numer raportu.
        let is_clear = collections.len() == 1 || privacy::are_numbered(&found);
        if found.len() != 1 || !is_clear {
            return None;
        }
        all.extend(padded(descriptor, *lengths)?);
    }
    (!all.is_empty()).then_some(all)
}

/// Windows nie daje oryginału. Odtworzony opis nie ma stałych bajtów z końca
/// raportu, więc dopisujemy je według długości, które system podaje osobno.
/// `usb_record::endpoints` polega na tym, że najdłuższy raport kolekcji ma tu
/// prawdziwą długość. `None`, gdy nie wiadomo, któremu ich brakuje.
fn padded(descriptor: &[u8], lengths: Lengths) -> Option<Vec<u8>> {
    let sizes = usb_record::sizes(descriptor)?;
    let mut data = descriptor.to_vec();
    let ways = [
        (Way::Input, 0x81),
        (Way::Output, 0x91),
        (Way::Feature, 0xb1),
    ];
    for ((way, item), length) in ways.into_iter().zip(lengths) {
        let mut own = sizes.iter().filter(|one| one.way == way);
        // Windows zawsze dolicza bajt numeru, także gdy raport go nie ma.
        let whole = u32::from(length.saturating_sub(1)) * 8;
        let Some(longest) = own.clone().max_by_key(|one| one.bits) else {
            if length == 0 {
                continue;
            }
            return None;
        };
        let missing = whole.checked_sub(longest.bits)?;
        // Krótsze od bajtu jest tylko wyrównanie.
        if missing < 8 {
            continue;
        }
        if own.nth(1).is_some() {
            // Raportów Feature nie ma na punktach końcowych.
            if way == Way::Feature {
                continue;
            }
            return None;
        }
        let (size, count) = match missing % 8 {
            0 => (8, missing / 8),
            _ => (1, missing),
        };
        let [low, high] = u16::try_from(count).ok()?.to_le_bytes();
        let end = data.pop().filter(|end| *end == 0xc0)?;
        if longest.id != 0 {
            data.extend([0x85, longest.id]);
        }
        data.extend([0x75, size, 0x96, low, high, item, 3, end]);
    }
    Some(data)
}

/// Opisy zapisane jako odczyty sprzed nagrania. USBPcap robi to samo z opcją
/// `--inject-descriptors`, ale pyta przy tym urządzenie.
#[derive(Clone, Debug)]
pub(super) struct Introduction {
    bus: u16,
    address: u16,
    /// Początek pytania i odpowiedź.
    answers: Vec<([u8; 6], Vec<u8>)>,
}

impl Introduction {
    pub fn new(place: &Place, bus: u16) -> Self {
        let device = &place.seat.device;
        let mut answers = vec![
            ([0x80, 6, 0, 1, 0, 0], device.identity.to_vec()),
            ([0x80, 6, 0, 2, 0, 0], configuration(place)),
        ];
        let reports = place.details.report_descriptors.iter();
        answers
            .extend(reports.map(|(number, data)| ([0x81, 6, 0, 0x22, *number, 0], data.clone())));
        Self {
            bus,
            address: place.address,
            answers,
        }
    }

    /// Rekordy pcap z czasem `at`, który nie może być późniejszy od pakietów.
    pub fn records(&self, at: Moment) -> Vec<u8> {
        let mut out = Vec::new();
        for ([kind, request, low, high, index, zero], data) in &self.answers {
            let Ok(length) = u16::try_from(data.len()) else {
                continue;
            };
            let [short, long] = length.to_le_bytes();
            let question = [*kind, *request, *low, *high, *index, *zero, short, long];
            self.record(at, false, &question, &mut out);
            self.record(at, true, data, &mut out);
        }
        out
    }

    /// `USBPCAP_BUFFER_CONTROL_HEADER` z `USBPcap.h`. Numer zlecenia zero mają
    /// tylko opisy dopisane, a nie podsłuchane.
    fn record(&self, at: Moment, is_answer: bool, data: &[u8], out: &mut Vec<u8>) {
        const HEADER: u16 = 28;
        const GET_DESCRIPTOR: u16 = 0x0b;
        const CONTROL_TRANSFER: u16 = 0x08;
        const CONTROL: u8 = 2;
        const COMPLETE: u8 = 3;
        let whole = u32::from(HEADER) + data.len() as u32;
        let (seconds, micros) = (at / 1_000_000, at % 1_000_000);
        out.extend(record_header(seconds as u32, micros as u32, whole, whole));
        out.extend(HEADER.to_le_bytes());
        out.extend([0; 8 + 4]);
        let function = if is_answer {
            CONTROL_TRANSFER
        } else {
            GET_DESCRIPTOR
        };
        out.extend(function.to_le_bytes());
        out.push(is_answer.into());
        out.extend(self.bus.to_le_bytes());
        out.extend(self.address.to_le_bytes());
        out.extend([0x80, CONTROL]);
        out.extend((data.len() as u32).to_le_bytes());
        out.push(if is_answer { COMPLETE } else { 0 });
        out.extend(data);
    }
}

/// Opis konfiguracji złożony z tego, co na pewno wiemy. Punktu końcowego
/// o nieznanym właścicielu tu nie ma, a poboru prądu Windows nie podaje.
fn configuration(place: &Place) -> Vec<u8> {
    let device = &place.seat.device;
    let count = place.interfaces.len() as u8;
    let mut data = vec![9, 2, 0, 0, count, device.configuration, 0, 0x80, 0];
    for one in &place.interfaces {
        let is_own = |pipe: &&Pipe| {
            let mut all = place.details.endpoints.iter();
            all.any(|end| (end.interface, end.address) == (one.number, pipe[2]))
        };
        let own: Vec<_> = device.pipes.iter().filter(is_own).collect();
        let class = [one.class, one.subclass, one.protocol];
        data.extend([9, 4, one.number, 0, own.len() as u8]);
        data.extend(class);
        data.push(0);
        if one.class == 3
            && let Some((_, bytes)) = place
                .details
                .report_descriptors
                .iter()
                .find(|(id, _)| *id == one.number)
            && let Ok(length) = u16::try_from(bytes.len())
        {
            data.extend([9, 0x21, 0x11, 1, 0, 1, 0x22]);
            data.extend(length.to_le_bytes());
        }
        data.extend(own.into_iter().flatten());
    }
    let length = data.len() as u16;
    data[2..4].copy_from_slice(&length.to_le_bytes());
    data
}

#[cfg(test)]
mod tests;
