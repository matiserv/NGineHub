//! Klawiatury Apex: kolory, ekran i powrót do fabrycznego efektu.
//!
//! Układ pakietów według dokumentacji społeczności (OpenRGB, apex-tux,
//! steelmc, ggez i OpenMouse).

use crate::config::Rgb;
use crate::keys::{KEYS, Key, width};
use crate::packet::Packet;
use crate::settings::{Adjustable, Port};
use crate::{boards, switches};
use ngine_core::lights::{Board, Shape, Spot};
use ngine_core::live::Frame;

pub const APEX_7_TKL: u16 = 0x1618;

/// Jak klawiatura przyjmuje kolory.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Lights {
    /// Każdy klawisz osobno.
    Keys,
    /// Każdy klawisz osobno, w stałej siatce 6 × 22.
    Matrix,
    /// Pasy od lewej do prawej.
    Zones(usize),
    /// Pięć części starej Apex.
    Parts,
    /// Jeden kolor całej klawiatury.
    Whole(Whole),
    /// Klawiatura bez kolorów albo bez opisanego sterowania nimi.
    None,
}

/// Polecenie koloru dla całej klawiatury.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Whole {
    M800,
    /// Apex M650 i M750 TKL. Liczba to długość raportu.
    Feature(usize),
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Screen {
    None,
    /// Wiersze od góry, najstarszy bit z lewej.
    Rows,
    /// Strony po osiem wierszy, najmłodszy bit u góry.
    Pages,
    /// To samo w ośmiu porcjach. Liczba to kod polecenia.
    Parts(u8),
}

/// Kolejne pokolenia mają inne kody tych samych poleceń.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Codes {
    First,
    Second,
    Third,
    /// Pierwsze albo drugie, a od oprogramowania 1.19.7 trzecie.
    Updated(bool),
}

#[derive(Clone, Copy, Debug)]
pub struct Model {
    pub pid: u16,
    pub name: &'static str,
    pub interface: i32,
    /// Klawiatura z blokiem numerycznym.
    pub full: bool,
    pub lights: Lights,
    pub screen: Screen,
    pub codes: Codes,
    /// Odmiana bezprzewodowa ma inny kod kolorów.
    radio: bool,
}

const fn model(pid: u16, name: &'static str, codes: Codes, full: bool, screen: Screen) -> Model {
    Model {
        pid,
        name,
        interface: 1,
        full,
        lights: Lights::Keys,
        screen,
        codes,
        radio: false,
    }
}

const fn radio(model: Model) -> Model {
    Model {
        interface: 3,
        radio: true,
        ..model
    }
}

const fn simple(pid: u16, name: &'static str, interface: i32, full: bool, lights: Lights) -> Model {
    Model {
        interface,
        lights,
        ..model(pid, name, Codes::First, full, Screen::None)
    }
}

use Codes::*;

const fn whole(pid: u16, name: &'static str, interface: i32, full: bool, kind: Whole) -> Model {
    simple(pid, name, interface, full, Lights::Whole(kind))
}

/// Klawiatura, w której ustawiamy tylko to, co jest we wspólnym panelu.
const fn dark(pid: u16, name: &'static str, interface: i32, full: bool) -> Model {
    simple(pid, name, interface, full, Lights::None)
}

pub const MODELS: [Model; 40] = [
    model(0x161c, "Apex 5", First, true, Screen::Rows),
    model(0x1650, "Apex 5 (2024)", First, true, Screen::Rows),
    model(0x1612, "Apex 7", First, true, Screen::Rows),
    model(0x1652, "Apex 7 (2024)", First, true, Screen::Rows),
    model(APEX_7_TKL, "Apex 7 TKL", First, false, Screen::Rows),
    model(0x1610, "Apex Pro", First, true, Screen::Rows),
    model(0x1614, "Apex Pro TKL", Updated(false), false, Screen::Rows),
    model(0x1640, "Apex Pro Gen 3", First, true, Screen::Pages),
    model(0x161e, "Apex Pro Mini", Second, false, Screen::None),
    model(0x1648, "Apex Pro Mini Gen 3", Second, false, Screen::None),
    model(0x1634, "Apex 9 TKL", Updated(true), false, Screen::None),
    model(0x1620, "Apex 9 Mini", Updated(true), false, Screen::None),
    // Obie klawiatury przyjmują obraz tym samym poleceniem, ale sprawdzone
    // źródła podają dla nich różną kolejność bitów.
    model(0x1628, "Apex Pro TKL 2023", Second, false, Screen::Rows),
    model(0x1642, "Apex Pro TKL Gen 3", Third, false, Screen::Pages),
    radio(model(
        0x1630,
        "Apex Pro TKL Wireless 2023",
        Third,
        false,
        Screen::None,
    )),
    radio(model(
        0x1632,
        "Apex Pro TKL Wireless 2023",
        Third,
        false,
        Screen::None,
    )),
    radio(model(
        0x1644,
        "Apex Pro TKL Wireless Gen 3",
        Third,
        false,
        Screen::Parts(0x4c),
    )),
    radio(model(
        0x1646,
        "Apex Pro TKL Wireless Gen 3",
        Third,
        false,
        Screen::Parts(0x0c),
    )),
    dark(0x1624, "Apex Pro Mini Wireless", 3, false),
    dark(0x1626, "Apex Pro Mini Wireless", 3, false),
    simple(0x161a, "Apex 3", 3, true, Lights::Zones(10)),
    simple(0x1622, "Apex 3 TKL", 1, false, Lights::Zones(8)),
    simple(0x1616, "Apex 150", 3, true, Lights::Zones(10)),
    simple(0x0616, "Apex M750", 2, true, Lights::Matrix),
    whole(0x0617, "Apex M750 TKL", 2, false, Whole::Feature(512)),
    whole(0x0619, "Apex M750 TKL PUBG", 2, false, Whole::Feature(512)),
    whole(0x0615, "Apex M650", 2, true, Whole::Feature(64)),
    whole(0x1600, "Apex M800", 0, true, Whole::M800),
    whole(0x1603, "Apex M800 Dota 2 2015", 0, true, Whole::M800),
    whole(0x1605, "Apex M800 Dota 2", 0, true, Whole::M800),
    dark(0x160c, "Apex M400", 0, true),
    dark(0x1607, "Apex M500", 0, true),
    dark(0x1609, "Apex M500 Evil Geniuses", 0, true),
    dark(0x160e, "Apex 100", 0, true),
    simple(0x1202, "Apex (2014)", 0, true, Lights::Parts),
    simple(0x1206, "Apex 350", 0, true, Lights::Parts),
    simple(0x120a, "OMEN Keyboard", 0, true, Lights::Parts),
    dark(0x1200, "Apex [RAW]", 0, true),
    dark(0x1208, "Apex 300", 0, true),
    dark(0x1204, "Guild Wars 2", 0, true),
];

impl Model {
    pub fn has_lights(&self) -> bool {
        !matches!(self.lights, Lights::None)
    }
}

pub fn find(pid: u16) -> Option<&'static Model> {
    MODELS.iter().find(|m| m.pid == pid)
}

pub fn adjustable(pid: u16) -> Option<(Port, &'static dyn Adjustable)> {
    let model = find(pid)?;
    let port = Port {
        interface: model.interface,
        page: 0xffc0,
    };
    let settings: &'static dyn Adjustable = match pid {
        0x161c | 0x1650 => &boards::APEX_5,
        0x1612 | 0x1652 | APEX_7_TKL => &boards::APEX_7,
        0x1610 | 0x1614 | 0x1640 => &switches::ApexPro,
        0x1634 | 0x1620 => &boards::APEX_9,
        0x161a => &boards::APEX_3,
        0x1616 => &boards::APEX_150,
        0x1622 => &boards::APEX_3_TKL,
        0x0616 | 0x0617 | 0x0619 => &boards::APEX_M750,
        0x0615 => &boards::APEX_M650,
        0x1600 | 0x1603 | 0x1605 => &boards::APEX_M800,
        0x160c | 0x1607 | 0x1609 | 0x160e => &boards::ONE_COLOUR,
        0x1202 | 0x1206 | 0x120a => &boards::FIVE_ZONES,
        0x1200 | 0x1208 | 0x1204 => &boards::APEX_RAW,
        _ => switches::find(pid)?,
    };
    Some((port, settings))
}

/// Klawiatura na kablu i przez radio ma dwa numery, a jedne ustawienia.
pub fn family(pid: u16) -> u16 {
    let name = find(pid).map(|m| m.name);
    MODELS
        .iter()
        .find(|m| Some(m.name) == name)
        .map_or(pid, |m| m.pid)
}

/// Kody HID w siatce Apex M750, od lewego dolnego rogu. 0: puste miejsce.
const MATRIX: [u8; 132] = [
    224, 227, 226, 0, 44, 0, 0, 0, 0, 230, 231, 240, 228, 0, 0, 80, 81, 79, 0, 93, 0, 94, 225, 29,
    27, 6, 25, 5, 17, 16, 54, 55, 56, 0, 229, 0, 0, 0, 82, 0, 84, 85, 86, 83, 57, 4, 22, 7, 9, 10,
    11, 13, 14, 15, 51, 52, 0, 40, 0, 0, 0, 0, 87, 88, 89, 0, 43, 20, 26, 8, 21, 23, 28, 24, 12,
    18, 19, 47, 48, 0, 49, 76, 77, 78, 90, 91, 92, 139, 53, 30, 31, 32, 33, 34, 35, 36, 37, 38, 39,
    45, 46, 0, 42, 73, 74, 75, 135, 136, 137, 138, 41, 58, 59, 60, 61, 0, 62, 63, 64, 65, 0, 66,
    67, 68, 69, 70, 71, 72, 0, 0, 0, 0,
];

/// Klawisze, od których stara Apex bierze kolor swoich pięciu części:
/// litery, blok numeryczny, rząd F, klawisze makr i logo.
const PARTS: [u8; 5] = [10, 93, 63, 41, 44];

/// Klawisz, od którego klawiatura z jednym kolorem bierze barwę w grach.
const MIDDLE: u8 = 10;

impl Model {
    /// Czy w ogóle warto pytać o oprogramowanie.
    pub fn asks_firmware(&self) -> bool {
        matches!(self.codes, Updated(_))
    }

    /// `firmware` to odpowiedź na zapytanie 0x90, bez numeru raportu.
    pub fn codes(&self, firmware: Option<&[u8]>) -> Codes {
        let Updated(second) = self.codes else {
            return self.codes;
        };
        let text: String = firmware
            .and_then(|reply| reply.strip_prefix(&[0x90]))
            .unwrap_or_default()
            .iter()
            .filter(|b| b.is_ascii_digit() || **b == b'.')
            .map(|b| *b as char)
            .collect();
        let mut parts = text.split('.').map(|n| n.parse::<u32>().unwrap_or(0));
        let version = [(); 3].map(|()| parts.next().unwrap_or(0));
        if version >= [1, 19, 7] {
            Third
        } else if second {
            Second
        } else {
            First
        }
    }

    fn has_key(&self, key: &Key) -> bool {
        self.full || !key.is_numpad()
    }

    /// Rozmieszczenie diod w kolejności, w której przyjmuje je `colors`.
    pub fn shape(&self) -> Option<Shape> {
        let over = |hid: u8| {
            let key = KEYS.iter().find(|key| key.hid == hid);
            key.map(|key| Spot::new(key.x / width(self.full), key.row as f32 / 5.0))
        };
        let size = if self.full {
            Board::FULL
        } else {
            Board::TENKEYLESS
        };
        let zones = |spots: Vec<Spot>| Shape::board(size, spots);
        Some(match self.lights {
            Lights::Keys | Lights::Matrix => Shape::Keys { full: self.full },
            Lights::Zones(count) => {
                let across = |n| Spot::new((n as f32 + 0.5) / count as f32, 0.6);
                zones((0..count).map(across).collect())
            }
            Lights::Parts => zones(PARTS.into_iter().filter_map(over).collect()),
            Lights::Whole(_) => zones(vec![Spot::new(0.5, 0.5)]),
            Lights::None => return None,
        })
    }

    /// Klawisze, których kolory z gry przejmują kolejne strefy.
    pub fn zone_keys(&self) -> Vec<u8> {
        match self.lights {
            Lights::Zones(count) => {
                let nearest = |n| {
                    let at = (n as f32 + 0.5) / count as f32 * width(self.full);
                    KEYS.iter()
                        .filter(|key| key.row == 3 && self.has_key(key))
                        .min_by(|a, b| (a.x - at).abs().total_cmp(&(b.x - at).abs()))
                        .map_or(0, |key| key.hid)
                };
                (0..count).map(nearest).collect()
            }
            Lights::Parts => PARTS.to_vec(),
            Lights::Whole(_) => vec![MIDDLE],
            Lights::Keys | Lights::Matrix | Lights::None => Vec::new(),
        }
    }

    /// Cała klawiatura w jednym kolorze.
    pub fn solid(&self, color: Rgb) -> Frame {
        let own = KEYS.iter().filter(|key| self.has_key(key));
        let by_key = matches!(self.lights, Lights::Keys | Lights::Matrix);
        Frame {
            keys: own.filter(|_| by_key).map(|key| (key.hid, color)).collect(),
            zones: vec![color; self.zone_keys().len()],
        }
    }

    /// Pakiety, po których klawiatura przyjmuje kolory z komputera.
    pub fn begin(&self, codes: Codes) -> Vec<Packet> {
        match self.lights {
            Lights::Keys if codes == Third => vec![Packet::feature(0, [0x4b]).padded(64)],
            Lights::Matrix => [
                &[0, 0, 0, 1, 0, 0x85][..],
                &[0, 0, 0, 3, 1, 0, 0xff],
                &[0, 0, 0, 1, 0, 0x85],
            ]
            .map(|bytes| Packet::feature(0, bytes).padded(512))
            .to_vec(),
            _ => Vec::new(),
        }
    }

    /// Klawiatura wraca do efektu ze swojej pamięci.
    pub fn release(&self, codes: Codes) -> Option<Packet> {
        // Dla modeli Mini żadne źródło nie podaje tego polecenia.
        let documented = self.lights == Lights::Keys && !matches!(self.pid, 0x161e | 0x1648);
        // 2023 Wireless accepts command 61, but no release has been
        // established for either the receiver or cable. Never borrow 41.
        if matches!(self.pid, 0x1630 | 0x1632) {
            return None;
        }
        let code = if codes == Third || self.pid == 0x1628 {
            0x41
        } else {
            0x3b
        };
        documented.then(|| Packet::write(0, [code]).padded(64))
    }

    pub fn tkl_direct(&self) -> bool {
        matches!(self.pid, 0x1628 | 0x1642 | 0x1630 | 0x1632)
    }

    /// Require one complete initial frame. A later patch may address even
    /// just one key. Unspecified ISO locations share the nearest ANSI key.
    pub fn complete_tkl(&self, frame: &Frame, old: Option<&Frame>) -> Option<Frame> {
        if !self.tkl_direct() {
            return None;
        }
        let known = |key| frame.key(key).or_else(|| old.and_then(|f| f.key(key)));
        let mut keys = Vec::with_capacity(86);
        for key in KEYS.iter().filter(|k| self.has_key(k)) {
            keys.push((key.hid, known(key.hid)?));
        }
        for (extra, adjacent) in [(0x32, 0x31), (0x64, 0xe1)] {
            let color = frame
                .key(extra)
                .or_else(|| frame.key(adjacent))
                .or_else(|| known(extra))
                .or_else(|| known(adjacent))?;
            keys.push((extra, color));
        }
        Some(Frame {
            keys,
            zones: Vec::new(),
        })
    }

    pub fn colors(&self, frame: &Frame, codes: Codes) -> Vec<Packet> {
        let zone = |n: usize| frame.zones.get(n).copied().unwrap_or_default();
        match self.lights {
            Lights::Keys => {
                let code = match codes {
                    First => 0x3a,
                    _ if self.radio => 0x61,
                    _ => 0x40,
                };
                let short = matches!(self.pid, 0x1634 | 0x1620 | 0x161e | 0x1648);
                let length = if short {
                    512
                } else if self.tkl_direct() && !self.radio {
                    644
                } else {
                    642
                };
                let complete;
                let frame = if self.tkl_direct() {
                    let Some(all) = self.complete_tkl(frame, None) else {
                        return Vec::new();
                    };
                    complete = all;
                    &complete
                } else {
                    frame
                };
                let own =
                    |hid: &u8| self.full || !KEYS.iter().any(|k| k.hid == *hid && k.is_numpad());
                let mut bytes = vec![code, 0];
                for (key, Rgb(r, g, b)) in frame.keys.iter().filter(|(hid, _)| own(hid)) {
                    if bytes.len() + 4 <= length {
                        bytes.extend([*key, *r, *g, *b]);
                        bytes[1] += 1;
                    }
                }
                vec![Packet::feature(0, bytes).padded(length)]
            }
            Lights::Matrix => {
                let mut bytes = vec![0, 0, 1, 0x8e, 1, 3, 6, 0x16];
                for hid in MATRIX {
                    let Rgb(r, g, b) = frame.key(hid).unwrap_or_default();
                    bytes.extend(if hid == 0 { [0xff, 0x32, 0] } else { [r, g, b] });
                }
                vec![Packet::feature(0, bytes).padded(512)]
            }
            Lights::Zones(count) => {
                let mut bytes = if count == 10 {
                    vec![0x0b, 0]
                } else {
                    vec![0x21, 0xff]
                };
                for n in 0..count {
                    let Rgb(r, g, b) = zone(n);
                    bytes.extend([r, g, b]);
                }
                vec![Packet::write(0, bytes).padded(if count == 10 { 32 } else { 64 })]
            }
            Lights::Parts => {
                let mut bytes = vec![7, 0];
                for n in 0..PARTS.len() {
                    let Rgb(r, g, b) = zone(n);
                    bytes.extend([r, g, b, FULL_LIGHT]);
                }
                vec![Packet::write(0, bytes).padded(32)]
            }
            Lights::Whole(kind) => kind.packets(zone(0)),
            Lights::None => Vec::new(),
        }
    }

    fn returns_screen(&self) -> bool {
        matches!(self.pid, 0x1628 | 0x1642)
    }

    /// Oddaje ekran klawiaturze. Pozostałe modele nie mają takiego polecenia.
    pub fn release_screen(&self) -> Option<Packet> {
        let packet = || Packet::write(0, [0x1f, 0x82]).padded(64);
        self.returns_screen().then(packet)
    }

    /// Obraz 128 × 40.
    pub fn screen(&self, lit: impl Fn(usize, usize) -> bool) -> Vec<Packet> {
        let mut rows = vec![0u8; 640];
        let mut pages = vec![0u8; 640];
        for y in 0..40 {
            for x in 0..128 {
                if lit(x, y) {
                    rows[y * 16 + x / 8] |= 0x80 >> (x % 8);
                    pages[y / 8 * 128 + x] |= 1 << (y % 8);
                }
            }
        }
        let (command, length): (&[u8], usize) = if self.returns_screen() {
            (&[0x1f, 0x81], 644)
        } else {
            (&[0x61], 642)
        };
        let whole = |image: Vec<u8>| {
            let bytes = [command, &image].concat();
            vec![Packet::feature(0, bytes).padded(length)]
        };
        match self.screen {
            Screen::None => Vec::new(),
            Screen::Rows => whole(rows),
            Screen::Pages => whole(pages),
            Screen::Parts(code) => pages
                .chunks(80)
                .enumerate()
                .map(|(n, part)| {
                    let [low, high] = (n as u16 * 80).to_le_bytes();
                    let mut bytes = vec![code, 1, low, high, 80, 0];
                    bytes.extend(part);
                    Packet::feature(0, bytes).padded(641)
                })
                .collect(),
        }
    }
}

const FULL_LIGHT: u8 = 8;

impl Whole {
    fn packets(self, Rgb(r, g, b): Rgb) -> Vec<Packet> {
        match self {
            Self::M800 => vec![Packet::write(0, [0x30, 0, r, g, b]).padded(32)],
            Self::Feature(length) => [
                &[0, 0, 0, 5, 1, 1, 0, 0, r, g, b][..],
                &[0, 0, 0, 4, 1, 0, 0, 0, 1, 0],
                &[0, 0, 0, 4, 1, 0, 1, 0, 1, 0],
            ]
            .map(|bytes| Packet::feature(0, bytes).padded(length))
            .to_vec(),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn keys(list: &[(u8, Rgb)]) -> Frame {
        Frame {
            keys: list.to_vec(),
            zones: Vec::new(),
        }
    }

    #[test]
    fn apex_7_tkl_keeps_the_reports_checked_on_hardware() {
        let apex = find(APEX_7_TKL).unwrap();
        let codes = apex.codes(None);
        let colors = apex
            .colors(
                &keys(&[(4, Rgb(1, 2, 3)), (93, Rgb(5, 5, 5)), (41, Rgb(9, 8, 7))]),
                codes,
            )
            .remove(0);
        assert!(colors.feature && colors.raw().len() == 643);
        assert_eq!(colors.raw()[..11], [0, 0x3a, 2, 4, 1, 2, 3, 41, 9, 8, 7]);
        assert_eq!(apex.release(codes).unwrap().raw()[..3], [0, 0x3b, 0]);
        assert!(apex.begin(codes).is_empty());

        let screen = apex.screen(|x, y| (x, y) == (0, 0) || (x, y) == (127, 39));
        assert_eq!(screen.len(), 1);
        let raw = screen[0].raw();
        assert_eq!((raw.len(), raw[1], raw[2], raw[641]), (643, 0x61, 0x80, 1));
    }

    #[test]
    fn too_many_colors_do_not_overflow() {
        let many = keys(&[(4, Rgb(1, 1, 1)); 500]);
        let count = |pid| {
            let model = find(pid).unwrap();
            let packet = model.colors(&many, model.codes(None)).remove(0);
            (packet.bytes[1], packet.raw().len())
        };
        assert_eq!(count(APEX_7_TKL), (160, 643));
        assert_eq!(count(0x1634), (127, 513));
    }

    #[test]
    fn newer_firmware_switches_to_the_third_generation() {
        let pro = find(0x1614).unwrap();
        let radio = find(0x1644).unwrap().colors(&Frame::default(), Third);
        assert!(pro.asks_firmware());
        assert_eq!(pro.codes(Some(b"\x901.19.6\0")), First);
        assert_eq!(pro.codes(Some(b"\x901.19.7\0\0")), Third);
        assert_eq!(pro.codes(Some(b"\x902.0.0")), Third);
        assert_eq!(pro.codes(Some(b"\x40xyz")), First);
        assert_eq!(find(0x1634).unwrap().codes(None), Second);
        assert_eq!(pro.colors(&Frame::default(), Third)[0].bytes[0], 0x40);
        assert_eq!(pro.begin(Third)[0].bytes[0], 0x4b);
        assert_eq!(pro.release(Third).unwrap().bytes[0], 0x41);
        assert_eq!(radio[0].bytes[0], 0x61);
    }

    #[test]
    fn each_zone_is_sent_in_the_order_of_the_drawing() {
        for (pid, count) in [(0x161a, 10), (0x1622, 8)] {
            let model = find(pid).unwrap();
            let shape = model.shape().unwrap();
            let spots = shape.spots();
            assert_eq!(shape.board_size() == Board::FULL, model.full);
            assert!(spots.is_sorted_by(|a, b| a.x < b.x));
            let zones = (1..=count).map(|n| Rgb(n, 0, 0)).collect();
            let frame = Frame {
                zones,
                ..Default::default()
            };
            let packet = model.colors(&frame, First).remove(0);
            let bytes = packet.bytes[2..].iter().step_by(3).copied();
            let reds: Vec<u8> = bytes.take(count as usize).collect();
            assert_eq!(reds, (1..=count).collect::<Vec<_>>());
        }
    }

    #[test]
    fn the_drawing_has_exactly_the_lights_of_every_model() {
        for model in &MODELS {
            let frame = model.solid(Rgb(1, 1, 1));
            match model.shape() {
                Some(Shape::Keys { full }) => {
                    assert_eq!(full, model.full);
                    assert!(!frame.keys.is_empty() && frame.zones.is_empty());
                }
                Some(Shape::Zones(spots) | Shape::Board { spots, .. }) => {
                    assert_eq!(frame.zones.len(), spots.len(), "{}", model.name);
                    assert!(frame.keys.is_empty() && !model.zone_keys().contains(&0));
                }
                None => assert!(frame.is_empty() && !model.has_lights()),
            }
        }
    }

    #[test]
    fn matrix_and_parts_have_the_documented_length() {
        let red = |pid| {
            let model = find(pid).unwrap();
            model.colors(&model.solid(Rgb(200, 0, 0)), First).remove(0)
        };
        let m750 = red(0x0616);
        assert_eq!(m750.raw().len(), 513);
        assert_eq!(m750.raw()[3..12], [1, 0x8e, 1, 3, 6, 0x16, 200, 0, 0]);
        assert_eq!(m750.raw()[9 + 3 * 3..12 + 3 * 3], [0xff, 0x32, 0]);
        let old = red(0x1202);
        assert_eq!(old.raw().len(), 33);
        assert_eq!(old.raw()[1..8], [7, 0, 200, 0, 0, 8, 200]);
    }

    #[test]
    fn third_generation_screen_is_split_into_parts() {
        let model = find(0x1646).unwrap();
        let parts = model.screen(|x, y| (x, y) == (81, 9));
        assert_eq!(parts.len(), 8);
        // Punkt (81, 9): strona 1, bajt 128 + 81 = 209, czyli porcja 2.
        assert_eq!(parts[2].raw()[..7], [0, 0x0c, 1, 160, 0, 80, 0]);
        assert_eq!(parts[2].bytes[6 + 49], 0b10);
        assert!(parts.iter().all(|p| p.raw().len() == 642));
    }

    #[test]
    fn tkl_lighting_has_distinct_transports_and_preserves_partial_frames() {
        for pid in [0x1628, 0x1642, 0x1630, 0x1632] {
            let model = find(pid).unwrap();
            let radio = matches!(pid, 0x1630 | 0x1632);
            let codes = model.codes(None);
            let one = keys(&[(4, Rgb(200, 40, 2))]);
            assert!(model.complete_tkl(&one, None).is_none());
            let full = model.solid(Rgb(1, 2, 3));
            let patched = model.complete_tkl(&one, Some(&full)).unwrap();
            assert_eq!(patched.key(4), Some(Rgb(200, 40, 2)));
            assert_eq!(patched.key(0x64), Some(Rgb(1, 2, 3)));
            assert_eq!(patched.key(0x32), Some(Rgb(1, 2, 3)));
            let packet = model.colors(&patched, codes).remove(0);
            assert_eq!(packet.raw().len(), if radio { 643 } else { 645 });
            assert_eq!(packet.bytes[1], 86);
            if radio {
                assert_eq!(packet.bytes[0], 0x61);
                let init = model.begin(codes).remove(0);
                assert!(init.feature && init.raw().len() == 65 && init.bytes[0] == 0x4b);
                assert!(model.release(codes).is_none());
                assert!(model.screen(|_, _| true).is_empty());
            } else {
                assert_eq!(packet.bytes[0], 0x40);
                assert_eq!(model.release(codes).unwrap().bytes[0], 0x41);
            }
        }
    }

    #[test]
    fn wired_tkl_screens_differ_only_in_bit_order() {
        let frame = |pid| {
            let model = find(pid).unwrap();
            assert_eq!(model.release_screen().unwrap().bytes[..2], [0x1f, 0x82]);
            model.screen(|x, y| (x, y) == (9, 1)).remove(0)
        };
        let (rows, pages) = (frame(0x1628), frame(0x1642));
        for packet in [&rows, &pages] {
            assert_eq!(packet.bytes[..2], [0x1f, 0x81]);
            assert_eq!(packet.raw().len(), 645);
        }
        assert_eq!(rows.bytes[2 + 17], 0x40);
        assert_eq!(pages.bytes[2 + 9], 0b10);
        assert!(find(APEX_7_TKL).unwrap().release_screen().is_none());
    }

    #[test]
    fn one_colour_keyboards_have_a_single_zone() {
        let colors = Frame {
            zones: vec![Rgb(1, 2, 3)],
            ..Default::default()
        };
        let m800 = find(0x1600).unwrap().colors(&colors, First);
        assert_eq!(m800[0].bytes[..5], [0x30, 0, 1, 2, 3]);
        let m650 = find(0x0615).unwrap().colors(&colors, First);
        assert_eq!((m650.len(), m650[0].raw().len()), (3, 65));
        assert_eq!(m650[0].bytes[..11], [0, 0, 0, 5, 1, 1, 0, 0, 1, 2, 3]);
        assert!(find(0x160e).unwrap().colors(&colors, First).is_empty());
    }

    #[test]
    fn every_keyboard_uses_the_shared_panel() {
        for model in &MODELS {
            let (port, _) = adjustable(model.pid).unwrap();
            assert_eq!(port.interface, model.interface, "{}", model.name);
        }
    }

    #[test]
    fn numbers_are_unique_and_pairs_share_settings() {
        let mut ids: Vec<u16> = MODELS.iter().map(|m| m.pid).collect();
        ids.sort_unstable();
        ids.dedup();
        assert_eq!(ids.len(), MODELS.len());
        assert_eq!(family(0x1646), family(0x1644));
        assert_ne!(family(0x1646), family(0x1642));
    }
}
