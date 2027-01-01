//! Wartości ustawiane przeciąganiem na wykresie: czułość, korektor i skok klawisza.

use gpui::{AnyElement, Context, IntoElement, ParentElement, Styled, div, prelude::*, px, rgb};
use ngine_core::{
    config::Rgb,
    device::{Input, Magnetic, Setting, Settings, Unit, Value},
    t,
};

use super::{Panel, view::Target};
use crate::{stage, widgets::*};

const GRAPH: f32 = 230.;
const TRAVEL: f32 = 320.;

/// Zakres z `Input::Range`. Czułość rośnie skokowo, więc jej skala jest
/// logarytmiczna, żeby 400 i 800 DPI nie zlały się na dole wykresu.
#[derive(Clone, Copy, Debug, PartialEq)]
struct Scale {
    min: u32,
    max: u32,
    step: u32,
    logarithmic: bool,
}

impl Scale {
    fn of(input: &Input) -> Option<(Self, u32, Unit)> {
        let Input::Range {
            value,
            min,
            max,
            step,
            unit,
        } = *input
        else {
            return None;
        };
        let scale = Self {
            min,
            max,
            step,
            logarithmic: unit == Unit::Dpi && min > 0,
        };
        Some((scale, value, unit))
    }

    fn position(self, value: u32) -> f32 {
        let (value, min, max) = (value as f32, self.min as f32, self.max as f32);
        if max <= min {
            0.
        } else if self.logarithmic {
            (value / min).ln() / (max / min).ln()
        } else {
            (value - min) / (max - min)
        }
    }

    /// Najbliższa wartość, którą urządzenie przyjmuje.
    fn value(self, position: f32) -> u32 {
        let position = position.clamp(0., 1.);
        let (min, max) = (self.min as f32, self.max as f32);
        let wanted = if self.logarithmic {
            min * (max / min).powf(position)
        } else {
            min + (max - min) * position
        };
        let steps = (self.max - self.min) / self.step;
        let chosen = ((wanted - min) / self.step as f32).round().max(0.) as u32;
        self.min + chosen.min(steps) * self.step
    }
}

struct Handle {
    setting: Setting,
    target: Target,
    scale: Scale,
    value: u32,
    unit: Unit,
    colour: Rgb,
}

impl Panel {
    /// Poziomy czułości albo pasma korektora jako punkty na jednej linii.
    pub(super) fn graph(
        &self,
        draft: &Settings,
        controls: &[(Setting, &Input)],
        picked: Option<Target>,
        cx: &mut Context<Self>,
    ) -> Option<AnyElement> {
        let handles: Vec<_> = controls
            .iter()
            .filter_map(|(setting, input)| {
                let target = match setting {
                    Setting::DpiStage(number) => Target::Stage(*number),
                    Setting::EqualiserBand(hertz) => Target::Band(*hertz),
                    _ => return None,
                };
                let (scale, value, unit) = Scale::of(input)?;
                let own = match target {
                    Target::Stage(number) => draft.colour(Setting::DpiStageColour(number)),
                    _ => None,
                };
                Some(Handle {
                    setting: *setting,
                    target,
                    scale,
                    value,
                    unit,
                    colour: own.unwrap_or(Rgb(255, 107, 44)),
                })
            })
            .collect();
        if handles.is_empty() {
            return None;
        }
        let count = handles.len() as f32;
        let across = |n: usize| (n as f32 + 0.5) / count;
        let level = handles.iter().find_map(|handle| match handle.unit {
            Unit::HalfDecibels { zero } => Some(handle.scale.position(zero)),
            _ => None,
        });
        let dots = handles
            .iter()
            .enumerate()
            .map(|(n, handle)| stage::Dot {
                x: across(n),
                y: handle.scale.position(handle.value),
                colour: handle.colour,
                selected: picked == Some(handle.target),
            })
            .collect();
        let labels: Vec<_> = handles
            .iter()
            .map(|handle| {
                let target = handle.target;
                let text = column()
                    .items_center()
                    .min_w_0()
                    .child(hint(handle.setting.label()))
                    .child(
                        div()
                            .font_family(DISPLAY)
                            .text_xs()
                            .whitespace_nowrap()
                            .child(handle.unit.format(handle.value)),
                    );
                tile_box(
                    self.id(format_args!("point-{:?}", handle.setting)),
                    picked == Some(target),
                    cx,
                )
                .flex_1()
                .min_w_0()
                .overflow_hidden()
                .on_click(cx.listener(move |panel, _, _, cx| {
                    panel.picked = Some(target);
                    cx.notify();
                }))
                .child(text)
            })
            .collect();
        let points: Vec<_> = handles
            .iter()
            .map(|handle| (handle.setting, handle.target, handle.scale))
            .collect();
        let area = drag_area(
            self.id("graph").into(),
            stage::INSET,
            self,
            cx,
            move |panel, (x, y), _| {
                // Złapany punkt zostaje w ręce, nawet gdy mysz zjedzie w bok.
                let nearest = ((x * points.len() as f32) as usize).min(points.len() - 1);
                let held = *panel.grabbed.get_or_insert(points[nearest].0);
                if let Some((setting, target, scale)) =
                    points.iter().find(|(setting, ..)| *setting == held)
                {
                    panel.picked = Some(*target);
                    panel.change(*setting, Value::Number(scale.value(1. - y)));
                }
            },
        );
        let graph = column()
            .gap_2()
            .flex_1()
            .min_w_0()
            .child(
                div()
                    .relative()
                    .w_full()
                    .h(px(GRAPH))
                    .rounded_md()
                    .bg(rgb(BACKGROUND))
                    .cursor_pointer()
                    .child(stage::curve(dots, level))
                    .child(area),
            )
            .child(
                div()
                    .flex()
                    .gap_1()
                    .px(px(stage::INSET - 4.))
                    .children(labels),
            )
            .child(hint(t!("device.graph_hint")));
        Some(graph.into_any_element())
    }

    /// Przekrój przełącznika z przesuwanym punktem zadziałania.
    pub(super) fn travel(
        &self,
        draft: &Settings,
        controls: &[(Setting, &Input)],
        cx: &mut Context<Self>,
    ) -> Option<AnyElement> {
        let key = controls.iter().find_map(|(setting, _)| match setting {
            Setting::Magnetic(id, _) => Some(*id),
            _ => None,
        });
        let binding = |global, field| {
            key.map(|key| Setting::Magnetic(key, field))
                .filter(|s| draft.value(*s).is_some())
                .unwrap_or(global)
        };
        let actuation = binding(Setting::ActuationPoint, Magnetic::Actuation);
        let press = binding(Setting::RapidTriggerPress, Magnetic::Press);
        let release = binding(Setting::RapidTriggerRelease, Magnetic::Release);
        let top = binding(Setting::TopDeadZone, Magnetic::Top);
        let bottom = binding(Setting::BottomDeadZone, Magnetic::Bottom);
        let secondary = key.map(|id| {
            let field = if draft
                .input(Setting::Magnetic(id, Magnetic::DksStart))
                .is_none()
                && controls
                    .iter()
                    .any(|(s, _)| *s == Setting::Magnetic(id, Magnetic::DksFull))
            {
                Magnetic::DksFull
            } else {
                Magnetic::Secondary
            };
            Setting::Magnetic(id, field)
        });
        let input = controls
            .iter()
            .find(|(setting, _)| *setting == actuation)?
            .1;
        let (scale, value, unit) = Scale::of(input)?;
        if unit != Unit::Travel {
            return None;
        }
        let full = scale.max.max(1) as f32;
        let mm = |setting| match draft.input(setting) {
            Some(Input::Range {
                unit: Unit::Travel,
                value,
                ..
            }) => Some(*value),
            _ => None,
        };
        let part = |setting| mm(setting).map(|value| value as f32 / full);
        let rapid = draft.is_on(binding(Setting::RapidTrigger, Magnetic::Rapid)) != Some(false);
        let drawing = stage::travel(stage::Travel {
            actuation: value as f32 / full,
            top: part(top).unwrap_or_default(),
            bottom: part(bottom).unwrap_or_default(),
            press: part(press).filter(|_| rapid),
            release: part(release).filter(|_| rapid),
            secondary: secondary.and_then(part),
            sample: self
                .travel
                .and_then(|(id, _, v)| v.filter(|_| Some(id) == key))
                .map(|v| f32::from(v) / 100.),
        });
        let area = drag_area(
            self.id("travel").into(),
            stage::INSET,
            self,
            cx,
            move |panel, (_, y), _| {
                let wanted = (y * full - scale.min as f32) / (full - scale.min as f32).max(1.);
                panel.change(actuation, Value::Number(scale.value(wanted)));
            },
        );
        let mark = |text: String, at: f32| {
            div()
                .absolute()
                .left(px(18.))
                .top(px(stage::INSET + at * (TRAVEL - 2. * stage::INSET) - 9.))
                .font_family(DISPLAY)
                .text_color(rgb(TEXT_DIM))
                .child(text)
        };
        let mut notes = row().flex_wrap().gap_3();
        let fields = [
            (ACCENT, Some(actuation)),
            (GOOD, secondary),
            (ACCENT, rapid.then_some(press)),
            (CHAT, rapid.then_some(release)),
            (WARNING, Some(top)),
            (WARNING, Some(bottom)),
        ];
        for (colour, item) in fields {
            let Some(setting) = item else { continue };
            let Some(depth) = mm(setting) else { continue };
            let label = match setting {
                Setting::Magnetic(_, field) => field.label(),
                _ => setting.label(),
            };
            let value = if self.mixed(setting) {
                t!("device.switch.mixed").into()
            } else {
                unit.format(depth)
            };
            notes = notes.child(
                row()
                    .gap_1()
                    .child(div().size(px(8.)).rounded_full().bg(rgb(colour)))
                    .child(hint(format!("{label} · {value}"))),
            );
        }
        let scene = column()
            .gap_3()
            .child(
                row()
                    .flex_wrap()
                    .justify_between()
                    .gap_2()
                    .child(card_title(t!("device.travel")))
                    .child(hint(t!("device.switch.step", unit.format(scale.step)))),
            )
            .children(
                key.filter(|_| self.switches.ids.len() > 1)
                    .map(|id| hint(t!("device.switch.reference", Magnetic::key(id)))),
            )
            .child(
                div()
                    .relative()
                    .w_full()
                    .h(px(TRAVEL))
                    .rounded_md()
                    .bg(rgb(BACKGROUND))
                    .cursor_pointer()
                    .child(drawing)
                    .child(mark(unit.format(0), 0.))
                    .child(mark(unit.format(scale.max), 1.))
                    .child(
                        mark(unit.format(value), value as f32 / full)
                            .left(gpui::relative(0.24))
                            .text_color(rgb(ACCENT))
                            .text_size(px(16.)),
                    )
                    .child(area),
            )
            .child(notes);
        Some(scene.into_any_element())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_position_gives_a_value_the_device_accepts() {
        let dpi = Input::range(800, 100..=18_050, 50, Unit::Dpi);
        let band = Input::range(24, 0..=48, 1, Unit::HalfDecibels { zero: 24 });
        for input in [dpi, band] {
            let (scale, ..) = Scale::of(&input).unwrap();
            for part in 0..=40 {
                let value = scale.value(part as f32 / 40.);
                let mut settings = Settings::new(
                    ngine_core::device::Storage::Device,
                    ngine_core::device::Origin::Device,
                )
                .with(Setting::Volume, input.clone());
                assert!(
                    settings.set(Setting::Volume, Value::Number(value)),
                    "{value}"
                );
                let back = scale.value(scale.position(value));
                assert_eq!(back, value);
            }
        }
    }
}
