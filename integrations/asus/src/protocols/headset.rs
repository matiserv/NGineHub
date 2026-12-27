//! Słuchawki ASUS. Żadne źródło nie podaje polecenia trwałego zapisu, więc
//! panel obiecuje ustawienia tylko do odłączenia zasilania.

pub(crate) mod delta_s;
mod first;
pub(crate) mod legacy;
mod newer;
#[cfg(test)]
mod tests;

pub use first::First;
pub use newer::{Battery, Newer, NewerLight};

use ngine_core::{
    config::Rgb,
    device::{Choice, Input, Setting, Settings},
    protocols::effects::{Effects, Look, Paint},
    t,
};

use super::{command::HeadsetLight, link::Reply};

/// Efekty obu generacji mają te same numery. Zero to nasz znak zgaszonego
/// światła, bo słuchawki mają do tego osobny przełącznik.
pub mod effects {
    use super::*;
    use ngine_core::protocols::effects::Effect;

    pub const OFF: u8 = 0;

    const LIST: &[Effect] = &[
        Effect::off(OFF, || t!("device.light.off")),
        Effect::still(1, || t!("device.light.static")).painted(Paint::Chosen(1)),
        Effect::still(2, || t!("device.light.breathing")).painted(Paint::Chosen(1)),
        Effect::still(3, || t!("device.light.flicker")).painted(Paint::Chosen(1)),
        Effect::still(4, || t!("device.light.spectrum")),
        Effect::still(5, || t!("device.light.rainbow")),
    ];

    const fn with(list: &'static [Effect]) -> Effects {
        Effects {
            list,
            brightness: 0..=100,
            speed: 0..=1,
        }
    }

    pub static WITH_RAINBOW: Effects = with(LIST);
    pub static FOUR: Effects = with(LIST.split_at(LIST.len() - 1).0);
}

/// Opis światła jest w obu generacjach taki sam: efekt, jasność i kolor.
fn look(effects: &Effects, is_on: bool, reply: &Reply) -> Look {
    let mut look = effects.usual(if is_on { reply[4] } else { effects::OFF });
    look.brightness = reply[5].into();
    look.colours[0] = Rgb(reply[6], reply[7], reply[8]);
    look
}

fn light(look: &Look) -> HeadsetLight {
    let Rgb(red, green, blue) = look.colours[0];
    HeadsetLight {
        effect: look.effect,
        brightness: look.brightness as u8,
        colour: [red, green, blue],
    }
}

/// Czas w minutach. Zero wyłącza usypianie.
fn sleep_time(minutes: u8, offered: &[u8]) -> Input {
    let names = [
        (0, t!("device.off")),
        (2, "2 min"),
        (3, "3 min"),
        (5, "5 min"),
        (10, "10 min"),
        (15, "15 min"),
        (30, "30 min"),
        (90, "90 min"),
    ];
    let options: Vec<_> = offered
        .iter()
        .filter_map(|minutes| {
            names
                .into_iter()
                .find(|(value, _)| *value == u32::from(*minutes))
        })
        .collect();
    Input::choice(minutes.into(), &Choice::list(&options))
}

fn voice_prompts(code: u8) -> Input {
    let options = [
        (0, t!("asus.voice.tones")),
        (1, t!("asus.voice.english")),
        (2, t!("asus.voice.chinese")),
    ];
    Input::choice(code.into(), &Choice::list(&options))
}

/// Trzy bajty jednego polecenia: uśpienie, próg ostrzeżenia i głos ostrzeżenia.
/// Ostatniego panel nie pokazuje, więc wraca bez zmian.
fn power(old: [u8; 3], after: &Settings) -> [u8; 3] {
    let value = |setting, old: u8| after.number(setting).map_or(old, |value| value as u8);
    [
        value(Setting::SleepTime, old[0]),
        value(Setting::LowBatteryWarning, old[1]),
        old[2],
    ]
}

fn is_power(setting: &Setting) -> bool {
    matches!(setting, Setting::SleepTime | Setting::LowBatteryWarning)
}

pub(crate) use newer::balance;
