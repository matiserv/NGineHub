//! Efekty wbudowane w urządzenie. Protokół podaje tabelę, a panel pokazuje
//! tylko te kontrolki, na które wybrany efekt reaguje.

use std::{ops::RangeInclusive, sync::Arc};

use crate::{
    config::Rgb,
    device::{Choice, Input, Setting, Settings, Topic, Unit},
};

/// Nazwa zależy od języka, więc pobieramy ją przy każdym opisie.
pub type Name = fn() -> &'static str;

/// Wartości z protokołu i ich nazwy.
pub type Names = &'static [(u8, Name)];

#[derive(Clone, Copy)]
pub enum Paint {
    /// Efekt ma własne barwy.
    Own,
    /// Tyle dowolnych kolorów.
    Chosen(u8),
    /// Jeden dowolny kolor albo barwy z urządzenia.
    ChosenOrOwn,
    /// Jeden kolor z listy urządzenia albo jego barwy.
    ListedOrOwn(Names),
}

#[derive(Clone, Copy)]
pub struct Effect {
    pub code: u8,
    pub name: Name,
    pub brightness: bool,
    pub speed: bool,
    pub directions: Names,
    pub paint: Paint,
}

impl Effect {
    /// Efekt z jasnością i tempem. Resztę tabela podaje osobno.
    pub const fn moving(code: u8, name: Name) -> Self {
        Self {
            code,
            name,
            brightness: true,
            speed: true,
            directions: &[],
            paint: Paint::Own,
        }
    }

    pub const fn still(code: u8, name: Name) -> Self {
        Self {
            speed: false,
            ..Self::moving(code, name)
        }
    }

    pub const fn off(code: u8, name: Name) -> Self {
        Self {
            brightness: false,
            ..Self::still(code, name)
        }
    }

    pub const fn painted(self, paint: Paint) -> Self {
        Self { paint, ..self }
    }

    pub const fn directed(self, directions: Names) -> Self {
        Self { directions, ..self }
    }
}

/// Wygląd wybrany w panelu. Zawiera też wartości, których efekt nie pokazuje.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Look {
    pub effect: u8,
    pub brightness: u32,
    pub speed: u32,
    pub direction: u8,
    /// Barwy z urządzenia zamiast wybranego koloru.
    pub own_colours: bool,
    pub listed_colour: u8,
    pub colours: [Rgb; Look::MOST_COLOURS],
}

impl Look {
    pub const MOST_COLOURS: usize = 7;
}

pub struct Effects {
    pub list: &'static [Effect],
    pub brightness: RangeInclusive<u32>,
    pub speed: RangeInclusive<u32>,
}

impl Effects {
    pub fn find(&self, code: u8) -> Option<&'static Effect> {
        self.list.iter().find(|effect| effect.code == code)
    }

    /// Punkt wyjścia, gdy urządzenie nie podaje danej wartości.
    pub fn usual(&self, effect: u8) -> Look {
        Look {
            effect,
            brightness: *self.brightness.end(),
            speed: self.speed.start().midpoint(*self.speed.end()),
            direction: 0,
            own_colours: false,
            listed_colour: 0,
            colours: [
                Rgb(255, 0, 0),
                Rgb(0, 255, 0),
                Rgb(0, 0, 255),
                Rgb(255, 255, 0),
                Rgb(255, 0, 255),
                Rgb(0, 255, 255),
                Rgb(255, 255, 255),
            ],
        }
    }

    /// Dokłada kontrolki wybranego efektu. Przy nieznanym efekcie zostaje sam
    /// wybór, bo nie wiadomo, co znaczą pozostałe bajty.
    pub fn describe(&self, settings: Settings, look: &Look) -> Settings {
        let options: Vec<_> = self
            .list
            .iter()
            .map(|effect| (u32::from(effect.code), (effect.name)()))
            .collect();
        let selected = Input::choice(look.effect.into(), &Choice::list(&options));
        let settings = settings.with(Setting::Effect, selected);
        let Some(effect) = self.find(look.effect) else {
            return settings;
        };
        let mut settings = settings;
        if effect.brightness {
            let level = Input::range(look.brightness, self.brightness.clone(), 1, Unit::Level);
            settings = settings.with(Setting::Brightness, level);
        }
        if effect.speed {
            let level = Input::range(look.speed, self.speed.clone(), 1, Unit::Level);
            settings = settings.with(Setting::Speed, level);
        }
        if !effect.directions.is_empty() {
            let direction = choice(look.direction, effect.directions);
            settings = settings.with(Setting::Direction, direction);
        }
        paint(settings, effect.paint, look)
    }

    /// Odtwarza wygląd z kontrolek.
    pub fn look(&self, settings: &Settings) -> Look {
        let number = |setting| settings.number(setting);
        let mut look = self.usual(number(Setting::Effect).unwrap_or_default() as u8);
        if let Some(level) = number(Setting::Brightness) {
            look.brightness = level;
        }
        if let Some(level) = number(Setting::Speed) {
            look.speed = level;
        }
        if let Some(direction) = number(Setting::Direction) {
            look.direction = direction as u8;
        }
        if let Some(own) = settings.is_on(Setting::RandomColour) {
            look.own_colours = own;
        }
        if let Some(listed) = number(Setting::Colour(1)) {
            look.listed_colour = listed as u8;
        }
        for (number, colour) in (1..).zip(&mut look.colours) {
            if let Some(chosen) = settings.colour(Setting::Colour(number)) {
                *colour = chosen;
            }
        }
        look
    }

    /// Po zmianie efektu pokazuje jego kontrolki zamiast poprzednich.
    pub fn reshape(&self, changed: Setting, mut draft: Settings) -> Settings {
        if !matches!(changed, Setting::Effect | Setting::RandomColour) {
            return draft;
        }
        let mut look = self.look(&draft);
        // Poprzedni efekt mógł mieć inne kierunki.
        let directions = self.find(look.effect).map_or(&[][..], |e| e.directions);
        if !directions.iter().any(|(code, _)| *code == look.direction) {
            look.direction = directions.first().map_or(0, |(code, _)| *code);
        }
        draft.retain(|setting| setting.topic() != Topic::Lighting);
        self.describe(draft, &look)
    }
}

/// Wygląd zapisuje się w całości, więc wystarczy jedna zmiana na tej karcie.
pub fn is_changed(changes: &[Setting]) -> bool {
    changes
        .iter()
        .any(|setting| setting.topic() == Topic::Lighting)
}

fn paint(settings: Settings, paint: Paint, look: &Look) -> Settings {
    let settings = match paint {
        Paint::ChosenOrOwn | Paint::ListedOrOwn(_) => {
            settings.with(Setting::RandomColour, Input::Toggle(look.own_colours))
        }
        Paint::Own | Paint::Chosen(_) => settings,
    };
    let single = Setting::Colour(1);
    match paint {
        Paint::Chosen(count) => {
            (1..=count)
                .zip(look.colours)
                .fold(settings, |settings, (number, colour)| {
                    settings.with(Setting::Colour(number), Input::Colour(colour))
                })
        }
        Paint::ChosenOrOwn if !look.own_colours => {
            settings.with(single, Input::Colour(look.colours[0]))
        }
        Paint::ListedOrOwn(colours) if !look.own_colours => {
            settings.with(single, choice(look.listed_colour, colours))
        }
        _ => settings,
    }
}

fn choice(selected: u8, names: Names) -> Input {
    let options: Arc<[Choice]> = names
        .iter()
        .map(|&(value, name)| Choice {
            value: value.into(),
            label: name(),
        })
        .collect();
    Input::choice(selected.into(), &options)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::device::{Origin, Storage, Value};

    const EFFECTS: Effects = Effects {
        list: &[
            Effect::off(0, || "off"),
            Effect::still(1, || "static").painted(Paint::Chosen(1)),
            Effect::moving(2, || "wave")
                .directed(&[(4, || "left"), (5, || "right")])
                .painted(Paint::ChosenOrOwn),
        ],
        brightness: 1..=4,
        speed: 1..=5,
    };

    fn described(effect: u8) -> Settings {
        let empty = Settings::new(Storage::Device, Origin::Device)
            .with(Setting::PollingRate, Input::Toggle(true));
        EFFECTS.describe(empty, &EFFECTS.usual(effect))
    }

    fn change(mut draft: Settings, setting: Setting, value: Value) -> Settings {
        assert!(draft.set(setting, value));
        EFFECTS.reshape(setting, draft)
    }

    #[test]
    fn controls_follow_the_chosen_effect_and_keep_common_values() {
        let red = Value::Colour(Rgb(9, 8, 7));
        let draft = change(described(1), Setting::Colour(1), red);
        let draft = change(draft, Setting::Brightness, Value::Number(2));
        assert_eq!(draft.number(Setting::Speed), None);

        let draft = change(draft, Setting::Effect, Value::Number(2));
        assert_eq!(draft.number(Setting::Speed), Some(3));
        assert_eq!(draft.number(Setting::Direction), Some(4));
        assert_eq!(draft.number(Setting::Brightness), Some(2));
        assert_eq!(draft.colour(Setting::Colour(1)), Some(Rgb(9, 8, 7)));

        let draft = change(draft, Setting::RandomColour, Value::Toggle(true));
        assert_eq!(draft.colour(Setting::Colour(1)), None);
        let draft = change(draft, Setting::Effect, Value::Number(0));
        assert_eq!(draft.number(Setting::Brightness), None);
        assert_eq!(draft.is_on(Setting::PollingRate), Some(true));
    }

    #[test]
    fn an_unknown_effect_shows_nothing_it_could_break() {
        let settings = described(77);
        assert_eq!(settings.number(Setting::Effect), Some(77));
        assert_eq!(settings.number(Setting::Brightness), None);
    }
}
