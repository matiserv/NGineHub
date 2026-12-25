//! Podświetlenie zapisane w urządzeniu, które świeci bez programu.

use ngine_core::config::Rgb;
use ngine_core::device::{Choice, Input, Setting, Settings, Unit, Value};
use ngine_core::t;

use super::Notes;

/// Dopóki nic nie zapisano z programu, efekt pozostaje nieznany.
const UNKNOWN: u32 = u32::MAX;
const FACTORY_COLOUR: Rgb = Rgb(255, 0, 0);

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Effect {
    Off,
    Static,
    Breathing,
    Spectrum,
}

impl Effect {
    const ALL: [Self; 4] = [Self::Off, Self::Static, Self::Breathing, Self::Spectrum];

    fn from_value(value: u32) -> Option<Self> {
        Self::ALL.into_iter().find(|effect| *effect as u32 == value)
    }

    fn label(self) -> &'static str {
        match self {
            Self::Off => t!("device.light.off"),
            Self::Static => t!("device.light.static"),
            Self::Breathing => t!("device.light.breathing"),
            Self::Spectrum => t!("device.light.spectrum"),
        }
    }
}

/// Z ilu klatek składa się jeden obieg animacji.
#[derive(Clone, Copy, Debug)]
pub struct Loop {
    pub breathing: usize,
    pub spectrum: usize,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Light {
    pub effect: Effect,
    pub colour: Rgb,
    /// W procentach.
    pub brightness: u8,
}

/// Efekty, które umie zapisać dane urządzenie.
pub const STILL: &[Effect] = &[Effect::Off, Effect::Static];
pub const ANIMATED: &[Effect] = &Effect::ALL;

/// Karta podświetlenia. Żadne z tych urządzeń nie podaje zapisanego efektu,
/// więc pokazujemy ostatni zapis z programu.
pub fn describe(shown: Settings, notes: &Notes, effects: &[Effect]) -> Settings {
    let brightness = notes.number(Setting::Brightness).unwrap_or(100);
    let mut shown = with_brightness(shown, notes, effects, brightness);
    shown.not_reported.push(Setting::Brightness);
    shown
}

/// Karta dla urządzenia, które samo podaje jasność w procentach.
pub fn with_brightness(
    shown: Settings,
    notes: &Notes,
    effects: &[Effect],
    brightness: u32,
) -> Settings {
    let options: Vec<_> = effects
        .iter()
        .map(|effect| (*effect as u32, effect.label()))
        .collect();
    let effect = notes.number(Setting::Effect).unwrap_or(UNKNOWN);
    let colour = notes.colour(Setting::Colour(1)).unwrap_or(FACTORY_COLOUR);
    let mut shown = shown
        .with(
            Setting::Effect,
            Input::choice(effect, &Choice::list(&options)),
        )
        .with(Setting::Colour(1), Input::Colour(colour))
        .with(
            Setting::Brightness,
            Input::range(brightness, 0..=100, 1, Unit::Percent),
        );
    shown
        .not_reported
        .extend([Setting::Effect, Setting::Colour(1)]);
    shown
}

const SETTINGS: [Setting; 3] = [Setting::Effect, Setting::Brightness, Setting::Colour(1)];

impl Light {
    /// Światło wybrane w panelu. `None`, dopóki nikt nie wskazał efektu.
    pub fn chosen(settings: &Settings) -> Option<Self> {
        Some(Self {
            effect: Effect::from_value(settings.number(Setting::Effect)?)?,
            ..Self::still(settings)?
        })
    }

    /// Światło do zapisania. Sam wybór koloru oznacza stałe światło.
    pub fn changed(before: &Settings, after: &Settings) -> Option<Self> {
        let changed = after.changed_from(before);
        if !SETTINGS.iter().any(|setting| changed.contains(setting)) {
            return None;
        }
        Self::chosen(after).or_else(|| Self::still(after))
    }

    fn still(settings: &Settings) -> Option<Self> {
        Some(Self {
            effect: Effect::Static,
            colour: settings.colour(Setting::Colour(1))?,
            brightness: settings.number(Setting::Brightness)?.min(100) as u8,
        })
    }

    pub fn remember(self, notes: &mut Notes) {
        notes.keep(Setting::Effect, Value::Number(self.effect as u32));
        notes.keep(Setting::Colour(1), Value::Colour(self.colour));
        notes.keep(Setting::Brightness, Value::Number(self.brightness.into()));
    }

    /// Jasność w skali jednego bajtu.
    pub fn brightness_byte(self) -> u8 {
        (u16::from(self.brightness) * 255 / 100) as u8
    }

    /// Kolor już przyciemniony, dla urządzeń bez osobnej jasności.
    pub fn dimmed(self) -> Rgb {
        self.colour.scale(f32::from(self.brightness) / 100.)
    }

    /// Klatki jednego obiegu, w pełnej jasności.
    pub fn frames(self, length: Loop) -> Vec<Rgb> {
        let animate = |count: usize, colour: &dyn Fn(f32) -> Rgb| {
            (0..count)
                .map(|frame| colour(frame as f32 / count as f32))
                .collect()
        };
        match self.effect {
            Effect::Off => vec![Rgb::default()],
            Effect::Static => vec![self.colour],
            Effect::Breathing => animate(length.breathing, &|phase| {
                self.colour.scale((phase * std::f32::consts::PI).sin())
            }),
            Effect::Spectrum => animate(length.spectrum, &Rgb::hue),
        }
    }

    pub fn dimmed_frames(self, length: Loop) -> Vec<Rgb> {
        let level = f32::from(self.brightness) / 100.;
        let frames = self.frames(length).into_iter();
        frames.map(|colour| colour.scale(level)).collect()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use ngine_core::device::{Origin, Storage};

    fn sheet(notes: &Notes) -> Settings {
        let empty = Settings::new(Storage::Device, Origin::Device);
        describe(empty, notes, ANIMATED)
    }

    #[test]
    fn a_colour_alone_means_solid_light_and_later_reads_show_the_last_save() {
        let before = sheet(&Notes::default());
        assert_eq!(Light::chosen(&before), None);
        assert_eq!(Light::changed(&before, &before), None);
        let mut after = before.clone();
        after.set(Setting::Colour(1), Value::Colour(Rgb(1, 2, 3)));
        let light = Light::changed(&before, &after).unwrap();
        assert_eq!((light.effect, light.colour), (Effect::Static, Rgb(1, 2, 3)));
        let mut notes = Notes::default();
        light.remember(&mut notes);
        assert_eq!(Light::chosen(&sheet(&notes)), Some(light));
    }

    #[test]
    fn animations_loop_without_a_jump_and_brightness_scales_every_frame() {
        let light = Light {
            effect: Effect::Breathing,
            colour: Rgb(200, 100, 0),
            brightness: 50,
        };
        let length = Loop {
            breathing: 40,
            spectrum: 60,
        };
        let frames = light.dimmed_frames(length);
        assert_eq!(frames.len(), 40);
        assert_eq!(frames[0], Rgb(0, 0, 0));
        assert_eq!(frames[20], Rgb(100, 50, 0));
        let off = Light {
            effect: Effect::Off,
            ..light
        };
        assert_eq!(off.frames(length), [Rgb(0, 0, 0)]);
    }
}
