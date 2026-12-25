//! Efekty klawiatur. Każdy efekt pamięta własne kolory i tempo.

use ngine_core::{
    config::Rgb,
    device::{Error, Setting, Settings},
    protocols::effects::{Effect, Effects, Look, Paint},
    t,
};

use crate::protocols::{
    command::{Change, EFFECT_PART, Question},
    link::{Link, Reply},
};

#[derive(Clone, Copy)]
pub enum Lighting {
    None,
    /// Klawiatura podaje pełny opis efektu, więc zmieniamy w nim tylko to,
    /// o co prosi użytkownik. Drugi kolor i tło zostają.
    Stored,
    /// Klawiatura podaje sam numer efektu.
    Blind {
        /// Od najwolniejszego.
        speeds: [u8; 3],
        /// Fale i piasek wysyła się w kilku częściach.
        parts: bool,
    },
}

mod code {
    pub const STATIC: u8 = 0;
    pub const BREATHING: u8 = 1;
    pub const CYCLE: u8 = 2;
    pub const REACTIVE: u8 = 3;
    pub const WAVE: u8 = 4;
    pub const RIPPLE: u8 = 5;
    pub const STARS: u8 = 6;
    pub const QUICKSAND: u8 = 7;
    pub const CURRENT: u8 = 8;
    pub const RAIN: u8 = 9;
}

const LIST: &[Effect] = &[
    Effect::still(code::STATIC, || t!("device.light.static")).painted(Paint::Chosen(1)),
    Effect::moving(code::BREATHING, || t!("device.light.breathing")).painted(Paint::ChosenOrOwn),
    Effect::moving(code::CYCLE, || t!("device.light.spectrum")),
    Effect::moving(code::REACTIVE, || t!("device.light.press_on")).painted(Paint::ChosenOrOwn),
    Effect::moving(code::WAVE, || t!("device.light.rainbow")),
    Effect::moving(code::RIPPLE, || t!("device.light.ripples")),
    Effect::moving(code::STARS, || t!("device.light.stars")).painted(Paint::ChosenOrOwn),
    Effect::moving(code::QUICKSAND, || t!("asus.light.quicksand")),
    Effect::moving(code::CURRENT, || t!("asus.light.current")).painted(Paint::ChosenOrOwn),
    Effect::moving(code::RAIN, || t!("device.light.rain")).painted(Paint::ChosenOrOwn),
];
static STORED: Effects = Effects {
    list: LIST,
    brightness: 0..=100,
    speed: 1..=5,
};
static BLIND: Effects = Effects {
    list: LIST,
    brightness: 0..=100,
    speed: 1..=3,
};

/// Opis efektu w pierwszej wysyłanej części.
mod field {
    pub const SPEED: usize = 0;
    pub const BRIGHTNESS: usize = 1;
    pub const COLOUR_MODE: usize = 2;
    pub const WIDTH: usize = 4;
    pub const COLOUR: usize = 5;
}
const RANDOM: u8 = 1;
/// Pierwszy bajt danych w odpowiedzi.
const DATA: usize = 4;

type Part = [u8; EFFECT_PART];

/// Mniejsza wartość to szybszy ruch. Efekt bez tempa nie ma tabeli.
fn stored_speeds(effect: u8) -> Option<[u8; 5]> {
    Some(match effect {
        code::BREATHING => [42, 36, 30, 23, 15],
        code::CYCLE => [62, 46, 31, 25, 18],
        code::REACTIVE => [22, 19, 15, 11, 8],
        code::WAVE => [85, 74, 62, 48, 35],
        code::RIPPLE => [120, 107, 100, 90, 80],
        code::STARS => [25, 20, 15, 12, 10],
        code::QUICKSAND => [20, 18, 15, 12, 10],
        code::CURRENT => [14, 12, 10, 7, 4],
        code::RAIN => [27, 23, 20, 17, 14],
        _ => return None,
    })
}

fn level(speeds: [u8; 5], value: u8) -> u32 {
    (1..)
        .zip(speeds)
        .min_by_key(|(_, speed)| speed.abs_diff(value))
        .map_or(1, |(level, _)| level)
}

/// Fale mają do siedmiu kolorów i nie mieszczą się w jednym raporcie.
fn part_count(effect: u8) -> u8 {
    match effect {
        code::WAVE | code::RIPPLE => 3,
        code::QUICKSAND => 2,
        _ => 1,
    }
}

fn has_colour(effect: &Effect, look: &Look) -> bool {
    match effect.paint {
        Paint::Chosen(_) => true,
        Paint::ChosenOrOwn => !look.own_colours,
        Paint::Own | Paint::ListedOrOwn(_) => false,
    }
}

impl Lighting {
    fn effects(self) -> Option<&'static Effects> {
        match self {
            Self::None => None,
            Self::Stored => Some(&STORED),
            Self::Blind { .. } => Some(&BLIND),
        }
    }

    pub fn describe(
        self,
        settings: Settings,
        link: &mut Link,
        identity: &Reply,
        shown: Option<&Settings>,
    ) -> Result<Settings, Error> {
        let effect = identity[9];
        Ok(match self {
            Self::None => settings,
            Self::Stored => {
                let look = match STORED.find(effect) {
                    Some(_) => stored_look(link, effect)?,
                    None => Some(STORED.usual(effect)),
                };
                match look {
                    Some(look) => STORED.describe(settings, &look),
                    None => settings,
                }
            }
            Self::Blind { .. } => {
                let look = Look {
                    effect,
                    ..shown.map_or_else(|| BLIND.usual(effect), |shown| BLIND.look(shown))
                };
                with_unknown_values(BLIND.describe(settings, &look))
            }
        })
    }

    pub fn reshape(self, changed: Setting, draft: Settings) -> Settings {
        match self.effects() {
            Some(effects) => effects.reshape(changed, draft),
            None => draft,
        }
    }

    pub fn apply(self, link: &mut Link, after: &Settings) -> Result<(), Error> {
        let Some(effects) = self.effects() else {
            return Ok(());
        };
        let look = effects.look(after);
        // Bajtów nieznanego efektu nie umiemy odtworzyć.
        let effect = effects.find(look.effect).ok_or(Error::UnexpectedReply)?;
        let parts = match self {
            Self::Blind { speeds, parts } => blind_parts(effect, &look, speeds, parts),
            Self::None | Self::Stored => stored_parts(link, effect, &look)?,
        };
        if send(link, effect.code, &parts).is_ok() {
            return Ok(());
        }
        // Odbiornik Omni potrafi odrzucić ostatnią część. Pomaga jedno
        // powtórzenie całości.
        const PAUSE: std::time::Duration = std::time::Duration::from_millis(300);
        link.port.pause(PAUSE);
        send(link, effect.code, &parts)
    }
}

/// Części mają numery malejące do zera.
fn send(link: &mut Link, effect: u8, parts: &[Part]) -> Result<(), Error> {
    for (part, data) in (0..parts.len() as u8).rev().zip(parts) {
        link.change(Change::KeyboardEffect {
            effect,
            part,
            data: *data,
        })?;
    }
    Ok(())
}

fn read_part(link: &mut Link, effect: u8, part: u8) -> Result<Option<Part>, Error> {
    let reply = link.ask_if_known(Question::KeyboardEffect { effect, part })?;
    Ok(reply.map(|reply| std::array::from_fn(|index| reply[DATA + index])))
}

fn stored_look(link: &mut Link, effect: u8) -> Result<Option<Look>, Error> {
    let Some(data) = read_part(link, effect, part_count(effect) - 1)? else {
        return Ok(None);
    };
    let mut look = STORED.usual(effect);
    look.brightness = data[field::BRIGHTNESS].into();
    look.own_colours = data[field::COLOUR_MODE] & 0x0f == RANDOM;
    if let Some(speeds) = stored_speeds(effect) {
        look.speed = level(speeds, data[field::SPEED]);
    }
    look.colours[0] = Rgb(
        data[field::COLOUR],
        data[field::COLOUR + 1],
        data[field::COLOUR + 2],
    );
    Ok(Some(look))
}

/// Opis z klawiatury z podmienionymi wartościami z panelu.
fn stored_parts(link: &mut Link, effect: &Effect, look: &Look) -> Result<Vec<Part>, Error> {
    let mut parts = Vec::new();
    for part in (0..part_count(effect.code)).rev() {
        let data = read_part(link, effect.code, part)?;
        parts.push(data.ok_or(Error::UnexpectedReply)?);
    }
    let first = &mut parts[0];
    first[field::BRIGHTNESS] = look.brightness as u8;
    if let Some(speeds) = stored_speeds(effect.code)
        && level(speeds, first[field::SPEED]) != look.speed
    {
        first[field::SPEED] = speeds[look.speed as usize - 1];
    }
    if matches!(effect.paint, Paint::ChosenOrOwn) {
        let mode = &mut first[field::COLOUR_MODE];
        *mode = (*mode & 0xf0) | u8::from(look.own_colours);
    }
    if has_colour(effect, look) {
        set_colour(first, look.colours[0]);
    }
    Ok(parts)
}

fn set_colour(part: &mut Part, Rgb(red, green, blue): Rgb) {
    part[field::COLOUR..field::COLOUR + 3].copy_from_slice(&[red, green, blue]);
}

/// Ramka z G-Helpera. Efekty bez wyboru koloru dostają barwy klawiatury.
fn blind_parts(effect: &Effect, look: &Look, speeds: [u8; 3], in_parts: bool) -> Vec<Part> {
    const USUAL_WIDTH: u8 = 2;
    let mut first = [0; EFFECT_PART];
    first[field::SPEED] = speeds[look.speed as usize - 1];
    first[field::BRIGHTNESS] = look.brightness as u8;
    first[field::WIDTH] = USUAL_WIDTH;
    if has_colour(effect, look) {
        set_colour(&mut first, look.colours[0]);
    } else {
        first[field::COLOUR_MODE] = RANDOM;
    }
    let count = if in_parts { part_count(effect.code) } else { 1 };
    let mut parts = vec![[0; EFFECT_PART]; count.into()];
    parts[0] = first;
    parts
}

fn with_unknown_values(mut settings: Settings) -> Settings {
    let unknown = [
        Setting::Brightness,
        Setting::Speed,
        Setting::RandomColour,
        Setting::Colour(1),
    ];
    settings.not_reported = unknown
        .into_iter()
        .filter(|setting| settings.value(*setting).is_some())
        .collect();
    settings
}
