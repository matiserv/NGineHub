//! Makra w pamięci klawiatury: lista kroków na stronie i pilnowanie, żeby
//! żaden klawisz nie został wciśnięty. Bajty zna dopiero rodzina klawiatur.

use std::ops::RangeInclusive;
use std::sync::Arc;

use crate::{
    device::{
        Choice, Error, Input, MacroPart, Magnetic, Setting, Settings, Step, Unit, key_event,
        macro_name,
    },
    t,
};

use super::keys;

const PAUSE_STEP: u32 = 10;
const LONGEST_PAUSE: u32 = 2000;
const DEFAULT_PAUSE: u16 = 50;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Event {
    pub code: u8,
    pub is_press: bool,
    pub pause: u16,
}

impl Event {
    fn new(code: u8, is_press: bool) -> Self {
        Self {
            code,
            is_press,
            pause: DEFAULT_PAUSE,
        }
    }

    /// Numer na liście kroków. Zero oznacza koniec makra.
    fn number(self) -> u32 {
        u32::from(self.is_press) << 8 | u32::from(self.code)
    }

    fn from_number(number: u32) -> Option<Self> {
        let code = number as u8;
        (code != 0).then(|| Self::new(code, number >> 8 != 0))
    }
}

/// Zwykłe naciśnięcie jednego klawisza.
pub fn press(key: u8) -> Vec<Event> {
    vec![Event::new(key, true), Event::new(key, false)]
}

/// Do czego należy makro: do jednego klawisza albo do numeru, który można
/// przypisać kilku klawiszom.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Owner {
    Key(u8),
    Number(u8),
}

impl Owner {
    fn field(self, number: u8, step: Step) -> Setting {
        match self {
            Self::Key(key) => Setting::Magnetic(key.into(), Magnetic::Macro(number, step)),
            Self::Number(own) => Setting::Macro(own, MacroPart::Step(number, step)),
        }
    }

    fn has_step(self, setting: Setting) -> bool {
        match setting {
            Setting::Magnetic(id, Magnetic::Macro(..)) => match self {
                Self::Key(key) => id == u16::from(key),
                Self::Number(_) => false,
            },
            Setting::Macro(number, MacroPart::Step(..)) => self == Self::Number(number),
            _ => false,
        }
    }
}

/// Kroki jednego makra na stronie.
#[derive(Clone, Copy)]
pub struct Script<'a> {
    pub owner: Owner,
    /// Klawisze do wyboru.
    pub keys: &'a [u8],
    pub most: usize,
    /// Najkrótsza pauza do wyboru.
    pub shortest: u32,
}

impl Script<'_> {
    /// Kroki, a za nimi jedno wolne miejsce na następny.
    pub fn describe(self, settings: Settings, events: &[Event]) -> Settings {
        let mut settings = settings;
        let choices = self.choices();
        for (number, event) in (1..).zip(events) {
            let pause = Input::range(
                event.pause.into(),
                self.shortest..=LONGEST_PAUSE,
                PAUSE_STEP,
                Unit::Milliseconds,
            );
            settings = settings
                .with(
                    self.owner.field(number, Step::Event),
                    Input::choice(event.number(), &choices),
                )
                .with(self.owner.field(number, Step::Pause), pause);
        }
        if events.len() < self.most {
            let next = self.owner.field(events.len() as u8 + 1, Step::Event);
            settings = settings.with(next, Input::choice(0, &choices));
        }
        settings
    }

    fn events(self, settings: &Settings) -> Vec<Event> {
        let number = |number, step| settings.number(self.owner.field(number, step));
        (1..=self.most as u8)
            .map_while(|step| {
                let mut event = Event::from_number(number(step, Step::Event)?)?;
                if let Some(pause) = number(step, Step::Pause) {
                    event.pause = pause as u16;
                }
                Some(event)
            })
            .collect()
    }

    /// Kroki ze strony. Suwak zaokrągla pauzę, więc nietkniętą bierzemy
    /// z klawiatury.
    pub fn wanted(self, changed: &[Setting], after: &Settings, stored: &[Event]) -> Vec<Event> {
        let mut events = self.events(after);
        for ((event, stored), number) in events.iter_mut().zip(stored).zip(1..) {
            if !changed.contains(&self.owner.field(number, Step::Pause)) {
                event.pause = stored.pause;
            }
        }
        events
    }

    /// Po zmianie kroku lista kończy się tam, gdzie makro. Klawisz, którego
    /// makro nie puszcza, zostałby wciśnięty, więc brakujące puszczenia
    /// dopisujemy sami. `empty` zastępuje makro bez kroków.
    pub fn reshape(self, changed: u8, mut draft: Settings, empty: Vec<Event>) -> Settings {
        let mut steps = self.events(&draft);
        if steps.is_empty() {
            steps = empty;
        }
        match_releases(&mut steps, usize::from(changed).saturating_sub(1));
        let missing = loop {
            let mut held: Vec<u8> = Vec::new();
            for step in &steps {
                held.retain(|code| *code != step.code);
                if step.is_press {
                    held.push(step.code);
                }
            }
            if steps.len() + held.len() <= self.most {
                break held;
            }
            steps.pop();
        };
        let missing = missing.into_iter().rev();
        steps.extend(missing.map(|code| Event::new(code, false)));
        draft.retain(|setting| !self.owner.has_step(setting));
        self.describe(draft, &steps)
    }

    fn choices(self) -> Arc<[Choice]> {
        let end = [(0, t!("device.magnetic.macro_end"))];
        let steps = self.keys.iter().flat_map(|&key| {
            [true, false].map(|is_press| {
                let number = Event::new(key, is_press).number();
                (number, key_event(key, is_press))
            })
        });
        Choice::list(&end.into_iter().chain(steps).collect::<Vec<_>>())
    }
}

/// Puszczenie klawisza, który nie jest wciśnięty, zostało po zamienionym kroku.
/// Pierwsze takie należy teraz do nowego klawisza, a pozostałe nic nie robią.
fn match_releases(steps: &mut Vec<Event>, changed: usize) {
    let mut held: Vec<u8> = Vec::new();
    let mut adopts = steps.get(changed).filter(|step| step.is_press).copied();
    let mut index = 0;
    steps.retain_mut(|step| {
        let is_after = index > changed;
        index += 1;
        if step.is_press {
            held.push(step.code);
            return true;
        }
        if !held.contains(&step.code) {
            let Some(new) = adopts
                .take()
                .filter(|new| is_after && held.contains(&new.code))
            else {
                return false;
            };
            step.code = new.code;
        }
        held.retain(|code| *code != step.code);
        true
    });
}

/// Jak długo gra makro po naciśnięciu klawisza.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Repeat {
    Once,
    Times(u16),
    /// Do ponownego naciśnięcia.
    Toggle,
    Held,
}

const ONCE: u32 = 0;
const TIMES: u32 = 1;
const TOGGLE: u32 = 2;
const HELD: u32 = 3;
/// Jedno powtórzenie to to samo co `Once`.
const FEWEST_TIMES: u16 = 2;

/// Makro, do którego odsyłają klawisze. `None` w polu `repeat` oznacza, że
/// klawiatura go nie podaje.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Macro {
    pub repeat: Option<Repeat>,
    pub events: Vec<Event>,
}

/// Zmiany jednego makra. Czego tu nie ma, zostaje takie, jakie było.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Edit {
    pub number: u8,
    pub repeat: Option<Repeat>,
    pub events: Option<Vec<Event>>,
}

/// Makra jednej klawiatury, numerowane od 1.
pub struct Bank {
    pub count: u8,
    /// Najwięcej kroków w jednym makrze.
    pub most: usize,
    pub times: RangeInclusive<u16>,
    /// Najkrótsza pauza do wyboru.
    pub shortest: u32,
    /// Czy umie grać do ponownego naciśnięcia.
    pub has_toggle: bool,
    /// Czy umie grać podczas trzymania.
    pub has_hold: bool,
}

impl Bank {
    fn script(&self, number: u8, keys: &'static [u8]) -> Script<'static> {
        Script {
            owner: Owner::Number(number),
            keys,
            most: self.most,
            shortest: self.shortest,
        }
    }

    /// Działania „Makro 1”, „Makro 2” i dalsze, z liczbą nadaną przez rodzinę.
    pub fn actions(&self, code: impl Fn(u8) -> u32) -> impl Iterator<Item = Choice> {
        (1..=self.count).map(move |number| Choice {
            value: code(number),
            label: macro_name(number),
        })
    }

    pub fn describe(&self, settings: Settings, number: u8, stored: &Macro) -> Settings {
        let settings = match stored.repeat {
            Some(repeat) => self.describe_repeat(settings, number, repeat),
            None => settings,
        };
        let script = self.script(number, keys());
        script.describe(settings, &stored.events)
    }

    fn describe_repeat(&self, settings: Settings, number: u8, repeat: Repeat) -> Settings {
        let own = Setting::Macro(number, MacroPart::Repeat);
        let mut modes = vec![
            (ONCE, t!("binding_editor.once")),
            (TIMES, t!("device.macro.times")),
        ];
        if self.has_toggle {
            modes.push((TOGGLE, t!("device.macro.toggle")));
        }
        if self.has_hold {
            modes.push((HELD, t!("binding_editor.held")));
        }
        let chosen = match repeat {
            Repeat::Once => ONCE,
            Repeat::Times(_) => TIMES,
            Repeat::Toggle => TOGGLE,
            Repeat::Held => HELD,
        };
        let settings = settings.with(own, Input::choice(chosen, &Choice::list(&modes)));
        match repeat {
            Repeat::Times(times) => self.describe_times(settings, number, times),
            _ => settings,
        }
    }

    fn describe_times(&self, settings: Settings, number: u8, times: u16) -> Settings {
        let limits = FEWEST_TIMES.into()..=u32::from(*self.times.end());
        let times = Input::range(times.into(), limits, 1, Unit::Level);
        settings.with(Setting::Macro(number, MacroPart::Times), times)
    }

    /// Dopasowuje stronę po zmianie kroku albo sposobu powtarzania.
    pub fn reshape(&self, changed: Setting, draft: Settings) -> Settings {
        match changed {
            Setting::Macro(number, MacroPart::Step(step, _)) => {
                let script = self.script(number, keys());
                script.reshape(step, draft, Vec::new())
            }
            Setting::Macro(number, MacroPart::Repeat) => {
                let times = Setting::Macro(number, MacroPart::Times);
                let has_times = draft.input(times).is_some();
                match draft.number(changed) == Some(TIMES) {
                    true if !has_times => self.describe_times(draft, number, FEWEST_TIMES),
                    false => draft.without(times),
                    true => draft,
                }
            }
            _ => draft,
        }
    }

    /// Zmiany do zapisania. `stored` to makro odczytane przed chwilą, a jego
    /// brak oznacza, że nie da się go bezpiecznie zmienić.
    pub fn edits(
        &self,
        before: &Settings,
        after: &Settings,
        mut stored: impl FnMut(u8) -> Result<Option<Macro>, Error>,
    ) -> Result<Vec<Edit>, Error> {
        let changed = after.changed_from(before);
        let mut edits = Vec::new();
        for number in 1..=self.count {
            let owner = Owner::Number(number);
            let touches_steps = changed.iter().any(|&own| owner.has_step(own));
            let repeat = Setting::Macro(number, MacroPart::Repeat);
            let times = Setting::Macro(number, MacroPart::Times);
            let touches_repeat = changed.contains(&repeat) || changed.contains(&times);
            if !touches_steps && !touches_repeat {
                continue;
            }
            let current = stored(number)?.ok_or(Error::ChangedMeanwhile)?;
            // Krok ma sens tylko razem z resztą makra, więc porównujemy całe.
            let empty = Settings::new(before.storage, before.origin);
            let now = self.describe(empty, number, &current);
            let is_own =
                |own: &Setting| matches!(own, Setting::Macro(other, _) if *other == number);
            let mut shown = before.clone();
            shown.retain(|own| is_own(&own));
            if !now.changed_from(&shown).is_empty() || !shown.changed_from(&now).is_empty() {
                return Err(Error::ChangedMeanwhile);
            }
            edits.push(Edit {
                number,
                repeat: touches_repeat.then(|| self.wanted_repeat(after, number)),
                events: touches_steps.then(|| {
                    let script = self.script(number, keys());
                    script.wanted(&changed, after, &current.events)
                }),
            });
        }
        Ok(edits)
    }

    fn wanted_repeat(&self, after: &Settings, number: u8) -> Repeat {
        match after.number(Setting::Macro(number, MacroPart::Repeat)) {
            Some(TIMES) => {
                let times = after.number(Setting::Macro(number, MacroPart::Times));
                Repeat::Times(times.unwrap_or(FEWEST_TIMES.into()) as u16)
            }
            Some(TOGGLE) => Repeat::Toggle,
            Some(HELD) => Repeat::Held,
            _ => Repeat::Once,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::device::{Origin, Storage, Value};

    const BANK: Bank = Bank {
        count: 2,
        most: 4,
        times: 1..=9,
        shortest: 0,
        has_toggle: true,
        has_hold: true,
    };

    fn page(repeat: Repeat, events: Vec<Event>) -> Settings {
        let stored = Macro {
            repeat: Some(repeat),
            events,
        };
        let empty = Settings::new(Storage::Device, Origin::Device);
        BANK.describe(empty, 1, &stored)
    }

    fn change(draft: Settings, part: MacroPart, value: u32) -> Settings {
        let mut draft = draft;
        let setting = Setting::Macro(1, part);
        assert!(draft.set(setting, Value::Number(value)), "{setting:?}");
        BANK.reshape(setting, draft)
    }

    fn step(number: u8) -> MacroPart {
        MacroPart::Step(number, Step::Event)
    }

    #[test]
    fn an_empty_macro_grows_step_by_step_and_lets_go_of_its_keys() {
        let empty = page(Repeat::Once, Vec::new());
        assert_eq!(empty.number(Setting::Macro(1, step(1))), Some(0));
        let one = change(empty, step(1), 0x104);
        let script = BANK.script(1, keys());
        assert_eq!(script.events(&one), press(4));
        // Trzeci krok wciska klawisz, więc czwarty go puszcza.
        let two = change(one, step(3), 0x105);
        assert_eq!(script.events(&two), [press(4), press(5)].concat());
        let none = change(two, step(1), 0);
        assert!(script.events(&none).is_empty());
    }

    #[test]
    fn the_number_of_repeats_shows_only_when_it_matters() {
        let times = Setting::Macro(1, MacroPart::Times);
        let once = page(Repeat::Once, press(4));
        assert_eq!(once.number(times), None);
        let several = change(once.clone(), MacroPart::Repeat, TIMES);
        assert_eq!(several.number(times), Some(2));
        let several = change(several, MacroPart::Times, 5);
        assert_eq!(BANK.wanted_repeat(&several, 1), Repeat::Times(5));
        assert_eq!(change(several, MacroPart::Repeat, ONCE), once);
    }

    #[test]
    fn a_macro_changed_elsewhere_is_not_overwritten() {
        let before = page(Repeat::Once, press(4));
        let after = change(before.clone(), MacroPart::Repeat, HELD);
        let now = |events| {
            let stored = Macro {
                repeat: Some(Repeat::Once),
                events,
            };
            BANK.edits(&before, &after, |_| Ok(Some(stored.clone())))
        };
        let edit = Edit {
            number: 1,
            repeat: Some(Repeat::Held),
            events: None,
        };
        assert_eq!(now(press(4)), Ok(vec![edit]));
        assert_eq!(now(press(5)), Err(Error::ChangedMeanwhile));
        let gone = BANK.edits(&before, &after, |_| Ok(None));
        assert_eq!(gone, Err(Error::ChangedMeanwhile));
    }
}
