//! Nagrania złożone w teście: te same zdarzenia w obu nagłówkach i formatach.

use super::frames::Order;
use super::*;
use crate::privacy::{Inputs, collections, spot};
use crate::trace::replay::Replay;

mod boundaries;

/// Modele spoza tabeli `privacy`: tu chodzi o samo czytanie nagrań.
const MOUSE: (u16, u16) = (0x1234, 0xc08b);
const KEYBOARD: (u16, u16) = (0x4321, 0x0110);
/// HID++ z tabeli.
const LOGITECH: (u16, u16) = (0x046d, 0xc08b);
const SERIAL: &str = "SN12AB34";
const MS: Moment = 1000;

const MOUSE_REPORT: &[u8] = &[
    0x05, 0x01, 0x09, 0x02, 0xa1, 0x01, 0x09, 0x01, 0xa1, 0x00, 0x05, 0x09, 0x19, 0x01, 0x29, 0x08,
    0x95, 0x08, 0x75, 0x01, 0x81, 0x02, 0x05, 0x01, 0x09, 0x30, 0x09, 0x31, 0x75, 0x08, 0x95, 0x02,
    0x81, 0x06, 0xc0, 0xc0,
];
/// Klawiatura `01`, klawisze multimedialne `03` i dwie kolekcje producenta.
const MIXED_REPORT: &[u8] = &[
    0x05, 0x01, 0x09, 0x06, 0xa1, 0x01, 0x85, 0x01, 0x05, 0x07, 0x19, 0xe0, 0x29, 0xe7, 0x95, 0x08,
    0x75, 0x08, 0x81, 0x02, 0xc0, 0x05, 0x0c, 0x09, 0x01, 0xa1, 0x01, 0x85, 0x03, 0x95, 0x02, 0x81,
    0x00, 0xc0, 0x06, 0x00, 0xff, 0x09, 0x01, 0xa1, 0x01, 0x85, 0x10, 0x95, 0x06, 0x09, 0x01, 0x81,
    0x00, 0x09, 0x01, 0x91, 0x00, 0xc0, 0x06, 0x00, 0xff, 0x09, 0x02, 0xa1, 0x01, 0x85, 0x11, 0x95,
    0x13, 0x09, 0x02, 0x81, 0x00, 0x09, 0x02, 0x91, 0x00, 0xc0,
];
const KEYS_REPORT: &[u8] = &[
    0x05, 0x01, 0x09, 0x06, 0xa1, 0x01, 0x05, 0x07, 0x19, 0x00, 0x29, 0x65, 0x95, 0x08, 0x75, 0x08,
    0x81, 0x00, 0xc0,
];
/// Raporty bez numeru.
const RAW_REPORT: &[u8] = &[
    0x06, 0x13, 0xff, 0x09, 0x61, 0xa1, 0x01, 0x09, 0x62, 0x75, 0x08, 0x95, 0x20, 0x81, 0x02, 0x09,
    0x63, 0x91, 0x02, 0xc0,
];

/// Interfejs: klasa, podklasa, protokół, punkty końcowe i opis raportów.
type Shape = ([u8; 3], &'static [u8], &'static [u8]);

const MOUSE_SHAPE: &[Shape] = &[
    ([3, 1, 2], &[0x81], MOUSE_REPORT),
    ([3, 0, 0], &[0x82], MIXED_REPORT),
];
const KEYBOARD_SHAPE: &[Shape] = &[
    ([3, 1, 1], &[0x81], KEYS_REPORT),
    ([3, 0, 0], &[0x82, 0x03], RAW_REPORT),
    ([8, 6, 0x50], &[0x84, 0x04], &[]),
];

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Style {
    Windows,
    /// Długość nagłówka i kolejność bajtów.
    Linux(usize, Order),
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum Container {
    Plain,
    Blocks,
}

struct Packet {
    at: Moment,
    address: u16,
    transfer: u8,
    endpoint: u8,
    id: u64,
    is_end: bool,
    setup: Option<[u8; 8]>,
    data: Vec<u8>,
    is_stalled: bool,
    /// Nagranie ma tylko długość danych.
    is_cut: bool,
}

#[derive(Default)]
struct Capture {
    packets: Vec<Packet>,
    next: u64,
    /// Opis dopisany przez USBPcap, a nie pytanie systemu.
    is_injected: bool,
}

fn number(order: Order, value: u64, size: usize) -> Vec<u8> {
    let mut bytes = value.to_le_bytes()[..size].to_vec();
    if order == Order::Big {
        bytes.reverse();
    }
    bytes
}

fn device(model: (u16, u16), release: u16) -> Vec<u8> {
    let numbers = [0x0200, 0, 0x4000, model.0, model.1, release];
    let mut data: Vec<u8> = numbers.iter().flat_map(|n: &u16| n.to_le_bytes()).collect();
    data.splice(0..0, [18, 1]);
    data.extend([1, 2, 3, 1]);
    data
}

fn configuration(shape: &[Shape]) -> Vec<u8> {
    let mut data = vec![9, 2, 0, 0, shape.len() as u8, 1, 0, 0xa0, 50];
    for (n, ([class, subclass, protocol], endpoints, report)) in shape.iter().enumerate() {
        let count = endpoints.len() as u8;
        data.extend([9, 4, n as u8, 0, count, *class, *subclass, *protocol, 0]);
        if *class == 3 {
            data.extend([9, 0x21, 0x11, 1, 0, 1, 0x22, report.len() as u8, 0]);
        }
        for endpoint in *endpoints {
            data.extend([7, 5, *endpoint, 3, 64, 0, 1]);
        }
    }
    let length = data.len() as u16;
    data[2..4].copy_from_slice(&length.to_le_bytes());
    data
}

fn text(value: &str) -> Vec<u8> {
    let units: Vec<u8> = value.encode_utf16().flat_map(u16::to_le_bytes).collect();
    [vec![units.len() as u8 + 2, 3], units].concat()
}

impl Capture {
    fn add(&mut self, at: Moment, address: u16, transfer: u8, endpoint: u8, data: &[u8]) -> u64 {
        self.next += 1;
        let id = if self.is_injected { 0 } else { self.next };
        self.packets.push(Packet {
            at,
            address,
            transfer,
            endpoint,
            id,
            is_end: false,
            setup: None,
            data: data.to_vec(),
            is_stalled: false,
            is_cut: false,
        });
        id
    }

    fn end(&mut self, at: Moment, id: u64, data: &[u8]) {
        let start = self.packets.iter().rfind(|one| one.id == id).unwrap();
        self.packets.push(Packet {
            at,
            is_end: true,
            setup: None,
            data: data.to_vec(),
            ..*start
        });
    }

    /// Zlecenie kontrolne, które trwa milisekundę.
    fn control(&mut self, at: Moment, address: u16, setup: [u8; 8], data: &[u8], answer: &[u8]) {
        let id = self.add(at, address, 2, setup[0] & 0x80, data);
        self.packets.last_mut().unwrap().setup = Some(setup);
        self.end(at + MS, id, answer);
    }

    fn describe(&mut self, at: Moment, address: u16, kind: u8, index: u8, answer: &[u8]) {
        let to = if kind == 0x22 { 0x81 } else { 0x80 };
        let (low, interface) = if kind == 3 { (index, 0) } else { (0, index) };
        let setup = [to, 6, low, kind, interface, 0, 0xff, 0];
        self.control(at, address, setup, &[], answer);
    }

    fn plug(&mut self, at: Moment, address: u16, model: (u16, u16), shape: &[Shape]) {
        self.describe(at, address, 1, 0, &device(model, 0x2703));
        let whole = configuration(shape);
        self.describe(at + 2 * MS, address, 2, 0, &whole[..9]);
        self.describe(at + 4 * MS, address, 2, 0, &whole);
        self.describe(at + 6 * MS, address, 3, 3, &text(SERIAL));
        for (n, (_, _, report)) in shape.iter().enumerate() {
            if !report.is_empty() {
                self.describe(at + 8 * MS, address, 0x22, n as u8, report);
            }
        }
    }

    /// Urządzenie podłączone przed nagraniem. Opisów raportów wtedy nie ma.
    fn injected(&mut self, at: Moment, address: u16, model: (u16, u16), shape: &[Shape]) {
        self.is_injected = true;
        self.describe(at, address, 1, 0, &device(model, 0x2703));
        self.describe(at, address, 2, 0, &configuration(shape));
        self.is_injected = false;
    }

    /// SET_REPORT: numer raportu jest także pierwszym bajtem danych.
    fn set(&mut self, at: Moment, address: u16, kind: u8, interface: u8, report: &[u8]) {
        let setup = [
            0x21,
            9,
            report[0],
            kind,
            interface,
            0,
            report.len() as u8,
            0,
        ];
        self.control(at, address, setup, report, &[]);
    }

    fn out(&mut self, at: Moment, address: u16, endpoint: u8, report: &[u8]) {
        let id = self.add(at, address, 1, endpoint, report);
        self.end(at + MS, id, &[]);
    }

    fn input(&mut self, at: Moment, address: u16, endpoint: u8, report: &[u8]) {
        let id = self.add(at - MS, address, 1, endpoint, &[]);
        self.end(at, id, report);
    }

    fn frame(packet: &Packet, style: Style) -> Vec<u8> {
        let setup = packet.setup.map_or(Vec::new(), |setup| setup.to_vec());
        let recorded = if packet.is_cut { &[] } else { &packet.data[..] };
        match style {
            Style::Windows => {
                let length = setup.len() + packet.data.len();
                let body = [&setup, recorded].concat();
                let is_control = packet.transfer == 2;
                let mut head = vec![27 + u8::from(is_control), 0];
                head.extend(packet.id.to_le_bytes());
                let status: u32 = if packet.is_stalled { 0xc000_0004 } else { 0 };
                head.extend(status.to_le_bytes());
                head.extend([9, 0, packet.is_end.into(), 1, 0]);
                head.extend(packet.address.to_le_bytes());
                head.extend([packet.endpoint, packet.transfer]);
                head.extend((length as u32).to_le_bytes());
                if is_control {
                    head.push(if packet.is_end { 3 } else { 0 });
                }
                [head, body].concat()
            }
            Style::Linux(header, order) => {
                let n = |value: u64, size| number(order, value, size);
                let has_data = !recorded.is_empty();
                let mut head = n(packet.id + 0xffff_8880_0000_0000, 8);
                head.push(if packet.is_end { b'C' } else { b'S' });
                head.extend([packet.transfer, packet.endpoint, packet.address as u8]);
                head.extend(n(1, 2));
                head.push(if packet.setup.is_some() { 0 } else { b'-' });
                head.push(if has_data { 0 } else { b'<' });
                head.extend(n(packet.at / 1_000_000, 8));
                head.extend(n(packet.at % 1_000_000, 4));
                let status = if packet.is_stalled { -32i32 } else { 0 };
                head.extend(n(u64::from(status as u32), 4));
                head.extend(n(packet.data.len() as u64, 4));
                head.extend(n(recorded.len() as u64, 4));
                head.extend(packet.setup.unwrap_or_default());
                head.resize(header, 0);
                [&head, recorded].concat()
            }
        }
    }

    fn write(&self, style: Style, container: Container, order: Order) -> Vec<u8> {
        let n = |value: u64, size| number(order, value, size);
        let link = match style {
            Style::Windows => 249,
            Style::Linux(48, _) => 189,
            Style::Linux(..) => 220,
        };
        let block = |kind: u64, mut body: Vec<u8>| {
            body.resize(body.len().next_multiple_of(4), 0);
            let total = n(body.len() as u64 + 12, 4);
            [n(kind, 4), total.clone(), body, total].concat()
        };
        let mut file = match container {
            Container::Plain => [
                n(0xa1b2_c3d4, 4),
                n(2, 2),
                n(4, 2),
                vec![0; 8],
                n(65535, 4),
                n(link, 4),
            ]
            .concat(),
            Container::Blocks => {
                let section = [n(0x1a2b_3c4d, 4), n(1, 2), n(0, 2), vec![0xff; 8]].concat();
                // Drugie źródło jest z sieci, a czas podajemy w nanosekundach.
                let ethernet = [n(1, 2), n(0, 2), n(0, 4)].concat();
                let resolution = [n(9, 2), n(1, 2), vec![9, 0, 0, 0], n(0, 4)].concat();
                let usb = [n(link, 2), n(0, 2), n(0, 4), resolution].concat();
                let packet = [n(0, 4), n(0, 8), n(3, 4), n(3, 4), vec![1, 2, 3]].concat();
                [
                    block(0x0a0d_0d0a, section),
                    block(1, ethernet),
                    block(1, usb),
                    block(5, vec![7; 20]),
                    block(6, packet),
                ]
                .concat()
            }
        };
        for packet in &self.packets {
            let data = Self::frame(packet, style);
            let length = n(data.len() as u64, 4);
            // Prawdziwy czas od 1970 roku.
            let at = packet.at + 1_798_374_665_000_000;
            match container {
                Container::Plain => {
                    file.extend(n(at / 1_000_000, 4));
                    file.extend(n(at % 1_000_000, 4));
                    file.extend([length.clone(), length, data].concat());
                }
                Container::Blocks => {
                    let ticks = at * 1000;
                    let time = [n(ticks >> 32, 4), n(ticks & 0xffff_ffff, 4)].concat();
                    let body = [n(1, 4), time, length.clone(), length, data].concat();
                    file.extend(block(6, body));
                }
            }
        }
        file
    }

    fn usual(&self) -> Vec<u8> {
        self.write(Style::Windows, Container::Blocks, Order::Little)
    }

    fn read(&self, model: (u16, u16)) -> Result<Recording, Problem> {
        load(&self.usual(), model, &[])
    }
}

fn load(
    file: &[u8],
    model: (u16, u16),
    connected: &[hid::Interface],
) -> Result<Recording, Problem> {
    let wanted = Wanted {
        model,
        connected,
        serials: &[],
    };
    read(file, &wanted).map(everything)
}

/// Nagranie ze zgodą na wszystko, na co można się zgodzić.
fn everything(mut capture: super::Capture) -> Recording {
    capture.store_mut().include_all(true);
    let consent = capture.store_mut().agree();
    capture.finish(consent)
}

/// Wiersze jednego interfejsu, tak jak w raporcie, ale bez znacznika zgody. Co
/// należy do której klasy, sprawdzają testy `privacy`.
fn lines(unit: &Unit, place: Place) -> Vec<String> {
    let part = unit.parts.iter().find(|part| part.place == place);
    let groups = part.map_or(&[][..], |part| &part.groups);
    let rows = groups.iter().flat_map(|(_, rows)| rows);
    rows.map(|row| row.line().replace(" :unrecognised", ""))
        .collect()
}

fn quiet(unit: &Unit, place: Place) -> Vec<String> {
    let parts = unit.parts.iter().filter(|part| part.place == place);
    let quiet = parts.flat_map(|part| &part.quiet);
    quiet.map(Quiet::line).collect()
}

fn ops(unit: &Unit, place: Place) -> Vec<String> {
    let mut found = lines(unit, place);
    found.retain(|line| Op::parse(line).is_some());
    found
}

/// Zmiana DPI w myszy: dwa polecenia z odpowiedziami i zwykły ruch.
fn change(capture: &mut Capture, at: Moment, address: u16, dpi: u8) {
    let long = |bytes: &[u8]| {
        let mut report = bytes.to_vec();
        report.resize(20, 0);
        report
    };
    capture.input(at, address, 0x81, &[0, 5, 5]);
    capture.set(at + MS, address, 2, 1, &long(&[0x11, 0xff, 0x0c, 0x2a]));
    let reply = long(&[0x11, 0xff, 0x0c, 0x2a, 0, 3, 0x20]);
    capture.input(at + 3 * MS, address, 0x82, &reply);
    let command = long(&[0x11, 0xff, 0x0c, 0x3a, 0, dpi]);
    capture.set(at + 10 * MS, address, 2, 1, &command);
    capture.input(at + 12 * MS, address, 0x82, &command);
}

fn dpi_session() -> Capture {
    let mut capture = Capture::default();
    capture.plug(0, 5, MOUSE, MOUSE_SHAPE);
    change(&mut capture, 1000 * MS, 5, 6);
    capture
}

const VENDOR: Place = Place::Interface(1);

fn count(recording: &Recording, reason: Reason) -> u64 {
    recording.tally.count(reason)
}

#[test]
fn both_tools_both_formats_and_both_byte_orders_give_the_same_conversation() {
    let capture = dpi_session();
    let expected = [
        "route > control 00",
        "1.001 > 1.0 11 FF 0C 2A +16",
        "route < interrupt 82",
        "1.003 < 0.0 11 FF 0C 2A 00 03 20 +13",
        "1.010 > 1.0 11 FF 0C 3A 00 06 +14",
        "1.012 < 0.0 11 FF 0C 3A 00 06 +14",
    ];
    for order in [Order::Little, Order::Big] {
        for style in [
            Style::Windows,
            Style::Linux(48, order),
            Style::Linux(64, order),
        ] {
            for container in [Container::Plain, Container::Blocks] {
                let file = capture.write(style, container, order);
                let found = load(&file, MOUSE, &[]).unwrap();
                let what = format!("{order:?} {style:?} {container:?}");
                assert_eq!(found.units.len(), 1, "{what}");
                assert_eq!(lines(&found.units[0], VENDOR), expected, "{what}");
                assert_eq!((found.requests(), found.is_cut), (2, false), "{what}");
                // Do kogo należy adres, wiadomo dopiero po opisie urządzenia.
                let reasons: Vec<_> = found.tally.reasons().collect();
                let expected = [
                    (Reason::Input, 1),
                    (Reason::Name, 1),
                    (Reason::OtherDevice, 2),
                    (Reason::Unrecognised, 4),
                ];
                assert_eq!(reasons, expected, "{what}");
                let tool = match style {
                    Style::Windows => "usbpcap",
                    _ => "usbmon",
                };
                assert_eq!(found.tool, tool);
                let part = &found.units[0].parts[0];
                assert_eq!(part.description, Description::Recording);
                assert_eq!(part.descriptor, MIXED_REPORT);
            }
        }
    }
}

#[test]
fn a_file_cut_at_any_byte_keeps_what_came_before() {
    let capture = dpi_session();
    for (style, container) in [
        (Style::Windows, Container::Plain),
        (Style::Linux(64, Order::Little), Container::Blocks),
    ] {
        let file = capture.write(style, container, Order::Little);
        let whole = load(&file, MOUSE, &[]).unwrap();
        let whole = ops(&whole.units[0], VENDOR);
        let mut most = 0;
        for length in 0..=file.len() {
            if let Ok(found) = load(&file[..length], MOUSE, &[]) {
                let part = ops(&found.units[0], VENDOR);
                // Ostatnie polecenie może nie mieć jeszcze zakończenia.
                let sure = part.len() - 1;
                assert_eq!(part[..sure], whole[..sure]);
                most = most.max(part.len());
            }
        }
        assert_eq!(most, whole.len());
    }
}

#[test]
fn damaged_bytes_and_wrong_lengths_never_stop_the_program() {
    let capture = dpi_session();
    for (style, container) in [
        (Style::Windows, Container::Plain),
        (Style::Windows, Container::Blocks),
        (Style::Linux(48, Order::Little), Container::Plain),
    ] {
        let file = capture.write(style, container, Order::Little);
        for at in 0..file.len() {
            for value in [0, 1, 0x7f, 0x80, 0xff] {
                let mut bad = file.clone();
                bad[at] = value;
                let _ = load(&bad, MOUSE, &[]);
            }
        }
    }
    // Pakiet dłuższy od pliku nie zajmuje pamięci na zapas.
    let mut file = capture.write(Style::Windows, Container::Plain, Order::Little);
    file[24 + 8..24 + 12].copy_from_slice(&u32::MAX.to_le_bytes());
    assert_eq!(load(&file, MOUSE, &[]), Err(Problem::NoUsb));
}

#[test]
fn other_files_are_named_for_what_they_are() {
    let empty = Capture::default();
    for file in [&b""[..], b"\x0a\x0d", b"NGineHub report 2\n", &[0xff; 64]] {
        assert_eq!(load(file, MOUSE, &[]), Err(Problem::NotRecording));
    }
    let nothing = empty.write(Style::Windows, Container::Blocks, Order::Little);
    assert_eq!(load(&nothing, MOUSE, &[]), Err(Problem::NoUsb));
    let found = dpi_session().read(KEYBOARD);
    assert_eq!(found, Err(Problem::NoDevice(vec![MOUSE])));
    let mut quiet = Capture::default();
    quiet.plug(0, 5, MOUSE, MOUSE_SHAPE);
    assert_eq!(quiet.read(MOUSE), Err(Problem::NoRequests));
    let missing = Path::new("no such recording.pcapng");
    let wanted = Wanted {
        model: MOUSE,
        connected: &[],
        serials: &[],
    };
    assert_eq!(open(missing, &wanted).unwrap_err(), Problem::Unreadable);
    let folder = std::env::temp_dir();
    assert_eq!(open(&folder, &wanted).unwrap_err(), Problem::Unreadable);
}

#[test]
fn another_device_never_gets_in_even_at_the_same_address() {
    let mut capture = dpi_session();
    // Obca klawiatura cały czas pisze i przyjmuje polecenia.
    capture.plug(2000 * MS, 6, KEYBOARD, KEYBOARD_SHAPE);
    capture.input(2100 * MS, 6, 0x82, &[0x77; 32]);
    capture.out(2200 * MS, 6, 0x03, &[0x77; 32]);
    // Mysz znika, a jej adres dostaje klawiatura.
    capture.plug(3000 * MS, 5, KEYBOARD, KEYBOARD_SHAPE);
    capture.out(3100 * MS, 5, 0x03, &[0x77; 32]);
    capture.input(3101 * MS, 5, 0x82, &[0x77; 32]);
    // Pakiety sprzed opisu urządzenia są niczyje.
    capture.out(3200 * MS, 9, 0x03, &[0x77; 32]);
    capture.plug(3300 * MS, 9, MOUSE, MOUSE_SHAPE);
    let found = capture.read(MOUSE).unwrap();
    let all = format!("{found:?}");
    assert!(!all.contains("119, 119"), "{all}");
    assert_eq!(found.requests(), 2);
    assert!(count(&found, Reason::OtherDevice) > 10);
}

#[test]
fn keys_and_movement_are_counted_but_never_kept() {
    let mut capture = Capture::default();
    capture.plug(0, 7, KEYBOARD, KEYBOARD_SHAPE);
    let mut command = vec![0x07, 0x03, 0x01];
    command.resize(32, 0);
    capture.out(1000 * MS, 7, 0x03, &command);
    capture.input(1050 * MS, 7, 0x82, &command);
    // Drugie polecenie, a zaraz po nim klawisze z taką samą treścią.
    capture.out(3000 * MS, 7, 0x03, &command);
    for n in 0..20 {
        capture.input(3001 * MS + n, 7, 0x81, &command[..8]);
    }
    capture.input(3050 * MS, 7, 0x82, &command);
    // GET_REPORT klawiatury podałby wciśnięte klawisze.
    let setup = [0xa1, 1, 0, 1, 0, 0, 8, 0];
    capture.control(3060 * MS, 7, setup, &[], &[0, 0, 4, 5, 6, 0, 0, 0]);
    let found = capture.read(KEYBOARD).unwrap();
    assert_eq!(count(&found, Reason::Input), 21);
    assert_eq!(count(&found, Reason::Typing), 2);
    assert_eq!(found.units[0].parts.len(), 1);
    assert_eq!(
        ops(&found.units[0], VENDOR),
        // Raport bez numeru zaczyna się w `hidapi` od zera, a odebrany nie.
        ["1.000 > 1.0 00 07 03 01 +29", "1.050 < 0.0 07 03 01 +29"]
    );
}

#[test]
fn an_event_on_the_vendor_interface_is_only_counted() {
    let mut capture = Capture::default();
    capture.plug(0, 5, LOGITECH, MOUSE_SHAPE);
    let mut event = vec![0x11, 0xff, 0x08, 0x00, 0x77];
    event.resize(20, 0);
    // Funkcja DPI ma miejsce 0C.
    let mut place = [0x11, 0xff, 0, 0x0a, 0x0c].to_vec();
    place.resize(20, 0);
    let lookup = [0x10, 0xff, 0, 0x0a, 0x22, 0x01, 0];
    capture.set(500 * MS, 5, 2, 1, &lookup);
    capture.input(502 * MS, 5, 0x82, &place);
    let command = [0x10, 0xff, 0x0c, 0x2a, 0, 0, 0];
    let mut reply = command.to_vec();
    reply[0] = 0x11;
    reply.resize(20, 0);
    // Bez polecenia, między poleceniem i odpowiedzią i zaraz po odpowiedzi.
    capture.input(900 * MS, 5, 0x82, &event);
    capture.set(1000 * MS, 5, 2, 1, &command);
    capture.input(1002 * MS, 5, 0x82, &event);
    capture.input(1004 * MS, 5, 0x82, &reply);
    capture.input(1005 * MS, 5, 0x82, &event);
    // Drugi raport z tym samym początkiem nie jest już odpowiedzią.
    capture.input(1006 * MS, 5, 0x82, &reply);
    // Odpowiedź po czasie też nie.
    capture.set(5000 * MS, 5, 2, 1, &command);
    capture.input(7001 * MS, 5, 0x82, &reply);
    let found = capture.read(LOGITECH).unwrap();
    assert_eq!(
        ops(&found.units[0], VENDOR),
        [
            "0.500 > 1.0 10 FF 00 0A 22 01 +1",
            "0.502 < 0.0 11 FF 00 0A 0C +15",
            "1.000 > 1.0 10 FF 0C 2A +3",
            "1.004 < 0.0 11 FF 0C 2A +16",
            "5.000 > 1.0 10 FF 0C 2A +3",
        ]
    );
    // Chwila zdarzenia mówi, kiedy naciśnięto klawisz, więc nie ma wierszy.
    assert_eq!(count(&found, Reason::NoRequest), 5);
    assert_eq!(
        quiet(&found.units[0], VENDOR),
        ["quiet 11 ?20 :no-matching-request <10"]
    );
    assert!(!format!("{found:?}").contains("119"));
}

#[test]
fn replies_find_their_requests_when_several_are_in_flight() {
    let mut capture = Capture::default();
    capture.plug(0, 7, KEYBOARD, KEYBOARD_SHAPE);
    for (n, command) in [[1, 7, 1], [1, 7, 2], [1, 7, 3]].iter().enumerate() {
        capture.out(1000 * MS + n as u64 * 100, 7, 0x03, command);
    }
    capture.input(1005 * MS, 7, 0x82, &[1, 7, 2, 0xbb]);
    capture.input(1006 * MS, 7, 0x82, &[1, 7, 1, 0xaa]);
    capture.input(1007 * MS, 7, 0x82, &[1, 7, 4, 0x77]);
    capture.input(1008 * MS, 7, 0x82, &[1, 7, 3, 0xcc]);
    let found = capture.read(KEYBOARD).unwrap();
    assert_eq!(
        lines(&found.units[0], VENDOR)[1..],
        [
            "1.000 > 1.0 00 01 07 01",
            "1.000 > 1.0 00 01 07 02",
            "1.000 > 1.0 00 01 07 03",
            "route < interrupt 82",
            "answers 1.000",
            "1.005 < 0.0 01 07 02 BB",
            "answers 1.000",
            "1.006 < 0.0 01 07 01 AA",
            "1.008 < 0.0 01 07 03 CC",
        ]
    );
}

/// Kolekcja podłączonej myszy, tak jak podaje ją Windows.
fn collection(number: i32, descriptor: &[u8]) -> hid::Interface {
    hid::Interface {
        path: format!("{number} {}", descriptor.len()),
        release: 0x2703,
        number,
        descriptor: descriptor.to_vec(),
        ..hid::Interface::default()
    }
}

#[test]
fn a_connected_device_replaces_the_descriptors_missing_from_the_recording() {
    let mut capture = Capture::default();
    capture.injected(0, 5, MOUSE, MOUSE_SHAPE);
    change(&mut capture, 1000 * MS, 5, 6);
    let file = capture.usual();
    let missing = load(&file, MOUSE, &[]).unwrap();
    assert!(missing.lacks_replies());
    // Także ruch, bo o pierwszym interfejsie też nic nie wiadomo.
    assert_eq!(count(&missing, Reason::Undescribed), 3);
    assert_eq!(missing.units[0].parts[0].description, Description::Missing);
    let kept = ops(&missing.units[0], VENDOR);
    assert_eq!(kept.len(), 1);
    let hidden = Op::parse(&kept[0]).unwrap();
    assert_eq!((hidden.hidden, hidden.repeats), (20, 2));
    assert!(hidden.data.is_empty());

    let connected = [
        collection(0, MOUSE_REPORT),
        collection(1, &MIXED_REPORT[..21]),
        collection(1, &MIXED_REPORT[34..]),
    ];
    let found = load(&file, MOUSE, &connected).unwrap();
    assert!(!found.lacks_replies());
    assert_eq!(ops(&found.units[0], VENDOR).len(), 4);
    let part = &found.units[0].parts[0];
    assert_eq!(part.description, Description::Connected);
    assert!(part.descriptor.is_empty());

    // Inne wydanie może mieć inne raporty, a kolekcja bez opisu może być
    // klawiaturą.
    let mut other = connected.clone();
    for one in &mut other {
        one.release = 0x2704;
    }
    let mut unread = connected.to_vec();
    unread.push(collection(1, &[]));
    for connected in [&other[..], &unread] {
        let found = load(&file, MOUSE, connected).unwrap();
        let unknown = 2 + u64::from(connected.len() == 3);
        assert_eq!(count(&found, Reason::Undescribed), unknown);
        assert_eq!(ops(&found.units[0], VENDOR), kept);
    }
    // W Linuksie drugi wiersz tej samej ścieżki nie powtarza opisu.
    let mut shared = [collection(1, MIXED_REPORT), collection(1, &[])];
    shared[1].path = shared[0].path.clone();
    let found = load(&file, MOUSE, &shared).unwrap();
    assert_eq!(ops(&found.units[0], VENDOR).len(), 4);
}

#[test]
fn serial_numbers_from_the_recording_and_from_the_system_are_masked() {
    let mut capture = Capture::default();
    capture.plug(0, 5, MOUSE, MOUSE_SHAPE);
    let setup = [0xa1, 1, 0x11, 3, 1, 0, 20, 0];
    let mut secret = b"\x11\x02".to_vec();
    secret.extend(SERIAL.to_ascii_lowercase().bytes());
    secret.extend(b"OTHER77!");
    capture.control(1000 * MS, 5, setup, &[], &secret);
    let serials = ["other77!".to_owned()];
    let wanted = Wanted {
        model: MOUSE,
        connected: &[],
        serials: &serials,
    };
    let found = everything(read(&capture.usual()[..], &wanted).unwrap());
    let hidden = "** ".repeat(16);
    assert_eq!(
        ops(&found.units[0], VENDOR),
        [format!("1.000 <f 1.0 11 02 {}", hidden.trim_end())]
    );

    // Numer przeczytany dopiero po poleceniu, które go zawiera.
    let mut late = Capture::default();
    late.injected(0, 5, MOUSE, MOUSE_SHAPE);
    late.describe(2 * MS, 5, 0x22, 1, MIXED_REPORT);
    late.set(1000 * MS, 5, 2, 1, b"\x11\x02SN12AB34");
    late.describe(2000 * MS, 5, 3, 3, &text(SERIAL));
    let found = late.read(MOUSE).unwrap();
    let hidden = "** ".repeat(8);
    assert_eq!(
        ops(&found.units[0], VENDOR),
        [format!("1.000 > 1.0 11 02 {}", hidden.trim_end())]
    );
}

#[test]
fn a_serial_number_sent_as_a_reply_is_masked_in_place() {
    let mut capture = Capture::default();
    capture.plug(0, 7, KEYBOARD, KEYBOARD_SHAPE);
    let command = [0x02, 0x1f, 0x82, 0x16];
    let mut reply = command.to_vec();
    reply.extend(b"PM2143H04203655");
    reply.resize(32, 0);
    capture.out(1000 * MS, 7, 0x03, &command);
    capture.input(1002 * MS, 7, 0x82, &reply);
    // W nieznanym poleceniu też mógłby stać numer, a pokazujemy je za zgodą.
    capture.out(1010 * MS, 7, 0x03, &reply[..12]);
    let found = capture.read(KEYBOARD).unwrap();
    let kept = ops(&found.units[0], VENDOR);
    let hidden = "** ".repeat(15);
    assert_eq!(kept[1], format!("1.002 < 0.0 02 1F 82 16 {hidden}+13"));
    assert!(kept[2].ends_with(&format!("16{}", " **".repeat(8))));

    // Z takiego zapisu nadal da się zrobić test.
    let read = Op::parse(&kept[1]).unwrap();
    let masked: Vec<_> = read.masked.iter().cloned().flatten().collect();
    assert_eq!((read.length, masked), (32, (4..19).collect()));
    assert_eq!(read.line(0), kept[1].replace("1.002", "0.000"));
}

#[test]
fn a_recording_without_the_contents_of_input_reports_is_not_damaged() {
    let mut capture = Capture::default();
    capture.plug(0, 7, KEYBOARD, KEYBOARD_SHAPE);
    let cut = |capture: &mut Capture| capture.packets.last_mut().unwrap().is_cut = true;
    capture.input(900 * MS, 7, 0x81, &[0, 0, 4, 0, 0, 0, 0, 0]);
    cut(&mut capture);
    // Klawisz bez treści to nadal klawisz.
    capture.out(1000 * MS, 7, 0x03, &[1, 7, 1]);
    capture.out(3004 * MS, 7, 0x03, &[1, 7, 1]);
    capture.input(3005 * MS, 7, 0x82, &[0x77; 32]);
    cut(&mut capture);
    capture.input(3006 * MS, 7, 0x82, &[1, 7, 1, 0xaa]);
    let setup = [0xa1, 1, 5, 3, 1, 0, 9, 0];
    capture.control(3010 * MS, 7, setup, &[], &[5; 9]);
    cut(&mut capture);
    for style in [
        Style::Windows,
        Style::Linux(48, Order::Little),
        Style::Linux(64, Order::Little),
    ] {
        let file = capture.write(style, Container::Plain, Order::Little);
        let found = load(&file, KEYBOARD, &[]).unwrap();
        assert_eq!(
            ops(&found.units[0], VENDOR),
            // Wiersz bez treści ma czas zaokrąglony do sekundy.
            [
                "3.000 <f 1.0 05 ?9 :not-recorded",
                "3.004 > 1.0 00 01 07 01",
                "3.006 < 0.0 01 07 01 AA",
            ],
            "{style:?}"
        );
        assert!(!found.is_cut && !found.lacks_replies());
        assert_eq!(count(&found, Reason::Input), 1);
        assert_eq!(count(&found, Reason::Typing), 1);
        assert_eq!(count(&found, Reason::Cut), 2);
    }

    // Raport mógł być klawiszem, gdy bez treści nie znamy jego numeru.
    let mut mixed = dpi_session();
    mixed.input(3000 * MS, 5, 0x82, &[0x11; 20]);
    cut(&mut mixed);
    let found = mixed.read(MOUSE).unwrap();
    assert_eq!(ops(&found.units[0], VENDOR).len(), 4);
    assert_eq!(count(&found, Reason::Input), 2);
}

#[test]
fn identical_devices_stay_apart_and_a_reconnected_one_stays_together() {
    // Obie myszy były podłączone od początku.
    let mut twins = Capture::default();
    twins.injected(0, 5, MOUSE, MOUSE_SHAPE);
    twins.injected(0, 6, MOUSE, MOUSE_SHAPE);
    change(&mut twins, 1000 * MS, 5, 6);
    change(&mut twins, 9000 * MS, 6, 7);
    assert_eq!(twins.read(MOUSE).unwrap().units.len(), 2);

    // Ruch obu przeplata się w czasie.
    let mut mixed = dpi_session();
    mixed.plug(2000 * MS, 6, MOUSE, MOUSE_SHAPE);
    change(&mut mixed, 3000 * MS, 6, 7);
    change(&mut mixed, 4000 * MS, 5, 8);
    let found = mixed.read(MOUSE).unwrap();
    let requests: Vec<_> = found.units.iter().map(|unit| unit.groups.len()).collect();
    assert_eq!(requests, [2, 1]);

    let mut again = dpi_session();
    again.plug(2000 * MS, 6, MOUSE, MOUSE_SHAPE);
    change(&mut again, 3000 * MS, 6, 7);
    let found = again.read(MOUSE).unwrap();
    assert_eq!(found.units.len(), 1);
    let groups = &found.units[0].groups;
    let joined: Vec<_> = groups.iter().map(|one| one.is_after_reconnect).collect();
    assert_eq!(joined, [false, true]);

    // Drugi egzemplarz podłączony w miejsce pierwszego ma inny numer seryjny.
    let other = text("SN99ZZ99");
    let mut packets = again.packets.iter_mut();
    let serial = packets.rfind(|one| one.data == text(SERIAL));
    serial.unwrap().data = other;
    assert_eq!(again.read(MOUSE).unwrap().units.len(), 2);
}

#[test]
fn a_pause_starts_a_group_and_polling_does_not() {
    let mut capture = Capture::default();
    capture.plug(0, 5, MOUSE, MOUSE_SHAPE);
    for (at, dpi) in [(1000, 6), (2500, 7), (6000, 8)] {
        change(&mut capture, at * MS, 5, dpi);
    }
    let count = |capture: &Capture| {
        let found = capture.read(MOUSE).unwrap();
        let groups = &found.units[0].groups;
        groups
            .iter()
            .map(|one| (one.at / MS, one.requests))
            .collect::<Vec<_>>()
    };
    assert_eq!(count(&capture), [(1001, 4), (6001, 2)]);
    // Pytanie o baterię co pół sekundy, przed zmianami i między nimi.
    let mut poll = vec![0x11, 0xff, 0x04, 0x1a];
    poll.resize(20, 0);
    for n in 0..16 {
        capture.set((200 + n * 500) * MS, 5, 2, 1, &poll);
        capture.input((202 + n * 500) * MS, 5, 0x82, &poll);
    }
    capture.packets.sort_by_key(|one| one.at);
    let found = count(&capture);
    assert_eq!(
        found.iter().map(|one| one.0).collect::<Vec<_>>(),
        [1001, 6001]
    );
}

#[test]
fn repeated_reports_are_written_once_with_a_count() {
    let mut capture = Capture::default();
    capture.plug(0, 7, KEYBOARD, KEYBOARD_SHAPE);
    for n in 0..5 {
        capture.out((1000 + n * 10) * MS, 7, 0x03, &[9, 9, 9]);
    }
    for n in 0..200 {
        capture.out((1100 + n * 10) * MS, 7, 0x03, &[1, 7, 1]);
        capture.input((1105 + n * 10) * MS, 7, 0x82, &[1, 7, 1, 5]);
    }
    let found = capture.read(KEYBOARD).unwrap();
    assert_eq!(
        lines(&found.units[0], VENDOR),
        [
            "route > interrupt 03",
            "1.000 > 1.0 00 09 09 09 x5",
            "route < interrupt 82",
            "repeated 200, lines 2",
            "1.100 > 1.0 00 01 07 01",
            "1.105 < 0.0 01 07 01 05",
        ]
    );
    assert_eq!(found.requests(), 205);
}

#[test]
fn a_long_recording_keeps_the_beginning_and_the_end_of_each_group() {
    let mut capture = Capture::default();
    capture.plug(0, 7, KEYBOARD, KEYBOARD_SHAPE);
    for n in 0..1000u32 {
        let [high, low, ..] = n.to_be_bytes()[2..] else {
            unreachable!()
        };
        capture.out(1000 * MS + u64::from(n) * MS, 7, 0x03, &[8, high, low, 1]);
    }
    let found = capture.read(KEYBOARD).unwrap();
    let all = lines(&found.units[0], VENDOR);
    assert_eq!(all.len(), 202);
    assert!(all.contains(&"skipped 800".to_owned()));
    assert!(all[1].ends_with("08 00 00 01") && all[201].ends_with("08 03 E7 01"));
    // Wiele grup po kolei wyczerpuje miejsce, a nie pamięć.
    let mut capture = Capture::default();
    capture.plug(0, 7, KEYBOARD, KEYBOARD_SHAPE);
    let mut data = [1; 64];
    for n in 0..4000u64 {
        data[1..9].copy_from_slice(&n.to_le_bytes());
        let pause = n / 100 * 3000;
        capture.out((1000 + n + pause) * MS, 7, 0x03, &data);
    }
    let found = capture.read(KEYBOARD).unwrap();
    let all = lines(&found.units[0], VENDOR);
    assert!(all.len() < 2100, "{}", all.len());
    assert_eq!(found.units[0].groups.len(), 40);
    assert_eq!(found.requests(), 4000);
}

#[test]
fn features_failures_and_missing_ends_are_written_like_in_the_journal() {
    let mut capture = Capture::default();
    capture.plug(0, 7, KEYBOARD, KEYBOARD_SHAPE);
    // Tak wysyła Razer: raport bez numeru.
    let setup = [0x21, 9, 0, 3, 1, 0, 4, 0];
    capture.control(1000 * MS, 7, setup, &[0, 0x1f, 5, 0], &[]);
    let setup = [0xa1, 1, 0, 3, 1, 0, 4, 0];
    capture.control(1010 * MS, 7, setup, &[], &[2, 0x1f, 5, 7]);
    capture.control(1020 * MS, 7, setup, &[], &[]);
    capture.packets.last_mut().unwrap().is_stalled = true;
    // Polecenia producenta spoza HID i zwykłe pytania systemu.
    capture.control(1030 * MS, 7, [0x40, 7, 0, 0, 1, 0, 1, 0], &[0x77], &[]);
    capture.control(1040 * MS, 7, [0x21, 0x0a, 0, 0, 1, 0, 0, 0], &[], &[]);
    // Pendrive w tej samej obudowie.
    let id = capture.add(1045 * MS, 7, 3, 0x04, &[0x77; 512]);
    capture.end(1046 * MS, id, &[]);
    capture.control(1050 * MS, 7, setup, &[], &[1]);
    capture.packets.pop();
    capture.out(1060 * MS, 7, 0x03, &[5, 6]);
    capture.packets.pop();
    let found = capture.read(KEYBOARD).unwrap();
    assert_eq!(
        ops(&found.units[0], VENDOR),
        // Wiersze bez treści mają czas zaokrąglony do sekundy.
        [
            "1.000 >f 1.0 00 00 1F 05 +1",
            "1.000 <f 1.0 +1 ! USB status C0000004",
            "1.000 <f 0.0 -",
            "1.010 <f 1.0 00 02 1F 05 07",
            "1.060 > 0.0 00 05 06 ! USB completion not recorded",
        ]
    );
    assert_eq!(count(&found, Reason::Transfer), 2);
    assert!(!format!("{found:?}").contains("119"));
}

#[test]
fn a_device_without_a_configuration_shows_only_requests() {
    let mut capture = Capture::default();
    capture.describe(0, 7, 1, 0, &device(KEYBOARD, 0x0100));
    capture.out(1000 * MS, 7, 0x03, &[5, 6, 7, 8]);
    capture.input(1001 * MS, 7, 0x82, &[5, 6, 7, 8]);
    // Bez opisu tak krótki raport mógł zapalić Caps Lock.
    capture.out(1100 * MS, 7, 0x03, &[0, 2]);
    let id = capture.add(1002 * MS, 7, 3, 0x04, &[0x77; 512]);
    capture.end(1003 * MS, id, &[]);
    let found = capture.read(KEYBOARD).unwrap();
    let place = Place::Endpoint(3);
    assert_eq!(place.name(), "ep03");
    assert_eq!(
        ops(&found.units[0], place),
        ["1.000 > 1.0 ?4 :other-transfer"]
    );
    assert_eq!(quiet(&found.units[0], place), ["quiet ?2 :lock-lights <10"]);
    assert_eq!(count(&found, Reason::Undescribed), 1);
}

#[test]
fn only_reports_declared_solely_by_the_vendor_may_be_replies() {
    let rule = |descriptor: &[u8]| spot(None, collections(descriptor).as_deref()).inputs;
    assert_eq!(rule(MIXED_REPORT), Inputs::Numbers([0x10, 0x11].into()));
    assert_eq!(rule(RAW_REPORT), Inputs::Vendor);
    assert_eq!(rule(MOUSE_REPORT), Inputs::User);
    assert_eq!(rule(&[KEYS_REPORT, RAW_REPORT].concat()), Inputs::User);
    // Ten sam numer w kolekcji klawiatury i producenta.
    let twice = [KEYS_REPORT, RAW_REPORT].map(|one| {
        let mut one = one.to_vec();
        one.splice(6..6, [0x85, 0x05]);
        one
    });
    assert_eq!(rule(&twice.concat()), Inputs::User);
    // Kolekcja producenta z polami klawiatury to nadal klawisze.
    let mut keys = RAW_REPORT.to_vec();
    keys.splice(7..9, [0x05, 0x07, 0x19, 0x00, 0x29, 0x65]);
    assert_eq!(rule(&keys), Inputs::User);
    // Strona zmieniona po nazwaniu funkcji nie robi z klawiatury producenta.
    let mut renamed = KEYS_REPORT.to_vec();
    renamed.splice(4..4, [0x06, 0x00, 0xff]);
    assert_eq!(rule(&renamed), Inputs::User);
    for length in 0..MIXED_REPORT.len() {
        // Ucięty opis podaje mniej numerów, ale nigdy nie dodaje klawiszy.
        let known = match rule(&MIXED_REPORT[..length]) {
            Inputs::Numbers(known) => known,
            Inputs::Vendor => panic!("{length}"),
            Inputs::User | Inputs::Unknown => Default::default(),
        };
        assert!(known.is_subset(&[0x10, 0x11].into()), "{length}");
    }
    for cut in [&[0xb4][..], &[0xc0], &[0xfe], &[0xfe, 9, 0]] {
        assert!(collections(cut).is_none());
    }
}

#[test]
fn our_code_can_be_tested_against_the_recorded_app() {
    let mut capture = dpi_session();
    let mut event = vec![0x11, 0xff, 0x08];
    event.resize(20, 0);
    capture.input(1002 * MS + 500, 5, 0x82, &event);
    capture.packets.sort_by_key(|one| one.at);
    let found = capture.read(MOUSE).unwrap();
    let rows = lines(&found.units[0], VENDOR).join("\n");
    let report = format!("[recording 046D:C08B if1 usbpcap]\ngroup 1, at 1.001\n{rows}\n");
    let mut device = Replay::from_report(&report, "recording 046D:C08B").unwrap();
    // Zdarzenie bez treści nie zasłania odpowiedzi.
    assert_eq!(device.left(), 4);
    let mut command = vec![0x11, 0xff, 0x0c, 0x2a];
    command.resize(20, 0);
    device.send(Kind::Write, &command).unwrap();
    let reply = device.receive(Kind::Read).unwrap().unwrap();
    assert_eq!(reply[..7], [0x11, 0xff, 0x0c, 0x2a, 0, 3, 0x20]);
    let own = "[traffic 046D:C08B#1 if1]\n-1 > 0.1 01\n";
    let both = own.to_owned() + &report;
    assert_eq!(Replay::from_report(&both, "046D:C08B").unwrap().left(), 1);
    let repeated = "[recording 046D:C08B if1]\n1 > 0.1 01 x3\n";
    assert_eq!(Replay::from_report(repeated, "046D").unwrap().left(), 3);
}
