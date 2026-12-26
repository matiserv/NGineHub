//! Światła zapisane przez wersje sprzed wspólnego katalogu efektów.
//! Przechodzą raz z `hyperngine.ini` do `lights.json`.

use std::collections::BTreeMap;

use ngine_core::config::{Effect, Lighting, Rgb, Tint};
use ngine_core::lights::{Look, Spot};

use crate::devices::{Kind, Model};

/// Linie z dawnego pliku, w niezmienionej postaci. Zostają w nim, dopóki
/// urządzenie się nie pojawi, bo dopiero wtedy znamy jego identyfikator.
pub type OldLights = BTreeMap<String, String>;

pub const KEYS: [&str; 9] = [
    "mode",
    "brightness",
    "speed",
    "color",
    "background",
    "zones",
    "tint",
    "zone_color",
    "zone_levels",
];

/// `None`, gdy urządzenie świeciło samo.
pub fn look(old: &OldLights, model: &Model) -> Option<Look> {
    let lights = model.lights.as_ref()?;
    let text = |key: &str| old.get(key).map_or("", String::as_str);
    let effect = match text("mode") {
        "solid" => Effect::Solid,
        "breathe" => Effect::Breathe,
        "wave" => Effect::Wave,
        "desk" => Effect::Desk,
        "off" => Effect::Off,
        _ => return None,
    };
    let share = |key: &str, usual: f32| {
        let value = text(key).parse().ok();
        value.filter(|v| (0.0..=1.0).contains(v)).unwrap_or(usual)
    };
    let color = |key: &str, usual: Rgb| parse_color(text(key)).unwrap_or(usual);
    let mut lighting = Lighting {
        effect,
        brightness: share("brightness", 1.0),
        speed: share("speed", 0.4),
        color: color("color", Rgb(255, 0, 0)),
        accent: color("zone_color", Rgb(0, 140, 255)),
        background: color("background", Rgb::default()),
        tint: match text("tint") {
            "dual" => Tint::Dual,
            "gradient" => Tint::Gradient,
            _ => Tint::Original,
        },
        ..Default::default()
    };
    if !lights.color {
        // Czerwone diody pomijały kolory. Teraz liczy się natężenie barwy.
        lighting.color = Rgb(255, 0, 0);
        lighting.accent = lighting.color;
        lighting.background = Rgb::default();
        lighting.tint = Tint::Original;
    }
    let mut look = Look {
        lighting,
        ..Default::default()
    };
    if text("zones") == "true" {
        split(&mut look, levels(text("zone_levels")), model);
    }
    Some(look)
}

/// Dawne dwie strefy. Stałe światło przenosimy dokładnie, a ruchomy efekt
/// dostaje przejście między oboma kolorami.
fn split(look: &mut Look, levels: [f32; 2], model: &Model) {
    let across = matches!(model.kind, Kind::Keyboard | Kind::Mousepad);
    let second = |spot: &Spot| (if across { spot.x } else { spot.y }) >= 0.5;
    let lights = model.lights.iter();
    let zones: Vec<bool> = lights.flat_map(|l| l.spots().map(second)).collect();
    if !(zones.contains(&true) && zones.contains(&false)) {
        return;
    }
    let light = &mut look.lighting;
    if light.effect == Effect::Solid && light.tint == Tint::Original {
        let colors = [light.color.scale(levels[0]), light.accent.scale(levels[1])];
        let painted = zones.iter().map(|second| colors[usize::from(*second)]);
        look.zones = (0..).zip(painted).collect();
        return;
    }
    light.brightness *= levels[0].max(levels[1]);
    if light.tint == Tint::Original && light.color != light.accent {
        light.tint = Tint::Gradient;
    }
}

fn levels(text: &str) -> [f32; 2] {
    let level = |text: &str| text.trim().parse::<u8>().ok().filter(|v| *v <= 100);
    let pair = text.split_once(',');
    match pair.map(|(first, second)| (level(first), level(second))) {
        Some((Some(first), Some(second))) => [first, second].map(|v| f32::from(v) / 100.0),
        _ => [1.0; 2],
    }
}

fn parse_color(text: &str) -> Option<Rgb> {
    let value = u32::from_str_radix(text, 16).ok()?;
    let [0, r, g, b] = value.to_be_bytes() else {
        return None;
    };
    (text.len() == 6).then_some(Rgb(r, g, b))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::protocol::named;

    fn moved(name: &str, lines: &[(&str, &str)]) -> Option<Look> {
        let owned = |(key, value): &(&str, &str)| (key.to_string(), value.to_string());
        look(&lines.iter().map(owned).collect(), named(name))
    }

    #[test]
    fn every_old_mode_has_its_effect_and_factory_light_stays_factory() {
        for (mode, effect) in [
            ("solid", Effect::Solid),
            ("breathe", Effect::Breathe),
            ("wave", Effect::Wave),
            ("desk", Effect::Desk),
            ("off", Effect::Off),
        ] {
            let lines = [("mode", mode), ("speed", "0.63")];
            let light = moved("Pulsefire Haste 2", &lines).unwrap().lighting;
            assert_eq!((light.effect, light.speed), (effect, 0.63));
            assert_eq!(light.color, Rgb(255, 0, 0));
        }
        for mode in ["device", "disco", ""] {
            assert_eq!(moved("Pulsefire Haste 2", &[("mode", mode)]), None);
        }
        assert_eq!(moved("SoloCast", &[("mode", "solid")]), None);
    }

    #[test]
    fn colors_and_tint_survive_and_damaged_values_become_usual() {
        let lines = [
            ("mode", "breathe"),
            ("brightness", "7"),
            ("color", "123456"),
            ("background", "1234567"),
            ("zone_color", "00ff00"),
            ("tint", "dual"),
        ];
        let light = moved("DuoCast", &lines).unwrap().lighting;
        assert_eq!((light.brightness, light.speed), (1.0, 0.4));
        assert_eq!(light.color, Rgb(0x12, 0x34, 0x56));
        assert_eq!(light.background, Rgb::default());
        assert_eq!((light.accent, light.tint), (Rgb(0, 255, 0), Tint::Dual));
    }

    #[test]
    fn two_still_zones_become_painted_lights_in_report_order() {
        let zones = [
            ("mode", "solid"),
            ("zones", "true"),
            ("color", "0000ff"),
            ("zone_levels", "25,75"),
        ];
        // W QuadCast 2 pierwsza jest strefa dolna, czyli dawna druga.
        let red = moved("QuadCast 2", &zones).unwrap();
        assert_eq!(red.zones[&0], Rgb(191, 0, 0));
        assert_eq!(red.zones[&1], Rgb(64, 0, 0));
        let single = moved("Pulsefire Haste 2", &zones).unwrap();
        assert!(single.zones.is_empty());
    }

    #[test]
    fn moving_zones_become_a_gradient_at_the_brighter_level() {
        let zones = [
            ("mode", "wave"),
            ("zones", "true"),
            ("brightness", "0.5"),
            ("zone_levels", "20,50"),
        ];
        let look = moved("QuadCast 2 S", &zones).unwrap();
        assert!(look.zones.is_empty());
        assert_eq!(look.lighting.tint, Tint::Gradient);
        assert_eq!(look.lighting.brightness, 0.25);
    }
}
