//! Ustawienia, które różne protokoły myszy opisują tak samo.

use std::ops::RangeInclusive;

use crate::{
    device::{Choice, Input, Setting, Settings, Unit, Value, key_name},
    keys::KEYS,
};

/// Wartość spoza sprawdzonego zakresu zostaje na liście jako „Inne”. Suwak
/// pokazałby zamiast niej najbliższą dozwoloną i wprowadziłby w błąd.
pub fn dpi(value: u32, limits: RangeInclusive<u32>, step: u32) -> Input {
    const ROUND: [(u32, &str); 5] = [
        (400, "400 DPI"),
        (800, "800 DPI"),
        (1600, "1600 DPI"),
        (3200, "3200 DPI"),
        (6400, "6400 DPI"),
    ];
    if limits.contains(&value) && (value - limits.start()).is_multiple_of(step) {
        return Input::range(value, limits, step, Unit::Dpi);
    }
    let allowed: Vec<_> = ROUND
        .into_iter()
        .filter(|(dpi, _)| limits.contains(dpi))
        .collect();
    Input::choice(value, &Choice::list(&allowed))
}

/// Częstotliwości, dla których znamy kody w protokołach.
pub const RATES: [(u32, &str); 7] = [
    (125, "125 Hz"),
    (250, "250 Hz"),
    (500, "500 Hz"),
    (1000, "1000 Hz"),
    (2000, "2000 Hz"),
    (4000, "4000 Hz"),
    (8000, "8000 Hz"),
];

pub fn polling_rate(hertz: u32, highest: u32) -> Input {
    let allowed: Vec<_> = RATES
        .into_iter()
        .filter(|(rate, _)| *rate <= highest)
        .collect();
    Input::choice(hertz, &Choice::list(&allowed))
}

/// Kodu protokołu szukamy w tabeli par: częstotliwość i kod.
pub fn rate_code(codes: &[(u32, u8)], hertz: u32) -> Option<u8> {
    let found = codes.iter().find(|(rate, _)| *rate == hertz);
    found.map(|(_, code)| *code)
}

pub fn rate_from_code(codes: &[(u32, u8)], code: u8) -> Option<u32> {
    let found = codes.iter().find(|(_, other)| *other == code);
    found.map(|(rate, _)| *rate)
}

pub fn lift_off(millimetres: u8) -> Input {
    Input::choice(
        millimetres.into(),
        &Choice::list(&[(1, "1 mm"), (2, "2 mm")]),
    )
}

/// Mysz nie może stać na poziomie, którego nie ma w obiegu.
pub fn keep_active_stage(changed: Setting, mut draft: Settings) -> Settings {
    if matches!(changed, Setting::DpiStageCount | Setting::ActiveDpiStage)
        && let Some(count) = draft.number(Setting::DpiStageCount)
        && draft
            .number(Setting::ActiveDpiStage)
            .is_some_and(|active| active > count)
    {
        draft.set(Setting::ActiveDpiStage, Value::Number(count));
    }
    draft
}

/// Klawisze, które można przypisać przyciskowi. Modyfikatorów nie ma, bo
/// protokoły zapisują je w osobnym polu.
pub fn keys() -> impl Iterator<Item = (u8, &'static str)> {
    KEYS.iter()
        .map(|key| key.hid)
        .filter(|&code| code < 0xe0)
        .map(|code| (code, key_name(code)))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::device::{Origin, Storage};

    #[test]
    fn a_sensitivity_outside_the_known_range_is_not_disguised() {
        let known = dpi(800, 200..=6200, 100);
        assert!(matches!(known, Input::Range { value: 800, .. }));
        for unusual in [7000, 850] {
            let input = dpi(unusual, 200..=6200, 100);
            assert_eq!(input.value(), Value::Number(unusual));
            assert!(matches!(input, Input::Choice { .. }));
        }
    }

    #[test]
    fn the_active_stage_never_exceeds_the_count() {
        let stages = |value| Input::range(value, 1..=8, 1, Unit::Level);
        let mut draft = Settings::new(Storage::Device, Origin::Device)
            .with(Setting::DpiStageCount, stages(6))
            .with(Setting::ActiveDpiStage, stages(5));
        assert!(draft.set(Setting::DpiStageCount, Value::Number(2)));
        let draft = keep_active_stage(Setting::DpiStageCount, draft);
        assert_eq!(draft.number(Setting::ActiveDpiStage), Some(2));
    }
}
