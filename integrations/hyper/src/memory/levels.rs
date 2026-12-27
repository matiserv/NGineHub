//! Pięć poziomów rozdzielczości w pamięci myszy, z kolorem każdego z nich.

use ngine_core::config::Rgb;
use ngine_core::device::{Choice, Input, Setting, Settings, Unit};

pub const COUNT: usize = 5;

/// Mysz przełącza przyciskiem tylko włączone poziomy. Panel włącza je
/// po kolei, a inny układ z innego programu zostawia bez zmian.
const MASKS: [(u32, &str); COUNT] = [
    (0b1, "1"),
    (0b11, "2"),
    (0b111, "3"),
    (0b1111, "4"),
    (0b11111, "5"),
];
const NUMBERS: [(u32, &str); COUNT] = [(1, "1"), (2, "2"), (3, "3"), (4, "4"), (5, "5")];

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Level {
    pub dpi: u16,
    pub colour: Rgb,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Levels {
    /// Liczony od zera.
    pub active: u8,
    /// Bit na każdy włączony poziom.
    pub mask: u8,
    pub levels: [Level; COUNT],
}

impl Levels {
    pub fn describe(&self, shown: Settings, max: u16, step: u16) -> Settings {
        let mut shown = shown
            .with(
                Setting::ActiveDpiStage,
                Input::choice(u32::from(self.active) + 1, &Choice::list(&NUMBERS)),
            )
            .with(
                Setting::DpiStageCount,
                Input::choice(self.mask.into(), &Choice::list(&MASKS)),
            );
        for (number, level) in (1..).zip(self.levels) {
            let dpi = Input::range(level.dpi.into(), 200..=max.into(), step.into(), Unit::Dpi);
            shown = shown
                .with(Setting::DpiStage(number), dpi)
                .with(Setting::DpiStageColour(number), Input::Colour(level.colour));
        }
        shown
    }

    /// Przenosi na tabelę z myszy tylko zmiany użytkownika. Poziom przełącza
    /// też przycisk, więc strona mogła już pokazywać stary.
    pub fn change(&mut self, changed: &[Setting], after: &Settings) -> Option<()> {
        for &setting in changed {
            let number = after.number(setting);
            let place = |number: u8| usize::from(number).checked_sub(1);
            match setting {
                Setting::ActiveDpiStage => {
                    self.active = number?.checked_sub(1)?.try_into().ok()?;
                }
                Setting::DpiStageCount => self.mask = number?.try_into().ok()?,
                Setting::DpiStage(level) => {
                    self.levels.get_mut(place(level)?)?.dpi = number?.try_into().ok()?;
                }
                Setting::DpiStageColour(level) => {
                    self.levels.get_mut(place(level)?)?.colour = after.colour(setting)?;
                }
                _ => {}
            }
        }
        if affected(changed) {
            self.active = enabled(self.active, self.mask)?;
        }
        Some(())
    }

    pub fn chosen(settings: &Settings) -> Option<Self> {
        let mut levels = [Level::default(); COUNT];
        for (number, level) in (1..).zip(&mut levels) {
            level.dpi = settings
                .number(Setting::DpiStage(number))?
                .try_into()
                .ok()?;
            level.colour = settings.colour(Setting::DpiStageColour(number))?;
        }
        let mask = settings.number(Setting::DpiStageCount)?.try_into().ok()?;
        let active = settings.number(Setting::ActiveDpiStage)?.checked_sub(1)?;
        Some(Self {
            active: enabled(active.try_into().ok()?, mask)?,
            mask,
            levels,
        })
    }
}

/// Wyłączony poziom nie może być wybrany, więc bierzemy pierwszy włączony.
fn enabled(active: u8, mask: u8) -> Option<u8> {
    let on = |level: &u8| mask & (1 << level) != 0;
    let mut levels = 0..COUNT as u8;
    if levels.contains(&active) && on(&active) {
        return Some(active);
    }
    levels.find(on)
}

/// Czy zmieniło się cokolwiek z tabeli poziomów.
pub fn affected(changed: &[Setting]) -> bool {
    changed.iter().any(|setting| {
        matches!(
            setting,
            Setting::ActiveDpiStage
                | Setting::DpiStageCount
                | Setting::DpiStage(_)
                | Setting::DpiStageColour(_)
        )
    })
}

#[cfg(test)]
pub fn sample() -> Levels {
    let level = |dpi, colour| Level { dpi, colour };
    Levels {
        active: 2,
        mask: 0b11111,
        levels: [
            level(400, Rgb(255, 0, 0)),
            level(800, Rgb(0, 0, 255)),
            level(1600, Rgb(255, 255, 0)),
            level(3200, Rgb(0, 255, 0)),
            level(6400, Rgb(255, 255, 255)),
        ],
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use ngine_core::device::{Origin, Storage, Value};

    #[test]
    fn levels_survive_the_panel_and_the_active_one_is_always_enabled() {
        let empty = Settings::new(Storage::Device, Origin::Device);
        let mut shown = sample().describe(empty, 26000, 50);
        assert_eq!(Levels::chosen(&shown), Some(sample()));
        assert!(shown.set(Setting::DpiStageCount, Value::Number(0b11)));
        assert_eq!(Levels::chosen(&shown).unwrap().active, 0);
        assert_eq!(enabled(1, 0b10100), Some(2));
        assert_eq!(enabled(1, 0), None);
    }
}
