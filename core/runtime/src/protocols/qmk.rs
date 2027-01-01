//! Klawiatury z firmware'em QMK: podświetlenie z trwałym zapisem przez Vial
//! albo VIA. Kolory na żywo są w `live`, klawisze i rozpoznanie nieznanego
//! modelu w `keymap`. Opis bajtów: docs/protocols/qmk.md.

pub mod actions;
pub mod definition;
pub mod keymap;
mod live;
pub mod names;
mod port;
pub mod presence;
pub mod remap;
pub mod vial;
mod wire;

use std::collections::BTreeMap;
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};

use crate::config::Rgb;
use crate::device::{Choice, Connection, Error, Input, Origin, Setting, Settings, Storage, Unit};
use crate::hid::Collection;
use crate::lights::Output;
use crate::t;

use port::{GET_LIGHTING, HidPort, SAVE_LIGHTING, SET_LIGHTING, request};
pub use port::{Port, Report};
pub use wire::{Part, Wire};

/// Każda klawiatura Vial ma ten znacznik w numerze seryjnym USB.
pub const SERIAL_MARK: &str = "vial:f64c2b3c";

const USAGE_PAGE: u16 = 0xff60;
const USAGE: u16 = 0x61;

const KEYCHRON: u16 = 0x3434;
/// Ultra-Link 8K i Link. Odpowiadają za klawiaturę, która się przez nie łączy,
/// a gdy jest ona na kablu albo śpi, milczą.
const KEYCHRON_RECEIVERS: [u16; 2] = [0xd028, 0xd030];

pub fn is_receiver(vid: u16, pid: u16) -> bool {
    vid == KEYCHRON && KEYCHRON_RECEIVERS.contains(&pid)
}

/// Podpolecenia podświetlenia VialRGB.
mod vial_rgb {
    pub const DIRECT: u16 = 1;
    pub const SOLID: u16 = 2;
    pub const INFO: u8 = 0x40;
    pub const MODE: u8 = 0x41;
    pub const SUPPORTED: u8 = 0x42;
    pub const PROTOCOL_VERSION: u16 = 1;
    pub const END_OF_LIST: u16 = 0xffff;
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Firmware {
    Vial,
    /// VIA z matrycą RGB i pełną listą efektów.
    Via,
    /// Model spoza listy. O podświetleniu wiemy tyle, ile sam odpowiedział.
    Other(Wire),
}

/// Klawiatury, którym program właśnie wysyła kolory, i ich własne
/// podświetlenie. Panel pokazuje i zmienia właśnie je, a nie klatkę animacji.
type Taken = BTreeMap<String, Light>;

/// Windows oddaje odpowiedź każdemu otwartemu uchwytowi, więc panel i animacja
/// rozmawiają na zmianę. Każda klawiatura ma własną kolejkę, bo milczący
/// odbiornik zatrzymywałby pozostałe na pół sekundy przy każdym pytaniu.
fn bus(instance: &str) -> &'static Mutex<Taken> {
    static BUSES: Mutex<BTreeMap<String, &'static Mutex<Taken>>> = Mutex::new(BTreeMap::new());
    let mut buses = BUSES.lock().unwrap_or_else(PoisonError::into_inner);
    // Zostaje do końca programu, a urządzeń jest najwyżej kilka.
    let bus = *buses
        .entry(instance.to_owned())
        .or_insert_with(|| Box::leak(Box::default()));
    drop(buses);
    bus
}

fn turn(instance: &str) -> MutexGuard<'static, Taken> {
    bus(instance).lock().unwrap_or_else(PoisonError::into_inner)
}

/// A dedicated handle avoids reopening the VIA collection for every key.
/// Only read-only KC_HE travel queries are permitted during a sweep.
pub struct TravelReader {
    lock: &'static Mutex<Taken>,
    port: HidPort,
}

impl TravelReader {
    pub fn keychron(pid: u16, instance: &str) -> Result<Self, Error> {
        if is_receiver(KEYCHRON, pid) {
            return Err(Error::OtherModel);
        }
        let device = raw_hid(KEYCHRON, pid).open(instance)?;
        Ok(Self {
            lock: bus(instance),
            port: HidPort::new(device).for_travel(),
        })
    }

    /// The caller drops an incomplete scan if the settings panel or an RGB
    /// frame currently owns this keyboard. No reservation spans two calls.
    pub fn read(&mut self, row: u8, column: u8) -> Result<Option<Report>, Error> {
        let Ok(_turn) = self.lock.try_lock() else {
            return Ok(None);
        };
        let report = self.port.exchange(request(&[0xa9, 0x30, row, column]))?;
        if report[..2] != [0xa9, 0x30] {
            return Err(Error::UnexpectedReply);
        }
        Ok(Some(report))
    }
}

/// Klawiatura po ponownym podłączeniu albo zmianie efektu klawiszami pokazuje
/// już własne podświetlenie, więc dawny zapis nic nie znaczy.
fn forget_stale(
    taken: &mut Taken,
    instance: &str,
    firmware: Firmware,
    port: &mut dyn Port,
) -> Result<(), Error> {
    if taken.contains_key(instance) && firmware.light(port)?.effect != firmware.live_effect() {
        taken.remove(instance);
    }
    Ok(())
}

pub struct QmkKeyboard {
    firmware: Firmware,
    collection: Collection,
    instance: String,
}

impl QmkKeyboard {
    pub fn new(firmware: Firmware, vid: u16, pid: u16, instance: String) -> Self {
        Self {
            firmware,
            collection: raw_hid(vid, pid),
            instance,
        }
    }

    fn talk<T>(
        &self,
        action: impl FnOnce(&mut dyn Port, Option<&mut Light>) -> Result<T, Error>,
    ) -> Result<T, Error> {
        // Otwieranie trwa długo, więc animacja na nie nie czeka.
        let mut port = HidPort::new(self.collection.open(&self.instance)?);
        let mut taken = turn(&self.instance);
        forget_stale(&mut taken, &self.instance, self.firmware, &mut port)?;
        action(&mut port, taken.get_mut(&self.instance))
    }

    /// Otwiera klawiaturę do wysyłania kolorów na żywo. Sam odczyt układu diod
    /// niczego jeszcze nie zmienia.
    pub fn live(&self) -> Result<Box<dyn Output>, Error> {
        self.live_with(live::Leds::by_key)
    }

    /// Jak `live`, ale każda dioda jest osobną strefą, w kolejności firmware'u.
    pub fn live_by_led(&self) -> Result<Box<dyn Output>, Error> {
        self.live_with(live::Leds::in_order)
    }

    fn live_with(
        &self,
        leds: fn(Firmware, &mut dyn Port) -> Result<live::Leds, Error>,
    ) -> Result<Box<dyn Output>, Error> {
        let is_radio = is_receiver(self.collection.vid, self.collection.pid);
        let port = HidPort::new(self.collection.open(&self.instance)?).for_frames(is_radio);
        let _turn = turn(&self.instance);
        let lights = live::Live::new(self.firmware, port, self.instance.clone(), leds)?;
        Ok(Box::new(lights.over_radio(is_radio)))
    }
}

/// Rozmowa o czymś innym niż podświetlenie, na zmianę z animacją.
pub fn talk<T>(
    vid: u16,
    pid: u16,
    instance: &str,
    action: impl FnOnce(&mut dyn Port) -> Result<T, Error>,
) -> Result<T, Error> {
    let port = HidPort::new(raw_hid(vid, pid).open(instance)?);
    let _turn = turn(instance);
    action(&mut port.for_keychron(vid == KEYCHRON))
}

fn raw_hid(vid: u16, pid: u16) -> Collection {
    Collection {
        vid,
        pid,
        interface: None,
        usage_page: USAGE_PAGE,
        usage: USAGE,
    }
}

impl Connection for QmkKeyboard {
    fn read(&self) -> Result<Settings, Error> {
        self.talk(|port, taken| read(self.firmware, port, taken.copied()))
    }

    fn write(&self, before: &Settings, after: &Settings) -> Result<Settings, Error> {
        self.talk(|port, taken| write(self.firmware, port, taken, before, after))
    }
}

/// Stan podświetlenia. Efekty mają numerację Vial także dla VIA.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct Light {
    effect: u16,
    speed: u8,
    hue: u8,
    saturation: u8,
    value: u8,
}

impl Light {
    /// Firmware przelicza jasność na własną skalę, więc po zapisie może ona
    /// wrócić z niewielką różnicą.
    fn matches(self, other: Self) -> bool {
        const ROUNDING: u8 = 2;
        let same_value = Self {
            value: other.value,
            ..self
        };
        same_value == other && self.value.abs_diff(other.value) <= ROUNDING
    }
}

impl Firmware {
    /// Podświetlenie sterowane poleceniami VIA. Vial ma własne.
    fn wire(self) -> Option<Wire> {
        match self {
            Self::Vial => None,
            Self::Via => Some(Wire::MATRIX),
            Self::Other(wire) => Some(wire),
        }
    }

    /// Nieznany firmware ma własną skalę jasności, a zgaszony może nie przyjąć
    /// koloru, więc sprawdzamy tylko to, co musi się zgadzać.
    fn took(self, wanted: Light, seen: Light) -> bool {
        match self {
            Self::Other(_) if wanted.effect == 0 => seen.effect == 0,
            Self::Other(_) => {
                seen == Light {
                    value: seen.value,
                    ..wanted
                }
            }
            _ => seen.matches(wanted),
        }
    }

    fn light(self, port: &mut dyn Port) -> Result<Light, Error> {
        if let Some(wire) = self.wire() {
            return wire.light(port);
        }
        let reply = port.exchange(request(&[GET_LIGHTING, vial_rgb::MODE]))?;
        Ok(Light {
            effect: u16::from_le_bytes([reply[2], reply[3]]),
            speed: reply[4],
            hue: reply[5],
            saturation: reply[6],
            value: reply[7],
        })
    }

    /// Zmienia tylko pamięć roboczą, więc odłączenie zasilania cofa zmianę.
    fn set(self, port: &mut dyn Port, light: Light) -> Result<(), Error> {
        if let Some(wire) = self.wire() {
            return wire.set_light(port, light);
        }
        let [low, high] = light.effect.to_le_bytes();
        port.exchange(request(&[
            SET_LIGHTING,
            vial_rgb::MODE,
            low,
            high,
            light.speed,
            light.hue,
            light.saturation,
            light.value,
        ]))
        .map(drop)
    }

    /// Efekt, na którym widać kolory wysyłane przez program.
    fn live_effect(self) -> u16 {
        match self {
            Self::Vial => vial_rgb::DIRECT,
            Self::Via | Self::Other(_) => vial_rgb::SOLID,
        }
    }

    /// Zapisuje na stałe to, co jest w pamięci roboczej.
    fn save(self, port: &mut dyn Port) -> Result<(), Error> {
        match self.wire() {
            Some(wire) => wire.save(port),
            None => port.exchange(request(&[SAVE_LIGHTING])).map(drop),
        }
    }

    /// Najjaśniejsza wartość dozwolona przez firmware.
    fn brightest(self, port: &mut dyn Port) -> Result<u8, Error> {
        if self.wire().is_some() {
            return Ok(u8::MAX);
        }
        let reply = port.exchange(request(&[GET_LIGHTING, vial_rgb::INFO]))?;
        let version = u16::from_le_bytes([reply[2], reply[3]]);
        if version != vial_rgb::PROTOCOL_VERSION || reply[4] == 0 {
            return Err(Error::UnexpectedReply);
        }
        Ok(reply[4])
    }

    fn effects(self, port: &mut dyn Port) -> Result<Vec<u16>, Error> {
        match self.wire() {
            Some(wire) => Ok(wire.effects()),
            None => vial_effects(port),
        }
    }

    fn effect_name(self, effect: u16) -> Option<&'static str> {
        match self {
            Self::Other(wire) => wire.effect_name(effect),
            _ => effect_name(effect),
        }
    }
}

/// Firmware podaje efekty porcjami, zawsze powyżej ostatniego numeru.
fn vial_effects(port: &mut dyn Port) -> Result<Vec<u16>, Error> {
    let mut effects = vec![0u16];
    loop {
        let last = effects[effects.len() - 1];
        let [low, high] = last.to_le_bytes();
        let packet = [GET_LIGHTING, vial_rgb::SUPPORTED, low, high];
        let reply = port.exchange(request(&packet))?;
        for pair in reply[2..].as_chunks().0 {
            let effect = u16::from_le_bytes(*pair);
            if effect == vial_rgb::END_OF_LIST {
                return Ok(effects);
            }
            if effect <= effects[effects.len() - 1] {
                return Err(Error::UnexpectedReply);
            }
            effects.push(effect);
        }
    }
}

fn read(firmware: Firmware, port: &mut dyn Port, taken: Option<Light>) -> Result<Settings, Error> {
    let brightest = firmware.brightest(port)?;
    let options: Arc<[Choice]> = firmware
        .effects(port)?
        .into_iter()
        .filter_map(|effect| {
            Some(Choice {
                value: effect.into(),
                label: firmware.effect_name(effect)?,
            })
        })
        .collect();
    let light = match taken {
        Some(light) => light,
        None => firmware.light(port)?,
    };
    let percent = u32::from(light.value) * 100 / u32::from(brightest);
    let mut settings = Settings::new(Storage::Device, Origin::Device)
        .with(
            Setting::Effect,
            Input::choice(light.effect.into(), &options),
        )
        .with(
            Setting::Brightness,
            Input::range(percent, 0..=100, 5, Unit::Percent),
        );
    if firmware.wire().is_none_or(Wire::has_speed) {
        let percent = u32::from(light.speed) * 100 / 255;
        let speed = Input::range(percent, 0..=100, 5, Unit::Percent);
        settings = settings.with(Setting::Speed, speed);
    }
    if firmware.wire().is_none_or(Wire::has_colour) {
        let colour = Input::Colour(colour(light.hue, light.saturation));
        settings = settings.with(Setting::Colour(1), colour);
    }
    Ok(settings)
}

fn write(
    firmware: Firmware,
    port: &mut dyn Port,
    taken: Option<&mut Light>,
    before: &Settings,
    after: &Settings,
) -> Result<Settings, Error> {
    let brightest = firmware.brightest(port)?;
    let shown = firmware.light(port)?;
    let mut light = taken.as_deref().copied().unwrap_or(shown);
    for setting in after.changed_from(before) {
        let number = after.number(setting).unwrap_or_default();
        match setting {
            Setting::Effect => light.effect = number as u16,
            Setting::Speed => light.speed = scale(number, 255),
            Setting::Brightness => light.value = scale(number, brightest),
            Setting::Colour(1) => {
                let chosen = after.colour(setting).unwrap_or_default();
                (light.hue, light.saturation) = hue_and_saturation(chosen);
            }
            _ => {}
        }
    }
    firmware.set(port, light)?;
    // Barwa i procenty mają w firmware mniejszą dokładność niż w panelu,
    // dlatego porównujemy wartości wysłane, a nie wyświetlane.
    if !firmware.took(light, firmware.light(port)?) {
        // Trwała pamięć jest jeszcze nietknięta.
        firmware.set(port, shown)?;
        return Err(Error::NotConfirmed);
    }
    firmware.save(port)?;
    let Some(taken) = taken else {
        return read(firmware, port, None);
    };
    // Zapis bierze całą pamięć roboczą, więc animacja musiała na chwilę ustąpić.
    *taken = light;
    firmware.set(port, shown)?;
    read(firmware, port, Some(light))
}

/// Zaokrągla w górę, żeby odczyt dał ten sam procent.
fn scale(percent: u32, brightest: u8) -> u8 {
    (percent * u32::from(brightest)).div_ceil(100) as u8
}

/// Kolor o pełnej jasności, bo jasność jest osobnym ustawieniem.
fn colour(hue: u8, saturation: u8) -> Rgb {
    const WHITE: Rgb = Rgb(255, 255, 255);
    let pure = Rgb::hue(f32::from(hue) / 256.);
    WHITE.mix(pure, f32::from(saturation) / 255.)
}

/// Pełny obrót barwy to 256 kroków. Szarość nie ma barwy ani nasycenia.
fn hue_and_saturation(Rgb(red, green, blue): Rgb) -> (u8, u8) {
    let [r, g, b] = [red, green, blue].map(f32::from);
    let (most, least) = (r.max(g).max(b), r.min(g).min(b));
    let spread = most - least;
    if spread == 0. {
        return (0, 0);
    }
    let sixth = if most == r {
        (g - b) / spread
    } else if most == g {
        2. + (b - r) / spread
    } else {
        4. + (r - g) / spread
    };
    let hue = (sixth / 6.).rem_euclid(1.) * 256.;
    (
        hue.round() as u16 as u8,
        (spread / most * 255.).round() as u8,
    )
}

/// Numery i nazwy efektów VialRGB. Tryb 1 wymaga ciągłego wysyłania kolorów,
/// więc nie ma go na liście.
fn effect_name(effect: u16) -> Option<&'static str> {
    Some(match effect {
        0 => t!("device.light.off"),
        2 => t!("device.light.static"),
        3 => "Alphas Mods",
        4 => "Gradient Up Down",
        5 => "Gradient Left Right",
        6 => t!("device.light.breathing"),
        7 => "Band Saturation",
        8 => "Band Value",
        9 => "Pinwheel Saturation",
        10 => "Pinwheel Value",
        11 => "Spiral Saturation",
        12 => "Spiral Value",
        13 => t!("device.light.spectrum"),
        14 => "Cycle Left Right",
        15 => "Cycle Up Down",
        16 => "Rainbow Chevron",
        17 => "Cycle Out In",
        18 => "Cycle Out In Dual",
        19 => "Cycle Pinwheel",
        20 => "Cycle Spiral",
        21 => "Dual Beacon",
        22 => "Rainbow Beacon",
        23 => "Rainbow Pinwheels",
        24 => "Raindrops",
        25 => "Jellybean Raindrops",
        26 => "Hue Breathing",
        27 => "Hue Pendulum",
        28 => "Hue Wave",
        29 => "Typing Heatmap",
        30 => "Digital Rain",
        31 => "Reactive Simple",
        32 => "Reactive",
        33 => "Reactive Wide",
        34 => "Reactive Multiwide",
        35 => "Reactive Cross",
        36 => "Reactive Multicross",
        37 => "Reactive Nexus",
        38 => "Reactive Multinexus",
        39 => "Splash",
        40 => "Multisplash",
        41 => "Solid Splash",
        42 => "Solid Multisplash",
        43 => "Pixel Rain",
        44 => "Pixel Fractal",
        _ => return None,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::device::Value;
    use wire::Field;

    /// Firmware z osobną pamięcią roboczą i trwałą.
    struct FakeKeyboard {
        working: [u8; 6],
        stored: [u8; 6],
        effects: Vec<u16>,
    }

    impl FakeKeyboard {
        fn new() -> Self {
            Self {
                working: [2, 0, 128, 0, 255, 100],
                stored: [0; 6],
                effects: (1..=30).collect(),
            }
        }
    }

    impl Port for FakeKeyboard {
        fn exchange(&mut self, request: Report) -> Result<Report, Error> {
            let mut reply = request;
            match request[..2] {
                [GET_LIGHTING, vial_rgb::INFO] => reply[2..5].copy_from_slice(&[1, 0, 200]),
                [GET_LIGHTING, vial_rgb::MODE] => reply[2..8].copy_from_slice(&self.working),
                [GET_LIGHTING, vial_rgb::SUPPORTED] => {
                    let last = u16::from_le_bytes([request[2], request[3]]);
                    reply[2..].fill(0xff);
                    let next = self.effects.iter().filter(|effect| **effect > last);
                    for (pair, effect) in reply[2..].chunks_mut(2).zip(next) {
                        pair.copy_from_slice(&effect.to_le_bytes());
                    }
                }
                [SET_LIGHTING, vial_rgb::MODE] => self.working.copy_from_slice(&request[2..8]),
                [SAVE_LIGHTING, _] => self.stored = self.working,
                _ => panic!("nieznane polecenie {request:02x?}"),
            }
            Ok(reply)
        }
    }

    #[test]
    fn a_saved_change_reaches_permanent_memory() {
        let mut keyboard = FakeKeyboard::new();
        let before = read(Firmware::Vial, &mut keyboard, None).unwrap();
        assert_eq!(before.number(Setting::Brightness), Some(50));
        assert_eq!(before.colour(Setting::Colour(1)), Some(Rgb(255, 0, 0)));
        let mut after = before.clone();
        assert!(after.set(Setting::Effect, Value::Number(30)));
        assert!(after.set(Setting::Colour(1), Value::Colour(Rgb(0, 0, 255))));
        write(Firmware::Vial, &mut keyboard, None, &before, &after).unwrap();
        assert_eq!(keyboard.stored, [30, 0, 128, 171, 255, 100]);
        assert!(!after.set(Setting::Effect, Value::Number(1)));
    }

    /// Skaluje jasność tak jak QMK, dlatego odczyt różni się od zapisu.
    struct ViaKeyboard {
        values: [[u8; 2]; 5],
        saved: bool,
    }

    impl Port for ViaKeyboard {
        fn exchange(&mut self, request: Report) -> Result<Report, Error> {
            assert_eq!(request[1], 3, "kanał matrycy RGB");
            let mut reply = request;
            let value = &mut self.values[usize::from(request[2])];
            match request[0] {
                GET_LIGHTING => reply[3..5].copy_from_slice(value),
                SET_LIGHTING => {
                    value.copy_from_slice(&request[3..5]);
                    if request[2] == Field::Brightness as u8 {
                        value[0] = value[0].saturating_sub(1);
                    }
                }
                _ => self.saved = true,
            }
            Ok(reply)
        }
    }

    #[test]
    fn via_keyboards_use_their_own_effect_numbers() {
        let mut keyboard = ViaKeyboard {
            values: [[0; 2], [255, 0], [1, 0], [128, 0], [0, 255]],
            saved: false,
        };
        let before = read(Firmware::Via, &mut keyboard, None).unwrap();
        // Stały kolor ma w Vial numer 2.
        assert_eq!(before.number(Setting::Effect), Some(2));
        let mut after = before.clone();
        assert!(after.set(Setting::Effect, Value::Number(0)));
        assert!(after.set(Setting::Brightness, Value::Number(60)));
        write(Firmware::Via, &mut keyboard, None, &before, &after).unwrap();
        assert_eq!(keyboard.values[Field::Effect as usize][0], 0);
        assert!(keyboard.saved);
    }

    #[test]
    fn brightness_steps_survive_the_conversion_to_firmware_units() {
        for brightest in [120, 200, 255] {
            for percent in (0..=100).step_by(5) {
                let value = u32::from(scale(percent, brightest));
                assert_eq!(value * 100 / u32::from(brightest), percent);
            }
        }
    }

    #[test]
    fn hue_and_saturation_describe_the_same_colour() {
        for (hue, saturation) in [(0, 255), (43, 200), (128, 255), (213, 90)] {
            let (h, s) = hue_and_saturation(colour(hue, saturation));
            assert!(h.abs_diff(hue) <= 1 && s.abs_diff(saturation) <= 1);
        }
        assert_eq!(hue_and_saturation(Rgb(90, 90, 90)), (0, 0));
    }
}
