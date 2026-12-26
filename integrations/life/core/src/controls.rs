//! Kontrolki wspólnego panelu, z których korzysta każda mysz i słuchawki
//! Logitech, niezależnie od protokołu.

use std::sync::Arc;

use ngine_core::device::{Choice, Input, MouseButton, Setting, Settings, Unit};
use ngine_core::t;

use crate::gadget::Dial;

pub type Control = (Setting, Input);

const LEVEL_NAMES: [&str; 5] = ["1", "2", "3", "4", "5"];
const RATES: [(u16, &str); 11] = [
    (125, "125 Hz"),
    (142, "142 Hz"),
    (166, "166 Hz"),
    (200, "200 Hz"),
    (250, "250 Hz"),
    (333, "333 Hz"),
    (500, "500 Hz"),
    (1000, "1000 Hz"),
    (2000, "2000 Hz"),
    (4000, "4000 Hz"),
    (8000, "8000 Hz"),
];

/// Poziomy czułości z profilu. Zero to wyłączony poziom, więc go nie ma na
/// liście. `active` liczymy od zera.
pub fn level_controls(dial: &Dial, levels: &[u16], active: u8) -> Vec<Control> {
    let used: Vec<usize> = (0..levels.len()).filter(|n| levels[*n] != 0).collect();
    let mut list: Vec<Control> = used
        .iter()
        .filter_map(|n| {
            let input = dpi_input(dial, levels[*n])?;
            Some((Setting::DpiStage(*n as u8 + 1), input))
        })
        .collect();
    if list.is_empty() {
        return list;
    }
    let name = |n: usize| (n as u32 + 1, LEVEL_NAMES[n]);
    let working: Vec<_> = used.iter().map(|n| name(*n)).collect();
    let counts: Vec<_> = (0..levels.len()).map(name).collect();
    let active = Input::choice(u32::from(active) + 1, &Choice::list(&working));
    let count = Input::choice(level_count(levels) as u32, &Choice::list(&counts));
    list.push((Setting::ActiveDpiStage, active));
    list.push((Setting::DpiStageCount, count));
    list
}

/// Liczba poziomów do ostatniego włączonego.
pub fn level_count(levels: &[u16]) -> usize {
    levels
        .iter()
        .rposition(|dpi| *dpi != 0)
        .map_or(0, |last| last + 1)
}

/// Nowe poziomy zaczynają od wartości ostatniego.
pub fn edit_levels(levels: &mut [u16], active: &mut u8, changed: &[Setting], after: &Settings) {
    if changed.contains(&Setting::DpiStageCount) {
        let count = number(after, Setting::DpiStageCount) as usize;
        let mut previous = 0;
        for (n, dpi) in levels.iter_mut().enumerate() {
            if n >= count {
                *dpi = 0;
            } else if *dpi == 0 {
                *dpi = previous;
            }
            previous = *dpi;
        }
    }
    for setting in changed {
        match *setting {
            Setting::DpiStage(level) => {
                let place = &mut levels[usize::from(level) - 1];
                if *place != 0 {
                    *place = number(after, *setting) as u16;
                }
            }
            Setting::ActiveDpiStage => *active = number(after, *setting) as u8 - 1,
            _ => {}
        }
    }
    *active = (*active).min(last_level(levels));
}

/// Miejsce ostatniego włączonego poziomu, liczone od zera.
pub fn last_level(levels: &[u16]) -> u8 {
    level_count(levels).saturating_sub(1) as u8
}

/// Suwak z najdrobniejszym krokiem, który trafia tylko w wartości znane myszy.
pub fn dpi_input(dial: &Dial, value: u16) -> Option<Input> {
    let options = &dial.options;
    let (first, last) = (*options.first()?, *options.last()?);
    let mut steps: Vec<u16> = options
        .windows(2)
        .filter_map(|pair| pair[1].checked_sub(pair[0]))
        .filter(|step| *step > 0)
        .collect();
    steps.sort_unstable();
    steps.dedup();
    let step = steps.into_iter().find(|step| {
        let mut positions = (first..=last).step_by(usize::from(*step));
        (last - first).is_multiple_of(*step) && positions.all(|dpi| options.contains(&dpi))
    })?;
    let limits = u32::from(first)..=u32::from(last);
    Some(Input::range(value.into(), limits, step.into(), Unit::Dpi))
}

pub fn rate_input(options: &[u16], value: u16) -> Input {
    let known: Vec<_> = RATES
        .into_iter()
        .filter(|(rate, _)| options.contains(rate))
        .map(|(rate, name)| (rate.into(), name))
        .collect();
    Input::choice(value.into(), &Choice::list(&known))
}

/// `names` mówi, który przycisk leży w którym miejscu pamięci. Jedynego lewego
/// przycisku nie ma na liście, żeby nie dało się stracić klikania.
pub fn button_controls(
    names: &[MouseButton],
    presses: &[u32],
    left: u32,
    actions: &Arc<[Choice]>,
) -> Vec<Control> {
    let only_left = presses.iter().filter(|press| **press == left).count() == 1;
    names
        .iter()
        .zip(presses)
        .filter(|(_, press)| !(only_left && **press == left))
        .map(|(button, press)| (Setting::Button(*button), Input::choice(*press, actions)))
        .collect()
}

/// Te wartości przyjmuje także G535, najbardziej wybredny model.
pub fn sleep_times() -> Arc<[Choice]> {
    Choice::list(&[
        (0, t!("device.off")),
        (1, "1 min"),
        (2, "2 min"),
        (5, "5 min"),
        (10, "10 min"),
        (15, "15 min"),
        (30, "30 min"),
    ])
}

pub fn number(settings: &Settings, setting: Setting) -> u32 {
    settings.number(setting).unwrap_or_default()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn dial(options: &[u16]) -> Dial {
        Dial {
            options: options.into(),
            value: options[0],
        }
    }

    #[test]
    fn a_dpi_slider_never_lands_between_values_the_mouse_knows() {
        let mixed: Vec<u16> = (100..200).chain((200..=1000).step_by(50)).collect();
        let Some(Input::Range { min, max, step, .. }) = dpi_input(&dial(&mixed), 800) else {
            panic!();
        };
        assert_eq!((min, max, step), (100, 1000, 50));
        assert_eq!(dpi_input(&dial(&[400]), 400), None);
        assert_eq!(dpi_input(&dial(&[400, 800, 1000]), 400), None);
    }

    #[test]
    fn the_only_left_click_cannot_be_reassigned() {
        let actions = Choice::list(&[(1, "left"), (2, "right")]);
        let names = |presses: &[u32]| -> Vec<Setting> {
            let buttons = [MouseButton::Left, MouseButton::Extra(2)];
            let list = button_controls(&buttons, presses, 1, &actions);
            list.into_iter().map(|(setting, _)| setting).collect()
        };
        let left = Setting::Button(MouseButton::Left);
        let second = Setting::Button(MouseButton::Extra(2));
        assert_eq!(names(&[1, 2]), [second]);
        assert_eq!(names(&[1, 1]), [left, second]);
    }
}
