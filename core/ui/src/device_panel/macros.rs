//! Makra zapisane w urządzeniu. Każde ma swój numer, a klawisz tylko do niego
//! odsyła, więc edytuje się je osobno, bez rysunku klawiatury.

use gpui::{Context, IntoElement, ParentElement, Styled, div};
use ngine_core::{
    device::{Input, MacroPart, Setting, Topic, macro_name},
    t,
};

use super::Panel;
use crate::widgets::*;

/// Od tej szerokości krok i jego pauza mieszczą się obok siebie.
const TWO_COLUMNS: f32 = 620.;

fn number_of(setting: Setting) -> Option<u8> {
    match setting {
        Setting::Macro(number, _) => Some(number),
        _ => None,
    }
}

impl Panel {
    pub(super) fn macros(
        &self,
        mut controls: Vec<(Setting, &Input)>,
        cx: &mut Context<Self>,
    ) -> gpui::Div {
        let mut numbers: Vec<u8> = controls
            .iter()
            .filter_map(|(setting, _)| number_of(*setting))
            .collect();
        numbers.dedup();
        let chosen = self
            .macro_number
            .filter(|number| numbers.contains(number))
            .or(numbers.first().copied());
        let Some(chosen) = chosen else {
            return div();
        };
        controls.retain(|(setting, _)| number_of(*setting) == Some(chosen));
        let (steps, general): (Vec<_>, Vec<_>) = controls
            .into_iter()
            .partition(|(setting, _)| matches!(setting, Setting::Macro(_, MacroPart::Step(..))));
        let choose = select(
            self.id("macro"),
            t!("device.macro.choose"),
            macro_name(chosen),
            numbers
                .iter()
                .map(|number| macro_name(*number).into())
                .collect(),
            self,
            cx,
            move |panel, index, _| panel.macro_number = numbers.get(index).copied(),
        );
        let is_wide = self.width >= TWO_COLUMNS;
        let step = |setting: Setting| match setting {
            Setting::Macro(_, MacroPart::Step(number, _)) => Some(number),
            _ => None,
        };
        let steps: Vec<_> = steps
            .chunk_by(|(one, _), (other, _)| step(*one) == step(*other))
            .map(|fields| {
                let fields = fields.iter().map(|(setting, input)| {
                    div()
                        .flex_1()
                        .min_w_0()
                        .child(self.control(*setting, input, cx))
                });
                let line = if is_wide {
                    div().flex().items_start().gap_4()
                } else {
                    column().gap_2()
                };
                line.children(fields.collect::<Vec<_>>())
            })
            .collect();
        card(Topic::Macros.title())
            .child(hint(t!("device.macro.hint")))
            .child(choose)
            .children(
                general
                    .into_iter()
                    .map(|(setting, input)| self.control(setting, input, cx).into_any_element())
                    .collect::<Vec<_>>(),
            )
            .children((!steps.is_empty()).then(divider))
            .children(steps)
    }
}
