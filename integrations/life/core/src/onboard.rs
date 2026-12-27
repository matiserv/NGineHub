//! Profile w pamięci myszy. Formaty 1–5 mają jeden układ, a 6 i 7 drugi.
//! Wszystko, czego nie znamy, przepisujemy bez zmian.

use ngine_core::device::MouseButton;
use serde::{Deserialize, Serialize};

use crate::config::Rgb;
use crate::gadget::{Effect, Light};

/// Tyle poziomów czułości mieści profil.
pub const LEVELS: usize = 5;
const NAME: std::ops::Range<usize> = 160..208;
/// Tylko w formatach 1–5.
const SNAPPING: usize = 17;
/// Opisy świateł, każdy po 11 bajtów: zwykłe i na czas bezczynności.
const LIGHTS: [usize; 2] = [208, 219];
const IDLE_LIGHTS: [usize; 2] = [230, 241];
/// Numer animacji z G HUB, która w G502 X PLUS i G705 zasłania zwykły efekt.
const ANIMATION: usize = 252;
/// Krótszy sektor nie pomieści profilu.
const SMALLEST: usize = 254;
/// Pierwszy format z drugim układem i jedyny rozmiar jego sektora.
pub const NEWER: u8 = 6;
const NEWER_SECTOR: usize = 255;
/// Tyle przycisków mieści w nim druga warstwa, bo dalej jest nazwa.
const NEWER_SHIFTED: u8 = 12;
/// Częstotliwości, które formaty 6 i 7 zapisują jako numer na tej liście.
pub const RATES: [u16; 7] = [125, 250, 500, 1000, 2000, 4000, 8000];

/// Miejsca pól, które w obu układach leżą gdzie indziej.
struct Layout {
    /// Poziom po włączeniu, a zaraz za nim ten na czas trzymania.
    usual: usize,
    levels: usize,
    /// Odległość między poziomami. W nowszym układzie za osią X jest jeszcze
    /// Y i wysokość, na której mysz przestaje śledzić ruch.
    step: usize,
    buttons: usize,
    shifted: usize,
}

/// Ile czego mieści pamięć urządzenia.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Shape {
    pub format: u8,
    pub profiles: u8,
    pub factory: u8,
    pub buttons: u8,
    pub sectors: u8,
    pub sector: usize,
    /// Druga warstwa przycisków pod G-Shift.
    pub shift: bool,
    /// Światła mogą grać własną animację zapisaną przez G HUB.
    pub animations: bool,
    /// Czujnik pozwala zmieniać wysokość, na której przestaje śledzić ruch.
    pub lift: bool,
}

impl Shape {
    /// Opis pamięci z funkcji zero. `None`, gdy to układ, którego nie znamy.
    pub fn parse(about: &[u8; 16]) -> Option<Self> {
        let known = about[0] == 1 && (1..=7).contains(&about[1]) && about[2] == 1;
        let mut shape = Self {
            format: about[1],
            profiles: about[3],
            factory: about[4],
            buttons: about[5],
            sectors: about[6],
            sector: u16::from_be_bytes([about[7], about[8]]).into(),
            shift: about[9] & 3 == 2,
            animations: false,
            lift: false,
        };
        if shape.newer() {
            // G305 X podaje jeden sektor, choć ma ich tyle, co profili i spis.
            shape.sectors = shape.sectors.max(shape.profiles.saturating_add(1));
            let holds_shift = !shape.shift || shape.buttons <= NEWER_SHIFTED;
            if shape.sector != NEWER_SECTOR || !holds_shift {
                return None;
            }
        }
        let fits = (SMALLEST..=1024).contains(&shape.sector)
            && (1..=16).contains(&shape.profiles)
            && shape.sectors > shape.profiles
            && (1..=16).contains(&shape.buttons);
        (known && fits).then_some(shape)
    }

    pub fn newer(&self) -> bool {
        self.format >= NEWER
    }

    fn layout(&self) -> Layout {
        if self.newer() {
            Layout {
                usual: 2,
                levels: 4,
                step: 5,
                buttons: 48,
                shifted: 112,
            }
        } else {
            Layout {
                usual: 1,
                levels: 3,
                step: 2,
                buttons: 32,
                shifted: 96,
            }
        }
    }
}

/// Dlaczego pamięci tylko się przyglądamy.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum Lock {
    /// Zapisu w formacie 6 nikt nie potwierdził na tylu myszach, co w 7.
    Format,
    /// Mysz nie ma spisu profili. Nowsza, przełączona wtedy na własną pamięć,
    /// traci przyciski aż do odłączenia.
    Empty,
}

/// Wszystkie profile urządzenia.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct Onboard {
    pub profiles: Vec<Stored>,
    /// Fizyczne sektory w kolejności spisu, także dla wyłączonych profili.
    #[serde(default)]
    pub sectors: Vec<u16>,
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
    #[serde(default)]
    pub lock: Option<Lock>,
    /// Co mysz przyjmie na obecnym połączeniu. Puste w formatach 1–5.
    #[serde(default)]
    pub rates: Vec<u16>,
    /// Działa częstotliwość dla kabla, a nie ta dla odbiornika.
    #[serde(default)]
    pub cable: bool,
}

/// Adres zapamiętany przy edycji. Sektor i aktywny profil mogą się
/// zmienić między odczytem w panelu a odebraniem polecenia przez silnik.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct ProfileTarget {
    pub number: u8,
    pub sector: u16,
    pub active: u16,
}

impl Onboard {
    pub fn target(&self, number: u8) -> Option<ProfileTarget> {
        self.profiles.get(usize::from(number))?;
        Some(ProfileTarget {
            number,
            sector: *self.sectors.get(usize::from(number))?,
            active: self.current_sector()?,
        })
    }

    pub fn current_sector(&self) -> Option<u16> {
        self.current()?;
        self.sectors.get(usize::from(self.active)).copied()
    }

    pub fn current(&self) -> Option<&Stored> {
        self.profiles.get(usize::from(self.active))
    }

    /// Częstotliwość profilu na obecnym połączeniu.
    pub fn rate(&self, profile: &Stored) -> u16 {
        profile.wired.filter(|_| self.cable).unwrap_or(profile.rate)
    }

    pub fn set_rate(&self, profile: &mut Stored, rate: u16) {
        match &mut profile.wired {
            Some(wired) if self.cable => *wired = rate,
            _ => profile.rate = rate,
        }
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
    /// Osobna częstotliwość na kablu. Wtedy `rate` dotyczy odbiornika.
    #[serde(default)]
    pub wired: Option<u16>,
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
        let layout = shape.layout();
        let numbered = |at: usize| RATES.get(usize::from(sector[at])).copied().unwrap_or(0);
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
            rate: if shape.newer() {
                numbered(0)
            } else {
                1000 / u16::from(sector[0].max(1))
            },
            wired: shape.newer().then(|| numbered(1)),
            dpi: std::array::from_fn(|n| {
                let dpi = word(sector, layout.levels + n * layout.step);
                if shape.newer() && dpi == u16::MAX {
                    0
                } else {
                    dpi
                }
            }),
            usual: sector[layout.usual],
            shift: sector[layout.usual + 1],
            snapping: match sector[SNAPPING] {
                _ if shape.newer() => None,
                0 => Some(false),
                1 => Some(true),
                _ => None,
            },
            light: read_light(&sector[LIGHTS[0]..][..11]),
            buttons: presses(layout.buttons, shape.buttons),
            shifted: presses(layout.shifted, if shape.shift { shape.buttons } else { 0 }),
        }
    }

    /// Wpisuje do sektora tylko to, co się w nim zmieniło, i poprawia sumę.
    pub fn write(&self, sector: &mut [u8], shape: &Shape) {
        let layout = shape.layout();
        let old = Self::read(sector, shape, self.on);
        if shape.newer() {
            let rates = [(Some(self.rate), Some(old.rate)), (self.wired, old.wired)];
            for (at, (new, old)) in rates.into_iter().enumerate() {
                let number = RATES.iter().position(|rate| Some(*rate) == new);
                if let Some(number) = number.filter(|_| new != old) {
                    sector[at] = number as u8;
                }
            }
            self.write_levels(sector, shape, &old);
        } else {
            if self.rate != old.rate {
                sector[0] = (1000 / self.rate.max(125)) as u8;
            }
            for (n, dpi) in self.dpi.iter().enumerate() {
                let place = &mut sector[layout.levels + n * layout.step..][..2];
                place.copy_from_slice(&dpi.to_le_bytes());
            }
        }
        sector[layout.usual..][..2].copy_from_slice(&[self.usual, self.shift]);
        let lists = [
            (layout.buttons, &self.buttons, &old.buttons),
            (layout.shifted, &self.shifted, &old.shifted),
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

    /// Zmienione poziomy nowszego układu. Oś Y dostaje tę samą czułość, chyba
    /// że mysz jej nie używa. Wysokość zostaje, a poziom, który jej nie ma,
    /// bierze ją ze zwykłego.
    fn write_levels(&self, sector: &mut [u8], shape: &Shape, old: &Self) {
        let layout = shape.layout();
        let at = |n: usize| layout.levels + n * layout.step;
        let used = |n: &usize| old.dpi.get(*n).is_some_and(|dpi| *dpi != 0);
        let usual = Some(usize::from(old.usual)).filter(used);
        let Some(usual) = usual.or_else(|| (0..LEVELS).find(used)) else {
            return;
        };
        let known = |lift: u8| (1..=3).contains(&lift);
        let (usual_y, lift) = (word(sector, at(usual) + 2), sector[at(usual) + 4]);
        for (n, (dpi, before)) in self.dpi.iter().zip(old.dpi).enumerate() {
            if *dpi == before {
                continue;
            }
            let y = if before == 0 {
                usual_y
            } else {
                word(sector, at(n) + 2)
            };
            let y = match y {
                _ if *dpi == 0 => 0,
                unused @ (0 | u16::MAX) => unused,
                _ => *dpi,
            };
            let place = &mut sector[at(n)..][..layout.step];
            place[..2].copy_from_slice(&dpi.to_le_bytes());
            place[2..4].copy_from_slice(&y.to_le_bytes());
            if shape.lift && *dpi != 0 && !known(place[4]) && known(lift) {
                place[4] = lift;
            }
        }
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

fn word(sector: &[u8], at: usize) -> u16 {
    u16::from_le_bytes([sector[at], sector[at + 1]])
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
        format: 3,
        profiles: 5,
        factory: 1,
        buttons: 11,
        sectors: 16,
        sector: 255,
        shift: true,
        animations: false,
        lift: false,
    };

    /// PRO X 2 DEX: pięć przycisków i pięć profili w formacie 7.
    const NEW: Shape = Shape {
        format: 7,
        buttons: 5,
        shift: false,
        lift: true,
        ..SHAPE
    };

    /// Początek profilu, który pokazał właściciel PRO X 2 DEX. Dalej są
    /// wymyślone wartości, żeby było widać zmianę każdego obcego bajtu.
    fn new_sector() -> Vec<u8> {
        let mut bytes: Vec<u8> = (0..255).map(|n| (n * 7 + 3) as u8).collect();
        bytes[..4].copy_from_slice(&[4, 3, 0, 0]);
        bytes[4..29].fill(0);
        bytes[4..9].copy_from_slice(&[0x40, 0x06, 0x40, 0x06, 2]);
        bytes[13] = 2;
        for (n, place) in bytes[48..68].chunks_mut(4).enumerate() {
            place.copy_from_slice(&[0x80, 1, 0, 1 << n]);
        }
        bytes[160..208].fill(0);
        bytes[160] = b'A';
        bytes[208..230].fill(0xff);
        seal(&mut bytes);
        bytes
    }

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
    fn a_newer_profile_reads_and_writes_back_untouched() {
        let before = new_sector();
        let stored = Stored::read(&before, &NEW, true);
        assert_eq!((stored.rate, stored.wired), (2000, Some(1000)));
        assert_eq!(stored.dpi, [1600, 0, 0, 0, 0]);
        assert_eq!((stored.usual, stored.shift), (0, 0));
        assert_eq!((&*stored.name, stored.snapping), ("A", None));
        assert_eq!(stored.buttons, [1, 2, 3, 4, 5].map(Press::Mouse));
        assert!(stored.shifted.is_empty());
        let mut after = before.clone();
        stored.write(&mut after, &NEW);
        assert_eq!(before, after);
    }

    #[test]
    fn a_newer_edit_changes_only_its_own_bytes() {
        let before = new_sector();
        let mut stored = Stored::read(&before, &NEW, true);
        (stored.rate, stored.wired) = (8000, Some(500));
        stored.dpi = [800, 3200, 6400, 0, 0];
        (stored.usual, stored.shift) = (1, 2);
        stored.buttons[4] = Press::Media(0xcd);
        stored.name = "Gra".into();
        let mut after = before.clone();
        stored.write(&mut after, &NEW);
        assert!(is_sealed(&after));
        assert_eq!(after[..4], [6, 2, 1, 2]);
        // Trzeci poziom nie miał wysokości, więc bierze ją z pierwszego.
        assert_eq!(after[4..9], [0x20, 0x03, 0x20, 0x03, 2]);
        assert_eq!(after[9..14], [0x80, 0x0c, 0x80, 0x0c, 2]);
        assert_eq!(after[14..19], [0x00, 0x19, 0x00, 0x19, 2]);
        let allowed = |n| matches!(n, 0..19 | 64..68 | 160..208 | 253..255);
        for n in 0..255 {
            assert!(before[n] == after[n] || allowed(n), "bajt {n}");
        }
        assert_eq!(Stored::read(&after, &NEW, true), stored);
        // Zwykły poziom może zniknąć w tym samym zapisie, który dodaje inny.
        let mut moved = Stored::read(&before, &NEW, true);
        (moved.dpi, moved.usual, moved.shift) = ([0, 800, 0, 0, 0], 1, 1);
        let mut other = before.clone();
        moved.write(&mut other, &NEW);
        assert_eq!(other[4..14], [0, 0, 0, 0, 2, 0x20, 0x03, 0x20, 0x03, 2]);
        // Wyłączony poziom traci obie osie.
        stored.dpi[2] = 0;
        stored.shift = 0;
        stored.write(&mut after, &NEW);
        assert_eq!(after[14..18], [0; 4]);
        assert_eq!(Stored::read(&after, &NEW, true), stored);
    }

    #[test]
    fn a_newer_level_keeps_what_the_sensor_does_not_use() {
        // Bez osi Y i wysokości, jak w G309, a wolny poziom to skasowana pamięć.
        let mut bytes = new_sector();
        bytes[6..9].fill(0);
        bytes[9..14].fill(0xff);
        let shape = Shape { lift: false, ..NEW };
        let mut stored = Stored::read(&bytes, &shape, true);
        assert_eq!(stored.dpi[..2], [1600, 0]);
        stored.dpi = [400, 800, 0, 0, 0];
        stored.write(&mut bytes, &shape);
        assert_eq!(bytes[4..9], [0x90, 0x01, 0, 0, 0]);
        assert_eq!(bytes[9..14], [0x20, 0x03, 0, 0, 0xff]);
        // Osobna czułość osi Y zostaje, dopóki nikt nie zmieni poziomu.
        let mut bytes = new_sector();
        bytes[6..8].copy_from_slice(&800u16.to_le_bytes());
        let mut stored = Stored::read(&bytes, &NEW, true);
        stored.rate = 1000;
        stored.write(&mut bytes, &NEW);
        assert_eq!(bytes[4..9], [0x40, 0x06, 0x20, 0x03, 2]);
    }

    #[test]
    fn an_unknown_newer_rate_is_left_alone() {
        let mut bytes = new_sector();
        bytes[1] = 0xff;
        let mut stored = Stored::read(&bytes, &NEW, true);
        assert_eq!(stored.wired, Some(0));
        stored.rate = 125;
        stored.write(&mut bytes, &NEW);
        assert_eq!(bytes[..2], [0, 0xff]);
    }

    #[test]
    fn the_rate_belongs_to_the_connection_in_use() {
        let mut profile = Stored::read(&new_sector(), &NEW, true);
        let mut onboard = Onboard::default();
        assert_eq!(onboard.rate(&profile), 2000);
        onboard.cable = true;
        assert_eq!(onboard.rate(&profile), 1000);
        onboard.set_rate(&mut profile, 250);
        assert_eq!((profile.rate, profile.wired), (2000, Some(250)));
        // Starsze formaty mają jedną częstotliwość dla obu połączeń.
        let mut profile = Stored::read(&sector(), &SHAPE, true);
        onboard.set_rate(&mut profile, 500);
        assert_eq!((onboard.rate(&profile), profile.wired), (500, None));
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
            (1, 0),
            (1, 8),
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

    #[test]
    fn newer_memory_needs_its_own_sector_size_and_room_for_the_second_layer() {
        // PRO 2 LIGHTSPEED i G305 X, który podaje za mało sektorów.
        let about = [1, 7, 1, 5, 1, 5, 16, 0, 255, 0x0a, 4, 0, 0, 0, 0, 0];
        let shape = Shape::parse(&about).unwrap();
        assert!(shape.newer() && shape.shift);
        assert_eq!((shape.format, shape.sectors), (7, 16));
        for (at, value, sectors) in [(6, 1, Some(6)), (8, 254, None), (5, 13, None)] {
            let mut other = about;
            other[at] = value;
            let shape = Shape::parse(&other);
            assert_eq!(shape.map(|shape| shape.sectors), sectors, "{at}");
        }
    }
}
