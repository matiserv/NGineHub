//! Opis z danych systemu musi przejść przez ten sam parser co nagrania.

use std::io::{self, Read};
use std::time::Duration;

use super::super::super::pcap::{LINK_USBPCAP, file_header};
use super::super::super::sieve::Sieve;
use super::super::super::{Finish, Got, Limits, Writer, launch};
use super::super::{Details, Device, Seat};
use super::*;
use crate::privacy::Reason;
use crate::trace::Kind;
use crate::usb_record::{self, Description, Part, Problem, Recording, Row, Wanted};

const MODEL: (u16, u16) = (0x1234, 0x5678);
const SECOND: u32 = 1_700_000_000;

/// Klawiatura z raportem `01`.
const KEYS: &[u8] = &[
    0x05, 0x01, 0x09, 0x06, 0xa1, 0x01, 0x85, 0x01, 0x05, 0x07, 0x19, 0x00, 0x29, 0x65, 0x95, 0x08,
    0x75, 0x08, 0x81, 0x00, 0xc0,
];
/// Producent z raportem `10` w obie strony.
const VENDOR: &[u8] = &[
    0x06, 0x00, 0xff, 0x09, 0x01, 0xa1, 0x01, 0x85, 0x10, 0x75, 0x08, 0x95, 0x06, 0x09, 0x01, 0x81,
    0x00, 0x09, 0x01, 0x91, 0x00, 0xc0,
];
/// Klawiatura z trybu BIOS, bez numeru raportu.
const BOOT: &[u8] = &[
    0x05, 0x01, 0x09, 0x06, 0xa1, 0x01, 0x05, 0x07, 0x19, 0x00, 0x29, 0x65, 0x95, 0x08, 0x75, 0x08,
    0x81, 0x00, 0xc0,
];

/// Producent z jednym raportem tej samej długości w obie strony.
fn vendor(id: u8, size: u8) -> Vec<u8> {
    let mut data = vec![
        0x06, 0x00, 0xff, 0x09, 0x01, 0xa1, 0x01, 0x85, id, 0x75, 0x08,
    ];
    data.extend([
        0x95, size, 0x09, 0x01, 0x81, 0x02, 0x09, 0x01, 0x91, 0x02, 0xc0,
    ]);
    data
}

const fn interface(number: u8, class: u8, subclass: u8, protocol: u8) -> Interface {
    Interface {
        number,
        class,
        subclass,
        protocol,
    }
}

fn pipe(address: u8, transfer: u8) -> Pipe {
    [7, 5, address, transfer, 64, 0, 1]
}

/// Miejsce, jakie zwróciłyby `find` i `describe`.
fn place(
    functions: usize,
    interfaces: &[Interface],
    pipes: &[Pipe],
    reports: &[(u8, Vec<u8>)],
) -> Place {
    let mut identity = [0; 18];
    identity[..2].copy_from_slice(&[18, 1]);
    identity[8..10].copy_from_slice(&MODEL.0.to_le_bytes());
    identity[10..12].copy_from_slice(&MODEL.1.to_le_bytes());
    Place {
        instance: String::new(),
        vid: MODEL.0,
        pid: MODEL.1,
        bus: Some(1),
        address: 5,
        interfaces: interfaces.to_vec(),
        details: Details {
            endpoints: endpoints(interfaces, functions, pipes),
            report_descriptors: reports.to_vec(),
            ..Details::default()
        },
        seat: Seat {
            hub: String::new(),
            port: 1,
            device: Device {
                identity,
                configuration: 1,
                pipes: pipes.to_vec(),
            },
        },
    }
}

/// Nagranie bez żadnego opisu, takie jak z podłączonego wcześniej urządzenia.
#[derive(Default)]
struct Traffic {
    data: Vec<u8>,
    count: u32,
    /// Pełne sekundy od początku.
    pause: u32,
}

impl Traffic {
    fn packet(&mut self, endpoint: u8, transfer: u8, end: bool, stage: Option<u8>, data: &[u8]) {
        self.count += 1;
        let header = 27 + u16::from(stage.is_some());
        let whole = u32::from(header) + data.len() as u32;
        let out = &mut self.data;
        let at = SECOND + self.pause;
        out.extend(record_header(at, self.count, whole, whole));
        out.extend(header.to_le_bytes());
        out.extend(0xffff_8000_0000_1000u64.to_le_bytes());
        out.extend([0; 6]);
        out.extend([end.into(), 1, 0, 5, 0, endpoint, transfer]);
        out.extend((data.len() as u32).to_le_bytes());
        out.extend(stage);
        out.extend(data);
    }

    fn input(&mut self, endpoint: u8, data: &[u8]) {
        self.packet(endpoint, 1, true, None, data);
    }

    /// SET_REPORT wysłany przez program producenta.
    fn command(&mut self, interface: u8, data: &[u8]) {
        let length = data.len() as u8;
        let setup = [0x21, 9, data[0], 2, interface, 0, length, 0];
        self.packet(0, 2, false, Some(0), &[&setup, data].concat());
        self.packet(0, 2, true, Some(3), &[]);
    }
}

struct Source {
    introduction: Introduction,
    data: io::Cursor<Vec<u8>>,
}

impl Writer for Source {
    fn read(&mut self, buffer: &mut [u8], _: Duration) -> io::Result<Got> {
        Ok(match self.data.read(buffer)? {
            0 => Got::End,
            length => Got::Data(length),
        })
    }

    fn excuse(&mut self, _: bool) -> Finish {
        Finish::Interrupted
    }

    fn introduce(&mut self, at: Moment) -> Vec<u8> {
        self.introduction.records(at)
    }
}

/// Cała droga: źródło, sito, kolejka i parser, bez podłączonego urządzenia.
fn record(place: &Place, traffic: Traffic) -> Result<Recording, Problem> {
    let data = [&file_header(LINK_USBPCAP)[..], &traffic.data].concat();
    let source = Source {
        introduction: Introduction::new(place, 1),
        data: io::Cursor::new(data),
    };
    let sieve = Sieve::new(1, place.address);
    let (capture, stream) = launch(source, sieve, || true, Limits::default(), |_| {}).unwrap();
    let wanted = Wanted {
        model: MODEL,
        connected: &[],
        serials: &[],
    };
    let read = usb_record::read(stream, &wanted);
    // Dopisane opisy nie udają podsłuchanych pakietów.
    let progress = capture.progress();
    assert_eq!(progress.packets, u64::from(traffic.count));
    assert_eq!(progress.bytes, traffic.data.len() as u64);
    read.map(|mut capture| capture.finish(None))
}

fn part(recording: &Recording, name: &str) -> Part {
    let [unit] = &recording.units[..] else {
        panic!("{} units", recording.units.len());
    };
    let mut parts = unit.parts.iter();
    let part = parts.find(|part| part.place.name() == name);
    part.unwrap_or_else(|| panic!("no {name}")).clone()
}

/// Rodzaje operacji, które mają w raporcie własny wiersz.
fn kinds(part: &Part) -> Vec<Kind> {
    let rows = part.groups.iter().flat_map(|(_, rows)| rows);
    rows.filter_map(|row| match row {
        Row::Op(op) => Some(op.kind),
        _ => None,
    })
    .collect()
}

#[test]
fn a_mixed_device_keeps_vendor_replies_and_hides_the_keys() {
    let both = [KEYS, VENDOR].concat();
    let place = place(
        0,
        &[interface(0, 3, 0, 0)],
        &[pipe(0x81, 3), pipe(0x02, 3)],
        &[(0, both.clone())],
    );
    let mut traffic = Traffic::default();
    traffic.input(0x81, &[1, 0, 4, 0, 0, 0, 0, 0, 0]);
    traffic.input(0x81, &[1, 0, 0, 0, 0, 0, 0, 0, 0]);
    // Polecenie zaraz po klawiszu mogłoby być reakcją na niego.
    traffic.pause += 4;
    traffic.command(0, &[0x10, 7, 1, 0, 0, 0, 0]);
    traffic.input(0x81, &[0x10, 7, 1, 2, 0, 0, 0]);
    traffic.pause += 4;
    traffic.input(0x81, &[1, 0, 5, 0, 0, 0, 0, 0, 0]);
    let recording = record(&place, traffic).unwrap();
    assert_eq!((recording.model, recording.tool), (MODEL, "usbpcap"));
    let part = part(&recording, "if0");
    assert_eq!(part.description, Description::Recording);
    assert_eq!(part.descriptor, both);
    assert_eq!(kinds(&part), [Kind::Write, Kind::Read]);
    assert_eq!(recording.tally.count(Reason::Input), 3);
    assert!(!recording.lacks_replies());
}

#[test]
fn an_endpoint_finds_its_interface_by_its_reports_and_not_by_its_number() {
    // Punkty idą odwrotnie do interfejsów. Dopasowanie po kolei pokazałoby
    // klawisze jako odpowiedzi producenta.
    let place = place(
        2,
        &[interface(0, 3, 0, 0), interface(1, 3, 1, 1)],
        &[pipe(0x81, 3), pipe(0x82, 3)],
        &[(0, VENDOR.to_vec()), (1, BOOT.to_vec())],
    );
    assert!(place.details.endpoints.is_empty());
    let mut traffic = Traffic::default();
    traffic.command(0, &[0x10, 7, 1, 0, 0, 0, 0]);
    traffic.input(0x82, &[0x10, 7, 1, 2, 0, 0, 0]);
    traffic.pause += 4;
    traffic.input(0x81, &[0x10, 0, 4, 5, 0, 0, 0, 0]);
    let recording = record(&place, traffic).unwrap();
    let part = part(&recording, "if0");
    assert_eq!(
        (part.description, &part.matched[..]),
        (Description::Recording, &[0x82][..])
    );
    assert_eq!(kinds(&part), [Kind::Write, Kind::Read]);
    assert_eq!(recording.tally.count(Reason::Input), 1);
    assert!(!recording.lacks_replies());
}

#[test]
fn a_headset_with_sound_keeps_its_replies() {
    let place = place(
        2,
        &[interface(0, 1, 1, 0), interface(3, 3, 0, 0)],
        &[pipe(0x01, 1), pipe(0x82, 1), pipe(0x83, 3), pipe(0x84, 3)],
        &[(3, vendor(0x10, 63))],
    );
    let report = |bytes: &[u8]| {
        let mut report = bytes.to_vec();
        report.resize(64, 0);
        report
    };
    let mut traffic = Traffic::default();
    traffic.command(3, &report(&[0x10, 7, 1]));
    // Stan głośności z punktu, który należy do dźwięku.
    traffic.input(0x84, &[1, 2]);
    traffic.input(0x83, &report(&[0x10, 7, 1, 2]));
    let recording = record(&place, traffic).unwrap();
    assert_eq!(recording.units[0].parts.len(), 1);
    let part = part(&recording, "if3");
    assert_eq!(kinds(&part), [Kind::Write, Kind::Read]);
    assert_eq!(part.matched, [0x83]);
}

#[test]
fn a_function_of_an_unknown_kind_or_without_a_description_hides_every_reply() {
    let known = (0, VENDOR.to_vec());
    for (other, reports) in [
        // Windows nie podał klasy, sterownik producenta albo kontroler gier.
        (interface(1, 0, 0, 0), vec![known.clone()]),
        (interface(1, 3, 0, 0), vec![known.clone()]),
        (interface(1, 0xff, 0x5d, 1), vec![known]),
    ] {
        let place = place(
            2,
            &[interface(0, 3, 0, 0), other],
            &[pipe(0x81, 3), pipe(0x82, 3)],
            &reports,
        );
        let mut traffic = Traffic::default();
        traffic.command(0, &[0x10, 7, 1, 0, 0, 0, 0]);
        traffic.input(0x81, &[0x10, 7, 1, 2, 0, 0, 0]);
        let recording = record(&place, traffic).unwrap();
        assert_eq!(kinds(&part(&recording, "if0")), [Kind::Write]);
        assert_eq!(recording.tally.count(Reason::Undescribed), 1);
    }
}

#[test]
fn twins_that_differ_only_in_bytes_windows_does_not_describe_stay_ambiguous() {
    // Oba raporty mają naprawdę 20 bajtów. Opis drugiego kończy się po 18.
    let first = joined(&[(vendor(0x11, 19), [20, 20, 0])]).unwrap();
    let second = joined(&[(vendor(0x11, 17), [20, 20, 0])]).unwrap();
    assert_ne!(first, second);
    let place = place(
        2,
        &[interface(0, 3, 0, 0), interface(1, 3, 0, 0)],
        &[pipe(0x81, 3), pipe(0x82, 3)],
        &[(0, first), (1, second)],
    );
    let mut report = vec![0x11, 7, 1, 9];
    report.resize(20, 0);
    let mut traffic = Traffic::default();
    for n in 0..50 {
        report[2] = n;
        traffic.command(0, &report);
        traffic.input(0x81, &report);
        traffic.command(1, &report);
        traffic.input(0x82, &report);
    }
    let recording = record(&place, traffic).unwrap();
    for name in ["if0", "if1"] {
        let kinds = kinds(&part(&recording, name));
        assert!(!kinds.is_empty() && kinds.iter().all(|kind| *kind == Kind::Write));
    }
    assert_eq!(recording.tally.count(Reason::Undescribed), 100);
}

#[test]
fn an_interface_without_a_description_keeps_only_commands() {
    let place = place(0, &[interface(0, 3, 0, 0)], &[pipe(0x81, 3)], &[]);
    let mut traffic = Traffic::default();
    traffic.command(0, &[0x10, 7, 1, 0, 0, 0, 0]);
    traffic.input(0x81, &[0x10, 7, 1, 2, 0, 0, 0]);
    let recording = record(&place, traffic).unwrap();
    let part = part(&recording, "if0");
    assert_eq!(part.description, Description::Missing);
    assert_eq!(kinds(&part), [Kind::Write]);
    assert_eq!(recording.tally.count(Reason::Undescribed), 1);
}

#[test]
fn a_recording_without_packets_still_names_its_device() {
    let place = place(0, &[interface(0, 3, 0, 0)], &[], &[]);
    let read = record(&place, Traffic::default());
    assert_eq!(read, Err(Problem::NoRequests));
}

#[test]
fn only_a_device_without_separate_functions_places_its_endpoints() {
    let (first, second) = (interface(1, 3, 0, 0), interface(2, 3, 0, 0));
    let pipes = [pipe(0x81, 3), pipe(0x03, 3)];
    let owners = |functions, interfaces: &[Interface]| {
        let found = endpoints(interfaces, functions, &pipes);
        let pair = |end: Endpoint| (end.interface, end.address);
        found.into_iter().map(pair).collect::<Vec<_>>()
    };
    assert_eq!(owners(0, &[first]), [(1, 0x81), (1, 0x03)]);
    assert!(owners(0, &[]).is_empty());
    assert!(owners(1, &[first]).is_empty());
    // Tyle samo punktów co interfejsów nadal nie mówi, który jest czyj.
    assert!(owners(2, &[first, second]).is_empty());
}

#[test]
fn a_foreign_driver_between_windows_and_the_device_gives_no_description() {
    let plain = |names: &[&str]| are_plain(names.iter().map(|name| format!(r"\Driver\{name}")));
    assert!(plain(&["HidUsb", "usbccgp"]));
    assert!(plain(&["HIDUSB", "ACPI", "USBPcap", "USBHUB3"]));
    assert!(!plain(&["mshidkmdf", "sshid", "usbccgp"]));
    assert!(!plain(&["HidUsb", "RzDev_0084", "usbccgp"]));
    assert!(!plain(&[]));
}

#[test]
fn collections_make_one_description_only_when_all_of_them_agree() {
    let keys = (KEYS.to_vec(), [9, 0, 0]);
    let vendor = (VENDOR.to_vec(), [7, 7, 0]);
    let boot = (BOOT.to_vec(), [9, 0, 0]);
    let both = joined(&[keys.clone(), vendor.clone()]).unwrap();
    assert_eq!(both, [KEYS, VENDOR].concat());
    assert_eq!(privacy::collections(&both).unwrap().len(), 2);
    assert_eq!(joined(std::slice::from_ref(&boot)).unwrap(), BOOT);
    // Bez numeru nic nie odróżnia klawiszy od reszty.
    assert_eq!(joined(&[vendor.clone(), boot]), None);
    assert_eq!(joined(&[]), None);
    for spoiled in [
        (Vec::new(), [0; 3]),
        (KEYS.to_vec(), [8, 0, 0]),
        (KEYS.to_vec(), [9, 2, 0]),
        (KEYS[..KEYS.len() - 1].to_vec(), [9, 0, 0]),
        (both, [9, 7, 0]),
    ] {
        assert_eq!(joined(&[vendor.clone(), spoiled]), None);
    }
}

#[test]
fn constant_bytes_missing_from_a_rebuilt_description_are_put_back() {
    let length = |descriptor: &[u8], way| {
        let sizes = usb_record::sizes(descriptor).unwrap();
        let mut own = sizes.into_iter().filter(|one| one.way == way);
        own.next().map(|one| one.bits / 8)
    };
    let same = joined(&[(VENDOR.to_vec(), [7, 7, 0])]).unwrap();
    assert_eq!(same, VENDOR);
    let longer = joined(&[(VENDOR.to_vec(), [7, 9, 0])]).unwrap();
    assert_eq!(length(&longer, Way::Input), Some(6));
    assert_eq!(length(&longer, Way::Output), Some(8));
    // Dopisane pola nie zmieniają tego, co uznajemy za wejście.
    let keys = joined(&[(BOOT.to_vec(), [17, 0, 0])]).unwrap();
    assert_eq!(length(&keys, Way::Input), Some(16));
    let inputs = |one: &[u8]| privacy::spot(None, privacy::collections(one).as_deref());
    assert_eq!(inputs(&keys), inputs(BOOT));
    assert_eq!(inputs(&longer), inputs(VENDOR));
    // Raport dłuższy, niż twierdzi Windows, albo bez pól.
    assert_eq!(joined(&[(VENDOR.to_vec(), [7, 6, 0])]), None);
    assert_eq!(joined(&[(VENDOR.to_vec(), [7, 7, 5])]), None);
    // Dwa raporty kolekcji: nie wiadomo, który jest krótszy od prawdziwego.
    let mut two = VENDOR[..VENDOR.len() - 1].to_vec();
    two.extend([
        0x85, 0x12, 0x09, 1, 0x81, 0, 0x09, 1, 0xb1, 0, 0x85, 0x13, 0x09, 1, 0xb1, 0, 0xc0,
    ]);
    assert!(joined(&[(two.clone(), [7, 7, 7])]).is_some());
    assert!(joined(&[(two.clone(), [7, 7, 9])]).is_some());
    assert_eq!(joined(&[(two, [9, 7, 7])]), None);
}
