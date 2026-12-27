//! Nagrania złożone tak, żeby zająć pamięć i czas albo wywrócić program. Plik
//! może pochodzić od kogokolwiek.

use std::time::{Duration, Instant};

use super::import::everything;
use super::*;
use crate::usb_record::{self, Capture, Problem, Wanted};

const MODEL: (u16, u16) = (0x1234, 0x5678);
/// Uczciwy odczyt trwa ułamek tego nawet bez optymalizacji.
const SOON: Duration = Duration::from_secs(15);

/// Plik USBPcap pisany pakiet po pakiecie.
struct Raw {
    file: Vec<u8>,
    id: u64,
    at: u64,
}

impl Raw {
    fn new() -> Self {
        let mut file = 0xa1b2_c3d4u32.to_ne_bytes().to_vec();
        file.extend([2u16.to_ne_bytes(), 4u16.to_ne_bytes()].concat());
        file.extend([0; 8]);
        file.extend((256u32 << 10).to_ne_bytes());
        file.extend(249u32.to_ne_bytes());
        Self {
            file,
            id: 0,
            at: 1_700_000_000_000_000,
        }
    }

    /// Nagłówek USBPcap i dane bez nagłówka pcap.
    fn packet(&self, to: (u16, u16), endpoint: u8, stage: Option<u8>, data: &[u8]) -> Vec<u8> {
        let is_end = stage == Some(3) || (stage.is_none() && endpoint & 0x80 != 0);
        let transfer = if stage.is_some() { 2 } else { 1 };
        let head = 27 + u16::from(stage.is_some());
        let mut packet = head.to_le_bytes().to_vec();
        packet.extend(self.id.to_le_bytes());
        packet.extend([0, 0, 0, 0, 9, 0, is_end.into()]);
        packet.extend(to.0.to_le_bytes());
        packet.extend(to.1.to_le_bytes());
        packet.extend([endpoint, transfer]);
        packet.extend((data.len() as u32).to_le_bytes());
        packet.extend(stage);
        packet.extend(data);
        packet
    }

    fn put(&mut self, to: (u16, u16), endpoint: u8, stage: Option<u8>, data: &[u8]) {
        let packet = self.packet(to, endpoint, stage, data);
        self.push(packet);
    }

    fn interrupt(&mut self, to: (u16, u16), endpoint: u8, data: &[u8]) {
        self.id += 1;
        self.put(to, endpoint, None, data);
        let mut ack = self.packet(to, endpoint, None, &[]);
        ack[16] = 1;
        self.push(ack);
    }

    fn push(&mut self, packet: Vec<u8>) {
        self.at += 100;
        for part in [self.at / 1_000_000, self.at % 1_000_000] {
            self.file.extend((part as u32).to_ne_bytes());
        }
        for _ in 0..2 {
            self.file.extend((packet.len() as u32).to_ne_bytes());
        }
        self.file.extend(packet);
    }

    fn asks(&mut self, to: (u16, u16), setup: [u8; 8], answer: &[u8]) {
        self.id += 1;
        self.put(to, 0x80, Some(0), &setup);
        self.put(to, 0x80, Some(3), answer);
    }

    fn device(&mut self, to: (u16, u16), model: (u16, u16)) {
        let mut data = vec![18, 1, 0, 2, 0, 0, 0, 64];
        data.extend(model.0.to_le_bytes());
        data.extend(model.1.to_le_bytes());
        data.extend([0, 1, 1, 2, 3, 1]);
        self.asks(to, [0x80, 6, 0, 1, 0, 0, 18, 0], &data);
    }

    fn serial(&mut self, to: (u16, u16), text: &str) {
        let units: Vec<u8> = text.encode_utf16().flat_map(u16::to_le_bytes).collect();
        let data = [&[units.len() as u8 + 2, 3], &units[..]].concat();
        self.asks(to, [0x80, 6, 3, 3, 9, 4, 255, 0], &data);
    }

    fn vendor(&mut self, to: (u16, u16), interface: u8, id: u8, size: u8) {
        let report = corpus::vendor(0xff13, 1, id, size);
        let [low, high] = (report.len() as u16).to_le_bytes();
        let all = [
            9, 2, 27, 0, 1, 1, 0, 0xa0, 50, 9, 4, interface, 0, 0, 3, 0, 0, 0, 9, 0x21, 0x11, 1, 0,
            1, 0x22, low, high,
        ];
        self.asks(to, [0x80, 6, 0, 2, 0, 0, 0xff, 0], &all);
        self.asks(to, [0x81, 6, 0, 0x22, interface, 0, 0xff, 0xff], &report);
    }

    /// SET_REPORT: rodzaj, interfejs i raport razem z numerem.
    fn sends(&mut self, to: (u16, u16), kind: u8, interface: u8, data: &[u8]) {
        let [low, high] = (data.len() as u16).to_le_bytes();
        let setup = [0x21, 9, data[0], kind, interface, 0, low, high];
        self.id += 1;
        self.put(to, 0, Some(0), &[&setup, data].concat());
        self.put(to, 0, Some(3), &[]);
    }

    fn read(&self) -> Result<Capture, Problem> {
        read(&self.file)
    }
}

fn read(file: &[u8]) -> Result<Capture, Problem> {
    let wanted = Wanted {
        model: MODEL,
        connected: &[],
        serials: &[],
    };
    usb_record::read(file, &wanted)
}

/// Każde podłączenie razy każdy numer seryjny, razy każdy raport.
#[test]
fn many_devices_with_many_serial_numbers_are_read_at_once() {
    let mut raw = Raw::new();
    let places: Vec<_> = (0..512u16).map(|n| (n / 100 + 1, n % 100 + 1)).collect();
    for to in &places {
        raw.device(*to, MODEL);
        raw.sends(*to, 3, 1, &[7, 1, 2, 3]);
    }
    for (n, to) in places.iter().enumerate() {
        for m in 0..8 {
            raw.serial(*to, &format!("SN{n:05}X{m}{}", "A".repeat(100)));
        }
    }
    let start = Instant::now();
    let mut capture = raw.read().unwrap();
    assert!(start.elapsed() < SOON, "{:?}", start.elapsed());
    // Reszta przepadła i widać, że czegoś brakuje.
    let recording = everything(&mut capture);
    assert!(recording.is_cut);
    assert!(recording.units.len() <= 64, "{}", recording.units.len());
}

/// Każda grupa ma własne miejsce w podglądzie.
#[test]
fn many_different_reports_do_not_make_many_groups() {
    let mut raw = Raw::new();
    raw.device((1, 5), MODEL);
    raw.vendor((1, 5), 0, 0, 8);
    for n in 0..20_000u32 {
        let [a, b, c, _] = n.to_le_bytes();
        raw.sends((1, 5), 3, c, &[a, b, 1, 2, 3, 4, 5, 6, 7]);
    }
    let start = Instant::now();
    let capture = raw.read().unwrap();
    let store = capture.store();
    assert_eq!(store.groups().len(), 256);
    assert!(start.elapsed() < SOON, "{:?}", start.elapsed());
    let counted = store.lost() + store.available() as u64;
    assert_eq!(counted, 20_000);
}

/// Nowy opis każe od nowa ocenić interfejsy, a endpoints szukać właścicieli.
#[test]
fn many_descriptions_are_not_read_over_and_over() {
    let mut raw = Raw::new();
    raw.device((1, 5), MODEL);
    raw.sends((1, 5), 3, 1, &[7, 1, 2, 3]);
    // Raporty bez opisu mogłyby cofnąć polecenie wysłane tuż przed nimi.
    raw.at += 5_000_000;
    // Prawie tyle kolekcji, ile wolno.
    let long = corpus::vendor(0xff13, 1, 0, 32).repeat(120);
    for n in 0..4_000u32 {
        let setup = [0x81, 6, 0, 0x22, n as u8, 0, 0xff, 0xff];
        raw.asks((1, 5), setup, &long);
        raw.id += 1;
        raw.put((1, 5), 0x81, None, &[1, 2, 3, 4]);
    }
    let start = Instant::now();
    let capture = raw.read();
    assert!(start.elapsed() < SOON, "{:?}", start.elapsed());
    assert!(capture.is_ok_and(|mut capture| capture.finish(None).is_cut));
}

#[test]
fn a_stranger_at_the_same_address_never_gets_in() {
    let mut raw = Raw::new();
    raw.device((1, 5), MODEL);
    raw.sends((1, 5), 3, 1, &[7, 1, 2, 3, 4]);
    raw.device((1, 5), (0x4321, 1));
    raw.sends((1, 5), 3, 1, b"\x07STRANGER");
    raw.asks((1, 5), [0xa1, 1, 7, 3, 1, 0, 9, 0], b"\x07STRANGER");
    let mut capture = raw.read().unwrap();
    let recording = everything(&mut capture);
    assert_eq!(recording.requests(), 1);
    corpus::assert_absent(
        "stranger",
        format!("{recording:?}").as_bytes(),
        &[b"STRANGER".to_vec()],
    );
}

fn block(kind: u32, mut body: Vec<u8>) -> Vec<u8> {
    body.resize(body.len().next_multiple_of(4), 0);
    let length = (body.len() as u32 + 12).to_le_bytes();
    [&kind.to_le_bytes()[..], &length, &body, &length].concat()
}

/// Zegar z pliku może mieć dowolną wartość i dokładność.
#[test]
fn impossible_times_never_stop_the_program() {
    let mut raw = Raw::new();
    let mut packets = Vec::new();
    let answer = [
        18, 1, 0, 2, 0, 0, 0, 64, 0x34, 0x12, 0x78, 0x56, 0, 1, 1, 2, 3, 1,
    ];
    raw.id = 1;
    packets.push(raw.packet((1, 5), 0x80, Some(0), &[0x80, 6, 0, 1, 0, 0, 18, 0]));
    packets.push(raw.packet((1, 5), 0x80, Some(3), &answer));
    for n in 0..4 {
        raw.id += 1;
        let sent = [0x21, 9, 1, 3, 0, 0, 5, 0, 1, n, 1, 2, 3];
        packets.push(raw.packet((1, 5), 0, Some(0), &sent));
        packets.push(raw.packet((1, 5), 0x81, None, &[0, 0, 4, 0]));
        packets.push(raw.packet((1, 5), 0, Some(3), &[]));
    }
    for resolution in [0, 6, 9, 19, 20, 0x7f, 0x80, 0x81, 0xff] {
        for time in [0, 1, u64::MAX, u64::MAX / 1_000_000, u64::MAX - 5] {
            let head = [&0x1a2b_3c4du32.to_le_bytes()[..], &[1, 0, 0, 0], &[0xff; 8]];
            let mut file = block(0x0a0d_0d0a, head.concat());
            let options = [9, 0, 1, 0, resolution, 0, 0, 0, 0, 0, 0, 0];
            file.extend(block(
                1,
                [&[249, 0, 0, 0, 0, 0, 4, 0][..], &options].concat(),
            ));
            for (n, packet) in packets.iter().enumerate() {
                let n = n as u64;
                let at = match n {
                    0..6 => time.wrapping_sub(n),
                    _ => time.wrapping_add(n * 1000),
                };
                let length = (packet.len() as u32).to_le_bytes();
                let head = [
                    [0; 4],
                    ((at >> 32) as u32).to_le_bytes(),
                    (at as u32).to_le_bytes(),
                    length,
                    length,
                ];
                file.extend(block(6, [&head.concat(), &packet[..]].concat()));
            }
            // Wynik jest dowolny, byle bez awarii.
            if let Ok(mut capture) = read(&file) {
                everything(&mut capture);
            }
        }
    }
}

/// W trybie BIOS klawiatura wysyła raporty bez numeru, chociaż jej opis mówi co
/// innego.
#[test]
fn a_keyboard_in_boot_mode_still_counts_as_typing() {
    let to = (1, 5);
    let mut raw = Raw::new();
    raw.device(to, MODEL);
    let mut all = vec![9, 2, 0, 0, 2, 1, 0, 0xa0, 50];
    let reports = [corpus::keyboard(1), corpus::vendor(0xff13, 1, 0, 32)];
    for (n, class, endpoint) in [(0, [3, 1, 1], 0x81), (1, [3, 0, 0], 0x02)] {
        all.extend([9, 4, n, 0, 1, class[0], class[1], class[2], 0]);
        all.extend([
            9,
            0x21,
            0x11,
            1,
            0,
            1,
            0x22,
            reports[n as usize].len() as u8,
            0,
        ]);
        all.extend([7, 5, endpoint, 3, 64, 0, 1]);
    }
    all[2] = all.len() as u8;
    raw.asks(to, [0x80, 6, 0, 2, 0, 0, 0xff, 0], &all);
    for (n, report) in reports.iter().enumerate() {
        raw.asks(to, [0x81, 6, 0, 0x22, n as u8, 0, 0xff, 0xff], report);
    }
    // SET_PROTOCOL.
    raw.asks(to, [0x21, 0x0b, 0, 0, 0, 0, 0, 0], &[]);
    raw.at += 5_000_000;
    raw.id += 1;
    raw.put(to, 0x81, None, &[0, 0, 0x17, 0, 0, 0, 0, 0]);
    raw.interrupt(to, 0x02, &[0x0c, 0x5c, 0x17, 0xee]);
    raw.id += 1;
    raw.put(to, 0x81, None, &[0; 8]);
    raw.at += 5_000_000;
    raw.interrupt(to, 0x02, &[0x0c, 0x5d, 0xe1, 0xee]);
    let recording = everything(&mut raw.read().unwrap());
    assert_eq!(recording.requests(), 1, "{recording:?}");
    assert_eq!(recording.tally.count(Reason::Typing), 1);
}

/// Numer seryjny z opisu USB w treści, na którą użytkownik się zgodził.
#[test]
fn a_known_serial_number_is_masked_in_every_usual_spelling() {
    let serial = "21430420";
    let packed = [0x21, 0x43, 0x04, 0x20];
    let text = serial.as_bytes().to_vec();
    let wide: Vec<u8> = text.iter().flat_map(|byte| [*byte, 0]).collect();
    let backwards = packed.iter().rev().copied().collect();
    for spelling in [text, wide, packed.to_vec(), backwards] {
        let mut raw = Raw::new();
        raw.device((1, 5), MODEL);
        raw.vendor((1, 5), 1, 7, 32);
        raw.serial((1, 5), serial);
        let mut data = [&[7, 0xc1], &spelling[..], &[0xe7]].concat();
        data.resize(33, 0);
        raw.sends((1, 5), 3, 1, &data);
        let recording = everything(&mut raw.read().unwrap());
        let shown = format!("{recording:?}");
        corpus::assert_absent("serial", shown.as_bytes(), std::slice::from_ref(&spelling));
        // Reszta polecenia nadal jest do czegoś przydatna.
        assert!(shown.contains("[7, 193, 42"), "{shown}");
    }
    // Zmyślony numer nie zasłania zwykłych bajtów.
    let mut raw = Raw::new();
    raw.device((1, 5), MODEL);
    raw.vendor((1, 5), 1, 7, 6);
    raw.serial((1, 5), "00000001");
    raw.sends((1, 5), 3, 1, &[7, 0xc1, 0, 0, 0, 1, 0xe7]);
    let shown = format!("{:?}", everything(&mut raw.read().unwrap()));
    assert!(shown.contains("[7, 193, 0, 0, 0, 1, 231]"), "{shown}");
}
