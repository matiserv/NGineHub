//! Klawiatury z firmware'em QMK: podświetlenie z trwałym zapisem przez Vial
//! albo starsze VIA. Kolory na żywo są w `live`. Opis bajtów:
//! docs/protocols/qmk.md.

mod live;

use std::collections::BTreeMap;
use std::sync::{Arc, Mutex, MutexGuard};

use hidapi::HidDevice;

use crate::config::Rgb;
use crate::device::{Choice, Connection, Error, Input, Origin, Setting, Settings, Storage, Unit};
use crate::hid::{self, Collection};
use crate::lights::Output;
use crate::t;

/// Każda klawiatura Vial ma ten znacznik w numerze seryjnym USB.
pub const SERIAL_MARK: &str = "vial:f64c2b3c";

const USAGE_PAGE: u16 = 0xff60;
const USAGE: u16 = 0x61;
const REPORT: usize = 32;
const REPLY_TIME_MS: i32 = 500;

const SET_LIGHTING: u8 = 0x07;
const GET_LIGHTING: u8 = 0x08;
const SAVE_LIGHTING: u8 = 0x09;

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

/// W VIA każda wartość ma osobne polecenie na wspólnym kanale matrycy RGB.
mod via_rgb {
    pub const CHANNEL: u8 = 3;
    pub const BRIGHTNESS: u8 = 1;
    pub const EFFECT: u8 = 2;
    pub const SPEED: u8 = 3;
    pub const COLOUR: u8 = 4;
    /// Tyle efektów ma wspólne menu VIA dla QMK.
    pub const EFFECTS: u16 = 44;
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Firmware {
    Vial,
    Via,
}

type Report = [u8; REPORT];

/// Klawiatury, którym program właśnie wysyła kolory, i ich własne
/// podświetlenie. Panel pokazuje i zmienia właśnie je, a nie klatkę animacji.
type Taken = BTreeMap<String, Light>;

/// Windows oddaje odpowiedź każdemu otwartemu uchwytowi, więc panel i animacja
/// rozmawiają na zmianę.
fn turn() -> MutexGuard<'static, Taken> {
    static BUS: Mutex<Taken> = Mutex::new(BTreeMap::new());
    BUS.lock().unwrap_or_else(|poisoned| poisoned.into_inner())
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
            collection: Collection {
                vid,
                pid,
                interface: None,
                usage_page: USAGE_PAGE,
                usage: USAGE,
            },
            instance,
        }
    }

    fn talk<T>(
        &self,
        action: impl FnOnce(&mut dyn Port, Option<&mut Light>) -> Result<T, Error>,
    ) -> Result<T, Error> {
        let mut taken = turn();
        let mut port = HidPort(self.collection.open(&self.instance)?);
        forget_stale(&mut taken, &self.instance, self.firmware, &mut port)?;
        action(&mut port, taken.get_mut(&self.instance))
    }

    /// Otwiera klawiaturę do wysyłania kolorów na żywo. Sam odczyt układu diod
    /// niczego jeszcze nie zmienia.
    pub fn live(&self) -> Result<Box<dyn Output>, Error> {
        let _turn = turn();
        let port = HidPort(self.collection.open(&self.instance)?);
        let lights = live::Live::new(self.firmware, port, self.instance.clone())?;
        Ok(Box::new(lights))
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

/// Wymiana jednego raportu, zastępowana w testach.
trait Port {
    fn exchange(&mut self, request: Report) -> Result<Report, Error>;
}

struct HidPort(HidDevice);

impl Port for HidPort {
    fn exchange(&mut self, request: Report) -> Result<Report, Error> {
        let packet = [&[0][..], &request].concat();
        let mut reply = [0; REPORT];
        // Zaległe odpowiedzi należą do drugiego uchwytu.
        while matches!(self.0.read_timeout(&mut reply, 0), Ok(1..)) {}
        hid::send(&self.0, &packet, false).map_err(|_| Error::Unavailable)?;
        match self.0.read_timeout(&mut reply, REPLY_TIME_MS) {
            Ok(REPORT) if reply[0] == request[0] => Ok(reply),
            Ok(0) | Err(_) => Err(Error::Unavailable),
            Ok(_) => Err(Error::UnexpectedReply),
        }
    }
}

fn request(start: &[u8]) -> Report {
    let mut report = [0; REPORT];
    report[..start.len()].copy_from_slice(start);
    report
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
    fn light(self, port: &mut dyn Port) -> Result<Light, Error> {
        match self {
            Self::Vial => {
                let reply = port.exchange(request(&[GET_LIGHTING, vial_rgb::MODE]))?;
                Ok(Light {
                    effect: u16::from_le_bytes([reply[2], reply[3]]),
                    speed: reply[4],
                    hue: reply[5],
                    saturation: reply[6],
                    value: reply[7],
                })
            }
            Self::Via => {
                let [effect, _] = via_value(port, via_rgb::EFFECT)?;
                let [speed, _] = via_value(port, via_rgb::SPEED)?;
                let [hue, saturation] = via_value(port, via_rgb::COLOUR)?;
                let [value, _] = via_value(port, via_rgb::BRIGHTNESS)?;
                Ok(Light {
                    effect: from_via_effect(effect),
                    speed,
                    hue,
                    saturation,
                    value,
                })
            }
        }
    }

    /// Zmienia tylko pamięć roboczą, więc odłączenie zasilania cofa zmianę.
    fn set(self, port: &mut dyn Port, light: Light) -> Result<(), Error> {
        match self {
            Self::Vial => {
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
                ]))?;
            }
            Self::Via => {
                for (id, value) in [
                    (via_rgb::EFFECT, [to_via_effect(light.effect), 0]),
                    (via_rgb::SPEED, [light.speed, 0]),
                    (via_rgb::COLOUR, [light.hue, light.saturation]),
                    (via_rgb::BRIGHTNESS, [light.value, 0]),
                ] {
                    let [first, second] = value;
                    let packet = [SET_LIGHTING, via_rgb::CHANNEL, id, first, second];
                    port.exchange(request(&packet))?;
                }
            }
        }
        Ok(())
    }

    /// Efekt, na którym widać kolory wysyłane przez program.
    fn live_effect(self) -> u16 {
        match self {
            Self::Vial => vial_rgb::DIRECT,
            Self::Via => vial_rgb::SOLID,
        }
    }

    /// Zapisuje na stałe to, co jest w pamięci roboczej.
    fn save(self, port: &mut dyn Port) -> Result<(), Error> {
        let packet = match self {
            Self::Vial => request(&[SAVE_LIGHTING]),
            Self::Via => request(&[SAVE_LIGHTING, via_rgb::CHANNEL]),
        };
        port.exchange(packet).map(drop)
    }

    /// Najjaśniejsza wartość dozwolona przez firmware.
    fn brightest(self, port: &mut dyn Port) -> Result<u8, Error> {
        if self == Self::Via {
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
        match self {
            Self::Vial => vial_effects(port),
            Self::Via => Ok((0..via_rgb::EFFECTS as u8).map(from_via_effect).collect()),
        }
    }
}

fn via_value(port: &mut dyn Port, id: u8) -> Result<[u8; 2], Error> {
    let reply = port.exchange(request(&[GET_LIGHTING, via_rgb::CHANNEL, id]))?;
    Ok([reply[3], reply[4]])
}

/// Vial wstawia tryb sterowania na żywo między wyłączony a stały kolor.
fn from_via_effect(effect: u8) -> u16 {
    u16::from(effect) + u16::from(effect > 0)
}

fn to_via_effect(effect: u16) -> u8 {
    effect.saturating_sub(1) as u8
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
                label: effect_name(effect)?,
            })
        })
        .collect();
    let light = match taken {
        Some(light) => light,
        None => firmware.light(port)?,
    };
    let percent = u32::from(light.value) * 100 / u32::from(brightest);
    Ok(Settings::new(Storage::Device, Origin::Device)
        .with(
            Setting::Effect,
            Input::choice(light.effect.into(), &options),
        )
        .with(
            Setting::Brightness,
            Input::range(percent, 0..=100, 5, Unit::Percent),
        )
        .with(
            Setting::Speed,
            Input::range(
                u32::from(light.speed) * 100 / 255,
                0..=100,
                5,
                Unit::Percent,
            ),
        )
        .with(
            Setting::Colour(1),
            Input::Colour(colour(light.hue, light.saturation)),
        ))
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
    firmware.save(port)?;
    // Barwa i procenty mają w firmware mniejszą dokładność niż w panelu,
    // dlatego porównujemy wartości wysłane, a nie wyświetlane.
    if !firmware.light(port)?.matches(light) {
        return Err(Error::NotConfirmed);
    }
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
            assert_eq!(request[1], via_rgb::CHANNEL);
            let mut reply = request;
            let value = &mut self.values[usize::from(request[2])];
            match request[0] {
                GET_LIGHTING => reply[3..5].copy_from_slice(value),
                SET_LIGHTING => {
                    value.copy_from_slice(&request[3..5]);
                    if request[2] == via_rgb::BRIGHTNESS {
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
        assert_eq!(keyboard.values[usize::from(via_rgb::EFFECT)][0], 0);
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
