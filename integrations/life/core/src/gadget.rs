//! Urządzenia Logitech G z protokołem HID++: myszy, klawiatury, słuchawki,
//! głośniki. Co umieją i co użytkownik im ustawił.

use std::collections::BTreeMap;
use std::time::Duration;

use serde::{Deserialize, Serialize};

use crate::config::{Action, Binding, Rgb};
use crate::lamps::Lamp;
use crate::onboard::{LEVELS, Onboard};

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub enum Kind {
    Keyboard,
    Mouse,
    Headset,
    Wheel,
    Speaker,
    #[default]
    Other,
}

impl Kind {
    /// Numer rodzaju z funkcji `0x0005`.
    pub fn of(number: u8) -> Self {
        match number {
            0 => Self::Keyboard,
            3 => Self::Mouse,
            8 => Self::Headset,
            10 => Self::Wheel,
            14 => Self::Speaker,
            _ => Self::Other,
        }
    }

    pub fn name(self) -> &'static str {
        match self {
            Self::Keyboard => ngine_core::t!("life.kind.keyboard"),
            Self::Mouse => ngine_core::t!("life.kind.mouse"),
            Self::Headset => ngine_core::t!("life.kind.headset"),
            Self::Wheel => ngine_core::t!("life.wheel.title"),
            Self::Speaker => ngine_core::t!("life.kind.speaker"),
            Self::Other => ngine_core::t!("life.kind.other"),
        }
    }
}

/// Podłączone urządzenie i tylko to, co samo zgłasza.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct Gadget {
    /// Stały dla egzemplarza, więc ustawienia wracają po podłączeniu.
    pub id: String,
    /// Identyfikator USB z huba. Za odbiornikiem zawiera też numer gniazda.
    #[serde(default)]
    pub instance: String,
    /// Zmienia się po ponownym otwarciu, nawet gdy profil pozostał ten sam.
    #[serde(default)]
    pub connection: u64,
    pub name: String,
    pub kind: Kind,
    pub firmware: String,
    pub battery: Option<Battery>,
    pub dpi: Option<Dial>,
    /// Raporty na sekundę.
    pub rate: Option<Dial>,
    pub brightness: Option<Span>,
    /// Efekty świateł, które umieją wszystkie strefy.
    pub effects: Vec<Effect>,
    /// Sprawdzona wersja HID++ z ulotnym zapisem i zwalnianiem świateł.
    #[serde(default)]
    pub volatile_rgb: bool,
    /// Silnik przejął światła tego egzemplarza dla wspólnej animacji.
    #[serde(default)]
    pub shared_active: bool,
    /// Podsłuch własnego głosu, 0–100.
    pub sidetone: Option<u8>,
    pub equalizer: Option<Equalizer>,
    /// Zakres obrotu kierownicy w stopniach.
    pub rotation: Option<Span>,
    /// Klawisze G albo przyciski myszy, którym można dać akcję.
    pub buttons: Vec<Button>,
    /// Liczba zestawów przełączanych klawiszami M i ten wybrany.
    pub banks: u8,
    pub bank: u8,
    /// Klawisze, które świecą osobno.
    pub lamps: Vec<Lamp>,
    /// Profile w pamięci urządzenia.
    pub onboard: Option<Onboard>,
    pub error: Option<String>,
}

impl Gadget {
    pub fn software_rgb(&self) -> bool {
        self.volatile_rgb && self.effects.contains(&Effect::Solid)
    }

    /// Numer jednostki HID++ bywa zerem lub powtarza się w kilku sztukach.
    /// Dlatego profil i kopie pamięci zawsze rozdzielamy według gniazda.
    pub fn bind(&mut self, port: &str, slot: u8, connection: u64) {
        let legacy = self.id.split('~').next().unwrap_or_default();
        self.id = format!("{legacy}~{port}-{slot:02x}");
        self.instance = if slot == crate::hidpp::WIRED {
            port.to_owned()
        } else {
            format!("{port}:{slot}")
        };
        self.connection = connection;
    }

    pub fn usb_id(&self) -> &str {
        self.instance.split(':').next().unwrap_or_default()
    }

    /// Stary profil bez numeru jednostki nie identyfikuje egzemplarza.
    pub fn legacy_id(&self) -> Option<&str> {
        let (old, _) = self.id.split_once('~')?;
        let (_, number) = old.split_once('-')?;
        let unit = u32::from_str_radix(number, 16).ok()?;
        (unit != 0 && unit != u32::MAX).then_some(old)
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Button {
    /// Numer z `Binding::button`.
    pub number: u8,
    pub name: String,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Battery {
    pub percent: Option<u8>,
    /// Odbiornik podaje tylko przedział. Nie pokazujemy go jako dokładny pomiar.
    #[serde(default)]
    pub level: Option<BatteryLevel>,
    /// Niektóre urządzenia znają tylko napięcie.
    pub millivolts: Option<u16>,
    pub charging: bool,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum BatteryLevel {
    Critical,
    Low,
    Good,
    Full,
}

impl BatteryLevel {
    pub fn label(self) -> &'static str {
        match self {
            Self::Critical => ngine_core::t!("life.battery.critical"),
            Self::Low => ngine_core::t!("life.battery.low"),
            Self::Good => ngine_core::t!("life.battery.good"),
            Self::Full => ngine_core::t!("life.battery.full"),
        }
    }
}

impl Battery {
    /// Ten sam opis w panelu i obok zegara.
    pub fn label(self) -> String {
        let value = match (self.percent, self.millivolts) {
            (Some(percent), _) => format!("{percent}%"),
            (None, Some(mv)) => {
                format!("{} V", ngine_core::i18n::decimal(f32::from(mv) / 1000.0, 2))
            }
            _ => match (self.level, self.charging) {
                (Some(level), true) => {
                    return ngine_core::t!("life.battery.charging_level", level.label());
                }
                (Some(level), false) => return level.label().into(),
                (None, true) => return ngine_core::t!("life.battery.charging").into(),
                (None, false) => return ngine_core::t!("life.battery.unknown").into(),
            },
        };
        if self.charging {
            ngine_core::t!("life.battery.charging_value")
        } else {
            ngine_core::t!("life.battery.value")
        }
    }
}

/// Wartość z listy, którą podaje urządzenie.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Dial {
    pub options: Vec<u16>,
    pub value: u16,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Span {
    pub low: u16,
    pub high: u16,
    pub value: u16,
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Equalizer {
    /// Środki pasm w Hz.
    pub bands: Vec<u16>,
    pub low: i8,
    pub high: i8,
    pub gains: Vec<i8>,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub enum Effect {
    Off,
    #[default]
    Solid,
    Breathe,
    Cycle,
}

impl Effect {
    pub const ALL: [Self; 4] = [Self::Off, Self::Solid, Self::Breathe, Self::Cycle];

    pub fn label(self) -> &'static str {
        match self {
            Self::Off => ngine_core::t!("life.leds.off"),
            Self::Solid => ngine_core::t!("life.lighting.solid"),
            Self::Breathe => ngine_core::t!("life.lighting.breathe"),
            Self::Cycle => ngine_core::t!("life.lighting.cycle"),
        }
    }

    pub fn animated(self) -> bool {
        matches!(self, Self::Breathe | Self::Cycle)
    }

    /// Numer efektu w HID++.
    pub fn code(self) -> u16 {
        match self {
            Self::Off => 0x00,
            Self::Solid => 0x01,
            Self::Breathe => 0x0a,
            Self::Cycle => 0x03,
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct Light {
    pub effect: Effect,
    pub color: Rgb,
    /// Czas jednego cyklu w milisekundach.
    pub period: u16,
    /// Jasność w procentach.
    pub level: u8,
}

impl Default for Light {
    fn default() -> Self {
        Self {
            effect: Effect::Solid,
            color: Rgb(255, 255, 255),
            period: 4000,
            level: 100,
        }
    }
}

impl Light {
    /// Jedna próbka dla podglądu i animacji liczonej przez LifeNgine.
    /// Jasność dotyczy całej kompozycji, łącznie z tłem.
    pub fn sample(self, background: Rgb, elapsed: Duration) -> Rgb {
        let period = f64::from(self.period.max(1)) / 1000.0;
        let phase = (elapsed.as_secs_f64() / period).fract() as f32;
        let color = match self.effect {
            Effect::Off => Rgb::default(),
            Effect::Solid => self.color,
            Effect::Breathe => {
                let strength = 0.5 - 0.5 * (phase * std::f32::consts::TAU).cos();
                background.mix(self.color, strength)
            }
            Effect::Cycle => Rgb::hue(phase).over(background),
        };
        color.scale(f32::from(self.level.clamp(1, 100)) / 100.0)
    }

    /// Dziesięć bajtów opisu efektu.
    pub fn parameters(&self) -> [u8; 10] {
        let Rgb(r, g, b) = self.color;
        let [high, low] = self.period.to_be_bytes();
        let level = self.level.clamp(1, 100);
        match self.effect {
            Effect::Off => [0; 10],
            Effect::Solid => {
                let Rgb(r, g, b) = self.color.scale(f32::from(level) / 100.0);
                [r, g, b, 0, 0, 0, 0, 0, 0, 0]
            }
            Effect::Breathe => [r, g, b, high, low, 0, level, 0, 0, 0],
            Effect::Cycle => [0, 0, 0, 0, 0, high, low, level, 0, 0],
        }
    }
}

/// Własny kolor każdego klawisza.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct KeyColors {
    /// Kolor klawiszy, których nie ma w `keys`.
    pub base: Rgb,
    pub keys: BTreeMap<Lamp, Rgb>,
}

impl KeyColors {
    pub fn of(&self, lamp: Lamp) -> Rgb {
        self.keys.get(&lamp).copied().unwrap_or(self.base)
    }
}

/// Ustawienia jednego urządzenia. `None` zostawia to, co ma ono w pamięci.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct GadgetSettings {
    /// Dopóki to wyłączone, niczego w urządzeniu nie zmieniamy.
    pub managed: bool,
    pub dpi: Option<u16>,
    pub rate: Option<u16>,
    pub brightness: Option<u16>,
    pub light: Option<Light>,
    /// Tło programowe pozostaje w profilu aplikacji. Czerń korzysta
    /// z efektu urządzenia bez ciągłego wysyłania klatek.
    pub background: Rgb,
    /// Ma pierwszeństwo przed `light`.
    pub colors: Option<KeyColors>,
    pub sidetone: Option<u8>,
    pub equalizer: Option<Vec<i8>>,
    pub rotation: Option<u16>,
    /// Akcje klawiszy G albo przycisków myszy.
    pub keys: Vec<Binding>,
    /// To samo pod M2 i M3.
    pub more_keys: [Vec<Binding>; 2],
    /// Poziomy, między którymi przełączają przyciski DPI. Zero to brak.
    pub levels: [u16; LEVELS],
    /// Czułość na czas trzymania przycisku.
    pub aim: u16,
}

impl Default for GadgetSettings {
    fn default() -> Self {
        Self {
            managed: false,
            dpi: None,
            rate: None,
            brightness: None,
            light: None,
            background: Rgb::default(),
            colors: None,
            sidetone: None,
            equalizer: None,
            rotation: None,
            keys: Vec::new(),
            more_keys: Default::default(),
            levels: [400, 800, 1600, 3200, 0],
            aim: 400,
        }
    }
}

impl GadgetSettings {
    pub fn local_frame(&self, elapsed: Duration) -> Option<Rgb> {
        let light = self.light?;
        (self.managed
            && self.colors.is_none()
            && light.effect.animated()
            && self.background != Rgb::default())
        .then(|| light.sample(self.background, elapsed))
    }

    /// Przypisania pod klawiszem M o tym numerze, licząc od zera.
    pub fn bank(&self, bank: u8) -> &Vec<Binding> {
        match bank {
            1 | 2 => &self.more_keys[usize::from(bank) - 1],
            _ => &self.keys,
        }
    }

    pub fn bind(&mut self, bank: u8, button: u8, shifted: bool, action: Option<Action>) {
        let keys = match bank {
            1 | 2 => &mut self.more_keys[usize::from(bank) - 1],
            _ => &mut self.keys,
        };
        keys.retain(|b| (b.button, b.shifted) != (button, shifted));
        keys.extend(action.map(|action| Binding {
            button,
            shifted,
            action,
        }));
    }

    /// Wszystkie przypisania, niezależnie od zestawu.
    pub fn bindings(&self) -> impl Iterator<Item = &Binding> {
        self.keys.iter().chain(self.more_keys.iter().flatten())
    }

    pub fn forget_macro(&mut self, id: u32) {
        for keys in [&mut self.keys].into_iter().chain(&mut self.more_keys) {
            keys.retain(|b| b.action != Action::Macro(id));
        }
    }

    /// Następny poziom czułości w górę, w dół albo w kółko.
    pub fn step(&self, now: u16, dpi: Dpi) -> Option<u16> {
        let mut levels: Vec<u16> = self
            .levels
            .into_iter()
            .filter(|level| *level != 0)
            .collect();
        levels.sort_unstable();
        let above = levels.iter().find(|level| **level > now);
        match dpi {
            Dpi::Up => above,
            Dpi::Down => levels.iter().rev().find(|level| **level < now),
            Dpi::Next => above.or(levels.first()),
            Dpi::Aim => return Some(self.aim).filter(|aim| *aim != 0),
        }
        .copied()
    }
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

/// Lista wartości z HID++: liczby od starszego bajtu, zero kończy. Liczba od
/// `0xE000` to krok między sąsiadami.
pub fn values(bytes: &[u8]) -> Vec<u16> {
    let mut list: Vec<u16> = Vec::new();
    let mut step = None;
    for pair in bytes.as_chunks::<2>().0 {
        let value = u16::from_be_bytes(*pair);
        match value {
            0 => break,
            0xe000.. => step = Some(value & 0x1fff).filter(|step| *step > 0),
            _ => {
                if let (Some(step), Some(&last)) = (step.take(), list.last()) {
                    let between = (last..value).step_by(usize::from(step)).skip(1);
                    list.extend(between);
                }
                list.push(value);
            }
        }
    }
    list
}

/// Czy lista wartości jest już pełna, czyli ma zero na końcu.
pub fn is_complete(bytes: &[u8]) -> bool {
    bytes.as_chunks::<2>().0.contains(&[0, 0])
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn receiver_slots_are_distinct_even_if_the_firmware_id_repeats() {
        let mut first = Gadget {
            id: "C543-FFFFFFFF".into(),
            ..Default::default()
        };
        let mut second = first.clone();
        first.bind("receiver", 1, 10);
        second.bind("receiver", 2, 11);
        assert_ne!(first.id, second.id);
        assert_ne!(first.instance, second.instance);
        assert_eq!(first.usb_id(), second.usb_id());
        assert_eq!(first.legacy_id(), None);
        let old = first.id.clone();
        first.bind("receiver", 1, 12);
        assert_eq!(first.id, old);
        assert_eq!(first.connection, 12);
    }

    #[test]
    fn a_step_fills_the_gap_between_neighbours() {
        assert_eq!(
            values(&[0x01, 0x90, 0x03, 0x20, 0, 0, 0x06, 0x40]),
            [400, 800]
        );
        assert_eq!(
            values(&[0, 100, 0xe0, 50, 1, 0x2c, 0, 0]),
            [100, 150, 200, 250, 300]
        );
        // Uszkodzona odpowiedź nie może zapętlić ani zapełnić pamięci.
        assert_eq!(values(&[0xe0, 0, 0, 100, 0xe0, 0, 0, 200]), [100, 200]);
        assert!(is_complete(&[0, 100, 0, 0]) && !is_complete(&[0, 100, 100, 0]));
    }

    #[test]
    fn sensitivity_steps_through_the_levels() {
        let wanted = GadgetSettings {
            levels: [1600, 0, 400, 800, 0],
            ..Default::default()
        };
        assert_eq!(wanted.step(800, Dpi::Up), Some(1600));
        assert_eq!(wanted.step(1600, Dpi::Up), None);
        assert_eq!(wanted.step(1600, Dpi::Next), Some(400));
        assert_eq!(wanted.step(1000, Dpi::Down), Some(800));
    }

    #[test]
    fn old_settings_still_load() {
        let old = r#"{"managed":true,"keys":[{"button":1,"shifted":false,"action":"Shift"}]}"#;
        let mut settings: GadgetSettings = serde_json::from_str(old).unwrap();
        assert_eq!(settings.background, Rgb::default());
        assert_eq!((settings.bank(0).len(), settings.bank(2).len()), (1, 0));
        settings.bind(2, 4, false, Some(Action::Macro(3)));
        assert_eq!(settings.bindings().count(), 2);
        settings.forget_macro(3);
        assert_eq!(settings.bindings().count(), 1);
        let colors = KeyColors {
            keys: [(4, Rgb(1, 2, 3))].into(),
            ..Default::default()
        };
        let text = serde_json::to_string(&colors).unwrap();
        assert_eq!(serde_json::from_str::<KeyColors>(&text).unwrap(), colors);
    }

    #[test]
    fn background_is_local_and_respects_brightness_and_key_overrides() {
        let light = Light {
            effect: Effect::Breathe,
            color: Rgb(200, 80, 40),
            level: 50,
            period: 2000,
        };
        let mut settings = GadgetSettings {
            managed: true,
            light: Some(light),
            ..Default::default()
        };
        // Domyślna czerń nie wymaga żadnych klatek programowych.
        assert_eq!(settings.local_frame(Duration::ZERO), None);
        settings.background = Rgb(10, 20, 100);
        let bytes = serde_json::to_vec(&settings).unwrap();
        assert_eq!(
            serde_json::from_slice::<GadgetSettings>(&bytes).unwrap(),
            settings
        );
        assert_eq!(settings.local_frame(Duration::ZERO), Some(Rgb(5, 10, 50)));
        assert_eq!(
            settings.local_frame(Duration::from_secs(1)),
            Some(Rgb(100, 40, 20))
        );
        assert_eq!(
            settings.local_frame(Duration::from_secs(2)),
            Some(Rgb(5, 10, 50))
        );
        assert_eq!(settings.light.unwrap().parameters(), light.parameters());

        settings.managed = false;
        assert_eq!(settings.local_frame(Duration::ZERO), None);
        settings.managed = true;
        let mut keys = KeyColors {
            keys: [(4, light.color)].into(),
            ..Default::default()
        };
        keys.base = settings.background;
        assert_eq!(keys.of(4), light.color);
        assert_eq!(keys.of(5), settings.background);
        settings.colors = Some(keys);
        assert_eq!(settings.local_frame(Duration::ZERO), None);
    }

    #[test]
    fn cycle_preview_and_software_frames_share_the_same_colors() {
        let light = Light {
            effect: Effect::Cycle,
            ..Default::default()
        };
        let mut settings = GadgetSettings {
            managed: true,
            light: Some(light),
            background: Rgb(0, 0, 120),
            ..Default::default()
        };
        let start = light.sample(settings.background, Duration::ZERO);
        assert_ne!(start, light.sample(Rgb::default(), Duration::ZERO));
        assert_eq!(settings.local_frame(Duration::ZERO), Some(start));
        assert_ne!(settings.local_frame(Duration::from_secs(2)), Some(start));
        assert_eq!(settings.local_frame(Duration::from_secs(4)), Some(start));
        settings.light = Some(Light::default());
        assert_eq!(settings.local_frame(Duration::ZERO), None);
    }

    #[test]
    fn effects_place_their_parameters() {
        let light = |effect| Light {
            effect,
            color: Rgb(10, 20, 30),
            period: 0x1234,
            level: 50,
        };
        assert_eq!(light(Effect::Solid).parameters()[..4], [5, 10, 15, 0]);
        assert_eq!(
            light(Effect::Breathe).parameters()[..7],
            [10, 20, 30, 0x12, 0x34, 0, 50]
        );
        assert_eq!(light(Effect::Cycle).parameters()[5..8], [0x12, 0x34, 50]);
    }
}
