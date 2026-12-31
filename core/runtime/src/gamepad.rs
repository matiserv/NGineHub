//! Kontroler do gier: stan na żywo, próba wibracji i kalibracja. Integracja
//! rozmawia ze sprzętem, a widoki, opisy i ocena gałek są wspólne.

use serde::{Deserialize, Serialize};

use crate::{device::Error, t};

/// Przycisk według położenia, bo każda marka nazywa go inaczej.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[repr(u8)]
pub enum Button {
    South,
    East,
    West,
    North,
    Up,
    Down,
    Left,
    Right,
    LeftShoulder,
    RightShoulder,
    LeftTrigger,
    RightTrigger,
    LeftStick,
    RightStick,
    Select,
    Start,
    Home,
    Capture,
    Touchpad,
    Mute,
    PaddleLeft,
    PaddleRight,
    LowerLeft,
    LowerRight,
}

impl Button {
    pub const ALL: [Self; 24] = [
        Self::South,
        Self::East,
        Self::West,
        Self::North,
        Self::Up,
        Self::Down,
        Self::Left,
        Self::Right,
        Self::LeftShoulder,
        Self::RightShoulder,
        Self::LeftTrigger,
        Self::RightTrigger,
        Self::LeftStick,
        Self::RightStick,
        Self::Select,
        Self::Start,
        Self::Home,
        Self::Capture,
        Self::Touchpad,
        Self::Mute,
        Self::PaddleLeft,
        Self::PaddleRight,
        Self::LowerLeft,
        Self::LowerRight,
    ];

    /// Napis z obudowy. Tylko nazwy bez napisu są tłumaczone.
    pub fn label(self, marks: Marks) -> &'static str {
        use Marks::{Letters, Shapes, Swapped};
        match (self, marks) {
            (Self::South, Shapes) => "✕",
            (Self::East, Shapes) => "○",
            (Self::West, Shapes) => "□",
            (Self::North, Shapes) => "△",
            (Self::South, Letters) | (Self::East, Swapped) => "A",
            (Self::East, Letters) | (Self::South, Swapped) => "B",
            (Self::West, Letters) | (Self::North, Swapped) => "X",
            (Self::North, Letters) | (Self::West, Swapped) => "Y",
            (Self::Up, _) => "↑",
            (Self::Down, _) => "↓",
            (Self::Left, _) => "←",
            (Self::Right, _) => "→",
            (Self::LeftShoulder, Shapes) => "L1",
            (Self::RightShoulder, Shapes) => "R1",
            (Self::LeftTrigger, Shapes) => "L2",
            (Self::RightTrigger, Shapes) => "R2",
            (Self::LeftStick, Shapes) => "L3",
            (Self::RightStick, Shapes) => "R3",
            (Self::LeftShoulder, Letters) => "LB",
            (Self::RightShoulder, Letters) => "RB",
            (Self::LeftTrigger, Letters) => "LT",
            (Self::RightTrigger, Letters) => "RT",
            (Self::LeftShoulder, Swapped) => "L",
            (Self::RightShoulder, Swapped) => "R",
            (Self::LeftTrigger, Swapped) => "ZL",
            (Self::RightTrigger, Swapped) => "ZR",
            (Self::LeftStick, _) => "LS",
            (Self::RightStick, _) => "RS",
            (Self::Select, Shapes) => "Create / Share",
            (Self::Start, Shapes) => "Options",
            (Self::Select, Letters) => "View",
            (Self::Start, Letters) => "Menu",
            (Self::Select, Swapped) => "−",
            (Self::Start, Swapped) => "+",
            (Self::Home, Shapes) => "PS",
            (Self::Home, Letters | Swapped) => "Home",
            (Self::Capture, _) => t!("pad.button.capture"),
            (Self::Touchpad, _) => t!("pad.button.touchpad"),
            (Self::Mute, _) => t!("pad.button.mute"),
            (Self::PaddleLeft, _) => t!("pad.button.paddle_left"),
            (Self::PaddleRight, _) => t!("pad.button.paddle_right"),
            (Self::LowerLeft, _) => t!("pad.button.lower_left"),
            (Self::LowerRight, _) => t!("pad.button.lower_right"),
        }
    }
}

/// Przycisk, którego nie ma zwykły pad. Gra widzi go tylko jako inny przycisk.
/// Nazwa to napis z obudowy.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
pub enum Extra {
    L4,
    R4,
    L5,
    R5,
    PL,
    PR,
    LM,
    RM,
    M1,
    M2,
    M3,
    M4,
    C,
    Z,
    Star,
}

impl Extra {
    pub fn label(self) -> &'static str {
        match self {
            Self::L4 => "L4",
            Self::R4 => "R4",
            Self::L5 => "L5",
            Self::R5 => "R5",
            Self::PL => "PL",
            Self::PR => "PR",
            Self::LM => "LM",
            Self::RM => "RM",
            Self::M1 => "M1",
            Self::M2 => "M2",
            Self::M3 => "M3",
            Self::M4 => "M4",
            Self::C => "C",
            Self::Z => "Z",
            Self::Star => "★",
        }
    }
}

/// Napisy na przyciskach.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Marks {
    /// Znaki PlayStation.
    Shapes,
    /// A na dole, jak na padach Xbox.
    #[default]
    Letters,
    /// B na dole, jak na padach Nintendo.
    Swapped,
}

/// Zbiór wciśniętych przycisków.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Buttons(u32);

impl Buttons {
    pub const fn with(self, button: Button, is_down: bool) -> Self {
        Self(self.0 | (is_down as u32) << button as u8)
    }

    pub fn has(self, button: Button) -> bool {
        self.0 & (1 << button as u8) != 0
    }

    pub fn union(self, other: Self) -> Self {
        Self(self.0 | other.0)
    }

    pub fn iter(self) -> impl Iterator<Item = Button> {
        Button::ALL
            .into_iter()
            .filter(move |button| self.has(*button))
    }
}

impl FromIterator<Button> for Buttons {
    fn from_iter<I: IntoIterator<Item = Button>>(all: I) -> Self {
        all.into_iter()
            .fold(Self::default(), |set, button| set.with(button, true))
    }
}

/// Wychylenie gałki od -1 do 1. Dodatnie Y to dół, tak jak na ekranie.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Tilt {
    pub x: f32,
    pub y: f32,
}

impl Tilt {
    /// Osie bajtowe ze środkiem w 128, jak w padach Sony.
    pub fn bytes(x: u8, y: u8) -> Self {
        let axis = |value: u8| ((f32::from(value) - 127.5) / 127.5).clamp(-1., 1.);
        Self {
            x: axis(x),
            y: axis(y),
        }
    }

    pub fn length(self) -> f32 {
        self.x.hypot(self.y)
    }
}

/// Jedna próbka. `None`, gdy pad nie ma takiej gałki albo spustu.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct State {
    /// Lewa i prawa.
    pub sticks: [Option<Tilt>; 2],
    /// Od 0 do 1.
    pub triggers: [Option<f32>; 2],
    pub buttons: Buttons,
}

/// Strumień stanu. Porzucenie go kończy odczyt.
pub trait Live: Send {
    /// `None` oznacza, że w tej chwili nic nie przyszło.
    fn state(&mut self) -> Result<Option<State>, Error>;
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
pub enum Motor {
    /// Cięższy, zwykle w lewym uchwycie.
    Strong,
    Weak,
    LeftTrigger,
    RightTrigger,
}

impl Motor {
    pub fn label(self) -> &'static str {
        match self {
            Self::Strong => t!("pad.motor.strong"),
            Self::Weak => t!("pad.motor.weak"),
            Self::LeftTrigger => t!("pad.motor.left_trigger"),
            Self::RightTrigger => t!("pad.motor.right_trigger"),
        }
    }
}

/// Co można skalibrować osobno.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Tuning {
    /// Położenie spoczynkowe gałek.
    Centre,
    /// Skrajne położenia gałek.
    Range,
}

impl Tuning {
    pub fn label(self) -> &'static str {
        match self {
            Self::Centre => t!("pad.tune.centre"),
            Self::Range => t!("pad.tune.range"),
        }
    }

    pub fn hint(self) -> &'static str {
        match self {
            Self::Centre => t!("pad.tune.centre.hint"),
            Self::Range => t!("pad.tune.range.hint"),
        }
    }
}

/// O co teraz prosi kalibracja.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Step {
    /// Odchyl gałki w podaną stronę i puść. Numer próbki od 1 i ich liczba.
    Release { sample: u8, of: u8 },
    /// Obracaj obiema gałkami po krawędzi.
    Rotate,
    /// Nowe wartości działają. Można je sprawdzić, a potem zachować.
    Check,
}

/// Trwająca kalibracja. Porzucenie bez `keep` musi przywrócić poprzedni stan
/// albo zostawić nowy tylko do wyłączenia pada.
pub trait Session: Send {
    fn step(&self) -> Step;

    /// Stan gałek w trakcie. `None`, gdy pad go wtedy nie wysyła.
    fn state(&mut self) -> Result<Option<State>, Error>;

    /// Użytkownik zrobił to, o co prosił bieżący krok.
    fn advance(&mut self) -> Result<Step, Error>;

    /// `false`, gdy pad nie przyjmie trwałego zapisu i `keep` zostawia wynik
    /// tylko do jego wyłączenia.
    fn lasts(&self) -> bool {
        true
    }

    /// Zapisuje wynik w trwałej pamięci pada.
    fn keep(self: Box<Self>) -> Result<(), Error>;
}

/// Kontroler jednego egzemplarza. Wszystko działa poza wątkiem okna.
pub trait Gamepad: Send + Sync {
    fn marks(&self) -> Marks;

    /// Przyciski, które ten pad potrafi zgłosić.
    fn buttons(&self) -> Buttons;

    fn watch(&self) -> Result<Box<dyn Live>, Error>;

    fn motors(&self) -> &'static [Motor] {
        &[]
    }

    /// Jedno krótkie drgnięcie. Wraca, gdy silnik jest już wyłączony.
    fn pulse(&self, _motor: Motor) -> Result<(), Error> {
        Err(Error::Unavailable)
    }

    fn tunings(&self) -> &'static [Tuning] {
        &[]
    }

    /// Powód, dla którego kalibracja jest teraz niedostępna, np. Bluetooth.
    fn tuning_blocked(&self) -> Option<&'static str> {
        None
    }

    fn tune(&self, _tuning: Tuning) -> Result<Box<dyn Session>, Error> {
        Err(Error::Unavailable)
    }

    /// Do czego można teraz wrócić.
    fn undo(&self) -> Option<Undo> {
        None
    }

    fn undo_tuning(&self) -> Result<(), Error> {
        Err(Error::Unavailable)
    }
}

/// Kalibracja, którą da się przywrócić.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Undo {
    /// Zapamiętana przez program przed pierwszym trwałym zapisem.
    Previous,
    /// Zapisana w padzie przez producenta.
    Factory,
}

impl Undo {
    pub fn label(self) -> &'static str {
        match self {
            Self::Previous => t!("pad.undo.previous"),
            Self::Factory => t!("pad.undo.factory"),
        }
    }

    pub fn hint(self) -> &'static str {
        match self {
            Self::Previous => t!("pad.undo.previous.hint"),
            Self::Factory => t!("pad.undo.factory.hint"),
        }
    }
}

/// Program na pełnym ekranie. Zmiana trybu pada w środku gry mogłaby odebrać
/// sterowanie starszej grze, która zna tylko krótkie raporty.
pub fn is_game_likely() -> bool {
    #[cfg(windows)]
    {
        use windows::Win32::UI::Shell::{
            QUNS_BUSY, QUNS_PRESENTATION_MODE, QUNS_RUNNING_D3D_FULL_SCREEN,
            SHQueryUserNotificationState,
        };
        // SAFETY: funkcja tylko zwraca liczbę i nie dostaje żadnych wskaźników.
        let state = unsafe { SHQueryUserNotificationState() };
        // Nieznany stan traktujemy jak grę, bo wtedy niczego nie wysyłamy.
        state.map_or(true, |state| {
            [
                QUNS_BUSY,
                QUNS_RUNNING_D3D_FULL_SCREEN,
                QUNS_PRESENTATION_MODE,
            ]
            .contains(&state)
        })
    }
    // Sterownik jądra Linuksa sam przełącza pady na pełne raporty.
    #[cfg(not(windows))]
    false
}

/// Kalibracje sprzed pierwszego trwałego zapisu. Plik zostaje na tym
/// komputerze, a klucz to ten sam skrót egzemplarza co w `lights.json`.
pub mod saved {
    use std::{
        collections::BTreeMap,
        fs,
        io::{self, Write},
        path::Path,
        sync::{Mutex, MutexGuard, PoisonError},
    };

    const MAX_FILE_SIZE: u64 = 256 * 1024;
    /// Panel pyta o kopię przy każdej klatce, więc plik czytamy tylko raz.
    static KNOWN: Mutex<Option<All>> = Mutex::new(None);

    type All = BTreeMap<String, Vec<u16>>;

    fn read(path: &Path) -> io::Result<All> {
        match fs::metadata(path) {
            Ok(info) if info.len() > MAX_FILE_SIZE => Err(io::ErrorKind::InvalidData.into()),
            Ok(_) => Ok(serde_json::from_slice(&fs::read(path)?)?),
            Err(error) if error.kind() == io::ErrorKind::NotFound => Ok(All::new()),
            Err(error) => Err(error),
        }
    }

    fn known() -> MutexGuard<'static, Option<All>> {
        KNOWN.lock().unwrap_or_else(PoisonError::into_inner)
    }

    pub fn load(instance: &str) -> Option<Vec<u16>> {
        let mut known = known();
        if known.is_none() {
            let path = ngine_platform::data_dir().ok()?.join("pads.json");
            *known = Some(read(&path).unwrap_or_default());
        }
        known.as_ref()?.get(&instance.to_lowercase()).cloned()
    }

    /// Zostawia pierwszy zapis, bo tylko on pochodzi od producenta.
    pub fn store_first(instance: &str, values: &[u16]) -> io::Result<()> {
        let mut known = known();
        *known = Some(store_at(&ngine_platform::data_dir()?, instance, values)?);
        Ok(())
    }

    fn store_at(directory: &Path, instance: &str, values: &[u16]) -> io::Result<All> {
        let path = directory.join("pads.json");
        let mut all = read(&path)?;
        let key = instance.to_lowercase();
        if all.contains_key(&key) {
            return Ok(all);
        }
        all.insert(key, values.to_vec());
        fs::create_dir_all(directory)?;
        let mut temp = tempfile::NamedTempFile::new_in(directory)?;
        temp.write_all(&serde_json::to_vec_pretty(&all)?)?;
        temp.as_file().sync_all()?;
        temp.persist(&path).map_err(|error| error.error)?;
        Ok(all)
    }

    #[cfg(test)]
    mod tests {
        use super::*;

        #[test]
        fn the_first_calibration_is_never_replaced() {
            let folder = tempfile::tempdir().unwrap();
            let path = folder.path().join("pads.json");
            store_at(folder.path(), "AbC", &[1, 2]).unwrap();
            store_at(folder.path(), "abc", &[3, 4]).unwrap();
            store_at(folder.path(), "other", &[5]).unwrap();
            let all = read(&path).unwrap();
            assert_eq!(all["abc"], [1, 2]);
            assert_eq!(all["other"], [5]);
            // Uszkodzonego pliku nie nadpisujemy, bo mogą w nim być cudze wartości.
            fs::write(&path, b"{").unwrap();
            assert!(store_at(folder.path(), "new", &[6]).is_err());
            assert_eq!(fs::read(&path).unwrap(), b"{");
        }
    }
}

/// Zasięg gałki zebrany przy obracaniu, jeden wycinek co 7,5 stopnia.
#[derive(Clone, Debug, PartialEq)]
pub struct Reach([f32; Self::PARTS]);

impl Default for Reach {
    fn default() -> Self {
        Self([0.; Self::PARTS])
    }
}

impl Reach {
    pub const PARTS: usize = 48;
    /// Bliżej środka kierunek jest przypadkowy.
    const EDGE: f32 = 0.5;

    pub fn add(&mut self, tilt: Tilt) {
        let length = tilt.length();
        if length < Self::EDGE || !length.is_finite() {
            return;
        }
        let turn = tilt.y.atan2(tilt.x).rem_euclid(std::f32::consts::TAU);
        let part = turn / std::f32::consts::TAU * Self::PARTS as f32;
        let place = &mut self.0[part as usize % Self::PARTS];
        *place = place.max(length);
    }

    /// Jaka część obwodu została już dotknięta, od 0 do 1.
    pub fn covered(&self) -> f32 {
        let seen = self.0.iter().filter(|length| **length > 0.).count();
        seen as f32 / Self::PARTS as f32
    }

    /// Odchylenie od okręgu w procentach. `None` przed pełnym obrotem.
    pub fn error(&self) -> Option<f32> {
        if self.covered() < 1. {
            return None;
        }
        let squares = self.0.iter().map(|length| (length - 1.).powi(2));
        Some((squares.sum::<f32>() / Self::PARTS as f32).sqrt() * 100.)
    }

    /// Punkty obrysu do rysunku.
    pub fn outline(&self) -> impl Iterator<Item = Tilt> + '_ {
        let seen = self.0.iter().enumerate();
        seen.filter(|(_, length)| **length > 0.)
            .map(|(part, length)| {
                let turn = (part as f32 + 0.5) / Self::PARTS as f32 * std::f32::consts::TAU;
                Tilt {
                    x: turn.cos() * length,
                    y: turn.sin() * length,
                }
            })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_button_has_its_own_bit_and_a_name_on_every_pad() {
        let mut all = Buttons::default();
        for button in Button::ALL {
            assert!(!all.has(button), "{button:?}");
            all = all.with(button, true);
            assert!(all.has(button));
            for marks in [Marks::Shapes, Marks::Letters, Marks::Swapped] {
                assert!(!button.label(marks).is_empty(), "{button:?} {marks:?}");
            }
        }
        assert_eq!(all.iter().count(), Button::ALL.len());
        assert_eq!(all, Button::ALL.into_iter().collect());
        assert!(!all.with(Button::Mute, false).iter().any(|b| b as u8 > 23));
        // Nintendo zamienia miejscami A z B i X z Y.
        assert_eq!(Button::South.label(Marks::Swapped), "B");
        assert_eq!(Button::North.label(Marks::Swapped), "X");
    }

    #[test]
    fn names_on_one_pad_do_not_repeat() {
        for marks in [Marks::Shapes, Marks::Letters, Marks::Swapped] {
            let names: std::collections::HashSet<_> =
                Button::ALL.iter().map(|b| b.label(marks)).collect();
            assert_eq!(names.len(), Button::ALL.len(), "{marks:?}");
        }
    }

    #[test]
    fn byte_axes_reach_both_ends_and_rest_near_zero() {
        let tilt = Tilt::bytes(0, 255);
        assert_eq!((tilt.x, tilt.y), (-1., 1.));
        assert!(Tilt::bytes(128, 127).length() < 0.01);
    }

    #[test]
    fn roundness_needs_a_whole_turn() {
        let turn = |scale: f32, parts: usize| {
            let mut reach = Reach::default();
            for i in 0..parts {
                let angle = i as f32 / 720. * std::f32::consts::TAU;
                reach.add(Tilt {
                    x: angle.cos() * scale,
                    y: angle.sin() * scale,
                });
            }
            reach
        };
        let half = turn(1., 360);
        assert!((half.covered() - 0.5).abs() < 0.03);
        assert_eq!(half.error(), None);
        assert!(turn(1., 720).error().unwrap() < 0.01);
        assert!((turn(0.9, 720).error().unwrap() - 10.).abs() < 0.1);
        // Ruch przy środku niczego nie mówi o krawędzi.
        assert_eq!(turn(0.3, 720), Reach::default());
        assert_eq!(turn(1., 720).outline().count(), Reach::PARTS);
        let mut broken = Reach::default();
        broken.add(Tilt { x: f32::NAN, y: 1. });
        assert_eq!(broken, Reach::default());
    }
}
