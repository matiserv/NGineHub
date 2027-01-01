//! Dodatkowe działanie jednego klawisza: DKS, Mod-Tap, Toggle i END. Klawisz ma
//! jedno naraz, więc wybór jednego chowa kontrolki pozostałych.

use std::sync::Arc;

use crate::{
    device::{Choice, Input, Magnetic, Setting, Settings, SnapPair, Stroke, Unit, key_name},
    i18n::source_label,
};

/// Numery na stronie. Tak samo numeruje je Gamma, więc jej nieznane funkcje
/// przechodzą bez tłumaczenia.
pub const NONE: u16 = 0;
pub const DKS: u16 = 1;
pub const MOD_TAP: u16 = 3;
pub const TOGGLE: u16 = 4;
pub const END: u16 = 5;
pub const MACRO: u16 = 6;

pub const STROKES: usize = 4;
/// Czasy są w setnych sekundy.
const TIME_STEP: u32 = 10;
/// Głębokości DKS są w dziesiątych milimetra.
const POINT_STEP: u32 = 10;

/// Ruch klawisza ma cztery chwile: początek wciskania (bit 0), pełne wciśnięcie
/// (2), początek puszczania (5) i koniec puszczania (7). Bity pomiędzy nimi
/// przedłużają działanie do następnej chwili.
pub mod moment {
    /// Cały ruch, od początku wciskania do końca puszczania.
    pub const WHOLE: u8 = 0x7f;
    /// Krótkie naciśnięcie w każdej z czterech chwil.
    pub const TAPS: [u8; 4] = [0x01, 0x04, 0x20, 0x80];
    /// Trzymanie od danej chwili do następnej. Po ostatniej nic już nie ma.
    pub const HOLDS: [u8; 3] = [0x03, 0x1c, 0x60];
}

/// Dane funkcji jednego klawisza. Nieużywane pola są zerami.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Extra {
    pub outputs: [u8; STROKES],
    pub moments: [u8; STROKES],
    /// Głębokość DKS w każdej z czterech chwil.
    pub points: [u8; STROKES],
    pub time: u8,
}

impl Extra {
    /// `is_wanted` mówi, które pola wziąć ze strony. Reszta zostaje bez zmian,
    /// bo suwak mógł je zaokrąglić.
    pub fn take(&mut self, key: u8, after: &Settings, is_wanted: impl Fn(Setting) -> bool) {
        let number = |field| {
            let setting = Setting::Magnetic(key.into(), field);
            after.number(setting).filter(|_| is_wanted(setting))
        };
        for (number_, place) in (1..).zip(0..STROKES) {
            if let Some(code) = number(Magnetic::Dks(number_, Stroke::Key)) {
                self.outputs[place] = code as u8;
            }
            if let Some(moment) = number(Magnetic::Dks(number_, Stroke::Moment)) {
                self.moments[place] = moment as u8;
            }
        }
        // Klawisz puszcza na tej samej głębokości, na której się wciskał.
        for (field, places) in [(Magnetic::DksStart, [0, 3]), (Magnetic::DksFull, [1, 2])] {
            if let Some(depth) = number(field) {
                for place in places {
                    self.points[place] = (depth / POINT_STEP) as u8;
                }
            }
        }
        for (field, place) in [
            (Magnetic::HoldKey, 0),
            (Magnetic::Output, 0),
            (Magnetic::TapKey, 1),
        ] {
            if let Some(code) = number(field) {
                self.outputs[place] = code as u8;
            }
        }
        for field in [Magnetic::HoldTime, Magnetic::Delay] {
            if let Some(time) = number(field) {
                self.time = (time / TIME_STEP) as u8;
            }
        }
    }
}

/// Co klawiatura umie zrobić z jednym klawiszem.
pub struct Functions {
    pub kinds: &'static [u16],
    /// Klawisze do wyboru.
    pub keys: &'static [u8],
    /// Czas nowego Mod-Tap i Toggle, w setnych sekundy.
    pub time: u8,
    pub has_toggle_delay: bool,
    /// Głębokości nowego DKS i najgłębsza dozwolona. `None`, gdy klawiatura
    /// ich nie podaje.
    pub points: Option<([u8; STROKES], u32)>,
    /// Czy funkcja zastępuje punkt zadziałania i Rapid Trigger klawisza.
    pub hides_travel: bool,
}

/// Pole, które należy do funkcji, a nie do samego przełącznika.
pub fn is_field(field: Magnetic) -> bool {
    matches!(
        field,
        Magnetic::Dks(..)
            | Magnetic::DksStart
            | Magnetic::DksFull
            | Magnetic::HoldKey
            | Magnetic::TapKey
            | Magnetic::HoldTime
            | Magnetic::Output
            | Magnetic::Delay
            | Magnetic::Macro(..)
    )
}

fn choice(key: u8) -> Setting {
    Setting::Magnetic(key.into(), Magnetic::Function)
}

/// Klawisz bez dodatkowej funkcji może należeć do pary Snap Tap.
fn is_free(draft: &Settings, key: u8) -> bool {
    let function = draft.number(choice(key));
    function.is_none_or(|function| function == u32::from(NONE))
}

impl Functions {
    /// Do wyboru innego klawisza wszystko działa jak zwykłe naciśnięcie.
    pub fn fresh(&self, key: u8, function: u16) -> Extra {
        let mut extra = Extra {
            outputs: [key, 0, 0, 0],
            ..Extra::default()
        };
        match function {
            DKS => {
                extra.moments[0] = moment::WHOLE;
                extra.points = self.points.map_or_else(Default::default, |(own, _)| own);
            }
            MOD_TAP => (extra.outputs[1], extra.time) = (key, self.time),
            TOGGLE if self.has_toggle_delay => extra.time = self.time,
            _ => {}
        }
        extra
    }

    /// Kontrolki zależne od funkcji. Dla zwykłego klawisza nie ma żadnej.
    fn fields(&self, function: u16, extra: &Extra) -> Vec<(Magnetic, Input)> {
        let keys = self.outputs();
        let output = |place: usize| Input::choice(extra.outputs[place].into(), &keys);
        let time = || {
            let time = u32::from(extra.time) * TIME_STEP;
            Input::range(time, TIME_STEP..=1000, TIME_STEP, Unit::Milliseconds)
        };
        match function {
            DKS => {
                let moments = moments();
                let strokes = (1..).zip(0..STROKES);
                let strokes = strokes.flat_map(|(number, place)| {
                    let moment = Input::choice(extra.moments[place].into(), &moments);
                    [
                        (Magnetic::Dks(number, Stroke::Key), output(place)),
                        (Magnetic::Dks(number, Stroke::Moment), moment),
                    ]
                });
                strokes.chain(self.depths(extra)).collect()
            }
            MOD_TAP => vec![
                (Magnetic::HoldKey, output(0)),
                (Magnetic::TapKey, output(1)),
                (Magnetic::HoldTime, time()),
            ],
            TOGGLE if self.has_toggle_delay => {
                vec![(Magnetic::Output, output(0)), (Magnetic::Delay, time())]
            }
            TOGGLE | END => vec![(Magnetic::Output, output(0))],
            _ => Vec::new(),
        }
    }

    fn depths(&self, extra: &Extra) -> Vec<(Magnetic, Input)> {
        let Some((_, deepest)) = self.points else {
            return Vec::new();
        };
        let depth = |place: usize, limits| {
            let depth = u32::from(extra.points[place]) * POINT_STEP;
            Input::range(depth, limits, POINT_STEP, Unit::Travel)
        };
        let start = depth(0, POINT_STEP..=deepest - POINT_STEP);
        let full = depth(1, 2 * POINT_STEP..=deepest);
        vec![(Magnetic::DksStart, start), (Magnetic::DksFull, full)]
    }

    /// Wybór funkcji i jej kontrolki.
    pub fn describe(&self, settings: Settings, key: u8, function: u16, extra: &Extra) -> Settings {
        let kinds = [NONE].iter().chain(self.kinds);
        let kinds: Vec<_> = kinds.map(|&kind| (kind.into(), name(kind))).collect();
        let kinds = Input::choice(function.into(), &Choice::list(&kinds));
        let fields = self.fields(function, extra).into_iter();
        fields.fold(
            settings.with(choice(key), kinds),
            |settings, (field, input)| settings.with(Setting::Magnetic(key.into(), field), input),
        )
    }

    /// Dopasowuje stronę po zmianie funkcji, głębokości DKS albo pary Snap Tap.
    /// `base` to zwykłe działanie klawisza, które funkcja zastępuje.
    pub fn reshape(
        &self,
        stored: &Settings,
        changed: Setting,
        mut draft: Settings,
        base: impl Fn(u8) -> Setting,
    ) -> Settings {
        match changed {
            Setting::Magnetic(id, Magnetic::Function) => {
                let Ok(key) = u8::try_from(id) else {
                    return draft;
                };
                draft = self.reshape_function(stored, key, draft, base(key));
                let is_plain = is_free(&draft, key);
                for pair in SnapPair::ALL {
                    if !pair.keys().contains(&key) {
                        continue;
                    }
                    let own = Setting::SnapTap(pair);
                    if !is_plain {
                        draft = draft.without(own).without(Setting::SnapTapMode(pair));
                    } else if draft.input(own).is_none()
                        && pair.keys().iter().all(|&key| is_free(&draft, key))
                        && let Some(input) = stored.input(own)
                    {
                        draft = draft.with(own, input.clone());
                    }
                }
                draft
            }
            Setting::Magnetic(id, field @ (Magnetic::DksStart | Magnetic::DksFull)) => {
                spread(id, field, draft)
            }
            Setting::SnapTap(pair) => {
                let is_on = draft.is_on(changed) == Some(true);
                for own in pair.keys().map(choice) {
                    if is_on {
                        draft = draft.without(own);
                    } else if draft.input(own).is_none()
                        && let Some(input) = stored.input(own)
                    {
                        draft = draft.with(own, input.clone());
                    }
                }
                draft
            }
            _ => draft,
        }
    }

    /// Gdy klawisz miał już wcześniej tę funkcję, wraca to, co jest
    /// w klawiaturze.
    fn reshape_function(
        &self,
        stored: &Settings,
        key: u8,
        mut draft: Settings,
        base: Setting,
    ) -> Settings {
        let own = choice(key);
        draft.retain(|setting| {
            let is_replaced = matches!(setting, Setting::Magnetic(id, field)
                if id == u16::from(key) && (self.hides_travel || is_field(field)));
            setting != base && (setting == own || !is_replaced)
        });
        let function = draft.number(own).unwrap_or_default() as u16;
        if stored.number(own) == Some(function.into()) {
            let kept = stored.switch(key.into());
            let kept = kept.chain(stored.input(base).map(|input| (base, input)));
            return kept.fold(draft, |draft, (setting, input)| {
                match draft.input(setting).is_some() {
                    true => draft,
                    false => draft.with(setting, input.clone()),
                }
            });
        }
        let fields = self
            .fields(function, &self.fresh(key, function))
            .into_iter();
        fields.fold(draft, |draft, (field, input)| {
            draft.with(Setting::Magnetic(key.into(), field), input)
        })
    }

    fn outputs(&self) -> Arc<[Choice]> {
        let none = [(0, source_label!("device.magnetic.none"))];
        let keys = self.keys.iter().map(|&key| (key.into(), key_name(key)));
        Choice::list(&none.into_iter().chain(keys).collect::<Vec<_>>())
    }
}

/// Pełne wciśnięcie musi być głębiej niż jego początek, więc jeden suwak
/// przesuwa drugi.
fn spread(id: u16, changed: Magnetic, draft: Settings) -> Settings {
    let [start, full] =
        [Magnetic::DksStart, Magnetic::DksFull].map(|field| Setting::Magnetic(id, field));
    let (Some(from), Some(to)) = (draft.number(start), draft.number(full)) else {
        return draft;
    };
    if from < to {
        return draft;
    }
    let mut draft = draft;
    let moved = match changed {
        Magnetic::DksStart => (full, from + POINT_STEP),
        _ => (start, to - POINT_STEP),
    };
    draft.set(moved.0, crate::device::Value::Number(moved.1));
    draft
}

fn name(function: u16) -> &'static str {
    match function {
        DKS => "DKS",
        MOD_TAP => "Mod-Tap",
        TOGGLE => "Toggle",
        END => "END",
        MACRO => source_label!("device.magnetic.macro"),
        _ => source_label!("device.magnetic.none"),
    }
}

/// Układy spoza listy zostają takie, jakie były.
fn moments() -> Arc<[Choice]> {
    Choice::list(&[
        (0, source_label!("device.off")),
        (moment::WHOLE.into(), source_label!("device.dks.whole")),
        (0x01, source_label!("device.dks.press")),
        (0x04, source_label!("device.dks.bottom")),
        (0x20, source_label!("device.dks.lift")),
        (0x80, source_label!("device.dks.release")),
        (0x03, source_label!("device.dks.press_bottom")),
        (0x1f, source_label!("device.dks.press_lift")),
        (0x1c, source_label!("device.dks.bottom_lift")),
        (0x7c, source_label!("device.dks.bottom_release")),
        (0x60, source_label!("device.dks.lift_release")),
        (0x05, source_label!("device.dks.press_and_bottom")),
        (0x81, source_label!("device.dks.press_and_release")),
    ])
}
