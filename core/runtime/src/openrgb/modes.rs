//! Tryb kontrolera w SDK OpenRGB: układ bajtów i zakresy, których pilnuje serwer.
//! https://codeberg.org/OpenRGB/OpenRGB/src/tag/release_1.1/Documentation/OpenRGBSDK.md#mode-data
//!
//! Serwer 1.1 pomija tryb ze zmienionym opisem lub wartością spoza zakresu i nie
//! zgłasza błędu. Dlatego opis odsyłamy bez zmian, a wartości przycinamy.

use std::io;
use std::sync::Arc;

use super::Data;
use crate::config::Rgb;
use crate::device::{Choice, Input, Setting, Settings, Unit};
use crate::t;

// Flagi trybu z RGBControllerInterface.h.
const HAS_SPEED: u32 = 1 << 0;
const HAS_LEFT_RIGHT: u32 = 1 << 1;
const HAS_UP_DOWN: u32 = 1 << 2;
const HAS_BRIGHTNESS: u32 = 1 << 4;
const HAS_LED_COLORS: u32 = 1 << 5;
const HAS_OWN_COLORS: u32 = 1 << 6;
const HAS_RANDOM_COLORS: u32 = 1 << 7;
const MANUAL_SAVE: u32 = 1 << 8;
const AUTOMATIC_SAVE: u32 = 1 << 9;

// Źródło kolorów trybu.
const NO_COLORS: u32 = 0;
const LED_COLORS: u32 = 1;
const OWN_COLORS: u32 = 2;
const RANDOM_COLORS: u32 = 3;

const COLOR_SOURCES: [(u32, u32); 3] = [
    (HAS_OWN_COLORS, OWN_COLORS),
    (HAS_LED_COLORS, LED_COLORS),
    (HAS_RANDOM_COLORS, RANDOM_COLORS),
];

/// Tryby, w których kontroler przyjmuje kolory diod. SetCustomMode szuka ich
/// w tej kolejności.
const CUSTOM_NAMES: [&str; 3] = ["Direct", "Custom", "Static"];

const WHITE: Rgb = Rgb(255, 255, 255);
/// Od tylu stopni suwak pokazuje procenty zamiast numeru poziomu.
const PERCENT_FROM: u32 = 50;

/// `min` oznacza najwolniej lub najciemniej i bywa większe od `max`.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
struct Limits {
    min: u32,
    max: u32,
}

impl Limits {
    fn parse(data: &mut Data) -> io::Result<Self> {
        Ok(Self {
            min: data.u32()?,
            max: data.u32()?,
        })
    }

    fn clamp(self, value: u32) -> u32 {
        value.clamp(self.min.min(self.max), self.min.max(self.max))
    }

    fn steps(self) -> u32 {
        self.min.abs_diff(self.max)
    }

    /// Suwak zawsze rośnie w prawo, także gdy zakres jest odwrócony.
    fn input(self, value: u32, first: u32) -> Input {
        let step = self.clamp(value).abs_diff(self.min);
        if self.steps() < PERCENT_FROM {
            return Input::range(first + step, first..=first + self.steps(), 1, Unit::Level);
        }
        Input::range(scale(step, self.steps(), 100), 0..=100, 1, Unit::Percent)
    }

    fn value(self, shown: u32, first: u32) -> u32 {
        let step = if self.steps() < PERCENT_FROM {
            shown.saturating_sub(first)
        } else {
            scale(shown, 100, self.steps())
        };
        self.clamp(if self.min <= self.max {
            self.min.saturating_add(step)
        } else {
            self.min.saturating_sub(step)
        })
    }
}

fn scale(value: u32, from: u32, to: u32) -> u32 {
    let (value, from, to) = (u64::from(value), u64::from(from), u64::from(to));
    ((value * to + from / 2) / from) as u32
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub(super) struct Mode {
    name: String,
    value: u32,
    flags: u32,
    speeds: Limits,
    brightnesses: Limits,
    color_counts: Limits,
    speed: u32,
    brightness: u32,
    direction: u32,
    color_source: u32,
    colors: Vec<Rgb>,
}

impl Mode {
    pub fn parse(data: &mut Data, version: u32) -> io::Result<Self> {
        let has_brightness = version >= 3;
        let name = data.string()?.to_owned();
        let value = data.u32()?;
        let flags = data.u32()?;
        let speeds = Limits::parse(data)?;
        let brightnesses = if has_brightness {
            Limits::parse(data)?
        } else {
            Limits::default()
        };
        let color_counts = Limits::parse(data)?;
        let speed = data.u32()?;
        let brightness = if has_brightness { data.u32()? } else { 0 };
        let direction = data.u32()?;
        let color_source = data.u32()?;
        let count = data.count()?;
        let colors = super::colors(data.take(count * 4)?);
        Ok(Self {
            name,
            value,
            flags,
            speeds,
            brightnesses,
            color_counts,
            speed,
            brightness,
            direction,
            color_source,
            colors,
        })
    }

    /// Ten sam blok włącza tryb (1101) i zapisuje go w urządzeniu (1102).
    pub fn packet(&self, index: usize) -> Vec<u8> {
        let mut packet = vec![0; 4];
        packet.extend((index as u32).to_le_bytes());
        packet.extend(((self.name.len() + 1) as u16).to_le_bytes());
        packet.extend(self.name.bytes());
        packet.push(0);
        for field in [
            self.value,
            self.flags,
            self.speeds.min,
            self.speeds.max,
            self.brightnesses.min,
            self.brightnesses.max,
            self.color_counts.min,
            self.color_counts.max,
            self.speed,
            self.brightness,
            self.direction,
            self.color_source,
        ] {
            packet.extend(field.to_le_bytes());
        }
        packet.extend((self.colors.len() as u16).to_le_bytes());
        for Rgb(r, g, b) in &self.colors {
            packet.extend([*r, *g, *b, 0]);
        }
        let size = packet.len() as u32;
        packet[..4].copy_from_slice(&size.to_le_bytes());
        packet
    }

    fn has(&self, flag: u32) -> bool {
        self.flags & flag != 0
    }

    pub fn saves(&self) -> bool {
        self.has(MANUAL_SAVE)
    }

    /// Każda zmiana trafia od razu do pamięci urządzenia.
    pub fn saves_itself(&self) -> bool {
        self.has(AUTOMATIC_SAVE)
    }

    pub fn has_brightness(&self) -> bool {
        self.has(HAS_BRIGHTNESS) && self.brightnesses.steps() > 0
    }

    fn has_speed(&self) -> bool {
        self.has(HAS_SPEED) && self.speeds.steps() > 0
    }

    pub fn uses_led_colors(&self) -> bool {
        self.color_source == LED_COLORS
    }

    /// Tryb, w którym działają wspólne RGB i ręczne kolory stref.
    pub fn is_custom(&self) -> bool {
        self.uses_led_colors() && CUSTOM_NAMES.contains(&self.name.as_str())
    }

    /// AORUS M2 podaje w OpenRGB 1.1 kolor i zarazem limit zera kolorów. Serwer
    /// odrzuca taki tryb, a usunięcie koloru wywołałoby błąd jego sterownika.
    fn can_be_set(&self) -> bool {
        !self.has(HAS_OWN_COLORS)
            || (self.color_counts.min <= u16::MAX as u32
                && self.colors.len() <= self.color_counts.max as usize)
    }

    fn directions(&self) -> Arc<[Choice]> {
        // Pozostałe kierunki OpenRGB nie występują w obsługiwanych sterownikach.
        [
            (HAS_LEFT_RIGHT, 0, t!("device.direction.left")),
            (HAS_LEFT_RIGHT, 1, t!("device.direction.right")),
            (HAS_UP_DOWN, 2, t!("device.direction.up")),
            (HAS_UP_DOWN, 3, t!("device.direction.down")),
        ]
        .into_iter()
        .filter(|(flag, ..)| self.has(*flag))
        .map(|(_, value, label)| Choice { value, label })
        .collect()
    }

    /// Kontrolki trybu bez jego nazwy i bez koloru diod.
    pub fn controls(&self) -> Vec<(Setting, Input)> {
        let mut controls = Vec::new();
        if self.has_brightness() {
            let input = self.brightnesses.input(self.brightness, self.darkest());
            controls.push((Setting::Brightness, input));
        }
        if self.has_speed() {
            controls.push((Setting::Speed, self.speeds.input(self.speed, 1)));
        }
        let directions = self.directions();
        if !directions.is_empty() {
            let input = Input::choice(self.direction, &directions);
            controls.push((Setting::Direction, input));
        }
        if self.has(HAS_RANDOM_COLORS) && self.has(HAS_OWN_COLORS | HAS_LED_COLORS) {
            let random = self.color_source == RANDOM_COLORS;
            controls.push((Setting::RandomColour, Input::Toggle(random)));
        }
        if self.color_source == OWN_COLORS {
            let colors = (1..=u8::MAX).zip(&self.colors);
            controls.extend(colors.map(|(n, c)| (Setting::Colour(n), Input::Colour(*c))));
        }
        controls
    }

    fn darkest(&self) -> u32 {
        self.brightnesses.min.min(self.brightnesses.max)
    }

    /// Przenosi wartości z panelu. Nieruszona kontrolka zachowuje dokładną
    /// wartość urządzenia, której procenty mogłyby nie odtworzyć.
    pub fn adjust(&mut self, wanted: &Settings) {
        let shown = self.controls();
        let changed = |setting| {
            let new = wanted.number(setting)?;
            let old = shown.iter().find(|(other, _)| *other == setting)?;
            (old.1.value() != crate::device::Value::Number(new)).then_some(new)
        };
        if let Some(brightness) = changed(Setting::Brightness) {
            self.brightness = self.brightnesses.value(brightness, self.darkest());
        }
        if let Some(speed) = changed(Setting::Speed) {
            self.speed = self.speeds.value(speed, 1);
        }
        if let Some(direction) = changed(Setting::Direction) {
            self.direction = direction;
        }
        if let Some(random) = wanted.is_on(Setting::RandomColour) {
            self.color_source = match random {
                true => RANDOM_COLORS,
                false if self.has(HAS_OWN_COLORS) => OWN_COLORS,
                false => LED_COLORS,
            };
        }
        for (number, color) in (1..=u8::MAX).zip(&mut self.colors) {
            if let Some(new) = wanted.colour(Setting::Colour(number))
                && self.color_source == OWN_COLORS
            {
                *color = new;
            }
        }
        self.fit();
    }

    /// Serwer sprawdza zakresy także dla parametrów, których tryb nie używa.
    /// Wartości startowe części sterowników leżą poza własnym zakresem.
    pub fn fit(&mut self) {
        self.speed = self.speeds.clamp(self.speed);
        self.brightness = self.brightnesses.clamp(self.brightness);
        let directions = self.directions();
        if !directions.iter().any(|d| d.value == self.direction) {
            self.direction = directions.first().map_or(0, |d| d.value);
        }
        let mut sources = COLOR_SOURCES.iter().filter(|(flag, _)| self.has(*flag));
        if !sources.clone().any(|(_, s)| *s == self.color_source) {
            self.color_source = sources.next().map_or(NO_COLORS, |(_, source)| *source);
        }
        if self.has(HAS_OWN_COLORS)
            && self.color_counts.min <= u16::MAX as u32
            && self.colors.len() < self.color_counts.min as usize
        {
            self.colors.resize(self.color_counts.min as usize, WHITE);
        }
    }

    /// Sterowniki zaczynają od czerni, więc nowo wybrany efekt byłby niewidoczny.
    pub fn light_up(&mut self) {
        light_up(&mut self.colors);
    }
}

pub(super) fn light_up(colors: &mut [Rgb]) {
    if colors.iter().all(|color| *color == Rgb(0, 0, 0)) {
        colors.fill(WHITE);
    }
}

/// Czy SetCustomMode wybierze tryb z osobnym kolorem każdej diody. Tryb, który
/// sam się zapisuje, zużywałby pamięć urządzenia kilkanaście razy na sekundę.
pub(super) fn paintable(modes: &[Mode]) -> bool {
    CUSTOM_NAMES
        .iter()
        .flat_map(|name| modes.iter().filter(move |mode| mode.name == *name))
        .find(|mode| matches!(mode.color_source, LED_COLORS | OWN_COLORS))
        .is_some_and(|mode| mode.uses_led_colors() && !mode.saves_itself())
}

/// Kontroler RGB i podkładki Cooler Master przyjmują kolory tylko poleceniem
/// zwykłego efektu. Dokumentacja OpenRGB opisuje je jako same zapisujące
/// ustawienia, choć tryby nie mają tej flagi, więc wymagamy trybu „Direct”.
pub(super) fn streams_colors(vendor: &str, modes: &[Mode]) -> bool {
    let cooler_master = ["Cooler Master", "CoolerMaster"].contains(&vendor.trim());
    paintable(modes) && (!cooler_master || modes.iter().any(|mode| mode.name == "Direct"))
}

/// Lista efektów z numerami trybów. Pomija te, których nie da się włączyć.
pub(super) fn effects(modes: &[Mode]) -> Arc<[Choice]> {
    choices(modes, false)
}

pub(super) fn volatile_effects(modes: &[Mode]) -> Arc<[Choice]> {
    choices(modes, true)
}

fn choices(modes: &[Mode], volatile: bool) -> Arc<[Choice]> {
    (0..)
        .zip(modes)
        .filter(|(_, mode)| mode.can_be_set() && (!volatile || !mode.saves_itself()))
        .filter_map(|(value, mode)| {
            let label = effect_label(&mode.name)?;
            Some(Choice { value, label })
        })
        .collect()
}

/// Nazwy trybów ze sterowników GIGABYTE, Palit, NvAPI, MSI i Cooler Master
/// w OpenRGB 1.1. Nieznanych nie pokazujemy, bo mogą robić coś innego niż
/// świecić, np. oddawać złącze płycie głównej.
fn effect_label(name: &str) -> Option<&'static str> {
    Some(match name {
        "Off" | "Turn Off" => t!("device.light.off"),
        "Direct" => t!("hub.effect.direct"),
        "Custom" => t!("hub.effect.custom"),
        "Static" => t!("device.light.static"),
        "Breathing" | "Pulse" => t!("device.light.breathing"),
        "Flashing" | "Flash" | "Blink" => t!("hub.effect.flash"),
        "Double Flash" | "Double Flashing" | "Double flashing" | "Doubleflashing"
        | "Dual Flashing" => t!("hub.effect.double_flash"),
        "Strobe" => t!("hub.effect.strobe"),
        "Color Cycle" => t!("hub.effect.color_cycle"),
        "Spectrum Cycle" | "Spectrum cycle" | "Spectrum" => t!("device.light.spectrum"),
        "Random" => t!("device.light.random"),
        "Gradient" => t!("hub.effect.gradient"),
        "Color Shift" | "Color shift" => t!("hub.effect.color_shift"),
        "Tricolor" | "Tri-Color" => t!("hub.effect.tricolor"),
        "Wave" => t!("hub.effect.wave"),
        "Wave 1" => t!("hub.effect.wave_1"),
        "Wave 2" => t!("hub.effect.wave_2"),
        "Wave 3" => t!("hub.effect.wave_3"),
        "Wave 4" => t!("hub.effect.wave_4"),
        "Rainbow" => t!("hub.effect.rainbow"),
        "Rainbow Wave" | "Rainbow wave" => t!("hub.effect.rainbow_wave"),
        "Rainbow Loop" => t!("hub.effect.rainbow_loop"),
        "Rainbow Marquee" => t!("hub.effect.rainbow_marquee"),
        "Marquee" | "MSI Marquee" => t!("hub.effect.marquee"),
        "Circle Marquee" => t!("hub.effect.circle_marquee"),
        "Radiate" => t!("hub.effect.radiate"),
        "Spin" => t!("hub.effect.spin"),
        "Switch" => t!("hub.effect.switch"),
        "Droplet" | "Water Drop" | "Water drop" => t!("hub.effect.droplet"),
        "Spiral" => t!("device.light.spiral"),
        "Curtain" => t!("hub.effect.curtain"),
        "Comet" => t!("hub.effect.comet"),
        "Chase" => t!("hub.effect.chase"),
        "Reactive" => t!("device.light.press_on"),
        "Ripple" => t!("device.light.ripples"),
        "Hedge" => t!("hub.effect.hedge"),
        "Meteor" => t!("msi.effect.meteor"),
        "Double Meteor" | "Double meteor" => t!("msi.effect.double_meteor"),
        "Stack" => t!("msi.effect.stack"),
        "Energy" => t!("msi.effect.energy"),
        "Planetary" => t!("msi.effect.planetary"),
        "Color Ring" | "Color ring" => t!("device.light.ring"),
        "Color Wave" | "Color wave" => t!("msi.effect.color_wave"),
        "Color Pulse" | "Color pulse" => t!("msi.effect.color_pulse"),
        "Rainbow Flashing" | "Rainbow flashing" => t!("msi.effect.rainbow_flash"),
        "Rainbow Double Flashing" | "Rainbow double flashing" => {
            t!("msi.effect.rainbow_double_flash")
        }
        "Lightning" => t!("device.light.discharge"),
        "Scanner" => t!("device.light.sweep"),
        "Fire" => t!("msi.effect.fire"),
        "Lava" => t!("msi.effect.lava"),
        "Reload" => t!("coolermaster.effect.reload"),
        "Recoil" => t!("coolermaster.effect.recoil"),
        "Refill" => t!("coolermaster.effect.refill"),
        "Fill Flow" => t!("coolermaster.effect.fill_flow"),
        "Heartbeat" => t!("coolermaster.effect.heartbeat"),
        "Fireball" => t!("coolermaster.effect.fireball"),
        "Reactive Fade" => t!("coolermaster.effect.reactive_fade"),
        "Reactive Punch" => t!("coolermaster.effect.reactive_punch"),
        "Reactive Tornado" => t!("coolermaster.effect.reactive_tornado"),
        "Water Ripple" => t!("coolermaster.effect.water_ripple"),
        "Circle Spectrum" => t!("coolermaster.effect.circle_spectrum"),
        "Breath Cycle" => t!("coolermaster.effect.breath_cycle"),
        "Mirage" => t!("coolermaster.effect.mirage"),
        "Bounce" => t!("coolermaster.effect.bounce"),
        "Demo" => t!("coolermaster.effect.demo"),
        "Crosshair" | "Cross" => t!("device.light.press_cross"),
        "Star" | "Stars" => t!("device.light.stars"),
        "Raindrop" | "Raindrops" => t!("device.light.rain"),
        "Snowing" => t!("device.light.snow"),
        "Snake" => t!("device.light.snake"),
        "Swirl" => t!("hub.effect.spin"),
        "Dazzle" => t!("hub.effect.dazzle"),
        "Claws" => t!("hub.effect.claws"),
        "Digital Wave" => t!("hub.effect.digital_wave"),
        "Digital A" => "Digital A",
        "Digital B" => "Digital B",
        "Digital C" => "Digital C",
        "Digital D" => "Digital D",
        "Digital E" => "Digital E",
        "Digital F" => "Digital F",
        "Digital G" => "Digital G",
        _ => return None,
    })
}

#[cfg(test)]
pub(super) mod tests {
    use super::*;
    use crate::device::{Origin, Storage, Value};

    /// Pola w kolejności z dokumentacji, bez udziału naszego kodera.
    pub fn wire(name: &str, fields: [u32; 12], colors: &[[u8; 4]]) -> Vec<u8> {
        let mut bytes = ((name.len() + 1) as u16).to_le_bytes().to_vec();
        bytes.extend(name.bytes());
        bytes.push(0);
        bytes.extend(fields.iter().flat_map(|field| field.to_le_bytes()));
        bytes.extend((colors.len() as u16).to_le_bytes());
        bytes.extend(colors.concat());
        bytes
    }

    fn parse(bytes: &[u8]) -> Mode {
        let mut data = Data(bytes);
        let mode = Mode::parse(&mut data, 5).unwrap();
        assert!(data.0.is_empty());
        mode
    }

    fn settings(mode: &Mode) -> Settings {
        let settings = Settings::new(Storage::Device, Origin::Assumed);
        let controls = mode.controls().into_iter();
        controls.fold(settings, |all, (setting, input)| all.with(setting, input))
    }

    /// Palit v2: tempo 4900..10 i wartość startowa 0 poza zakresem.
    fn palit_breathing() -> Mode {
        let flags = HAS_OWN_COLORS | HAS_SPEED;
        parse(&wire(
            "Breathing",
            [2, flags, 0x1324, 0x0a, 0, 0, 2, 2, 0, 0, 0, OWN_COLORS],
            &[[0; 4], [0; 4]],
        ))
    }

    #[test]
    fn packet_repeats_the_server_description_and_starts_with_its_own_size() {
        let described = wire(
            "Pulse",
            [7, 0x171, 0, 5, 0, 99, 1, 8, 3, 80, 0, 2],
            &[[1, 2, 3, 0], [4, 5, 6, 0]],
        );
        let packet = parse(&described).packet(9);
        assert_eq!(packet[..4], (packet.len() as u32).to_le_bytes());
        assert_eq!(packet[4..8], [9, 0, 0, 0]);
        assert_eq!(packet[8..], described);
    }

    #[test]
    fn older_descriptions_have_no_brightness() {
        let mut bytes = wire("Static", [1, 0x20, 0, 5, 1, 1, 4, 0, 1, 0, 0, 0], &[]);
        let end = bytes.len();
        // W wersjach 1 i 2 brakuje trzech pól po cztery bajty.
        bytes.drain(end - 14..end - 2);
        let mode = Mode::parse(&mut Data(&bytes), 1).unwrap();
        assert_eq!((mode.speed, mode.color_source), (4, 1));
        assert_eq!(mode.brightnesses, Limits::default());
    }

    #[test]
    fn reversed_speed_grows_to_the_right_and_defaults_are_clamped() {
        let mut mode = palit_breathing();
        let shown = settings(&mode);
        assert_eq!(shown.number(Setting::Speed), Some(100));
        mode.fit();
        assert_eq!(mode.speed, 10);
        let mut slowest = shown.clone();
        assert!(slowest.set(Setting::Speed, Value::Number(0)));
        mode.adjust(&slowest);
        assert_eq!(mode.speed, 0x1324);
    }

    #[test]
    fn untouched_controls_keep_the_exact_device_value() {
        let mut mode = palit_breathing();
        mode.speed = 1234;
        let mut wanted = settings(&mode);
        assert!(wanted.set(Setting::Colour(2), Value::Colour(Rgb(9, 8, 7))));
        mode.adjust(&wanted);
        assert_eq!(mode.speed, 1234);
        assert_eq!(mode.colors, [Rgb(0, 0, 0), Rgb(9, 8, 7)]);
    }

    #[test]
    fn short_ranges_show_levels() {
        let limits = Limits { min: 0x0a, max: 6 };
        for (raw, level) in [(0x0a, 1), (8, 3), (6, 5)] {
            assert_eq!(limits.input(raw, 1).value(), Value::Number(level));
            assert_eq!(limits.value(level, 1), raw);
        }
    }

    #[test]
    fn direction_and_colour_source_fall_back_to_what_the_mode_allows() {
        let flags = HAS_UP_DOWN | HAS_RANDOM_COLORS | HAS_LED_COLORS;
        let mut mode = parse(&wire("Wave", [0, flags, 0, 0, 0, 0, 0, 0, 5, 5, 0, 0], &[]));
        mode.fit();
        assert_eq!((mode.direction, mode.color_source), (2, LED_COLORS));
        assert_eq!((mode.speed, mode.brightness), (0, 0));
        let mut wanted = settings(&mode);
        assert!(wanted.set(Setting::RandomColour, Value::Toggle(true)));
        mode.adjust(&wanted);
        assert_eq!(mode.color_source, RANDOM_COLORS);
    }

    #[test]
    fn modes_that_are_not_lighting_effects_are_not_offered() {
        for name in ["Fan control", "Passthrough", "Pass Thru", "Multilayer"] {
            assert_eq!(effect_label(name), None, "{name}");
        }
    }

    #[test]
    fn a_mode_the_server_always_rejects_is_not_offered() {
        // AORUS M2: jeden kolor przy limicie 0.
        let broken = [0, HAS_OWN_COLORS, 0, 0, 0, 0, 0, 0, 0, 0, 0, OWN_COLORS];
        let modes = [
            parse(&wire("Static", broken, &[[0; 4]])),
            parse(&wire("Off", [0; 12], &[])),
            parse(&wire("Unknown", [0; 12], &[])),
        ];
        let offered: Vec<_> = effects(&modes).iter().map(|e| e.value).collect();
        assert_eq!(offered, [1]);
    }

    #[test]
    fn per_led_colours_need_the_mode_that_the_server_would_pick() {
        let mode = |name: &str, source| {
            let mut fields = [0; 12];
            fields[11] = source;
            parse(&wire(name, fields, &[]))
        };
        assert!(paintable(&[mode("Static", 1), mode("Off", 0)]));
        assert!(paintable(&[mode("Static", 2), mode("Direct", 1)]));
        // C300 GLASS: „Custom” ma jeden kolor całego trybu.
        assert!(!paintable(&[mode("Custom", 2), mode("Static", 1)]));
        assert!(!paintable(&[mode("Breathing", 1)]));
        for (name, live) in [("Direct", true), ("Custom", false), ("Static", false)] {
            assert_eq!(streams_colors("Cooler Master", &[mode(name, 1)]), live);
            assert!(streams_colors("MSI", &[mode(name, 1)]), "{name}");
        }
    }
}
