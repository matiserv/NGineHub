//! Podświetlenie myszy. Każda strefa ma własny efekt, a panel ustawia je razem.

use ngine_core::{
    config::Rgb,
    device::{Error, Settings},
    protocols::effects::{Effect, Effects, Look, Names, Paint},
    t,
};

use crate::protocols::{
    command::{Change, MouseLight, Question},
    link::{Link, Reply},
};

/// Sposób, w jaki mysz podaje światło stref.
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum ZoneReading {
    OneByOne,
    /// Jedna odpowiedź ze wszystkimi strefami.
    Together,
}

/// Kod zgaszonego światła zależy od generacji myszy.
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum OffCode {
    Current,
    Older,
}

pub struct Light {
    /// 0 logo, 1 rolka, 2 spód.
    pub zones: &'static [u8],
    pub effects: &'static Effects,
    pub reading: ZoneReading,
}

mod code {
    pub const STATIC: u8 = 0;
    pub const BREATHING: u8 = 1;
    pub const CYCLE: u8 = 2;
    pub const RAINBOW: u8 = 3;
    pub const REACTIVE: u8 = 4;
    pub const COMET: u8 = 5;
    pub const BATTERY: u8 = 6;
    /// Myszy bez tęczy mają reakcję na kliknięcie w jej miejscu.
    pub const REACTIVE_WITHOUT_RAINBOW: u8 = 3;
}

const TURNS: Names = &[
    (0, || t!("device.light.clockwise")),
    (1, || t!("device.light.counterclockwise")),
];

const STATIC: Effect =
    Effect::still(code::STATIC, || t!("device.light.static")).painted(Paint::Chosen(1));
const BREATHING: Effect =
    Effect::still(code::BREATHING, || t!("device.light.breathing")).painted(Paint::Chosen(1));
const CYCLE: Effect = Effect::still(code::CYCLE, || t!("device.light.spectrum"));
const RAINBOW: Effect =
    Effect::moving(code::RAINBOW, || t!("device.light.rainbow")).directed(TURNS);
const REACTIVE: Effect =
    Effect::still(code::REACTIVE, || t!("device.light.press_on")).painted(Paint::Chosen(1));
const COMET: Effect = Effect::still(code::COMET, || t!("device.light.tail"))
    .directed(TURNS)
    .painted(Paint::ChosenOrOwn);
const BATTERY: Effect = Effect::still(code::BATTERY, || t!("asus.light.battery"));
const REACTIVE_WITHOUT_RAINBOW: Effect = Effect::still(code::REACTIVE_WITHOUT_RAINBOW, || {
    t!("device.light.press_on")
})
.painted(Paint::Chosen(1));

const fn off(kind: OffCode) -> Effect {
    let code = match kind {
        OffCode::Current => 0xf0,
        OffCode::Older => 0xff,
    };
    Effect::off(code, || t!("device.light.off"))
}

const fn with(list: &'static [Effect], highest: u32) -> Effects {
    Effects {
        list,
        brightness: 0..=highest,
        speed: 1..=SPEEDS.len() as u32,
    }
}

/// Od najwolniejszego.
const SPEEDS: [u8; 3] = [9, 7, 5];
const PERCENT: u32 = 100;
/// Starsze myszy mają pięć poziomów jasności.
const LEVELS: u32 = 4;

const ALL: &[Effect] = &[STATIC, BREATHING, CYCLE, RAINBOW, REACTIVE, COMET, BATTERY];
/// Bez trybu baterii, bo mysz jej nie ma.
const WIRED: &[Effect] = &[STATIC, BREATHING, CYCLE, RAINBOW, REACTIVE, COMET];
const ALL_WITH_OFF: &[Effect] = &[
    off(OffCode::Current),
    STATIC,
    BREATHING,
    CYCLE,
    RAINBOW,
    REACTIVE,
    COMET,
    BATTERY,
];
const OLDER_WITH_OFF: &[Effect] = &[
    off(OffCode::Older),
    STATIC,
    BREATHING,
    CYCLE,
    RAINBOW,
    REACTIVE,
    COMET,
    BATTERY,
];
const SINGLE_DIODE: &[Effect] = &[
    off(OffCode::Current),
    STATIC,
    BREATHING,
    CYCLE,
    REACTIVE,
    BATTERY,
];
/// Tęcza tych myszy ma inne tempo i wymaga własnego koloru.
const WITHOUT_RAINBOW: &[Effect] = &[STATIC, BREATHING, CYCLE, REACTIVE, COMET];
const SIMPLE: &[Effect] = &[STATIC, BREATHING, CYCLE, REACTIVE_WITHOUT_RAINBOW];
const GLADIUS_WIRELESS: &[Effect] = &[STATIC, BREATHING, CYCLE, REACTIVE, BATTERY];

/// Zestawy efektów, z których wybiera katalog.
pub mod effects {
    use super::*;

    pub static ALL_IN_PERCENT: Effects = with(ALL, PERCENT);
    pub static ALL_IN_LEVELS: Effects = with(ALL, LEVELS);
    pub static WIRED: Effects = with(super::WIRED, PERCENT);
    pub static ALL_AND_OFF: Effects = with(ALL_WITH_OFF, PERCENT);
    pub static OLDER_AND_OFF: Effects = with(OLDER_WITH_OFF, LEVELS);
    pub static SINGLE_DIODE: Effects = with(super::SINGLE_DIODE, PERCENT);
    pub static WITHOUT_RAINBOW: Effects = with(super::WITHOUT_RAINBOW, LEVELS);
    pub static SIMPLE: Effects = with(super::SIMPLE, LEVELS);
    pub static GLADIUS_WIRELESS: Effects = with(super::GLADIUS_WIRELESS, LEVELS);
}

impl Light {
    fn read_zone(&self, link: &mut Link, zone: u8) -> Result<Option<Zone>, Error> {
        /// Pięć bajtów na strefę: efekt, jasność i kolor.
        const ENTRY: usize = 5;
        Ok(match self.reading {
            ZoneReading::OneByOne => link
                .ask_if_known(Question::MouseLight { zone })?
                .map(|reply| Zone::new(&reply, 0, [10, 11, 12])),
            ZoneReading::Together => link
                .ask_if_known(Question::MouseLight { zone: 0 })?
                .map(|reply| Zone::new(&reply, ENTRY * usize::from(zone), [20, 21, 22])),
        })
    }

    fn read(&self, link: &mut Link) -> Result<Option<Vec<Zone>>, Error> {
        self.zones
            .iter()
            .map(|&zone| self.read_zone(link, zone))
            .collect()
    }

    pub fn describe(&self, settings: Settings, link: &mut Link) -> Result<Settings, Error> {
        let Some(zones) = self.read(link)? else {
            return Ok(settings);
        };
        let Some(first) = zones.first() else {
            return Ok(settings);
        };
        let mut settings = self.effects.describe(settings, &self.look(first));
        if zones.iter().any(|zone| zone != first) {
            settings.notice = Some(t!("asus.zones_differ"));
        }
        Ok(settings)
    }

    fn look(&self, zone: &Zone) -> Look {
        let light = zone.0;
        let nearest = (1..)
            .zip(SPEEDS)
            .min_by_key(|(_, speed)| speed.abs_diff(light.speed))
            .map_or(1, |(level, _)| level);
        let mut look = self.effects.usual(light.effect);
        look.brightness = light.brightness.into();
        look.speed = nearest;
        look.direction = light.direction;
        look.own_colours = light.random == 1;
        let [red, green, blue] = light.colour;
        look.colours[0] = Rgb(red, green, blue);
        look
    }

    pub fn apply(&self, link: &mut Link, after: &Settings) -> Result<(), Error> {
        let look = self.effects.look(after);
        // Bajtów nieznanego efektu nie umiemy odtworzyć.
        let effect = self
            .effects
            .find(look.effect)
            .ok_or(Error::UnexpectedReply)?;
        let has_colour = match effect.paint {
            Paint::Chosen(_) => true,
            Paint::ChosenOrOwn => !look.own_colours,
            Paint::Own | Paint::ListedOrOwn(_) => false,
        };
        let Rgb(red, green, blue) = look.colours[0];
        let light = MouseLight {
            effect: look.effect,
            brightness: look.brightness as u8,
            colour: if has_colour {
                [red, green, blue]
            } else {
                [0; 3]
            },
            direction: look.direction,
            random: (matches!(effect.paint, Paint::ChosenOrOwn) && look.own_colours).into(),
            speed: if effect.speed {
                SPEEDS[look.speed as usize - 1]
            } else {
                0
            },
        };
        for &zone in self.zones {
            link.change(Change::MouseLight { zone, light })?;
        }
        // Panel pokazuje pierwszą strefę, więc zgodność pozostałych sprawdzamy tu.
        let zones = self.read(link)?.ok_or(Error::NotConfirmed)?;
        if zones.windows(2).all(|pair| pair[0] == pair[1]) {
            Ok(())
        } else {
            Err(Error::NotConfirmed)
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct Zone(MouseLight);

impl Zone {
    /// `shared` to miejsca kierunku, losowego koloru i tempa.
    fn new(reply: &Reply, offset: usize, shared: [usize; 3]) -> Self {
        let at = |index: usize| reply[4 + offset + index];
        Self(MouseLight {
            effect: at(0),
            brightness: at(1),
            colour: [at(2), at(3), at(4)],
            direction: reply[shared[0]],
            random: reply[shared[1]],
            speed: reply[shared[2]],
        })
    }
}
