//! Snap Tap w klawiaturach, które trzymają listę par i jeden wspólny włącznik.

use std::sync::Arc;

use crate::{
    device::{Choice, Error, Input, Setting, Settings, SnapPair, key_name},
    i18n::source_label,
};

/// Z dwóch wciśniętych klawiszy działa ostatni.
const LAST_INPUT_WINS: u8 = 0;
/// Zawsze działa pierwszy albo drugi klawisz pary, a przy `NEITHER` żaden.
const FIRST_WINS: u8 = 1;
const SECOND_WINS: u8 = 2;
const NEITHER: u8 = 3;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Pair {
    pub kind: u8,
    pub keys: [u8; 2],
}

impl Pair {
    fn joins(self, [first, second]: [u8; 2]) -> bool {
        self.keys == [first, second] || self.keys == [second, first]
    }

    /// Rodzaj zależy od kolejności klawiszy, a program producenta mógł
    /// zapisać je odwrotnie niż panel. Ta sama zamiana działa w obie strony.
    fn turned(self, keys: [u8; 2], kind: u8) -> u8 {
        match kind {
            FIRST_WINS if self.keys != keys => SECOND_WINS,
            SECOND_WINS if self.keys != keys => FIRST_WINS,
            kind => kind,
        }
    }
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct SnapTap {
    pub on: bool,
    pub pairs: Vec<Pair>,
}

pub fn is_known_kind(kind: u8) -> bool {
    kind <= NEITHER
}

fn is_own(setting: &Setting) -> bool {
    matches!(setting, Setting::SnapTap(_) | Setting::SnapTapMode(_))
}

pub fn is_changed(changed: &[Setting]) -> bool {
    changed.iter().any(is_own)
}

fn modes(pair: SnapPair) -> Arc<[Choice]> {
    let [first, second] = pair.keys();
    Choice::list(&[
        (LAST_INPUT_WINS.into(), source_label!("device.snap.last")),
        (FIRST_WINS.into(), key_name(first)),
        (SECOND_WINS.into(), key_name(second)),
        (NEITHER.into(), source_label!("device.snap.neither")),
    ])
}

/// Czy klawisz należy do włączonej pary.
pub fn is_taken(settings: &Settings, code: u8) -> bool {
    let mut pairs = SnapPair::ALL.into_iter();
    pairs.any(|pair| {
        pair.keys().contains(&code) && settings.is_on(Setting::SnapTap(pair)) == Some(true)
    })
}

/// Pierwszeństwo ma sens tylko we włączonej parze.
pub fn reshape(stored: &Settings, changed: Setting, draft: Settings) -> Settings {
    let Setting::SnapTap(pair) = changed else {
        return draft;
    };
    let mode = Setting::SnapTapMode(pair);
    if draft.is_on(changed) != Some(true) {
        return draft.without(mode);
    }
    if draft.input(mode).is_some() {
        return draft;
    }
    let usual = || Input::choice(LAST_INPUT_WINS.into(), &modes(pair));
    let input = stored.input(mode).cloned().unwrap_or_else(usual);
    draft.with(mode, input)
}

/// Znacznik pary zapisanej w mapie klawiszy: {znacznik, rodzaj, klawisz, klawisz}.
/// Oba klawisze mają ten sam wpis.
pub const ENTRY: u8 = 0x0b;
/// Rodzaje w takim wpisie, w kolejności ze strony.
const ENTRY_KINDS: [u8; 4] = [3, 1, 2, 4];
const FACTORY: [u8; 4] = [0; 4];

fn entry(keys: &[u8], slots: &[(usize, u8)], code: u8) -> Option<(usize, [u8; 4])> {
    let slot = slots.iter().find(|slot| slot.1 == code)?.0;
    Some((slot, *keys.as_chunks().0.get(slot)?))
}

/// Pary z mapy klawiszy. `slots` to miejsce i kod każdego klawisza.
pub fn read_entries(keys: &[u8], slots: &[(usize, u8)]) -> SnapTap {
    let own = |code| entry(keys, slots, code).map(|(_, entry)| entry);
    let pairs = slots.iter().filter_map(|&(_, code)| {
        let found @ [ENTRY, kind, first, second] = own(code)? else {
            return None;
        };
        // Nieznany rodzaj zostaje sobą, byle nie udawał żadnego z naszych.
        let known = ENTRY_KINDS.iter().position(|&own| own == kind);
        let kind = known.map_or(kind | 0x80, |kind| kind as u8);
        let keys = [first, second];
        (code == first && own(second) == Some(found)).then_some(Pair { kind, keys })
    });
    let pairs: Vec<_> = pairs.collect();
    SnapTap {
        on: !pairs.is_empty(),
        pairs,
    }
}

/// Przenosi zmienione pary do mapy odczytanej przed chwilą.
pub fn write_entries(
    keys: &mut [u8],
    slots: &[(usize, u8)],
    before: &Settings,
    after: &Settings,
) -> Result<(), Error> {
    let changed = after.changed_from(before);
    let mut new = read_entries(keys, slots);
    new.apply(before, after)?;
    for own in SnapPair::ALL {
        if !changed.contains(&Setting::SnapTap(own))
            && !changed.contains(&Setting::SnapTapMode(own))
        {
            continue;
        }
        let wanted = match new.find(own.keys()) {
            Some(pair) => {
                let kind = ENTRY_KINDS.get(usize::from(pair.kind));
                [
                    ENTRY,
                    *kind.ok_or(Error::ChangedMeanwhile)?,
                    pair.keys[0],
                    pair.keys[1],
                ]
            }
            None => FACTORY,
        };
        for code in own.keys() {
            let (slot, old) = entry(keys, slots, code).ok_or(Error::Unavailable)?;
            if let [ENTRY, _, first, second] = old {
                // Klawisz odchodzi z pary z programu producenta, więc drugi
                // z tej pary też wraca do zwykłego działania.
                for partner in [first, second] {
                    if let Some((slot, found)) = entry(keys, slots, partner)
                        && found == old
                    {
                        keys.as_chunks_mut().0[slot] = FACTORY;
                    }
                }
            }
            keys.as_chunks_mut().0[slot] = wanted;
        }
    }
    Ok(())
}

/// Działanie klawisza z pary wybiera się przełącznikiem Snap Tap, więc `reshape`
/// chowa też wybór zwykłego działania.
pub fn reshape_entries(stored: &Settings, changed: Setting, draft: Settings) -> Settings {
    let mut draft = reshape(stored, changed, draft);
    let Setting::SnapTap(pair) = changed else {
        return draft;
    };
    for key in pair.keys().map(Setting::Key) {
        if draft.is_on(changed) == Some(true) {
            draft = draft.without(key);
        } else if draft.input(key).is_none()
            && let Some(input) = stored.input(key)
        {
            draft = draft.with(key, input.clone());
        }
    }
    draft
}

impl SnapTap {
    fn find(&self, keys: [u8; 2]) -> Option<&Pair> {
        self.pairs.iter().find(|pair| pair.joins(keys))
    }

    pub fn describe(&self, settings: Settings) -> Settings {
        SnapPair::ALL.into_iter().fold(settings, |settings, own| {
            let keys = own.keys();
            let pair = self.find(keys).filter(|_| self.on);
            let settings = settings.with(Setting::SnapTap(own), Input::Toggle(pair.is_some()));
            let Some(pair) = pair else {
                return settings;
            };
            let kind = pair.turned(keys, pair.kind);
            let mode = Input::choice(kind.into(), &modes(own));
            settings.with(Setting::SnapTapMode(own), mode)
        })
    }

    /// Przenosi zmiany do listy odczytanej przed chwilą. Pary ustawione
    /// w programie producenta zostają. Włącznik jest wspólny, więc gaśnie
    /// dopiero z ostatnią z nich.
    pub fn apply(&mut self, before: &Settings, after: &Settings) -> Result<(), Error> {
        let now = self.describe(Settings::new(before.storage, before.origin));
        let mut own = SnapPair::ALL
            .into_iter()
            .flat_map(|pair| [Setting::SnapTap(pair), Setting::SnapTapMode(pair)]);
        if own.any(|setting| now.value(setting) != before.value(setting)) {
            return Err(Error::ChangedMeanwhile);
        }
        for own in SnapPair::ALL {
            let keys = own.keys();
            if after.is_on(Setting::SnapTap(own)) != Some(true) {
                self.pairs.retain(|pair| !pair.joins(keys));
                continue;
            }
            let mode = after.number(Setting::SnapTapMode(own));
            let mode = mode.map_or(LAST_INPUT_WINS, |mode| mode as u8);
            match self.pairs.iter_mut().find(|pair| pair.joins(keys)) {
                Some(pair) => pair.kind = pair.turned(keys, mode),
                None => self.pairs.push(Pair { kind: mode, keys }),
            }
        }
        self.on = !self.pairs.is_empty();
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::device::{Origin, Storage, Value};

    fn page(snap: &SnapTap) -> Settings {
        snap.describe(Settings::new(Storage::Device, Origin::Device))
    }

    fn chosen(snap: &SnapTap, setting: Setting, value: Value) -> SnapTap {
        let before = page(snap);
        let mut after = before.clone();
        assert!(after.set(setting, value));
        let after = reshape(&before, setting, after);
        let mut snap = snap.clone();
        snap.apply(&before, &after).unwrap();
        snap
    }

    fn switched(snap: &SnapTap, pair: SnapPair, on: bool) -> SnapTap {
        chosen(snap, Setting::SnapTap(pair), Value::Toggle(on))
    }

    #[test]
    fn pairs_made_elsewhere_stay_and_keep_the_switch_on() {
        let foreign = Pair {
            kind: 2,
            keys: [0x14, 0x08],
        };
        let start = SnapTap {
            on: true,
            pairs: vec![foreign],
        };
        let with = switched(&start, SnapPair::LeftRight, true);
        assert_eq!(with.pairs.len(), 2);
        assert_eq!(with.pairs[1].kind, LAST_INPUT_WINS);
        let without = switched(&with, SnapPair::LeftRight, false);
        assert_eq!(without, start);
    }

    #[test]
    fn a_pair_that_was_switched_off_does_not_return_with_another_one() {
        let start = SnapTap {
            on: false,
            pairs: vec![Pair {
                kind: 1,
                keys: [0x07, 0x04],
            }],
        };
        let forward = switched(&start, SnapPair::ForwardBack, true);
        assert_eq!(forward.pairs.len(), 1);
        assert_eq!(forward.pairs[0].keys, [0x1a, 0x16]);
        let none = switched(&forward, SnapPair::ForwardBack, false);
        assert_eq!(none, SnapTap::default());
    }

    #[test]
    fn the_winning_key_is_named_even_when_the_pair_is_stored_backwards() {
        let mode = Setting::SnapTapMode(SnapPair::LeftRight);
        let stored = |kind| SnapTap {
            on: true,
            pairs: vec![Pair {
                kind,
                keys: [0x07, 0x04],
            }],
        };
        // Pierwszy zapisany klawisz to D, a na stronie jest drugi.
        assert_eq!(page(&stored(1)).number(mode), Some(2));
        let a_wins = chosen(&stored(1), mode, Value::Number(1));
        assert_eq!(a_wins, stored(2));
        let neither = chosen(&a_wins, mode, Value::Number(3));
        assert_eq!(neither, stored(3));
        // Rodzaj, którego nie znamy, zostaje przy zmianie drugiej pary.
        let odd = switched(&stored(9), SnapPair::ForwardBack, true);
        assert_eq!(odd.pairs[0].kind, 9);
    }

    #[test]
    fn a_pair_changed_elsewhere_stops_the_save() {
        let before = page(&SnapTap::default());
        let mut after = before.clone();
        let sides = Setting::SnapTap(SnapPair::LeftRight);
        assert!(after.set(sides, Value::Toggle(true)));
        let mut now = SnapTap {
            on: true,
            pairs: vec![Pair {
                kind: 0,
                keys: [0x1a, 0x16],
            }],
        };
        assert_eq!(now.apply(&before, &after), Err(Error::ChangedMeanwhile));
    }
}
