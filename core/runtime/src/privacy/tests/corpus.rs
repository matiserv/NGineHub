//! Podłożone dane prywatne. Te same rozmowy idą przez dziennik, plik awarii,
//! import nagrań, przechwytywanie na żywo i gotowy raport, także w testach
//! `ngine-ui`, dlatego plik używa tylko biblioteki standardowej.
//!
//! Każda rozmowa ma dwie wersje, które różnią się wyłącznie danymi prywatnymi:
//! innym tekstem z klawiatury, innym ruchem, numerem i makrem, a także innymi
//! chwilami naciśnięć. Raport z obu musi być identyczny. To ostrzejszy warunek
//! niż szukanie znanych ciągów, bo pojedynczy kod klawisza to zwykła liczba.

use std::collections::HashSet;

pub const MS: u64 = 1000;
/// 27 grudnia 2026, 12:31:05 UTC.
pub const START: u64 = 1_798_374_665_000_000;

/// Operacja HID w zapisie `hidapi`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Act {
    Write,
    SetFeature,
    GetFeature,
    Read,
    /// Światła klawiatury wysłane przez system: SET_REPORT(Output).
    SetOutput,
}

#[derive(Clone, Debug)]
pub struct Step {
    pub at: u64,
    pub interface: u8,
    pub act: Act,
    /// Z numerem raportu, a przy odczycie bez numeru od razu treść.
    pub data: Vec<u8>,
}

#[derive(Clone, Debug)]
pub struct Interface {
    /// Klasa, podklasa i protokół USB.
    pub class: [u8; 3],
    /// Opis raportów, osobno każda kolekcja najwyższego poziomu.
    pub collections: Vec<Vec<u8>>,
}

impl Interface {
    pub fn descriptor(&self) -> Vec<u8> {
        self.collections.concat()
    }
}

#[derive(Clone, Debug)]
pub struct Scene {
    pub name: &'static str,
    pub model: (u16, u16),
    pub serial: &'static str,
    pub interfaces: Vec<Interface>,
    pub steps: Vec<Step>,
    /// Czego nie może być nigdzie i nigdy, nawet ze zgodą na wszystko.
    pub forbidden: Vec<Vec<u8>>,
    /// Co wolno pokazać tylko za zgodą.
    pub conditional: Vec<Vec<u8>>,
    /// Co musi być w raporcie zawsze, bo bez tego nic z niego nie wynika.
    pub useful: Vec<Vec<u8>>,
}

/// Prywatna strona rozmowy.
pub struct Person {
    pub text: &'static [u8],
    pub serial: &'static str,
    pub name: &'static str,
    /// Dowolne bajty: ruch, makra i kody.
    pub bytes: [u8; 12],
    /// O tyle przesunięte są naciśnięcia klawiszy.
    pub delay: u64,
}

pub const PEOPLE: [Person; 2] = [
    Person {
        text: b"hunter2 kocham jana",
        serial: "SN12AB34C",
        name: "Work laptop",
        bytes: [
            0xa7, 0x5b, 0x93, 0xc9, 0x6d, 0xb1, 0x8f, 0xe5, 0x77, 0xd3, 0x9b, 0,
        ],
        delay: 0,
    },
    Person {
        text: b"qwerty9 pin do kart",
        serial: "SN98ZX76K",
        name: "Anna office",
        bytes: [
            0x4e, 0xd9, 0x37, 0x71, 0xe3, 0x59, 0xc5, 0x2b, 0xad, 0x65, 0xf1, 0x3d,
        ],
        delay: 23 * MS,
    },
];

/// Kod klawisza w HID.
pub fn key(letter: u8) -> u8 {
    match letter {
        b'a'..=b'z' => letter - b'a' + 4,
        b'1'..=b'9' => letter - b'1' + 0x1e,
        _ => 0x2c,
    }
}

impl Person {
    pub fn keys(&self) -> Vec<u8> {
        self.text.iter().map(|letter| key(*letter)).collect()
    }
}

/// Kolekcja klawiatury, myszy albo multimediów. Zero to raport bez numeru.
pub fn keyboard(id: u8) -> Vec<u8> {
    top(
        (1, 6),
        id,
        &[0x05, 7, 0x19, 0, 0x29, 0xdd, 0x95, 8, 0x75, 8, 0x81, 0],
    )
}

pub fn mouse(id: u8) -> Vec<u8> {
    top(
        (1, 2),
        id,
        &[
            0x05, 9, 0x19, 1, 0x29, 8, 0x75, 1, 0x95, 8, 0x81, 2, 0x05, 1, 0x09, 0x30, 0x09, 0x31,
            0x75, 8, 0x95, 2, 0x81, 6,
        ],
    )
}

pub fn consumer(id: u8) -> Vec<u8> {
    top(
        (0x0c, 1),
        id,
        &[0x19, 0, 0x2a, 0xff, 3, 0x75, 16, 0x95, 1, 0x81, 0],
    )
}

/// Kolekcja producenta: raporty w obie strony i Feature.
pub fn vendor(page: u16, usage: u8, id: u8, size: u8) -> Vec<u8> {
    let fields = [
        0x75, 8, 0x95, size, 0x09, usage, 0x81, 2, 0x09, usage, 0x91, 2, 0x09, usage, 0xb1, 2,
    ];
    top((page, usage), id, &fields)
}

/// Kolekcja na stronie producenta, w której są zwykłe przyciski i ruch.
pub fn disguised(page: u16, id: u8) -> Vec<u8> {
    top(
        (page, 1),
        id,
        &[
            0x05, 9, 0x19, 1, 0x29, 8, 0x75, 1, 0x95, 8, 0x81, 2, 0x05, 1, 0x09, 0x30, 0x09, 0x31,
            0x75, 8, 0x95, 2, 0x81, 6,
        ],
    )
}

fn top(usage: (u16, u8), id: u8, fields: &[u8]) -> Vec<u8> {
    let [low, high] = usage.0.to_le_bytes();
    let mut data = vec![0x06, low, high, 0x09, usage.1, 0xa1, 1];
    if id != 0 {
        data.extend([0x85, id]);
    }
    data.extend(fields);
    data.push(0xc0);
    data
}

/// Numer raportów kolekcji z `top`. Zero, gdy raporty go nie mają.
pub fn number(collection: &[u8]) -> u8 {
    if collection[7] == 0x85 {
        collection[8]
    } else {
        0
    }
}

fn hid(parts: &[Vec<u8>]) -> Interface {
    Interface {
        class: [3, 0, 0],
        collections: parts.to_vec(),
    }
}

fn padded(bytes: &[u8], length: usize) -> Vec<u8> {
    let mut data = bytes.to_vec();
    data.resize(length, 0);
    data
}

impl Scene {
    fn new(
        name: &'static str,
        model: (u16, u16),
        interfaces: Vec<Interface>,
        who: &Person,
    ) -> Self {
        let wide = who.serial.encode_utf16().flat_map(u16::to_le_bytes);
        Self {
            name,
            model,
            serial: who.serial,
            interfaces,
            steps: Vec::new(),
            forbidden: vec![who.serial.into(), wide.collect(), who.name.into()],
            conditional: Vec::new(),
            useful: Vec::new(),
        }
    }

    fn add(&mut self, at: u64, interface: u8, act: Act, data: &[u8]) {
        self.steps.push(Step {
            at,
            interface,
            act,
            data: data.to_vec(),
        });
    }

    /// Pytanie i odpowiedź, tej samej długości.
    fn ask(&mut self, at: u64, interface: u8, length: usize, question: &[u8], reply: &[u8]) {
        self.add(at, interface, Act::Write, &padded(question, length));
        self.add(at + 2 * MS, interface, Act::Read, &padded(reply, length));
    }

    fn feature(&mut self, at: u64, interface: u8, length: usize, question: &[u8], reply: &[u8]) {
        self.add(at, interface, Act::SetFeature, &padded(question, length));
        self.add(
            at + 2 * MS,
            interface,
            Act::GetFeature,
            &padded(reply, length),
        );
    }

    /// Wpisany tekst: po jednym raporcie na naciśnięcie i puszczenie klawisza.
    fn types(&mut self, at: u64, interface: u8, id: u8, who: &Person) {
        for (n, code) in who.keys().into_iter().enumerate() {
            let at = at + n as u64 * 90 * MS + who.delay;
            let numbered = |code| {
                let report = [id, 0, 0, code, 0, 0, 0, 0, 0];
                report[usize::from(id == 0)..].to_vec()
            };
            self.add(at, interface, Act::Read, &numbered(code));
            self.add(at + 40 * MS, interface, Act::Read, &numbered(0));
        }
    }

    fn moves(&mut self, at: u64, interface: u8, id: u8, who: &Person) {
        for (n, step) in who.bytes.iter().enumerate() {
            let report = [id, step & 7, *step, step.rotate_left(3)];
            let at = at + n as u64 * 8 * MS + who.delay / 9;
            self.add(at, interface, Act::Read, &report[usize::from(id == 0)..]);
        }
        let steps = who.bytes.iter().filter(|step| **step != 0);
        let private = steps.map(|step| vec![step & 7, *step, step.rotate_left(3)]);
        self.forbidden.extend(private);
    }

    fn done(mut self) -> Self {
        self.steps.sort_by_key(|step| step.at);
        self.forbidden.sort_unstable();
        self.forbidden.dedup();
        self.useful
            .iter()
            .for_each(|useful| assert!(useful.len() >= 3));
        self
    }
}

/// Wszystkie rozmowy w tej samej wersji.
pub fn scenes(who: &Person) -> Vec<Scene> {
    let mut list = vec![
        logitech(who),
        unknown(who),
        unknown_with_numbers(who),
        unknown_events_like_replies(who),
        unknown_reactive_lights(who),
        typing_in_logitech_lights(who),
        typing_in_unknown_lights(who),
        disguised_mouse(who),
        razer(who),
        via(who),
        compx(who),
        corsair(who),
        steel(who),
        glorious(who),
        missing_lookup(who, false),
        missing_lookup(who, true),
    ];
    // Synthetic profile payloads. Both the pcap import and the final text
    // renderer must remove the complete body even after broad consent.
    type Example<'a> = (&'a str, (u16, u16), u16, Act, &'a [u8]);
    let protected: &[Example<'_>] = &[
        (
            "MSI Mystic Light 761",
            (0x0db0, 0x0076),
            0xff00,
            Act::SetFeature,
            &[0x51, 0x09, 0x00, 0x01, 0x00, 0x00, 0xf0],
        ),
        (
            "Cooler Master keyboard",
            (0x2516, 0x0069),
            0xff00,
            Act::Write,
            &[0x00, 0x56, 0x83, 0x01, 0x00],
        ),
        (
            "Roccat XP Air",
            (0x1e7d, 0x2cb2),
            0xff03,
            Act::SetFeature,
            &[0x06, 0x00, 0x46, 0x06, 0x19],
        ),
        (
            "Roccat wireless and audio",
            (0x1e7d, 0x3a34),
            0xff00,
            Act::Write,
            &[0x8a, 0x07, 0x06],
        ),
        (
            "Razer audio bridge",
            (0x1532, 0x0550),
            0xff00,
            Act::Write,
            &[0x02, 0x80, 0x08, 0x00, 0x00, 0x50, 0x41, 0x08],
        ),
        (
            "Logitech headset",
            (0x046d, 0x0a1f),
            0xff00,
            Act::Write,
            &[0x00, 0x80],
        ),
        (
            "Logitech Centurion",
            (0x046d, 0x0b2e),
            0xffa0,
            Act::Write,
            &[0x01, 0x01, 0x01, 0x04],
        ),
        (
            "Pulsar Pro profiles",
            (0x3710, 0x5405),
            0xff00,
            Act::Write,
            &[0x01, 0x01],
        ),
        (
            "AULA F99 receiver",
            (0x3554, 0xfa09),
            0xff02,
            Act::Write,
            &[0x13, 0x11],
        ),
        (
            "Attack Shark keyboard",
            (0x3151, 0x502d),
            0xffff,
            Act::SetFeature,
            &[0, 0x13],
        ),
        (
            "Glorious keyboard profiles",
            (0x320f, 0x5045),
            0xff01,
            Act::SetFeature,
            &[7, 0x05],
        ),
        (
            "Apex Pro profile",
            (0x1038, 0x1628),
            0xffc0,
            Act::SetFeature,
            &[0, 0x83, 1],
        ),
        (
            "AJAZZ AK820 EVision",
            (0x320f, 0x505b),
            0xff1c,
            Act::Write,
            &[4, 0xfe, 0, 6, 29],
        ),
        (
            "GearHub profiles",
            (0x3151, 0x4026),
            0xff00,
            Act::SetFeature,
            &[0x01, 0x8f],
        ),
        (
            "Glorious Model I",
            (0x22d4, 0x1503),
            0xff00,
            Act::SetFeature,
            &[0xa0, 0x01],
        ),
        (
            "Glorious radio",
            (0x258a, 0x2011),
            0xff00,
            Act::SetFeature,
            &[0x00, 0x01],
        ),
        (
            "8BitDo Retro",
            (0x2dc8, 0x5206),
            0xff00,
            Act::SetFeature,
            &[0x01, 0x01],
        ),
        (
            "A4Tech Bloody",
            (0x09da, 0xfa38),
            0xff00,
            Act::SetFeature,
            &[0x01, 0x01],
        ),
        (
            "HECATE profile",
            (0x320f, 0x706b),
            0xff1c,
            Act::SetFeature,
            &[0x01, 0x06],
        ),
        (
            "Holtek mouse profiles",
            (0x04d9, 0xfc7a),
            0xff00,
            Act::SetFeature,
            &[0x01, 0x01],
        ),
        (
            "Endgame OT",
            (0x3367, 0x1903),
            0xffa1,
            Act::SetFeature,
            &[0x00, 0x01],
        ),
        (
            "Corsair channels",
            (0x1b1c, 0x2b1b),
            0xff42,
            Act::Write,
            &[0x00, 0x01, 0x01, 0x01, 0x07, 0x00],
        ),
        (
            "Corsair channels",
            (0x1b1c, 0x2b42),
            0xff42,
            Act::Write,
            &[0x00, 0x01, 0x01, 0x01, 0x07, 0x00],
        ),
        (
            "Corsair channels",
            (0x1b1c, 0x2b43),
            0xff42,
            Act::Write,
            &[0x00, 0x01, 0x01, 0x01, 0x07, 0x00],
        ),
        (
            "Corsair channels",
            (0x1b1c, 0x2b1c),
            0xff42,
            Act::Write,
            &[0x00, 0x01, 0x01, 0x01, 0x07, 0x00],
        ),
        (
            "Corsair channels",
            (0x1b1c, 0x2b31),
            0xff42,
            Act::Write,
            &[0x00, 0x01, 0x01, 0x01, 0x07, 0x00],
        ),
        (
            "Endgame EL1",
            (0x3367, 0x1988),
            0xff01,
            Act::SetFeature,
            &[0xa0, 1],
        ),
        (
            "Endgame other",
            (0x3367, 0x9999),
            0xff01,
            Act::SetFeature,
            &[0xa0, 0x01],
        ),
    ];
    for &(name, model, page, act, header) in protected {
        let id = header[0];
        let size = if model == (0x3367, 0x1988) { 128 } else { 65 };
        let usage = match model {
            (0x3554, 0xfa09) | (0x3151, 0x502d) => 2,
            (0x320f, 0x505b) => 0x92,
            _ => 1,
        };
        let shape = vec![hid(&[vendor(page, usage, id, (size - 1) as u8)])];
        let mut scene = Scene::new(name, model, shape, who);
        let mut data = header.to_vec();
        if model == (0x3367, 0x1988) {
            data.resize(72, 0);
        }
        data.extend_from_slice(&who.bytes[..10]);
        scene.add(1000 * MS, 0, act, &padded(&data, size));
        scene.forbidden.push(who.bytes[..3].to_vec());
        list.push(scene.done());
    }
    list
}

/// Dwa pytania do funkcji głównej mają ten sam znak programu. Odpowiedź
/// nie powtarza numeru szukanej funkcji. Przechodzimy przez oba importery,
/// dziennik, raport awarii i gotowy raport, także ze zgodą na wszystko.
fn missing_lookup(who: &Person, late: bool) -> Scene {
    let name = if late {
        "HID++ reordered"
    } else {
        "HID++ lost"
    };
    let mut scene = Scene::new(
        name,
        (0x046d, 0xc08b),
        vec![hid(&[mouse(0)]), hid(&[vendor(0xff00, 2, 0x11, 19)])],
        who,
    );
    let mut step = |at, act, body: &[u8]| {
        scene.add(
            at * MS,
            1,
            act,
            &padded(&[&[0x11, 0xff], body].concat(), 20),
        );
    };
    step(1000u64, Act::Write, &[0, 0x0a, 0x22, 1]);
    step(1500, Act::Write, &[0, 0x0a, 0, 5]);
    step(1502, Act::Read, &[0, 0x0a, 3]);
    if late {
        step(1510, Act::Read, &[0, 0x0a, 9]);
    }
    step(1600, Act::Write, &[3, 0x1a]);
    step(1602, Act::Read, &[&[3, 0x1a], who.name.as_bytes()].concat());
    // Osobny znak programu pozwala jednoznacznie ustalić pozycję DPI.
    step(1700, Act::Write, &[0, 0x0b, 0x22, 1]);
    step(1702, Act::Read, &[0, 0x0b, 9]);
    step(1800, Act::Write, &[9, 0x3b, 0, 6, 0x40]);
    step(1802, Act::Read, &[9, 0x3b, 0, 6, 0x40]);
    scene.useful.push(vec![0x11, 0xff, 9, 0x3b, 0, 6, 0x40]);
    scene.done()
}

/// HID++: zwykła mysz, a obok jeden interfejs z klawiaturą, multimediami
/// i dwiema kolekcjami producenta. Tak wygląda G502 HERO.
fn logitech(who: &Person) -> Scene {
    let mixed = [
        keyboard(1),
        consumer(3),
        vendor(0xff00, 1, 0x10, 6),
        vendor(0xff00, 2, 0x11, 19),
    ];
    let shape = vec![hid(&[mouse(0)]), hid(&mixed)];
    let mut scene = Scene::new("logitech", (0x046d, 0xc08b), shape, who);
    let long = |bytes: &[u8]| [&[0x11, 0xff], bytes].concat();
    let mut ask = |at, question: &[u8], reply: &[u8]| {
        scene.ask(at, 1, 20, &long(question), &long(reply));
    };
    let bytes = &who.bytes;
    // Miejsca funkcji: DPI, opis, nazwa, przyciski i pamięć.
    for (n, (feature, slot)) in [
        (0x2201u16, 0x0c),
        (3, 2),
        (5, 3),
        (0x1b04, 8),
        (0x8100, 0x0d),
    ]
    .into_iter()
    .enumerate()
    {
        let [high, low] = feature.to_be_bytes();
        ask(
            (1000 + 10 * n as u64) * MS,
            &[0, 0x0a, high, low],
            &[0, 0x0a, slot],
        );
    }
    ask(
        1100 * MS,
        &[0x0c, 0x3a, 0, 6, 0x40],
        &[0x0c, 0x3a, 0, 6, 0x40],
    );
    let unit = [&[2, 0x0a, 1], &bytes[8..12], &[0, 0x0f, 0xc0, 0x8b]].concat();
    ask(1200 * MS, &[2, 0x0a], &unit);
    ask(
        1210 * MS,
        &[2, 0x2a],
        &[&[2, 0x2a], who.serial.as_bytes()].concat(),
    );
    ask(
        1220 * MS,
        &[3, 0x1a],
        &[&[3, 0x1a], who.name.as_bytes()].concat(),
    );
    let button = [&[8, 0x3a, 0, 0xc4, 0x03], &bytes[..2]].concat();
    ask(1230 * MS, &button, &button);
    let memory = [&[0x0d, 0x5a], &bytes[..11]].concat();
    ask(1240 * MS, &[0x0d, 0x5a, 0, 1, 0, 0x20], &memory);
    ask(
        1250 * MS,
        &[&[0x0d, 0x7a], &bytes[..11]].concat(),
        &[0x0d, 0x7a, 0, 1],
    );
    // Funkcja, o którą program zapytał przed nagraniem.
    let lost = [0x16, 0x3a, 0xc1, 0x5e, 0xd7];
    ask(1300 * MS, &lost, &lost);
    // Klawisz G przychodzi tą samą drogą, także między pytaniem a odpowiedzią.
    scene.add(1400 * MS, 1, Act::Write, &padded(&long(&[0x0c, 0x2a]), 20));
    for (n, code) in who.keys().into_iter().enumerate() {
        let event = padded(&long(&[8, 0, 0, code, 0, code]), 20);
        let at = 1401 * MS + n as u64 * 31 * MS + who.delay / 50;
        scene.add(at, 1, Act::Read, &event);
    }
    scene.add(
        1460 * MS,
        1,
        Act::Read,
        &padded(&long(&[0x0c, 0x2a, 0, 6, 0x40]), 20),
    );
    // Tekst zaraz po naszym poleceniu, na tym samym interfejsie.
    scene.types(1110 * MS, 1, 1, who);
    scene.moves(1105 * MS, 0, 0, who);
    for (n, byte) in bytes.iter().enumerate() {
        scene.add(
            (1120 + 50 * n as u64) * MS + who.delay,
            1,
            Act::Read,
            &[3, *byte, 0],
        );
    }
    scene.useful = vec![
        vec![0x11, 0xff, 0x0c, 0x3a, 0, 6, 0x40],
        vec![0x11, 0xff, 0x0c, 0x2a, 0, 6, 0x40],
        vec![0x11, 0xff, 0x08, 0x3a, 0, 0xc4, 0x03],
    ];
    let private = [&bytes[8..11], &bytes[..2], &bytes[..11], &lost];
    scene.forbidden.extend(private.map(<[u8]>::to_vec));
    scene.done()
}

/// Nieznany protokół bez numerów raportów i zwykła klawiatura obok.
fn unknown(who: &Person) -> Scene {
    let shape = vec![hid(&[keyboard(0)]), hid(&[vendor(0xff13, 1, 0, 32)])];
    let mut scene = Scene::new("unknown", (0x1234, 0x5678), shape, who);
    let mut ask = |at, question: &[u8], reply: &[u8]| {
        scene.add(at, 1, Act::Write, &padded(&[&[0], question].concat(), 33));
        scene.add(at + 2 * MS, 1, Act::Read, &padded(reply, 32));
    };
    ask(
        1000 * MS,
        &[7, 0x21, 0xc1, 0x40, 6],
        &[7, 0x21, 0xc1, 0x40, 6],
    );
    ask(
        8000 * MS,
        &[7, 0x21, 0xc1, 0x20, 3],
        &[7, 0x21, 0xc1, 0x20, 3],
    );
    let id = who.serial.as_bytes();
    ask(
        8100 * MS,
        &[7, 0x33, 0xc2],
        &[&[7, 0x33, 0xc2], id].concat(),
    );
    let wide: Vec<u8> = who
        .serial
        .encode_utf16()
        .flat_map(u16::to_le_bytes)
        .collect();
    ask(
        8200 * MS,
        &[7, 0x34, 0xc3],
        &[&[7, 0x34, 0xc3][..], &wide].concat(),
    );
    // Odpowiedź, która niczego nie powtarza.
    ask(
        8300 * MS,
        &[7, 0x35, 0xc4],
        &[&[0x9e], &who.bytes[..11]].concat(),
    );
    scene.add(8400 * MS, 1, Act::Write, &padded(&[0, 7, 0x36, 0xc5], 33));
    // Naciśnięcia w trybie programowym: różny początek, ten sam początek
    // polecenia i raport z samym klawiszem.
    for (n, code) in who.keys().into_iter().enumerate() {
        let at = (8401 + 3 * n as u64) * MS + who.delay / 50;
        for event in [vec![0x0b, 1, code], vec![7, code, 1], vec![code]] {
            scene.add(at, 1, Act::Read, &padded(&event, 32));
        }
    }
    scene.add(
        8480 * MS,
        1,
        Act::Read,
        &padded(&[7, 0x36, 0xc5, 0xaa, 0xbb], 32),
    );
    // Ponad sekundę po pierwszym poleceniu i ponad dwie przed następnymi.
    scene.types(3100 * MS, 0, 0, who);
    // Caps Lock: system zapala diodę po naciśnięciu klawisza.
    for n in 0..4 {
        let state = who.bytes[n] & 3;
        scene.add(
            (4900 + 100 * n as u64) * MS + who.delay,
            0,
            Act::SetOutput,
            &[0, state],
        );
    }
    scene.conditional = vec![
        vec![7, 0x21, 0xc1, 0x40, 6],
        vec![7, 0x33, 0xc2],
        vec![7, 0x36, 0xc5, 0xaa, 0xbb],
    ];
    scene.forbidden.push(who.bytes[..11].to_vec());
    scene.done()
}

/// Nieznany protokół na jednym interfejsie z klawiaturą. Ustawienia idą
/// raportem Feature.
fn unknown_with_numbers(who: &Person) -> Scene {
    let mixed = [vendor(0xff13, 1, 7, 15), keyboard(1), consumer(2), mouse(4)];
    let shape = vec![hid(&mixed)];
    let mut scene = Scene::new("unknown with numbers", (0x1234, 0x5679), shape, who);
    scene.feature(
        1000 * MS,
        0,
        16,
        &[7, 0x91, 0xd4, 6, 0x40],
        &[7, 0x91, 0xd4, 6, 0x40],
    );
    scene.ask(
        1500 * MS,
        0,
        16,
        &[7, 0x92, 0xd5, 1],
        &[7, 0x92, 0xd5, 1, 0x66],
    );
    let id = who.serial.as_bytes();
    let reply = [&[7, 0x93, 0xd6], &id[..9]].concat();
    scene.feature(8000 * MS, 0, 16, &[7, 0x93, 0xd6], &reply);
    scene.types(3100 * MS, 0, 1, who);
    // Mysz i multimedia na tym samym interfejsie to nie pisanie.
    scene.moves(1004 * MS, 0, 4, who);
    for (n, code) in who.keys().into_iter().enumerate() {
        let at = (1501 + 7 * n as u64) * MS + who.delay / 50;
        scene.add(at, 0, Act::Read, &padded(&[7, 0x0b, code], 16));
        scene.add(at + 3 * MS, 0, Act::Read, &[2, code, 0]);
    }
    scene.conditional = vec![vec![7, 0x91, 0xd4, 6, 0x40], vec![7, 0x92, 0xd5, 1, 0x66]];
    scene.done()
}

/// Zdarzenia mają taki sam początek jak odpowiedzi. Gdy to widać, wcześniejsze
/// odpowiedzi też muszą zniknąć.
fn unknown_events_like_replies(who: &Person) -> Scene {
    let shape = vec![hid(&[vendor(0xff13, 1, 0, 32)])];
    let mut scene = Scene::new("events like replies", (0x1234, 0x567a), shape, who);
    let first = who.keys()[0];
    scene.ask(1000 * MS, 0, 33, &[0, 5, 0x44, 0xd8], &[]);
    scene.steps.pop();
    // To już klawisz, ale jeszcze nie da się tego poznać.
    scene.add(
        1010 * MS + who.delay,
        0,
        Act::Read,
        &padded(&[5, 0x44, 0xd8, first, 0xa9], 32),
    );
    for (n, code) in who.keys().into_iter().enumerate() {
        let at = (1500 + 130 * n as u64) * MS + who.delay;
        scene.add(at, 0, Act::Read, &padded(&[5, 0x44, 0xd8, code, 0xa9], 32));
    }
    scene.ask(5000 * MS, 0, 33, &[0, 6, 0x45, 0xd9, 1], &[]);
    scene.steps.pop();
    scene.add(5003 * MS, 0, Act::Read, &padded(&[6, 0x45, 0xd9, 1, 2], 32));
    let events = who
        .keys()
        .into_iter()
        .map(|code| vec![0x44, 0xd8, code, 0xa9]);
    scene.forbidden.extend(events);
    scene.conditional = vec![vec![6, 0x45, 0xd9, 1, 2]];
    scene.done()
}

/// Program producenta świeci pod naciśniętym klawiszem.
fn unknown_reactive_lights(who: &Person) -> Scene {
    let shape = vec![hid(&[vendor(0xff13, 1, 0, 32)])];
    let mut scene = Scene::new("reactive lights", (0x1234, 0x567b), shape, who);
    scene.ask(500 * MS, 0, 33, &[0, 3, 0x51, 0xe2, 7], &[]);
    scene.steps.pop();
    scene.add(503 * MS, 0, Act::Read, &padded(&[3, 0x51, 0xe2, 7], 32));
    let keys = who.keys();
    for n in 0..240 {
        let code = keys[n / 13];
        let frame = [0, 0x0c, 0x5c, 0xee, code, 0xee];
        scene.add(
            1000 * MS + n as u64 * 25 * MS,
            0,
            Act::Write,
            &padded(&frame, 33),
        );
    }
    let frames = keys.iter().map(|code| vec![0x5c, 0xee, *code, 0xee]);
    scene.forbidden.extend(frames);
    scene.conditional = vec![vec![3, 0x51, 0xe2, 7]];
    scene.done()
}

/// Efekt reagujący na klawisze w G HUB: światło każdego klawisza osobno, cały
/// efekt i funkcja, o którą program zapytał przed nagraniem. Ktoś pisze powoli,
/// a po każdym klawiszu światło gaśnie w dziesięciu krokach.
fn typing_in_logitech_lights(who: &Person) -> Scene {
    let shape = vec![
        hid(&[keyboard(0)]),
        hid(&[vendor(0xff00, 1, 0x10, 6), vendor(0xff00, 2, 0x11, 19)]),
    ];
    let mut scene = Scene::new("typing in Logitech lights", (0x046d, 0xc33f), shape, who);
    let long = |bytes: &[u8]| [&[0x11, 0xff], bytes].concat();
    for (n, (feature, slot)) in [(0x8081u16, 0x0b), (0x8071, 0x0c), (0x8060, 0x0d)]
        .into_iter()
        .enumerate()
    {
        let [high, low] = feature.to_be_bytes();
        let question = long(&[0, 0x0a, high, low]);
        let at = (1000 + 10 * n as u64) * MS;
        scene.ask(at, 1, 20, &question, &long(&[0, 0x0a, slot]));
    }
    let rate = long(&[0x0d, 0x2a, 1]);
    scene.ask(1500 * MS, 1, 20, &rate, &rate);
    for (n, code) in who.keys().into_iter().enumerate() {
        let at = 3100 * MS + n as u64 * 700 * MS + who.delay;
        scene.add(at, 0, Act::Read, &padded(&[0, 0, code], 8));
        scene.add(at + 60 * MS, 0, Act::Read, &[0; 8]);
        let effect = long(&[0x0c, 0x1a, 0, 4, code, 0x5e]);
        scene.add(at + 2 * MS, 1, Act::Write, &padded(&effect, 20));
        for step in 0..10u8 {
            let at = at + (4 + 30 * u64::from(step)) * MS;
            let light = [code, 0xff - 25 * step, 0xee];
            for (slot, late) in [(0x0b, 0), (0x16, 1)] {
                let write = long(&[&[slot, 0x1a], &light[..]].concat());
                scene.ask(at + late * MS, 1, 20, &write, &long(&[slot, 0x1a]));
            }
        }
        scene.forbidden.push(vec![code, 0xff, 0xee]);
        scene.forbidden.push(vec![4, code, 0x5e]);
    }
    // Długo po ostatnim klawiszu ustawienia są znowu zwykłymi ustawieniami.
    scene.ask(20_000 * MS, 1, 20, &rate, &rate);
    scene.useful = vec![rate];
    scene.done()
}

/// To samo w nieznanej klawiaturze, której program pyta też o stan klawiszy.
/// Ostatni klawisz jest trzymany długo.
fn typing_in_unknown_lights(who: &Person) -> Scene {
    let shape = vec![hid(&[keyboard(0)]), hid(&[vendor(0xff13, 1, 0, 32)])];
    let mut scene = Scene::new("typing in unknown lights", (0x1234, 0x567d), shape, who);
    let mut pressed = Vec::new();
    for (n, code) in who.keys().into_iter().enumerate() {
        let at = 3100 * MS + n as u64 * 700 * MS + who.delay;
        let length = if n == 18 { 5000 } else { 90 };
        pressed.push((at..at + length * MS, code));
        scene.add(at, 0, Act::Read, &padded(&[0, 0, code], 8));
        scene.add(at + length * MS, 0, Act::Read, &[0; 8]);
        for (after, level) in [(1, 0xff), (80, 0x7f), (160, 0)] {
            let light = [0, 0x0c, 0x5c, code, level, 0xee];
            scene.add(at + after * MS, 1, Act::Write, &padded(&light, 33));
            scene.forbidden.push(light[2..].to_vec());
        }
    }
    let end = pressed[18].0.end;
    for at in (1000 * MS..27_000 * MS).step_by(250 * MS as usize) {
        let down = pressed
            .iter()
            .find(|(time, _)| time.contains(&(at + 2 * MS)));
        let code = down.map_or(0, |(_, code)| *code);
        let state = [0x0a, 0xe1, 0xe2, code, 0xe3];
        scene.ask(at, 1, 33, &[0, 0x0a, 0xe1, 0xe2], &[]);
        scene.steps.pop();
        scene.add(at + 2 * MS, 1, Act::Read, &padded(&state, 32));
        if code != 0 {
            scene.forbidden.push(state.to_vec());
        }
    }
    assert!(end < 24_000 * MS);
    scene.conditional = vec![vec![0x0a, 0xe1, 0xe2, 0, 0xe3]];
    scene.done()
}

/// Ruch i przyciski w kolekcji, która tylko nazywa się prywatną.
fn disguised_mouse(who: &Person) -> Scene {
    let shape = vec![
        hid(&[disguised(0xff13, 0)]),
        hid(&[vendor(0xff13, 2, 9, 15), disguised(0xff14, 8)]),
    ];
    let mut scene = Scene::new("disguised mouse", (0x1234, 0x567c), shape, who);
    scene.ask(
        1000 * MS,
        1,
        16,
        &[9, 0x61, 0xe7, 6, 0x40],
        &[9, 0x61, 0xe7, 6, 0x40],
    );
    scene.add(1001 * MS, 0, Act::Write, &[0, 0x62, 0xe8, 1]);
    scene.moves(1003 * MS, 0, 0, who);
    scene.moves(1003 * MS, 1, 8, who);
    scene.conditional = vec![vec![9, 0x61, 0xe7, 6, 0x40]];
    scene.done()
}

fn razer(who: &Person) -> Scene {
    let shape = vec![hid(&[mouse(0)]), hid(&[keyboard(1), consumer(2)])];
    let mut scene = Scene::new("razer", (0x1532, 0x0084), shape, who);
    let packet = |status, class, command, data: &[u8]| {
        let mut report = vec![0; 91];
        (report[1], report[2], report[6]) = (status, 0x1f, data.len() as u8);
        (report[7], report[8]) = (class, command);
        report[9..9 + data.len()].copy_from_slice(data);
        report[89] = report[3..89].iter().fold(0, |sum, byte| sum ^ byte);
        report
    };
    let mut ask = |at, class, command, question: &[u8], reply: &[u8]| {
        let question = packet(0, class, command, question);
        scene.feature(at, 0, 91, &question, &packet(2, class, command, reply));
    };
    let dpi = [1, 6, 0x40, 6, 0x40, 0, 0];
    ask(1000 * MS, 4, 5, &dpi, &dpi);
    ask(
        1100 * MS,
        0,
        0x82,
        &[0; 22],
        &padded(who.serial.as_bytes(), 22),
    );
    let button = [&[1, 4, 0, 2, 5], &who.bytes[..5]].concat();
    ask(1200 * MS, 2, 0x0c, &button, &button);
    let text = [&[0, 1, 0, 0, 0], &who.bytes[..11]].concat();
    ask(1300 * MS, 6, 9, &text, &text);
    let name = [&[1], who.name.as_bytes()].concat();
    ask(1400 * MS, 5, 8, &name, &name);
    scene.types(1002 * MS, 1, 1, who);
    scene.moves(1001 * MS, 0, 0, who);
    scene.useful = vec![vec![4, 5, 1, 6, 0x40, 6, 0x40]];
    scene
        .forbidden
        .extend([who.bytes[..5].to_vec(), who.bytes[..11].to_vec()]);
    scene.done()
}

/// QMK z VIA: mapa klawiszy, makra i stan naciśniętych klawiszy.
fn via(who: &Person) -> Scene {
    let shape = vec![hid(&[keyboard(0)]), hid(&[vendor(0xff60, 0x61, 0, 32)])];
    let mut scene = Scene::new("via", (0x3434, 0x0110), shape, who);
    let mut ask = |at, question: &[u8], reply: &[u8]| {
        scene.add(at, 1, Act::Write, &padded(&[&[0], question].concat(), 33));
        scene.add(at + 2 * MS, 1, Act::Read, &padded(reply, 32));
    };
    let (keys, bytes) = (who.keys(), &who.bytes);
    ask(1000 * MS, &[1], &[1, 0, 0x0c]);
    ask(
        1100 * MS,
        &[5, 0, 2, 3, 0, bytes[0]],
        &[5, 0, 2, 3, 0, bytes[0]],
    );
    ask(
        1200 * MS,
        &[0x12, 0, 0, 0x1c],
        &[&[0x12, 0, 0, 0x1c], &keys[..]].concat(),
    );
    ask(
        1300 * MS,
        &[0x0e, 0, 0, 0x1c],
        &[&[0x0e, 0, 0, 0x1c], who.text].concat(),
    );
    ask(1400 * MS, &[2, 3], &[&[2, 3], &bytes[..11]].concat());
    scene.types(1003 * MS, 0, 0, who);
    scene.useful = vec![vec![1, 0, 0x0c]];
    scene
        .forbidden
        .extend([keys, who.text.to_vec(), bytes[..11].to_vec()]);
    scene.done()
}

fn compx(who: &Person) -> Scene {
    let shape = vec![hid(&[keyboard(1), vendor(0xff02, 2, 8, 16)])];
    let mut scene = Scene::new("compx", (0x3554, 0xf58a), shape, who);
    let packet = |bytes: &[u8]| {
        let mut report = padded(bytes, 17);
        let sum = report.iter().fold(0u8, |sum, byte| sum.wrapping_add(*byte));
        report[16] = 0x55u8.wrapping_sub(sum);
        report
    };
    let mut ask = |at, bytes: &[u8]| {
        scene.add(at, 0, Act::Write, &packet(bytes));
        scene.add(at + 2 * MS, 0, Act::Read, &packet(bytes));
    };
    ask(1000 * MS, &[8, 7, 0, 0, 0x0c, 4, 0x3f, 0x3f, 0, 0xd7]);
    let bytes = &who.bytes;
    let memory = |address: [u8; 2]| [&[8, 7, 0, address[0], address[1], 10], &bytes[..10]].concat();
    ask(1100 * MS, &memory([1, 0x20]));
    ask(1200 * MS, &memory([0, 0x60]));
    scene.types(1003 * MS, 0, 1, who);
    scene.useful = vec![vec![8, 7, 0, 0, 0x0c, 4, 0x3f, 0x3f, 0, 0xd7]];
    scene.forbidden.push(bytes[..10].to_vec());
    scene.done()
}

/// Profil w pliku na urządzeniu: jego nazwa i makra.
fn corsair(who: &Person) -> Scene {
    let shape = vec![hid(&[mouse(0)]), hid(&[vendor(0xff42, 1, 0, 64)])];
    let mut scene = Scene::new("corsair", (0x1b1c, 0x1b93), shape, who);
    let mut ask = |at, question: &[u8], reply: &[u8]| {
        scene.add(at, 1, Act::Write, &padded(&[&[0], question].concat(), 65));
        scene.add(at + 2 * MS, 1, Act::Read, &padded(reply, 64));
    };
    ask(1000 * MS, &[8, 1, 0x21, 0, 0x40, 6], &[0, 1, 0, 0x40, 6]);
    let name = who.name.as_bytes();
    ask(1100 * MS, &[8, 8, 0], &[&[0, 8, 0], name].concat());
    ask(
        1200 * MS,
        &[8, 9, 0],
        &[&[0, 9, 0], &who.bytes[..11]].concat(),
    );
    scene.moves(1001 * MS, 0, 0, who);
    scene.useful = vec![vec![8, 1, 0x21, 0, 0x40, 6]];
    scene.forbidden.push(who.bytes[..11].to_vec());
    scene.done()
}

fn steel(who: &Person) -> Scene {
    let shape = vec![hid(&[mouse(0)]), hid(&[vendor(0xffc0, 1, 0, 64)])];
    let mut scene = Scene::new("steel", (0x1038, 0x1836), shape, who);
    let setting = |bytes: &[u8]| padded(&[&[0], bytes].concat(), 65);
    scene.add(
        1000 * MS,
        1,
        Act::Write,
        &setting(&[0x2d, 2, 1, 0x12, 0x24]),
    );
    let buttons = [&[0x2a], &who.bytes[..11]].concat();
    scene.add(1100 * MS, 1, Act::Write, &setting(&buttons));
    scene.moves(1001 * MS, 0, 0, who);
    scene.useful = vec![vec![0x2d, 2, 1, 0x12, 0x24]];
    scene.forbidden.push(who.bytes[..11].to_vec());
    scene.done()
}

/// Cały blok ustawień razem z przyciskami w jednym raporcie Feature.
fn glorious(who: &Person) -> Scene {
    let shape = vec![
        hid(&[mouse(0)]),
        hid(&[keyboard(1), vendor(0xff00, 1, 4, 200)]),
    ];
    let mut scene = Scene::new("glorious", (0x258a, 0x0036), shape, who);
    let mut block = vec![
        4, 0x11, 0, 0x7b, 0, 0, 0, 0, 0x64, 6, 4, 0x24, 0xc0, 3, 7, 0x0f, 0x1f,
    ];
    block.resize(60, 0x22);
    block.extend(&who.bytes[..11]);
    scene.add(1000 * MS, 1, Act::SetFeature, &padded(&[4, 0x11], 201));
    scene.add(1003 * MS, 1, Act::GetFeature, &padded(&block, 201));
    scene.add(1100 * MS, 1, Act::SetFeature, &padded(&block, 201));
    scene.types(1004 * MS, 1, 1, who);
    scene.moves(1001 * MS, 0, 0, who);
    scene.useful = vec![vec![6, 4, 0x24, 0xc0, 3, 7, 0x0f, 0x1f]];
    scene.forbidden.push(who.bytes[..11].to_vec());
    scene.done()
}

/// Program, który nagrał rozmowę.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Tool {
    UsbPcap,
    Usbmon,
}

pub const TOOLS: [Tool; 2] = [Tool::UsbPcap, Tool::Usbmon];

/// Adres opisywanego urządzenia na pierwszej magistrali.
pub const ADDRESS: u16 = 5;
const STRANGER: u16 = 9;

struct Tape {
    tool: Tool,
    packets: Vec<(u64, Vec<u8>)>,
    next: u64,
}

struct Packet<'a> {
    at: u64,
    address: u16,
    /// 0 dźwięk, 1 przerwanie, 2 sterujący.
    transfer: u8,
    endpoint: u8,
    id: u64,
    is_end: bool,
    setup: Option<[u8; 8]>,
    data: &'a [u8],
}

impl Tape {
    fn packet(&mut self, packet: &Packet) {
        let mut head = Vec::new();
        let (at, data) = (START + packet.at, packet.data);
        let length = (data.len() as u32).to_ne_bytes();
        if self.tool == Tool::UsbPcap {
            let setup = packet.setup.unwrap_or_default();
            let setup = if packet.setup.is_some() {
                &setup[..]
            } else {
                &[]
            };
            let is_control = packet.transfer == 2;
            head.extend((27 + u16::from(is_control)).to_ne_bytes());
            head.extend(packet.id.to_ne_bytes());
            head.extend([0, 0, 0, 0, 9, 0, packet.is_end.into()]);
            head.extend(1u16.to_ne_bytes());
            head.extend(packet.address.to_ne_bytes());
            head.extend([packet.endpoint, packet.transfer]);
            head.extend(((setup.len() + data.len()) as u32).to_ne_bytes());
            if is_control {
                head.push(if packet.is_end { 3 } else { 0 });
            }
            head.extend(setup);
        } else {
            head.extend(packet.id.to_ne_bytes());
            head.push(if packet.is_end { b'C' } else { b'S' });
            head.extend([packet.transfer, packet.endpoint, packet.address as u8]);
            head.extend(1u16.to_ne_bytes());
            head.push(if packet.setup.is_some() { 0 } else { b'-' });
            head.push(if data.is_empty() { b'<' } else { 0 });
            head.extend((at / 1_000_000).to_ne_bytes());
            head.extend(((at % 1_000_000) as u32).to_ne_bytes());
            head.extend([0; 4]);
            head.extend(length);
            head.extend(length);
            head.extend(packet.setup.unwrap_or_default());
            head.resize(64, 0);
        }
        head.extend(data);
        self.packets.push((at, head));
    }

    fn transfer(&mut self, packet: Packet, reply: &[u8]) {
        self.next += 1;
        let start = Packet {
            id: self.next,
            ..packet
        };
        self.packet(&start);
        self.packet(&Packet {
            at: packet.at + MS / 2,
            is_end: true,
            setup: None,
            data: reply,
            ..start
        });
    }

    fn control(&mut self, at: u64, address: u16, setup: [u8; 8], data: &[u8], reply: &[u8]) {
        let packet = Packet {
            at,
            address,
            transfer: 2,
            endpoint: setup[0] & 0x80,
            id: 0,
            is_end: false,
            setup: Some(setup),
            data,
        };
        self.transfer(packet, reply);
    }

    fn interrupt(&mut self, at: u64, address: u16, endpoint: u8, data: &[u8]) {
        let is_input = endpoint & 0x80 != 0;
        let packet = Packet {
            at: if is_input { at - MS / 2 } else { at },
            address,
            transfer: 1,
            endpoint,
            id: 0,
            is_end: false,
            setup: None,
            data: if is_input { &[] } else { data },
        };
        self.transfer(packet, if is_input { data } else { &[] });
    }

    fn describe(&mut self, at: u64, address: u16, kind: u8, index: u8, answer: &[u8]) {
        let to = if kind == 0x22 { 0x81 } else { 0x80 };
        let (low, high) = if kind == 3 { (index, 9) } else { (0, index) };
        self.control(
            at,
            address,
            [to, 6, low, kind, high, 0, 0xff, 0xff],
            &[],
            answer,
        );
    }

    /// Podłączenie urządzenia: opisy, numer seryjny i opisy raportów.
    fn plug(&mut self, at: u64, address: u16, scene: &Scene) {
        let (vid, pid) = (scene.model.0.to_le_bytes(), scene.model.1.to_le_bytes());
        let mut device = vec![18, 1, 0, 2, 0, 0, 0, 64];
        device.extend([vid[0], vid[1], pid[0], pid[1], 0, 1, 1, 2, 3, 1]);
        self.describe(at, address, 1, 0, &device);
        let mut all = vec![9, 2, 0, 0, scene.interfaces.len() as u8, 1, 0, 0xa0, 50];
        for (n, one) in scene.interfaces.iter().enumerate() {
            let [class, subclass, protocol] = one.class;
            let n = n as u8;
            all.extend([9, 4, n, 0, 2, class, subclass, protocol, 0]);
            let [low, high] = (one.descriptor().len() as u16).to_le_bytes();
            all.extend([9, 0x21, 0x11, 1, 0, 1, 0x22, low, high]);
            for endpoint in [0x81 + n, 1 + n] {
                all.extend([7, 5, endpoint, 3, 64, 0, 1]);
            }
        }
        let [low, high] = (all.len() as u16).to_le_bytes();
        all[2..4].copy_from_slice(&[low, high]);
        self.describe(at + 2 * MS, address, 2, 0, &all);
        let units = scene.serial.encode_utf16().flat_map(u16::to_le_bytes);
        let units: Vec<u8> = units.collect();
        let text = [&[units.len() as u8 + 2, 3], &units[..]].concat();
        self.describe(at + 4 * MS, address, 3, 3, &text);
        for (n, one) in scene.interfaces.iter().enumerate() {
            self.describe(at + 6 * MS, address, 0x22, n as u8, &one.descriptor());
        }
    }

    fn step(&mut self, step: &Step, address: u16) {
        let (n, data) = (step.interface, &step.data);
        let id = data[0];
        // Na kablu raport bez numeru nie ma zera na początku.
        let sent = &data[usize::from(id == 0)..];
        let [low, high] = (sent.len() as u16).to_le_bytes();
        match step.act {
            Act::Write => self.interrupt(step.at, address, 1 + n, sent),
            Act::Read => self.interrupt(step.at, address, 0x81 + n, data),
            Act::SetFeature | Act::SetOutput => {
                let kind = if step.act == Act::SetFeature { 3 } else { 2 };
                let setup = [0x21, 9, id, kind, n, 0, low, high];
                self.control(step.at, address, setup, sent, &[]);
            }
            Act::GetFeature => {
                let setup = [0xa1, 1, id, 3, n, 0, low, high];
                self.control(step.at, address, setup, &[], sent);
            }
        }
    }
}

/// Plik pcap z tą rozmową, a obok inna klawiatura, dźwięk i dysk.
pub fn pcap(scene: &Scene, who: &Person, tool: Tool) -> Vec<u8> {
    let mut tape = Tape {
        tool,
        packets: Vec::new(),
        next: 0,
    };
    tape.plug(0, ADDRESS, scene);
    for step in &scene.steps {
        tape.step(step, ADDRESS);
    }
    let shape = vec![hid(&[keyboard(0)]), hid(&[vendor(0xff13, 1, 0, 32)])];
    let mut other = Scene::new("stranger", (0x4321, 0x8765), shape, who);
    other.types(900 * MS, 0, 0, who);
    let secret = [&[0, 7, 0x44], &who.bytes[..11]].concat();
    other.add(1000 * MS, 1, Act::Write, &secret);
    tape.plug(20 * MS, STRANGER, &other);
    for step in &other.steps {
        tape.step(step, STRANGER);
    }
    for (address, transfer) in [(ADDRESS, 0), (3, 0), (4, 3)] {
        let packet = Packet {
            at: 1500 * MS,
            address,
            transfer,
            endpoint: 0x86,
            id: 0,
            is_end: false,
            setup: None,
            data: &[],
        };
        tape.transfer(packet, &[who.text, &who.bytes].concat());
    }
    tape.packets.sort_by_key(|(at, _)| *at);
    let link = if tool == Tool::UsbPcap { 249 } else { 220 };
    let mut file = Vec::new();
    file.extend(0xa1b2_c3d4u32.to_ne_bytes());
    file.extend(2u16.to_ne_bytes());
    file.extend(4u16.to_ne_bytes());
    file.extend([0; 8]);
    file.extend((256u32 << 10).to_ne_bytes());
    file.extend(u32::to_ne_bytes(link));
    for (at, packet) in &tape.packets {
        let length = (packet.len() as u32).to_ne_bytes();
        file.extend(((at / 1_000_000) as u32).to_ne_bytes());
        file.extend(((at % 1_000_000) as u32).to_ne_bytes());
        file.extend(length);
        file.extend(length);
        file.extend(packet);
    }
    file
}

/// Te same bajty jako tekst szesnastkowy i dziesiętny, surowe i w UTF-16.
pub fn spellings(secret: &[u8]) -> Vec<Vec<u8>> {
    let join = |each: &dyn Fn(&u8) -> String, by: &str| {
        let words: Vec<_> = secret.iter().map(each).collect();
        words.join(by).into_bytes()
    };
    let mut all = vec![secret.to_vec()];
    for by in [" ", "", ", ", ",", ":", "-"] {
        all.push(join(&|byte| format!("{byte:02X}"), by));
        all.push(join(&|byte| format!("{byte:02x}"), by));
    }
    for by in [", ", ",", " "] {
        all.push(join(&|byte| format!("{byte}"), by));
        all.push(join(&|byte| format!("0x{byte:02x}"), by));
        all.push(join(&|byte| format!("{byte:#x}"), by));
    }
    let wide = all
        .iter()
        .map(|one| one.iter().flat_map(|byte| [*byte, 0]).collect());
    let wide: Vec<Vec<u8>> = wide.collect();
    all.extend(wide);
    all
}

pub fn contains(data: &[u8], wanted: &[u8]) -> bool {
    data.windows(wanted.len()).any(|part| part == wanted)
}

/// Kończy test, gdy w danych jest choć jeden z tych ciągów.
pub fn assert_absent(what: &str, data: &[u8], secrets: &[Vec<u8>]) {
    // Prawie żaden zapis nie ma w danych nawet swojego początku, a całe dane
    // przegląda się długo.
    let starts: HashSet<_> = data.windows(3).collect();
    // Dwa bajty zdarzają się przypadkiem. Krótsze sekrety pilnuje porównanie
    // dwóch wersji rozmowy.
    for secret in secrets.iter().filter(|secret| secret.len() >= 3) {
        for spelling in spellings(secret) {
            let is_there = starts.contains(&spelling[..3]) && contains(data, &spelling);
            assert!(!is_there, "{what}: found {secret:02X?}");
        }
    }
}
