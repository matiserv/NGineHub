//! Ustawienia w pamięci pada. Każda rodzina podaje, jak je odczytać, opisać
//! i wysłać, a przebieg zapisu jest wspólny: cały odczyt, zmiana wybranych pól
//! w kopii, zapis różnic i ponowny odczyt. Gdy pad ma potem coś innego,
//! wracają poprzednie wartości.

use std::time::Duration;

use ngine_core::{
    device::{Error, Input, Setting, Settings, Topic, Unit, Value},
    protocols::reports::Port,
};

/// Kopia tego, co pad ma w pamięci.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Image {
    /// Profil, z którego pad teraz korzysta, liczony tak jak w protokole.
    pub slot: u8,
    pub bytes: Vec<u8>,
}

pub trait Memory: Send + Sync {
    /// Sprawdza też, czy to na pewno ten model. Inny dostaje `OtherModel`.
    fn load(&self, port: &mut dyn Port) -> Result<Image, Error>;

    fn describe(&self, image: &Image) -> Settings;

    /// Zmienia tylko kopię w programie.
    fn change(&self, image: &mut Image, setting: Setting, value: Value) -> Result<(), Error>;

    /// Wysyła różnice i utrwala je w padzie.
    fn store(&self, port: &mut dyn Port, now: &Image, wanted: &Image) -> Result<(), Error>;

    fn select(&self, _: &mut dyn Port, _number: u8) -> Result<(), Error> {
        Err(Error::Unavailable)
    }

    /// Porównanie po zapisie. Część pól pad zmienia sam.
    fn is_same(&self, found: &Image, wanted: &Image) -> bool {
        found == wanted
    }

    /// Po takiej zmianie pad rozłącza się i wraca jako nowe urządzenie.
    fn reconnects(&self, _now: &Image, _wanted: &Image) -> bool {
        false
    }

    /// Także wybór innego profilu może rozłączyć tego pada.
    fn leaves(&self) -> bool {
        false
    }
}

/// Pady zgłaszają zmianę częstotliwości, zanim znikną z USB.
const LEAVES_AFTER: Duration = Duration::from_millis(1500);
const RETURN_STEP: Duration = Duration::from_millis(500);
const RETURN_TRIES: usize = 16;

/// Otwiera pada, który właśnie się rozłączył.
pub fn wait_for<P: Port>(port: &mut P, open: &dyn Fn() -> Result<P, Error>) -> Result<(), Error> {
    port.pause(LEAVES_AFTER);
    for _ in 0..RETURN_TRIES {
        if let Ok(found) = open() {
            *port = found;
            return Ok(());
        }
        port.pause(RETURN_STEP);
    }
    Err(Error::Unavailable)
}

fn send<P: Port>(
    memory: &dyn Memory,
    port: &mut P,
    open: &dyn Fn() -> Result<P, Error>,
    now: &Image,
    wanted: &Image,
) -> Result<Image, Error> {
    memory.store(port, now, wanted)?;
    if memory.reconnects(now, wanted) {
        wait_for(port, open)?;
    }
    memory.load(port)
}

/// Efekt decyduje, które kolory i tempo widać, więc razem z nim zapisują się
/// wszystkie wartości z tej karty.
fn chosen(before: &Settings, after: &Settings) -> Vec<(Setting, Value)> {
    let changed = after.changed_from(before);
    let has_effect = changed.contains(&Setting::Effect);
    after
        .visible_controls()
        .filter(|(setting, _)| {
            changed.contains(setting) || has_effect && setting.topic() == Topic::Lighting
        })
        .map(|(setting, input)| (setting, input.value()))
        .collect()
}

pub fn save<P: Port>(
    memory: &dyn Memory,
    mut port: P,
    open: &dyn Fn() -> Result<P, Error>,
    before: &Settings,
    after: &Settings,
) -> Result<Image, Error> {
    let old = memory.load(&mut port)?;
    let shown = memory.describe(&old);
    let changes = chosen(before, after);
    let is_current = |(setting, _): &(Setting, Value)| {
        before.value(*setting).is_none() || shown.value(*setting) == before.value(*setting)
    };
    if !shown.same_profile(before) || !changes.iter().all(is_current) {
        return Err(Error::ChangedMeanwhile);
    }
    let mut wanted = old.clone();
    for (setting, value) in changes {
        memory.change(&mut wanted, setting, value)?;
    }
    if wanted == old {
        return Ok(old);
    }
    let (found, error) = match send(memory, &mut port, open, &old, &wanted) {
        Ok(found) if memory.is_same(&found, &wanted) => return Ok(found),
        Ok(found) => (Ok(found), Error::NotConfirmed),
        // Bez odpowiedzi nie wiemy, co doszło, więc sprawdzamy to jeszcze raz.
        Err(error) => (memory.load(&mut port), error),
    };
    if let Ok(found) = found {
        restore(memory, &mut port, open, &found, &old);
    }
    Err(error)
}

fn restore<P: Port>(
    memory: &dyn Memory,
    port: &mut P,
    open: &dyn Fn() -> Result<P, Error>,
    found: &Image,
    old: &Image,
) {
    // Inny aktywny profil oznacza, że ktoś go przełączył. Tamtego nie ruszamy.
    if found.slot != old.slot || memory.is_same(found, old) {
        return;
    }
    let back = send(memory, port, open, found, old);
    if !back.is_ok_and(|found| memory.is_same(&found, old)) {
        ngine_core::trace::error("pads", "previous settings could not be restored");
    }
}

/// Nowe kontrolki świateł po wybraniu innego efektu.
pub fn show_effect(memory: &dyn Memory, image: &Image, draft: Settings) -> Settings {
    let mut image = image.clone();
    let changed = draft
        .value(Setting::Effect)
        .map(|effect| memory.change(&mut image, Setting::Effect, effect));
    if changed != Some(Ok(())) {
        return draft;
    }
    let own = |setting: Setting| {
        matches!(
            setting,
            Setting::Colour(_) | Setting::Speed | Setting::Brightness
        )
    };
    let shown = memory.describe(&image);
    let mut draft = draft;
    draft.retain(|setting| !own(setting));
    let lights = shown.visible_controls();
    lights
        .filter(|(setting, _)| own(*setting))
        .fold(draft, |draft, (setting, input)| {
            draft.with(setting, input.clone())
        })
}

/// Kolor taki, jaki pad naprawdę zapamięta. Część zna tylko odcień i nasycenie.
pub fn settle_colour(
    memory: &dyn Memory,
    image: &Image,
    changed: Setting,
    mut draft: Settings,
) -> Settings {
    let mut image = image.clone();
    for setting in [Setting::Effect, changed] {
        let Some(value) = draft.value(setting) else {
            continue;
        };
        if memory.change(&mut image, setting, value).is_err() {
            return draft;
        }
    }
    if let Some(stored) = memory.describe(&image).value(changed) {
        draft.set(changed, stored);
    }
    draft
}

/// Początek zakresu musi leżeć przed końcem. Druga granica ustępuje tej, którą
/// ruszył użytkownik.
pub fn keep_order(changed: Setting, mut draft: Settings) -> Settings {
    use ngine_core::device::{StickPart, TravelPart};
    let (start, end) = match changed {
        Setting::Stick(hand, StickPart::Start | StickPart::End) => (
            Setting::Stick(hand, StickPart::Start),
            Setting::Stick(hand, StickPart::End),
        ),
        Setting::Travel(hand, TravelPart::Start | TravelPart::End) => (
            Setting::Travel(hand, TravelPart::Start),
            Setting::Travel(hand, TravelPart::End),
        ),
        _ => return draft,
    };
    if let (Some(low), Some(high)) = (draft.number(start), draft.number(end))
        && low + GAP > high
    {
        if changed == start {
            draft.set(end, Value::Number((low + GAP).min(100)));
        } else {
            draft.set(start, Value::Number(high.saturating_sub(GAP)));
        }
    }
    draft
}

/// Najwęższy zakres w procentach.
const GAP: u32 = 5;

/// Początek kończy się przed setką, żeby zawsze został jakiś zakres.
pub fn start(percent: u32) -> Input {
    Input::range(percent, 0..=100 - GAP, 1, Unit::Percent)
}

pub fn end(percent: u32) -> Input {
    Input::range(percent, GAP..=100, 1, Unit::Percent)
}

pub fn percent(value: u32) -> Input {
    Input::range(value, 0..=100, 1, Unit::Percent)
}

/// Liczba z listy albo suwaka. Zakres sprawdził już `Settings::set`.
pub fn number(value: Value) -> Result<u32, Error> {
    match value {
        Value::Number(number) => Ok(number),
        _ => Err(Error::UnexpectedReply),
    }
}

pub fn toggle(value: Value) -> Result<bool, Error> {
    match value {
        Value::Toggle(on) => Ok(on),
        _ => Err(Error::UnexpectedReply),
    }
}

pub fn byte(value: Value) -> Result<u8, Error> {
    u8::try_from(number(value)?).map_err(|_| Error::UnexpectedReply)
}

/// Część skali urządzenia jako procent i z powrotem. Skala od stu w górę
/// oddaje dokładnie ten sam procent.
pub fn to_percent(raw: u32, full: u32) -> u32 {
    (raw.min(full) * 100 + full / 2) / full
}

pub fn from_percent(percent: u32, full: u32) -> u32 {
    (percent.min(100) * full + 50) / 100
}

/// Odcinki, w których kopie się różnią, zaokrąglone do `unit` bajtów.
pub fn differences(now: &[u8], wanted: &[u8], unit: usize) -> Vec<std::ops::Range<usize>> {
    let mut runs: Vec<std::ops::Range<usize>> = Vec::new();
    for start in (0..wanted.len()).step_by(unit) {
        let block = start..(start + unit).min(wanted.len());
        if now.get(block.clone()) == wanted.get(block.clone()) {
            continue;
        }
        match runs.last_mut() {
            Some(last) if last.end == block.start => last.end = block.end,
            _ => runs.push(block),
        }
    }
    runs
}

#[cfg(test)]
pub mod tests {
    use std::cell::RefCell;

    use ngine_core::device::{Hand, Origin, StickPart, Storage};

    use super::*;

    /// Udawany pad: odpowiada na raporty tak, jak opisuje to protokół.
    pub trait Pad {
        fn answer(&mut self, report: &[u8]) -> Vec<Vec<u8>>;
    }

    pub struct FakePort<'a, T> {
        pub pad: &'a RefCell<T>,
        queue: std::collections::VecDeque<Vec<u8>>,
    }

    impl<'a, T: Pad> FakePort<'a, T> {
        pub fn new(pad: &'a RefCell<T>) -> Self {
            let queue = std::collections::VecDeque::new();
            Self { pad, queue }
        }
    }

    impl<T: Pad> Port for FakePort<'_, T> {
        fn send_feature(&mut self, _: &[u8]) -> Result<(), Error> {
            panic!("pady nie używają raportów funkcji")
        }
        fn feature(&mut self, _: u8, _: usize) -> Result<Vec<u8>, Error> {
            panic!("pady nie używają raportów funkcji")
        }
        fn send_output(&mut self, report: &[u8]) -> Result<(), Error> {
            self.queue.extend(self.pad.borrow_mut().answer(report));
            Ok(())
        }
        fn input(&mut self, _: u8, _: Duration) -> Result<Option<Vec<u8>>, Error> {
            Ok(self.queue.pop_front())
        }
        fn pause(&mut self, _: Duration) {}
    }

    pub fn read<T: Pad>(memory: &dyn Memory, pad: &RefCell<T>) -> Settings {
        memory.describe(&memory.load(&mut FakePort::new(pad)).unwrap())
    }

    /// Zapisuje zmiany tak jak panel, razem z dopasowaniem kontrolek.
    pub fn change<T: Pad>(
        memory: &dyn Memory,
        pad: &RefCell<T>,
        changes: &[(Setting, Value)],
    ) -> Result<Settings, Error> {
        let image = memory.load(&mut FakePort::new(pad))?;
        let before = memory.describe(&image);
        let mut after = before.clone();
        for &(setting, value) in changes {
            assert!(after.set(setting, value), "{setting:?} {value:?}");
            match setting {
                Setting::Effect => after = show_effect(memory, &image, after),
                Setting::Colour(_) => after = settle_colour(memory, &image, setting, after),
                _ => {}
            }
            after = keep_order(setting, after);
        }
        let open = || Ok(FakePort::new(pad));
        let image = save(memory, FakePort::new(pad), &open, &before, &after)?;
        memory.describe(&image).confirm(&before, &after)
    }

    /// Każda kontrolka po kolei dostaje inną wartość, a pad ma ją zapamiętać
    /// i nie zmienić przy tym żadnej innej.
    pub fn every_control_is_saved_alone<T: Pad>(memory: &dyn Memory, pad: &RefCell<T>) {
        let controls: Vec<_> = read(memory, pad)
            .visible_controls()
            .map(|(setting, input)| (setting, input.clone()))
            .collect();
        for (setting, input) in controls {
            let other = match &input {
                Input::Toggle(on) => Value::Toggle(!on),
                Input::Choice { selected, options } => {
                    let other = options.iter().find(|option| option.value != *selected);
                    Value::Number(other.unwrap().value)
                }
                Input::Range {
                    value, min, max, ..
                } if value == max => Value::Number(*min),
                Input::Range { max, .. } => Value::Number(*max),
                Input::Colour(_) => Value::Colour(ngine_core::config::Rgb(1, 2, 3)),
            };
            // Pierścień G7 Pro zapisuje sam odcień, więc kolor może być inny.
            let is_colour = matches!(input, Input::Colour(_));
            let before = read(memory, pad);
            let after = change(memory, pad, &[(setting, other)])
                .unwrap_or_else(|error| panic!("{setting:?} {other:?}: {error:?}"));
            if is_colour {
                assert_ne!(after.value(setting), Some(input.value()));
            } else {
                assert_eq!(after.value(setting), Some(other), "{setting:?}");
            }
            assert_eq!(read(memory, pad), after, "{setting:?}");
            let is_expected = |changed: &Setting| {
                *changed == setting
                    || keep_order(setting, after.clone()).value(*changed) == after.value(*changed)
                        && is_pair(setting, *changed)
                    || setting == Setting::Effect && changed.topic() == Topic::Lighting
                    || matches!(setting, Setting::PadProfile(_))
            };
            let changed = after.changed_from(&before);
            assert!(
                changed.iter().all(is_expected),
                "{setting:?} zmienia też {changed:?}"
            );
            change(memory, pad, &[(setting, input.value())]).unwrap();
        }
    }

    fn is_pair(one: Setting, other: Setting) -> bool {
        use ngine_core::device::TravelPart;
        matches!(
            (one, other),
            (Setting::Stick(a, StickPart::Start | StickPart::End), Setting::Stick(b, _)) if a == b
        ) || matches!(
            (one, other),
            (Setting::Travel(a, TravelPart::Start | TravelPart::End), Setting::Travel(b, _)) if a == b
        )
    }

    #[test]
    fn percents_survive_the_trip_through_the_scale_of_the_pad() {
        for full in [100, 127, 128, 255, 1000] {
            for value in 0..=100 {
                assert_eq!(to_percent(from_percent(value, full), full), value);
            }
        }
    }

    #[test]
    fn differences_are_whole_blocks_and_neighbours_join() {
        let now = [0; 20];
        let mut wanted = now;
        wanted[1] = 1;
        wanted[7] = 1;
        wanted[17] = 1;
        assert_eq!(differences(&now, &wanted, 4), [0..8, 16..20]);
        assert_eq!(differences(&now, &wanted, 1), [1..2, 7..8, 17..18]);
        assert!(differences(&now, &now, 4).is_empty());
    }

    #[test]
    fn the_other_end_of_a_range_gives_way() {
        let part = |part| Setting::Stick(Hand::Left, part);
        let settings = Settings::new(Storage::Device, Origin::Device)
            .with(part(StickPart::Start), start(10))
            .with(part(StickPart::End), end(90));
        let set = |setting, value| {
            let mut draft = settings.clone();
            assert!(draft.set(setting, Value::Number(value)));
            let draft = keep_order(setting, draft);
            let of = |setting| draft.number(setting).unwrap();
            (of(part(StickPart::Start)), of(part(StickPart::End)))
        };
        assert_eq!(set(part(StickPart::Start), 95), (95, 100));
        assert_eq!(set(part(StickPart::Start), 40), (40, 90));
        assert_eq!(set(part(StickPart::End), 5), (0, 5));
    }
}
