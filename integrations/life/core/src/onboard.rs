//! Profile w pamięci myszy. Układ jest wspólny dla formatów 1–5, a wszystko,
//! czego nie znamy, przepisujemy bez zmian.

use ngine_core::device::MouseButton;
use serde::{Deserialize, Serialize};

use crate::config::Rgb;
use crate::gadget::{Effect, Light};

/// Tyle poziomów czułości mieści profil.
pub const LEVELS: usize = 5;
const NAME: std::ops::Range<usize> = 160..208;
const BUTTONS: usize = 32;
const SHIFTED: usize = 96;
const SNAPPING: usize = 17;
/// Opisy świateł, każdy po 11 bajtów: zwykłe i na czas bezczynności.
const LIGHTS: [usize; 2] = [208, 219];
const IDLE_LIGHTS: [usize; 2] = [230, 241];
/// Numer animacji z G HUB, która w G502 X PLUS i G705 zasłania zwykły efekt.
const ANIMATION: usize = 252;
/// Krótszy sektor nie pomieści profilu.
const SMALLEST: usize = 254;

/// Ile czego mieści pamięć urządzenia.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Shape {
    pub profiles: u8,
    pub factory: u8,
    pub buttons: u8,
    pub sectors: u8,
    pub sector: usize,
    /// Druga warstwa przycisków pod G-Shift.
    pub shift: bool,
    /// Światła mogą grać własną animację zapisaną przez G HUB.
    pub animations: bool,
}

impl Shape {
    /// Opis pamięci z funkcji zero. `None`, gdy to układ, którego nie znamy.
    pub fn parse(about: &[u8; 16]) -> Option<Self> {
        let known = about[0] == 1 && (1..=5).contains(&about[1]) && about[2] == 1;
        let shape = Self {
            profiles: about[3],
            factory: about[4],
            buttons: about[5],
            sectors: about[6],
            sector: u16::from_be_bytes([about[7], about[8]]).into(),
            shift: about[9] & 3 == 2,
            animations: false,
        };
        let fits = (SMALLEST..=1024).contains(&shape.sector)
            && (1..=16).contains(&shape.profiles)
            && shape.sectors > shape.profiles
            && (1..=16).contains(&shape.buttons);
        (known && fits).then_some(shape)
    }
}

/// Wszystkie profile urządzenia.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct Onboard {
    pub profiles: Vec<Stored>,
    /// Miejsce działającego profilu na liście.
    #[serde(default)]
    pub active: u8,
    /// Czy przyciski mają drugą warstwę.
    pub shift: bool,
    /// Jest kopia sprzed pierwszego zapisu.
    pub backup: bool,
    /// Fabryczne działania przycisków. Po nich poznajemy, gdzie który leży.
    #[serde(default)]
    pub factory: Vec<Press>,
}

impl Onboard {
    pub fn current(&self) -> Option<&Stored> {
        self.profiles.get(usize::from(self.active))
    }

    /// Przyciski w kolejności pamięci. Nazwę dostaje ten, którego fabryczne
    /// działanie wskazuje jeden konkretny przycisk, reszta zostaje z numerem.
    pub fn names(&self) -> Vec<MouseButton> {
        let mut names: Vec<MouseButton> = Vec::new();
        let count = self.current().map_or(0, |profile| profile.buttons.len());
        for (place, number) in (0..count).zip(1..) {
            let known = self.factory.get(place).and_then(|press| press.place());
            let known = known.filter(|name| !names.contains(name));
            names.push(known.unwrap_or(MouseButton::Extra(number)));
        }
        names
    }

    /// Numery włączonych profili. Tylko między nimi mysz umie się przełączać.
    pub fn enabled(&self) -> Vec<u8> {
        (0..)
            .zip(&self.profiles)
            .filter(|(_, profile)| profile.on)
            .map(|(number, _)| number)
            .collect()
    }
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct Stored {
    pub on: bool,
    pub name: String,
    /// Raporty na sekundę.
    pub rate: u16,
    /// Zero to wyłączony poziom.
    pub dpi: [u16; LEVELS],
    /// Poziom po włączeniu.
    pub usual: u8,
    /// Poziom na czas trzymania przycisku DPI.
    pub shift: u8,
    /// Prostowanie ruchu. `None`, gdy mysz nie wypełnia tego pola.
    #[serde(default)]
    pub snapping: Option<bool>,
    pub light: Option<Light>,
    pub buttons: Vec<Press>,
    pub shifted: Vec<Press>,
}

/// Co robi przycisk, gdy żaden program nie działa.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum Press {
    /// Przycisk myszy, liczony od jedynki.
    Mouse(u8),
    /// Klawisz z HID i dodatki, bity od lewego Ctrl.
    Key {
        modifiers: u8,
        usage: u8,
    },
    Media(u16),
    Special(u8),
    Nothing,
    /// Makro albo coś nowszego. Zostaje, jak było.
    Other([u8; 4]),
}

impl Press {
    /// Działania samej myszy, które mają nazwę.
    pub const SPECIAL: [(u8, &str); 14] = [
        (0x03, "DPI w górę"),
        (0x04, "DPI w dół"),
        (0x05, "Następny poziom DPI"),
        (0x06, "Zwykły poziom DPI"),
        (0x07, "DPI na czas trzymania"),
        (0x08, "Następny profil"),
        (0x09, "Poprzedni profil"),
        (0x0a, "Profile po kolei"),
        (0x0b, "G-Shift"),
        (0x0c, "Stan baterii"),
        (0x01, "Rolka w lewo"),
        (0x02, "Rolka w prawo"),
        (0x11, "Rolka w górę"),
        (0x10, "Rolka w dół"),
    ];

    /// Liczba, pod którą działanie widać na liście wyboru.
    pub fn code(self) -> u32 {
        u32::from_be_bytes(self.bytes())
    }

    pub fn from_code(code: u32) -> Self {
        Self::read(code.to_be_bytes())
    }

    fn place(self) -> Option<MouseButton> {
        Some(match self {
            Self::Mouse(1) => MouseButton::Left,
            Self::Mouse(2) => MouseButton::Right,
            Self::Mouse(3) => MouseButton::Middle,
            Self::Mouse(4) => MouseButton::Back,
            Self::Mouse(5) => MouseButton::Forward,
            Self::Special(0x01) => MouseButton::TiltLeft,
            Self::Special(0x02) => MouseButton::TiltRight,
            Self::Special(0x05) => MouseButton::Dpi,
            Self::Special(0x07) => MouseButton::Sniper,
            _ => return None,
        })
    }

    fn read(bytes: [u8; 4]) -> Self {
        let word = u16::from_be_bytes([bytes[2], bytes[3]]);
        match bytes {
            [0x80, 0x01, ..] if word.is_power_of_two() => Self::Mouse(word.ilog2() as u8 + 1),
            [0x80, 0x02, modifiers, usage] => Self::Key { modifiers, usage },
            [0x80, 0x03, ..] => Self::Media(word),
            [0x90, code, ..] if Self::SPECIAL.iter().any(|(known, _)| *known == code) => {
                Self::Special(code)
            }
            [0x80, 0x00, ..] | [0xff, 0xff, 0xff, 0xff] => Self::Nothing,
            other => Self::Other(other),
        }
    }

    fn bytes(self) -> [u8; 4] {
        match self {
            Self::Mouse(button) => {
                let [high, low] = (1u16 << (button.clamp(1, 16) - 1)).to_be_bytes();
                [0x80, 0x01, high, low]
            }
            Self::Key { modifiers, usage } => [0x80, 0x02, modifiers, usage],
            Self::Media(usage) => {
                let [high, low] = usage.to_be_bytes();
                [0x80, 0x03, high, low]
            }
            Self::Special(code) => [0x90, code, 0xff, 0],
            Self::Nothing => [0x80, 0x00, 0xff, 0xff],
            Self::Other(bytes) => bytes,
        }
    }
}

impl Stored {
    /// Odczytuje profil z sektora o sprawdzonej sumie.
    pub fn read(sector: &[u8], shape: &Shape, on: bool) -> Self {
        let presses = |start: usize, count: u8| -> Vec<Press> {
            let bytes = sector[start..].as_chunks::<4>().0;
            bytes
                .iter()
                .take(count.into())
                .map(|b| Press::read(*b))
                .collect()
        };
        let name = &sector[NAME];
        let letters = name
            .as_chunks::<2>()
            .0
            .iter()
            .map(|b| u16::from_le_bytes(*b));
        let letters: Vec<u16> = letters.take_while(|c| *c != 0 && *c != 0xffff).collect();
        Self {
            on,
            name: String::from_utf16_lossy(&letters),
            rate: 1000 / u16::from(sector[0].max(1)),
            dpi: std::array::from_fn(|n| {
                u16::from_le_bytes([sector[3 + n * 2], sector[4 + n * 2]])
            }),
            usual: sector[1],
            shift: sector[2],
            snapping: match sector[SNAPPING] {
                0 => Some(false),
                1 => Some(true),
                _ => None,
            },
            light: read_light(&sector[LIGHTS[0]..][..11]),
            buttons: presses(BUTTONS, shape.buttons),
            shifted: presses(SHIFTED, if shape.shift { shape.buttons } else { 0 }),
        }
    }

    /// Wpisuje do sektora tylko to, co się w nim zmieniło, i poprawia sumę.
    pub fn write(&self, sector: &mut [u8], shape: &Shape) {
        let old = Self::read(sector, shape, self.on);
        if self.rate != old.rate {
            sector[0] = (1000 / self.rate.max(125)) as u8;
        }
        (sector[1], sector[2]) = (self.usual, self.shift);
        for (n, dpi) in self.dpi.iter().enumerate() {
            sector[3 + n * 2..][..2].copy_from_slice(&dpi.to_le_bytes());
        }
        let lists = [
            (BUTTONS, &self.buttons, &old.buttons),
            (SHIFTED, &self.shifted, &old.shifted),
        ];
        for (start, new, old) in lists {
            for (n, (new, old)) in new.iter().zip(old).enumerate() {
                if new != old {
                    sector[start + n * 4..][..4].copy_from_slice(&new.bytes());
                }
            }
        }
        if self.name != old.name {
            let target = &mut sector[NAME];
            target.fill(if self.name.is_empty() { 0xff } else { 0 });
            let mut used = 0;
            for letter in self.name.chars() {
                let bytes = letter.len_utf16() * 2;
                if used + bytes + 2 > target.len() {
                    break;
                }
                for code in letter.encode_utf16(&mut [0; 2]) {
                    target[used..used + 2].copy_from_slice(&code.to_le_bytes());
                    used += 2;
                }
            }
        }
        if let Some(snapping) = self.snapping.filter(|_| self.snapping != old.snapping) {
            sector[SNAPPING] = snapping.into();
        }
        if let Some(light) = self.light.filter(|_| self.light != old.light) {
            for start in LIGHTS {
                sector[start..][..11].copy_from_slice(&light_bytes(light));
            }
            // Puste pole znaczy „jak zwykle”, więc takiego nie wypełniamy.
            for start in IDLE_LIGHTS {
                if sector[start] != 0xff {
                    sector[start..][..11].copy_from_slice(&light_bytes(light));
                }
            }
            if shape.animations {
                sector[ANIMATION] = 0;
            }
        }
        seal(sector);
    }

    /// Dlaczego takiego profilu nie wolno zapisać.
    pub fn trouble(&self) -> Option<&'static str> {
        let level = |n: u8| self.dpi.get(usize::from(n)).is_some_and(|dpi| *dpi != 0);
        if !level(self.usual) || !level(self.shift) {
            return Some(ngine_core::t!("life.memory.need_dpi"));
        }
        let left = |press: &Press| *press == Press::Mouse(1);
        if !self.buttons.iter().any(left) {
            return Some(ngine_core::t!("life.memory.need_left"));
        }
        None
    }

    /// Ocenia też liczbę przycisków. Lewy przycisk dopisany poza końcem
    /// prawdziwej tabeli przeszedłby kontrolę szkicu, ale nie trafiłby do myszy.
    pub fn fits_buttons(&self, before: &Self) -> bool {
        let valid = |new: &[Press], old: &[Press]| {
            new.len() == old.len()
                && new.iter().zip(old).all(|(press, previous)| match press {
                    Press::Other(_) => press == previous,
                    Press::Special(code) => Press::SPECIAL.iter().any(|(id, _)| id == code),
                    Press::Mouse(number) => (1..=16).contains(number),
                    _ => true,
                })
        };
        valid(&self.buttons, &before.buttons) && valid(&self.shifted, &before.shifted)
    }
}

fn light_bytes(light: Light) -> [u8; 11] {
    let mut bytes = [0; 11];
    bytes[0] = light.effect.code() as u8;
    bytes[1..].copy_from_slice(&light.parameters());
    bytes
}

/// Efekt w takiej postaci, w jakiej urządzenie go odda: stały kolor nie ma
/// osobnej jasności, a wyłączone światła nie pamiętają koloru.
pub fn as_stored(light: Light) -> Light {
    read_light(&light_bytes(light)).unwrap_or(light)
}

/// Pierwszy bajt to numer efektu, dalej jego dziesięć parametrów.
pub fn read_light(bytes: &[u8]) -> Option<Light> {
    let code = u16::from(bytes[0]);
    let effect = Effect::ALL
        .into_iter()
        .find(|effect| effect.code() == code)?;
    let usual = Light::default();
    let color = Rgb(bytes[1], bytes[2], bytes[3]);
    let word = |n: usize| u16::from_be_bytes([bytes[n], bytes[n + 1]]);
    // Zero znaczy tu pełną jasność.
    let level = |n: usize| {
        if bytes[n] == 0 {
            100
        } else {
            bytes[n].min(100)
        }
    };
    Some(match effect {
        Effect::Off => Light { effect, ..usual },
        Effect::Solid => Light {
            effect,
            color,
            ..usual
        },
        Effect::Breathe => Light {
            effect,
            color,
            period: word(4),
            level: level(7),
        },
        Effect::Cycle => Light {
            effect,
            period: word(6),
            level: level(8),
            ..usual
        },
    })
}

/// Spis profili: numer sektora i czy profil jest włączony.
pub fn directory(sector: &[u8], shape: &Shape) -> Option<Vec<(u16, bool)>> {
    if !is_sealed(sector) {
        return None;
    }
    let entries = sector[..sector.len() - 2].as_chunks::<4>().0.iter();
    let list: Vec<_> = entries
        .take_while(|e| e[..2] != [0xff, 0xff])
        .take(shape.profiles.into())
        .map(|e| (u16::from_be_bytes([e[0], e[1]]), e[2] == 1))
        .collect();
    let known = list.iter().enumerate().all(|(n, (number, _))| {
        (1..u16::from(shape.sectors)).contains(number)
            && !list[..n].iter().any(|(previous, _)| previous == number)
            && sector[4 * n + 2] <= 1
    });
    (known && !list.is_empty()).then_some(list)
}

/// Włącza albo wyłącza profil w istniejącym spisie.
pub fn enable(directory: &mut [u8], profile: usize, on: bool) {
    directory[profile * 4 + 2] = on.into();
    seal(directory);
}

/// Spis dla pamięci, która go jeszcze nie ma.
pub fn write_directory(list: &[(u16, bool)], shape: &Shape) -> Vec<u8> {
    let mut sector = vec![0xff; shape.sector];
    for (place, (number, on)) in sector.chunks_mut(4).zip(list) {
        let [high, low] = number.to_be_bytes();
        place.copy_from_slice(&[high, low, (*on).into(), 0]);
    }
    let end = list.len() * 4;
    sector[end..end + 4].copy_from_slice(&[0xff, 0xff, 0, 0]);
    seal(&mut sector);
    sector
}

/// Suma, której urządzenie szuka w dwóch ostatnich bajtach sektora.
fn sum(bytes: &[u8]) -> u16 {
    bytes.iter().fold(0xffff, |sum, byte| {
        (0..8).fold(sum ^ u16::from(*byte) << 8, |sum: u16, _| {
            if sum & 0x8000 != 0 {
                sum << 1 ^ 0x1021
            } else {
                sum << 1
            }
        })
    })
}

fn seal(sector: &mut [u8]) {
    let end = sector.len() - 2;
    let sum = sum(&sector[..end]).to_be_bytes();
    sector[end..].copy_from_slice(&sum);
}

pub fn is_sealed(sector: &[u8]) -> bool {
    sector
        .split_last_chunk::<2>()
        .is_some_and(|(body, end)| sum(body).to_be_bytes() == *end)
}

#[cfg(test)]
mod tests {
    use super::*;

    const SHAPE: Shape = Shape {
        profiles: 5,
        factory: 1,
        buttons: 11,
        sectors: 16,
        sector: 255,
        shift: true,
        animations: false,
    };

    /// Sektor z wymyślonymi wartościami w polach, których nie znamy.
    fn sector() -> Vec<u8> {
        let mut bytes: Vec<u8> = (0..255).map(|n| (n * 7 + 3) as u8).collect();
        bytes[..13].copy_from_slice(&[1, 2, 0, 0x90, 1, 0x20, 3, 0x40, 6, 0x80, 0x0c, 0, 0]);
        bytes[32..44].copy_from_slice(&[0x80, 1, 0, 1, 0x80, 2, 1, 6, 0x90, 5, 0xff, 0]);
        bytes[160..208].fill(0);
        bytes[160..164].copy_from_slice(&[b'A', 0, 0x42, 0x01]);
        bytes[208..212].copy_from_slice(&[1, 10, 20, 30]);
        seal(&mut bytes);
        bytes
    }

    #[test]
    fn the_sum_has_the_standard_check_value() {
        assert_eq!(sum(b"123456789"), 0x29b1);
    }

    #[test]
    fn a_profile_reads_and_writes_back_untouched() {
        let before = sector();
        let stored = Stored::read(&before, &SHAPE, true);
        assert_eq!((&*stored.name, stored.rate, stored.usual), ("Ał", 1000, 2));
        assert_eq!(stored.dpi, [400, 800, 1600, 3200, 0]);
        let key = Press::Key {
            modifiers: 1,
            usage: 6,
        };
        assert_eq!(
            stored.buttons[..3],
            [Press::Mouse(1), key, Press::Special(5)]
        );
        assert_eq!(stored.light.unwrap().color, Rgb(10, 20, 30));
        assert_eq!((stored.buttons.len(), stored.shifted.len()), (11, 11));
        let mut after = before.clone();
        stored.write(&mut after, &SHAPE);
        assert_eq!(before, after);
    }

    #[test]
    fn an_edit_changes_only_its_own_bytes() {
        let before = sector();
        let mut stored = Stored::read(&before, &SHAPE, true);
        stored.dpi[1] = 1000;
        stored.buttons[1] = Press::Media(0xcd);
        stored.name = "Gra".into();
        let mut after = before.clone();
        stored.write(&mut after, &SHAPE);
        assert!(is_sealed(&after));
        let allowed = |n| matches!(n, 5 | 6 | 36..40 | 160..208 | 253..255);
        for n in 0..255 {
            assert!(before[n] == after[n] || allowed(n), "bajt {n}");
        }
        assert_eq!(Stored::read(&after, &SHAPE, true), stored);
    }

    #[test]
    fn a_new_light_fills_idle_blocks_only_when_the_mouse_uses_them() {
        let light = Some(Light {
            color: Rgb(1, 2, 3),
            ..Default::default()
        });
        let mut before = sector();
        before[IDLE_LIGHTS[1]..][..11].fill(0xff);
        let mut stored = Stored::read(&before, &SHAPE, true);
        stored.light = light;
        let mut after = before.clone();
        stored.write(&mut after, &SHAPE);
        for start in [LIGHTS[0], LIGHTS[1], IDLE_LIGHTS[0]] {
            assert_eq!(after[start..][..4], [1, 1, 2, 3]);
        }
        assert_eq!(after[IDLE_LIGHTS[1]..][..11], [0xff; 11]);
        assert_eq!(after[ANIMATION], before[ANIMATION]);
        let animated = Shape {
            animations: true,
            ..SHAPE
        };
        stored.light = Some(Light::default());
        stored.write(&mut after, &animated);
        assert_eq!(after[ANIMATION], 0);
    }

    #[test]
    fn snapping_is_offered_only_when_the_field_is_filled() {
        let mut bytes = sector();
        for (byte, expected) in [(0, Some(false)), (1, Some(true)), (0xff, None)] {
            bytes[SNAPPING] = byte;
            assert_eq!(Stored::read(&bytes, &SHAPE, true).snapping, expected);
        }
        bytes[SNAPPING] = 0;
        let mut stored = Stored::read(&bytes, &SHAPE, true);
        stored.snapping = Some(true);
        stored.write(&mut bytes, &SHAPE);
        assert_eq!(bytes[SNAPPING], 1);
    }

    #[test]
    fn stored_light_keeps_only_what_the_device_remembers() {
        let half = Light {
            color: Rgb(200, 100, 0),
            level: 50,
            ..Default::default()
        };
        let stored = as_stored(half);
        assert_eq!((stored.color, stored.level), (Rgb(100, 50, 0), 100));
        assert_eq!(as_stored(stored), stored);
    }

    #[test]
    fn useless_profiles_are_refused() {
        let good = Stored::read(&sector(), &SHAPE, true);
        assert_eq!(good.trouble(), None);
        assert!(
            Stored {
                usual: 4,
                ..good.clone()
            }
            .trouble()
            .is_some()
        );
        let mut mute = good;
        mute.buttons[0] = Press::Nothing;
        assert!(mute.trouble().is_some());
    }

    #[test]
    fn a_name_never_ends_with_half_of_a_surrogate_pair() {
        let mut bytes = sector();
        let mut profile = Stored::read(&bytes, &SHAPE, true);
        let prefix = "A".repeat(22);
        profile.name = format!("{prefix}🎮");
        profile.write(&mut bytes, &SHAPE);
        assert_eq!(Stored::read(&bytes, &SHAPE, true).name, prefix);
    }

    #[test]
    fn the_directory_survives_a_round_trip() {
        let list = [(1, true), (2, false), (3, true)];
        let bytes = write_directory(&list, &SHAPE);
        assert_eq!(
            bytes[..16],
            [0, 1, 1, 0, 0, 2, 0, 0, 0, 3, 1, 0, 0xff, 0xff, 0, 0]
        );
        assert_eq!(directory(&bytes, &SHAPE).unwrap(), list);
        let mut edited = bytes.clone();
        enable(&mut edited, 1, true);
        assert_eq!(directory(&edited, &SHAPE).unwrap()[1], (2, true));
        enable(&mut edited, 1, false);
        assert_eq!(edited, bytes);
        // Pusta pamięć i cudze numery sektorów to nie spis.
        assert_eq!(directory(&[0xff; 255], &SHAPE), None);
        assert_eq!(
            directory(&write_directory(&[(40, true)], &SHAPE), &SHAPE),
            None
        );
        assert_eq!(
            directory(&write_directory(&[(1, true), (1, false)], &SHAPE), &SHAPE),
            None
        );
    }

    #[test]
    fn only_known_memory_is_accepted() {
        let about = [1, 3, 1, 5, 1, 11, 16, 0, 255, 0x0a, 1, 0, 0, 0, 0, 0];
        assert_eq!(Shape::parse(&about), Some(SHAPE));
        for (at, value) in [
            (0, 2),
            (1, 6),
            (2, 2),
            (3, 0),
            (5, 0),
            (5, 17),
            (6, 5),
            (8, 16),
        ] {
            let mut other = about;
            other[at] = value;
            assert_eq!(Shape::parse(&other), None, "{at}");
        }
    }
}
