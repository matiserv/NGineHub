//! Wspólne modele kierownicy, profili gier i programowalnych przycisków.
//! Bez formatów raportów urządzeń, transportu ani zapisu sprzętowego.

use serde::{Deserialize, Serialize};
use std::path::PathBuf;

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub enum Connection {
    #[default]
    Absent,
    /// Kierownica zmienia tryb pracy.
    Switching,
    /// Nazwa podłączonej kierownicy i czy znamy jej raport.
    Ready {
        name: String,
        live: bool,
    },
    Failed(String),
}

impl Connection {
    pub fn is_ready(&self) -> bool {
        matches!(self, Self::Ready { .. })
    }

    /// Czy widać położenie i przyciski.
    pub fn is_live(&self) -> bool {
        matches!(self, Self::Ready { live: true, .. })
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct Engine {
    pub rpm: f32,
    pub limit: f32,
}

/// Próba siły na życzenie użytkownika.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum ForceTest {
    Left,
    Right,
    Spring,
    Damper,
    Vibration,
}

/// Gra, która potrzebuje dodatku, żeby podać obroty.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Truck {
    pub name: String,
    pub plugin: bool,
}

/// Adres zapamiętany przy edycji. Sektor i aktywny profil mogą się
/// zmienić między odczytem w panelu a odebraniem polecenia przez silnik.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct ProfileTarget {
    pub number: u8,
    pub sector: u16,
    pub active: u16,
}

/// Zmiana czułości przyciskiem.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum Dpi {
    Up,
    Down,
    Next,
    /// Dokładniej, dopóki przycisk jest wciśnięty.
    Aim,
}

impl Dpi {
    pub const ALL: [(Self, &str); 4] = [
        (Self::Up, "DPI w górę"),
        (Self::Down, "DPI w dół"),
        (Self::Next, "Następny poziom DPI"),
        (Self::Aim, "DPI na czas trzymania"),
    ];
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Axis {
    Wheel,
    Gas,
    Brake,
    Clutch,
}

impl Axis {
    pub const ALL: [(Self, &str); 4] = [
        (Self::Wheel, "Kierownica"),
        (Self::Gas, "Gaz"),
        (Self::Brake, "Hamulec"),
        (Self::Clutch, "Sprzęgło"),
    ];
}

/// Czułość osi 0–100, 50 to linia prosta, więcej daje
/// szybszą reakcję blisko środka osi.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct Curves {
    pub wheel: u8,
    pub gas: u8,
    pub brake: u8,
    pub clutch: u8,
}

/// Czułość, przy której oś się nie zmienia.
pub const LINEAR: u8 = 50;

impl Default for Curves {
    fn default() -> Self {
        Self {
            wheel: LINEAR,
            gas: LINEAR,
            brake: LINEAR,
            clutch: LINEAR,
        }
    }
}

impl Curves {
    pub fn of(&self, axis: Axis) -> u8 {
        match axis {
            Axis::Wheel => self.wheel,
            Axis::Gas => self.gas,
            Axis::Brake => self.brake,
            Axis::Clutch => self.clutch,
        }
    }

    pub fn of_mut(&mut self, axis: Axis) -> &mut u8 {
        match axis {
            Axis::Wheel => &mut self.wheel,
            Axis::Gas => &mut self.gas,
            Axis::Brake => &mut self.brake,
            Axis::Clutch => &mut self.clutch,
        }
    }
}

/// Wartość osi po krzywej, dla krzywej kwadratowej. Obie liczby od
/// -1 do 1, zero to środek osi.
pub fn curved(value: f32, sensitivity: u8) -> f32 {
    let s = f32::from(sensitivity.min(100)) / 100.0;
    let t = value.abs().min(1.0);
    let result = (1.0 - s) * t * t + s * (1.0 - (1.0 - t) * (1.0 - t));
    result.copysign(value)
}

/// Ustawienia kierownicy na pulpicie albo w jednej grze.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Profile {
    /// Pełny obrót w stopniach.
    pub range: u16,
    /// Sprężyna centrująca w procentach. Gry z siłą zwrotną jej nie potrzebują.
    pub spring: u8,
    /// Opór przy szybkim obracaniu, w procentach. Działa tylko poza grami.
    pub damping: u8,
    pub curves: Curves,
    /// Gaz i hamulec na jednej osi, dla starszych gier.
    pub combined_pedals: bool,
    pub leds: Leds,
    pub bindings: Vec<Binding>,
    /// Gra nie widzi przycisków, które mają tu przypisaną akcję.
    pub hide: bool,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub enum Leds {
    #[default]
    Off,
    /// Obroty silnika z gry.
    Rpm {
        /// Procent obrotów maksymalnych, przy którym zapala się pierwsza para.
        first: u8,
        /// Procent, od którego wszystkie migają.
        flash: u8,
    },
    /// Stale zapalone pary diod.
    Fixed(u8),
}

impl Leds {
    pub const RPM: Self = Self::Rpm {
        first: 70,
        flash: 96,
    };
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Game {
    pub name: String,
    /// Nazwa pliku programu, na przykład `acs.exe`.
    pub exe: String,
    pub on: bool,
    pub profile: Profile,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Binding {
    pub button: u8,
    /// Działa razem z przytrzymanym modyfikatorem.
    pub shifted: bool,
    pub action: Action,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub enum Action {
    Key(Shortcut),
    Mouse(MouseButton),
    Media(Media),
    /// Numer makra, `Macro::id`.
    Macro(u32),
    /// Przytrzymany włącza drugą warstwę przycisków.
    Shift,
    /// Program albo plik.
    Open(PathBuf),
    /// Tylko dla myszy, w której jest ten przycisk.
    Dpi(Dpi),
}

/// Klawisz, sam albo z Ctrl, Alt i Shift.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Shortcut {
    pub key: u16,
    pub ctrl: bool,
    pub alt: bool,
    pub shift: bool,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum MouseButton {
    Left,
    Right,
    Middle,
    Back,
    Forward,
}

impl MouseButton {
    pub const ALL: [(Self, &str); 5] = [
        (Self::Left, "Mysz: lewy"),
        (Self::Right, "Mysz: prawy"),
        (Self::Middle, "Mysz: środkowy"),
        (Self::Back, "Mysz: wstecz"),
        (Self::Forward, "Mysz: dalej"),
    ];
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum Media {
    PlayPause,
    Next,
    Previous,
    VolumeUp,
    VolumeDown,
    Mute,
}

impl Media {
    pub const ALL: [(Self, &str); 6] = [
        (Self::PlayPause, "Odtwarzaj lub wstrzymaj"),
        (Self::Next, "Następny utwór"),
        (Self::Previous, "Poprzedni utwór"),
        (Self::VolumeUp, "Głośniej"),
        (Self::VolumeDown, "Ciszej"),
        (Self::Mute, "Wycisz dźwięk"),
    ];

    pub fn key(self) -> u16 {
        match self {
            Self::PlayPause => 0xb3,
            Self::Next => 0xb0,
            Self::Previous => 0xb1,
            Self::VolumeUp => 0xaf,
            Self::VolumeDown => 0xae,
            Self::Mute => 0xad,
        }
    }
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Macro {
    /// Stały numer, żeby zmiana nazwy albo kolejności nie psuła przypisań.
    pub id: u32,
    pub name: String,
    pub repeat: Repeat,
    pub steps: Vec<Step>,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub enum Repeat {
    #[default]
    Once,
    /// Dopóki przycisk jest wciśnięty.
    Held,
    /// Od naciśnięcia do następnego naciśnięcia.
    Toggle,
}

impl Repeat {
    pub const ALL: [(Self, &str); 3] = [
        (Self::Once, "Raz"),
        (Self::Held, "Gdy trzymam"),
        (Self::Toggle, "Włącz i wyłącz"),
    ];
}

/// Klawisze zapisane kodem Windows.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum Step {
    Down(u16),
    Up(u16),
    WaitMs(u32),
}

impl Default for Profile {
    fn default() -> Self {
        Self {
            range: 900,
            spring: 20,
            damping: 0,
            curves: Curves::default(),
            combined_pedals: false,
            leds: Leds::Off,
            bindings: Vec::new(),
            hide: true,
        }
    }
}

impl Profile {
    /// Gra sama daje siłę zwrotną, więc sprężyna by przeszkadzała.
    pub fn for_game() -> Self {
        Self {
            spring: 0,
            leds: Leds::RPM,
            ..Self::default()
        }
    }

    /// Akcja przycisku. Bez wpisu w drugiej warstwie działa pierwsza.
    pub fn action(&self, button: u8, shifted: bool) -> Option<&Action> {
        let find = |shifted| {
            self.bindings
                .iter()
                .find(|b| b.button == button && b.shifted == shifted)
        };
        let binding = shifted
            .then(|| find(true))
            .flatten()
            .or_else(|| find(false));
        binding.map(|b| &b.action)
    }

    /// Bity przycisków obsługiwanych przez filtr wejścia.
    pub fn hidden(&self, count: usize) -> u32 {
        let buttons = self.bindings.iter().map(|b| u32::from(b.button));
        let known = buttons.filter(|n| self.hide && *n < count.min(32) as u32);
        known.fold(0, |mask, n| mask | 1 << n)
    }

    pub fn bind(&mut self, button: u8, shifted: bool, action: Option<Action>) {
        self.bindings
            .retain(|b| (b.button, b.shifted) != (button, shifted));
        self.bindings.extend(action.map(|action| Binding {
            button,
            shifted,
            action,
        }));
    }
}

/// Wspólny warunek zapisu szkicu i profilu w pamięci myszy.
pub fn profile_error(
    dpi: &[u16],
    usual: u8,
    shift: u8,
    primary_click: bool,
) -> Option<&'static str> {
    let valid = |n: u8| dpi.get(usize::from(n)).is_some_and(|dpi| *dpi != 0);
    if !valid(usual) || !valid(shift) {
        return Some(crate::t!("life.memory.need_dpi"));
    }
    if !primary_click {
        return Some(crate::t!("life.memory.need_left"));
    }
    None
}
