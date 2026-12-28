//! Światła urządzeń HID++ w języku wspólnego katalogu efektów: gdzie leżą
//! strefy i jak przenieść wygląd zapisany przez starsze wydania.

use std::collections::BTreeMap;

use ngine_core::adapters::UsbInstance;
use ngine_core::config::{Effect as Pattern, Lighting, Palette, Rgb, Tint};
use ngine_core::device::LightZone;
use ngine_core::layout::Element;
use ngine_core::lights::{self, Board, Look, Looks, Shape, Spot};
use serde::{Deserialize, Serialize};

use crate::gadget::{Effect, Gadget, GadgetSettings, Kind};
use crate::{VENDOR, lamps};

/// Miejsca stref z funkcji `0x8070` i `0x8071`.
mod place {
    pub const PRIMARY: u16 = 1;
    pub const LOGO: u16 = 2;
    pub const LEFT: u16 = 3;
    pub const RIGHT: u16 = 4;
}

/// W tych myszach główna strefa to rolka. W innych bywa wskaźnikiem DPI.
const WHEEL_IS_LIT: [&str; 2] = ["G403", "G703"];

/// Klawiatury bez bloku cyfr, po nazwie z katalogu.
const SMALL_KEYBOARDS: [&str; 3] = ["TKL", "G410", "G PRO"];

/// Rodzaj urządzenia na mapie biurka i w kluczu zapisanego wyglądu.
pub fn element(kind: Kind) -> Option<Element> {
    Some(match kind {
        Kind::Keyboard => Element::Keyboard,
        Kind::Mouse => Element::Mouse,
        Kind::Headset => Element::Headset,
        Kind::Speaker => Element::Speakers,
        Kind::Wheel | Kind::Other => return None,
    })
}

/// Diody, do których program może wysyłać kolory.
pub fn shape(gadget: &Gadget) -> Option<(Element, Shape)> {
    let element = element(gadget.kind).filter(|_| gadget.software_rgb())?;
    let shape = if gadget.has_key_lights() {
        let full = gadget.lamps.iter().any(|lamp| lamps::is_keypad(*lamp));
        Shape::Keys { full }
    } else {
        zones(element, gadget)
    };
    Some((element, shape))
}

pub fn key(gadget: &Gadget) -> Option<String> {
    Some(lights::key(element(gadget.kind)?, &gadget.instance))
}

/// Klucze własnych wyglądów urządzeń za podłączonymi odbiornikami. Windows nie
/// pokazuje takich urządzeń, a uśpionego nie widzi nawet silnik.
pub fn behind_receivers(looks: &Looks, usb: &[UsbInstance]) -> Vec<String> {
    let plugged = |key: &str| {
        let instance = key.split_once('/').map(|(_, instance)| instance);
        // Za dwukropkiem stoi miejsce w odbiorniku. Na kablu go nie ma.
        let receiver = instance.and_then(|instance| instance.split_once(':'));
        receiver.is_some_and(|(id, _)| {
            let mut ours = usb.iter().filter(|device| device.vid == VENDOR);
            ours.any(|device| device.id.eq_ignore_ascii_case(id))
        })
    };
    let ours = looks.iter().filter(|(_, look)| look.is_ours());
    ours.map(|(key, _)| key)
        .filter(|key| plugged(key))
        .cloned()
        .collect()
}

/// Gdy znane miejsca się powtarzają albo któregoś brakuje, strefy tworzą linię.
fn zones(element: Element, gadget: &Gadget) -> Shape {
    let places = &gadget.zones;
    let named = |spot: Spot, place: u16| match zone_name(element, gadget, place) {
        Some(name) => spot.named(name),
        None => spot,
    };
    let known: Option<Vec<_>> = places.iter().map(|at| position(element, *at)).collect();
    let apart = |spots: &Vec<(f32, f32)>| {
        let repeated = |n: usize| spots[..n].contains(&spots[n]);
        spots.len() > 1 && !(0..spots.len()).any(repeated)
    };
    if let Some(spots) = known.filter(apart) {
        let spots = spots.into_iter().zip(places);
        return Shape::zones(spots.map(|((x, y), at)| named(Spot::new(x, y), *at)));
    }
    let line = Shape::line(element, places.len());
    let spots = line.spots().iter().zip(places);
    let spots = spots.map(|(spot, at)| named(*spot, *at));
    if element == Element::Keyboard {
        // Wzór ma na niej tę samą skalę co pod osobnymi klawiszami.
        let small = SMALL_KEYBOARDS
            .iter()
            .any(|name| gadget.name.contains(name));
        let size = if small {
            Board::TENKEYLESS
        } else {
            Board::FULL
        };
        return Shape::board(size, spots);
    }
    Shape::zones(spots)
}

fn zone_name(element: Element, gadget: &Gadget, place: u16) -> Option<LightZone> {
    let lights_wheel = || WHEEL_IS_LIT.iter().any(|model| gadget.name.contains(model));
    match place {
        place::LOGO => Some(LightZone::Logo),
        place::LEFT => Some(LightZone::Left),
        place::RIGHT => Some(LightZone::Right),
        place::PRIMARY if element == Element::Mouse && lights_wheel() => Some(LightZone::Wheel),
        _ => None,
    }
}

fn position(element: Element, place: u16) -> Option<(f32, f32)> {
    Some(match (element, place) {
        (Element::Mouse, place::PRIMARY) => (0.5, 0.2),
        (Element::Mouse, place::LOGO) => (0.5, 0.8),
        (Element::Headset, place::PRIMARY) => (0.5, 0.75),
        (Element::Headset, place::LOGO) => (0.5, 0.35),
        (Element::Mouse | Element::Headset | Element::Speakers, place::LEFT) => (0.2, 0.5),
        (Element::Mouse | Element::Headset | Element::Speakers, place::RIGHT) => (0.8, 0.5),
        _ => return None,
    })
}

/// Światła sprzed wspólnego katalogu efektów. Czekają w pliku ustawień, aż
/// urządzenie się podłączy, i wtedy znikają.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct OldLights {
    #[serde(skip_serializing_if = "Option::is_none")]
    background: Option<Rgb>,
    #[serde(skip_serializing_if = "Option::is_none")]
    tint: Option<Tint>,
    #[serde(skip_serializing_if = "Option::is_none")]
    secondary: Option<Rgb>,
    #[serde(skip_serializing_if = "Option::is_none")]
    colors: Option<OldColors>,
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
struct OldColors {
    base: Rgb,
    /// Numery lamp jako tekst, bo `serde(flatten)` nie czyta kluczy liczbowych.
    keys: BTreeMap<String, Rgb>,
}

impl GadgetSettings {
    /// Czy to urządzenie ma jeszcze światła w dawnym zapisie.
    pub fn has_old_lights(&self, gadget: &Gadget) -> bool {
        gadget.software_rgb() && (self.light.is_some() || self.old_lights != OldLights::default())
    }

    pub fn forget_old_lights(&mut self) {
        self.light = None;
        self.old_lights = OldLights::default();
    }

    /// Dawny wygląd. `None`, gdy program nie sterował światłami.
    pub fn old_look(&self) -> Option<Look> {
        let old = &self.old_lights;
        if !self.managed || (self.light.is_none() && old.colors.is_none()) {
            return None;
        }
        let light = self.light.unwrap_or_default();
        let mut lighting = Lighting {
            effect: Pattern::Solid,
            tint: old.tint.unwrap_or_default(),
            color: light.color,
            accent: old.secondary.unwrap_or(Rgb(40, 100, 255)),
            background: old.background.unwrap_or_default(),
            ..Default::default()
        };
        let mut keys = BTreeMap::new();
        if let Some(colors) = &old.colors {
            lighting.color = colors.base;
            keys.extend(colors.keys.iter().filter_map(|(lamp, color)| {
                let lamp = lamp.parse().ok().filter(|lamp| *lamp <= 0xff)?;
                Some((lamps::source(lamp), *color))
            }));
        } else {
            lighting.brightness = f32::from(light.level.clamp(1, 100)) / 100.0;
            let seconds = f32::from(light.period.max(1)) / 1000.0;
            match light.effect {
                Effect::Off => lighting.effect = Pattern::Off,
                Effect::Solid => {}
                Effect::Breathe => {
                    lighting.effect = Pattern::Breathe;
                    lighting.speed = speed(1.0 / seconds);
                }
                Effect::Cycle => {
                    lighting.effect = Pattern::Cycle;
                    // Wspólna zmiana kolorów robi pół obrotu na cykl.
                    lighting.speed = speed(2.0 / seconds);
                    if lighting.tint == Tint::Original {
                        lighting.palette = Palette::Rainbow;
                    }
                }
            }
        }
        Some(Look {
            lighting,
            keys,
            ..Default::default()
        })
    }
}

/// Tempo ze wspólnego suwaka dla tylu cykli na sekundę.
fn speed(cycles: f32) -> f32 {
    ngine_core::tempo::from_turns(cycles)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::gadget::Light;

    fn gadget(kind: Kind, name: &str, zones: &[u16]) -> Gadget {
        Gadget {
            kind,
            name: name.into(),
            zones: zones.to_vec(),
            effects: vec![Effect::Solid],
            volatile_rgb: true,
            ..Default::default()
        }
    }

    fn spots(gadget: &Gadget) -> Vec<Spot> {
        match shape(gadget) {
            Some((_, Shape::Zones(spots))) => spots.to_vec(),
            other => panic!("{other:?}"),
        }
    }

    #[test]
    fn only_an_own_look_behind_a_plugged_receiver_calls_for_the_engine() {
        let usb = |vid: u16, id: &str| UsbInstance {
            vid,
            pid: 0xc539,
            id: id.into(),
        };
        let own = Look {
            lighting: Lighting {
                effect: Pattern::Solid,
                ..Default::default()
            },
            ..Default::default()
        };
        let mut left_alone = own.clone();
        left_alone.lighting.effect = Pattern::Device;
        let key = |instance: &str| lights::key(Element::Mouse, instance);
        let looks = Looks::from([
            (key("USB\\A:1"), own.clone()),
            (key("USB\\A:2"), left_alone),
            // Na kablu, odłączony odbiornik i sprzęt innej marki.
            (key("USB\\A"), own.clone()),
            (key("USB\\B:1"), own.clone()),
            (key("USB\\C:1"), own),
        ]);
        let plugged = [usb(VENDOR, "USB\\A"), usb(0x1234, "USB\\C")];
        assert_eq!(behind_receivers(&looks, &plugged), [key("USB\\A:1")]);
        assert!(behind_receivers(&looks, &[]).is_empty());
        assert!(behind_receivers(&Looks::new(), &plugged).is_empty());
    }

    #[test]
    fn known_zones_lie_where_the_device_says() {
        let names = |gadget: &Gadget| -> Vec<_> {
            let spots = spots(gadget);
            spots.iter().map(|spot| (spot.y, spot.name)).collect()
        };
        let mouse = gadget(Kind::Mouse, "Logitech G703", &[1, 2]);
        let expected = [(0.2, Some(LightZone::Wheel)), (0.8, Some(LightZone::Logo))];
        assert_eq!(names(&mouse), expected);
        let hero = gadget(Kind::Mouse, "Logitech G502 HERO", &[1, 2]);
        assert_eq!(names(&hero)[0], (0.2, None));
        // Powtórzone i nieznane miejsca nie mogą na siebie zachodzić.
        for zones in [&[1, 1, 2][..], &[0, 9, 1]] {
            let spots = spots(&gadget(Kind::Mouse, "", zones));
            assert_eq!(spots.len(), 3);
            assert!(spots[0].y < spots[1].y && spots[1].y < spots[2].y);
        }
    }

    #[test]
    fn a_keyboard_with_key_lights_knows_whether_it_has_a_keypad() {
        let mut board = gadget(Kind::Keyboard, "", &[1]);
        board.lamps = vec![4, 5, 6];
        let keys = |full| Some((Element::Keyboard, Shape::Keys { full }));
        assert_eq!(shape(&board), keys(false));
        board.lamps.push(0x59);
        assert_eq!(shape(&board), keys(true));
        // Bez świateł pod klawiszami zostają strefy w skali całej klawiatury.
        let mut plain = gadget(Kind::Keyboard, "Logitech G410", &[1]);
        let size = |board: &Gadget| match shape(board) {
            Some((_, Shape::Board { size, spots })) if spots.len() == 1 => size,
            other => panic!("{other:?}"),
        };
        assert_eq!(size(&plain), Board::TENKEYLESS);
        plain.name = "Logitech G213 Prodigy".into();
        assert_eq!(size(&plain), Board::FULL);
        // Mysz numeruje tą samą funkcją swoje diody, a nie klawisze.
        board.kind = Kind::Mouse;
        assert_eq!(spots(&board).len(), 1);
        board.volatile_rgb = false;
        assert_eq!(shape(&board), None);
    }

    #[test]
    fn painted_keys_from_an_older_release_become_a_shared_look() {
        let old = r#"{"managed":true,"tint":"gradient","secondary":[0,0,9],
            "colors":{"base":[9,0,0],"keys":{"4":[1,2,3],"101":[4,5,6],"513":[7,7,7]}}}"#;
        let mut settings: GadgetSettings = serde_json::from_str(old).unwrap();
        let text = serde_json::to_string(&settings).unwrap();
        assert_eq!(
            serde_json::from_str::<GadgetSettings>(&text).unwrap(),
            settings
        );
        let look = settings.old_look().unwrap();
        assert_eq!(look.lighting.effect, Pattern::Solid);
        assert_eq!(look.lighting.tint, Tint::Gradient);
        assert_eq!(look.lighting.color, Rgb(9, 0, 0));
        assert_eq!(look.lighting.accent, Rgb(0, 0, 9));
        let keys = [(4, Rgb(1, 2, 3)), (240, Rgb(4, 5, 6))];
        assert_eq!(look.keys, keys.into());

        let mouse = gadget(Kind::Mouse, "", &[1]);
        assert!(settings.has_old_lights(&mouse));
        settings.forget_old_lights();
        assert!(!settings.has_old_lights(&mouse) && settings.old_look().is_none());
        assert!(!serde_json::to_string(&settings).unwrap().contains("colors"));
    }

    #[test]
    fn an_old_effect_keeps_its_tempo_brightness_and_colours() {
        let settings = |effect, managed| GadgetSettings {
            managed,
            light: Some(Light {
                effect,
                color: Rgb(1, 2, 3),
                period: 4000,
                level: 50,
            }),
            ..Default::default()
        };
        let breathe = settings(Effect::Breathe, true).old_look().unwrap().lighting;
        assert_eq!(
            (breathe.effect, breathe.brightness),
            (Pattern::Breathe, 0.5)
        );
        assert_eq!(breathe.color, Rgb(1, 2, 3));
        assert!((ngine_core::tempo::turns(breathe.speed) - 0.25).abs() < 1e-6);
        let cycle = settings(Effect::Cycle, true).old_look().unwrap().lighting;
        assert_eq!(
            (cycle.effect, cycle.palette),
            (Pattern::Cycle, Palette::Rainbow)
        );
        assert_eq!(settings(Effect::Solid, false).old_look(), None);
    }
}
