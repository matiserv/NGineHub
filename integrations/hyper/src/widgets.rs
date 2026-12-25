//! Kontrolki okna. Kolory, kroje i kształty są wspólne z programem Ster.

use gpui::{
    AnyElement, Context, Hsla, InteractiveElement, IntoElement, ParentElement, PathBuilder,
    StatefulInteractiveElement, Styled, canvas, div, point, prelude::FluentBuilder, px, rgb,
};

use crate::devices::Polar;
use crate::lighting::Color;
use crate::ui::{Panel, Slider};
pub use ngine_ui::widgets::{
    ACCENT, BACKGROUND, Controls, Icon, LINE, RAISED, SIDEBAR, TEXT, TEXT_DIM, TRACK, VOICE, card,
    column, decibels, faded, heading, hint, icon, percent, row, switch_enabled as switch,
};
pub type Cx<'a> = Context<'a, Panel>;
const DISABLED: f32 = 0.4;

/// Zakładka urządzenia na pasku nad stroną.
pub fn tab(
    index: usize,
    symbol: Icon,
    name: &'static str,
    selected: bool,
    cx: &mut Cx,
    pick: fn(&mut Panel, usize, &mut Cx),
) -> AnyElement {
    let ink = if selected { TEXT } else { TEXT_DIM };
    row()
        .id(("urządzenie", index))
        .min_w_0()
        .gap_2()
        .px_3()
        .h(px(32.0))
        .rounded_md()
        .text_color(rgb(ink))
        .when(selected, |this| this.bg(rgb(RAISED)))
        .when(!selected, |this| {
            this.cursor_pointer()
                .hover(|style| style.text_color(rgb(TEXT)))
                .on_click(cx.listener(move |panel, _, _, cx| pick(panel, index, cx)))
        })
        .child(icon(symbol, 16.0, if selected { ACCENT } else { TEXT_DIM }))
        .child(div().min_w_0().truncate().child(name))
        .into_any_element()
}

/// Ramka z tytułem, która trzyma razem jedną sprawę.
pub fn button(
    id: &'static str,
    symbol: Icon,
    label: &'static str,
    primary: bool,
    cx: &mut Cx,
    click: impl Fn(&mut Panel, &mut Cx) + 'static,
) -> AnyElement {
    if primary {
        ngine_ui::widgets::primary(id, symbol, label, cx, click)
    } else {
        ngine_ui::widgets::button_with(id, symbol, label, true, cx, click)
    }
}

/// Kilka możliwości obok siebie, z których działa najwyżej jedna.
pub fn choices<T: Copy + PartialEq + 'static>(
    current: Option<T>,
    options: &[(T, &'static str)],
    enabled: bool,
    cx: &mut Cx,
    pick: fn(&mut Panel, T, &mut Cx),
) -> AnyElement {
    let tiles: Vec<_> = options
        .iter()
        .map(|&(value, name)| {
            let selected = Some(value) == current;
            row()
                .id(name)
                .flex_1()
                .justify_center()
                .h(px(28.0))
                .px_2()
                .rounded(px(5.0))
                .whitespace_nowrap()
                .when(selected, |this| this.bg(rgb(TRACK)))
                .when(!selected, |this| this.text_color(rgb(TEXT_DIM)))
                .when(enabled, |this| {
                    this.cursor_pointer()
                        .when(!selected, |this| {
                            this.hover(|style| style.text_color(rgb(TEXT)))
                        })
                        .on_click(cx.listener(move |panel, _, _, cx| pick(panel, value, cx)))
                })
                .child(name)
        })
        .collect();
    div()
        .flex()
        .gap(px(2.0))
        .p(px(3.0))
        .rounded_lg()
        .bg(rgb(BACKGROUND))
        .when(!enabled, |this| this.opacity(DISABLED))
        .children(tiles)
        .into_any_element()
}

/// Próbki kolorów w jednym rzędzie. Wybraną otacza obwódka.
pub fn swatches(
    current: Color,
    colors: &'static [(&'static str, Color)],
    enabled: bool,
    cx: &mut Cx,
    pick: fn(&mut Panel, Color, &mut Cx),
) -> AnyElement {
    let dots = colors.iter().map(|&(name, color)| {
        let [r, g, b] = color.map(u32::from);
        div()
            .id(name)
            .p(px(3.0))
            .rounded_full()
            .border_2()
            .border_color(if color == current {
                rgb(TEXT)
            } else {
                faded(TEXT, 0.0)
            })
            .when(enabled, |this| {
                this.cursor_pointer()
                    .on_click(cx.listener(move |panel, _, _, cx| pick(panel, color, cx)))
            })
            .child(
                div()
                    .size(px(18.0))
                    .rounded_full()
                    .bg(rgb(r << 16 | g << 8 | b)),
            )
    });
    row()
        .justify_between()
        .when(!enabled, |this| this.opacity(DISABLED))
        .child("Kolor")
        .child(row().gap(px(2.0)).children(dots))
        .into_any_element()
}

/// Kafelek charakterystyki z jej wykresem.
pub fn polar_tile(
    polar: Polar,
    name: &'static str,
    selected: bool,
    enabled: bool,
    cx: &mut Cx,
    pick: fn(&mut Panel, Polar, &mut Cx),
) -> AnyElement {
    let ink = if selected { ACCENT } else { TEXT_DIM };
    column()
        .id(name)
        .flex_1()
        .items_center()
        .gap_2()
        .py_3()
        .rounded_md()
        .border_1()
        .border_color(rgb(if selected { ACCENT } else { LINE }))
        .when(selected, |this| this.bg(faded(ACCENT, 0.14)))
        .when(!selected, |this| this.text_color(rgb(TEXT_DIM)))
        .when(!enabled, |this| this.opacity(DISABLED))
        .when(enabled, |this| {
            this.cursor_pointer()
                .when(!selected, |this| {
                    this.hover(|style| style.bg(rgb(RAISED)).text_color(rgb(TEXT)))
                })
                .on_click(cx.listener(move |panel, _, _, cx| pick(panel, polar, cx)))
        })
        .child(polar_glyph(polar, rgb(ink).into()))
        .child(name)
        .into_any_element()
}

/// Suwak z podpisem i wartością. Wartość biegnie od 0.0 do 1.0.
#[allow(clippy::too_many_arguments)]
pub fn slider(
    slider: Slider,
    label: &'static str,
    value: f32,
    text: String,
    color: u32,
    enabled: bool,
    panel: &Panel,
    cx: &mut Cx,
) -> AnyElement {
    column()
        .when(!enabled, |view| view.opacity(DISABLED))
        .child(ngine_ui::widgets::slider(
            format!("{slider:?}"),
            label,
            value,
            text,
            color,
            panel,
            cx,
            move |panel, value, cx| {
                if enabled {
                    panel.slide(slider, value, cx);
                }
            },
        ))
        .into_any_element()
}

fn polar_glyph(polar: Polar, color: Hsla) -> impl IntoElement {
    canvas(
        |_, _, _| (),
        move |bounds, _, window, _| {
            let center = bounds.center();
            let radius = bounds.size.width / 2.0 - px(1.0);
            for curve in polar_curves(polar) {
                let mut path = PathBuilder::stroke(px(1.6));
                for (index, (x, y)) in curve.into_iter().enumerate() {
                    let at = point(center.x + radius * x, center.y + radius * y);
                    if index == 0 {
                        path.move_to(at);
                    } else {
                        path.line_to(at);
                    }
                }
                if let Ok(path) = path.build() {
                    window.paint_path(path, color);
                }
            }
        },
    )
    .size(px(30.0))
}

fn polar_curves(polar: Polar) -> Vec<Vec<(f32, f32)>> {
    use std::f32::consts::{PI, TAU};
    const STEPS: usize = 64;
    let trace = |curve: &dyn Fn(f32) -> (f32, f32)| -> Vec<(f32, f32)> {
        (0..=STEPS)
            .map(|step| curve(step as f32 / STEPS as f32 * TAU))
            .collect()
    };
    let ring = |x: f32, y: f32, r: f32| trace(&move |a| (x + r * a.cos(), y + r * a.sin()));
    match polar {
        Polar::Cardioid => vec![trace(&|a| {
            let r = 0.78 * (1.0 + (a - PI / 2.0).cos());
            (r * a.cos() * 0.75, 0.62 - r * a.sin() * 0.95)
        })],
        Polar::Omni => vec![ring(0.0, 0.0, 0.8)],
        Polar::Bidirectional => vec![ring(0.0, -0.45, 0.43), ring(0.0, 0.45, 0.43)],
        Polar::Stereo => vec![ring(-0.38, 0.0, 0.55), ring(0.38, 0.0, 0.55)],
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn fractional_gain_rounds_to_tenths() {
        use ngine_core::i18n::{Language, language};
        let mark = if language() == Language::En { '.' } else { ',' };
        assert_eq!(decibels(19.125), format!("+19{mark}1 dB"));
        assert_eq!(decibels(-9.375), format!("-9{mark}4 dB"));
        assert_eq!(decibels(-0.01), format!("0{mark}0 dB"));
        assert_eq!(percent(0.4), "40%");
    }

    #[test]
    fn glyphs_stay_inside_their_box() {
        for polar in [
            Polar::Cardioid,
            Polar::Omni,
            Polar::Bidirectional,
            Polar::Stereo,
        ] {
            for (x, y) in polar_curves(polar).into_iter().flatten() {
                assert!(x.abs() <= 1.0 && y.abs() <= 1.0, "{polar:?} {x} {y}");
            }
        }
    }
}
