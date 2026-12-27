//! Wskaźniki bez gestów edycji. Brak danych nie jest pozycją zerową.
use std::f32::consts::TAU;

use crate::widgets::*;
use gpui::{
    Bounds, IntoElement, ParentElement, PathBuilder, Pixels, Styled, canvas, div, point, px,
    relative, rgb,
};
use ngine_core::t;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Missing {
    Waiting,
    Stale,
    Offline,
    Unsupported,
}

impl Missing {
    pub fn label(self) -> &'static str {
        match self {
            Self::Waiting => t!("measurement.waiting"),
            Self::Stale => t!("measurement.stale"),
            Self::Offline => t!("measurement.offline"),
            Self::Unsupported => t!("measurement.unsupported"),
        }
    }
}

pub type Reading<T> = Result<T, Missing>;

fn percentage(value: Reading<f32>) -> String {
    value.map_or_else(|_| "—".into(), percent)
}

/// Pasywny pasek, bez uchwytu suwaka. Wartość jest ułamkiem zakresu.
pub fn level(name: &'static str, value: Reading<f32>, color: u32) -> gpui::Div {
    row()
        .gap_3()
        .child(
            div()
                .w(px(90.0))
                .flex_none()
                .text_color(rgb(TEXT_DIM))
                .child(name),
        )
        .child(
            div()
                .flex_1()
                .min_w_0()
                .h(px(8.0))
                .rounded_full()
                .bg(rgb(if value.is_ok() { TRACK } else { LINE }))
                .children(value.ok().map(|value| {
                    div()
                        .h_full()
                        .rounded_full()
                        .w(relative(value.clamp(0.0, 1.0)))
                        .bg(rgb(color))
                })),
        )
        .child(
            div()
                .flex_none()
                .w(px(48.0))
                .text_right()
                .font_family(DISPLAY)
                .text_color(rgb(if value.is_ok() { TEXT } else { TEXT_DIM }))
                .child(percentage(value)),
        )
}

/// Kąt i osie z jednego raportu. Przy braku raportu wspólny opis przyczyny.
pub fn wheel<const N: usize>(
    angle: Reading<f32>,
    pedals: [(&'static str, Reading<f32>); N],
) -> gpui::Div {
    let text = angle.map_or("—".into(), |angle| {
        format!("{angle:.0}°").replace("-0°", "0°")
    });
    let status = angle.map_or_else(Missing::label, |_| t!("measurement.live"));
    panel_box().child(
        row()
            .flex_wrap()
            .gap_5()
            .child(
                div()
                    .flex_none()
                    .size(px(178.))
                    .child(drawing(angle.unwrap_or(0.0), angle.is_ok())),
            )
            .child(
                column()
                    .flex_1()
                    .min_w(px(206.))
                    .gap_4()
                    .child(
                        row()
                            .gap_3()
                            .child(
                                div()
                                    .flex_none()
                                    .font_family(DISPLAY)
                                    .text_color(rgb(if angle.is_ok() { TEXT } else { TEXT_DIM }))
                                    .text_size(px(40.0))
                                    .line_height(px(46.0))
                                    .child(text),
                            )
                            .child(hint(status)),
                    )
                    .children(
                        pedals
                            .into_iter()
                            .map(|(name, value)| level(name, value, ACCENT)),
                    ),
            ),
    )
}
/// Obrys kierownicy obrócony o podany kąt.
fn drawing(angle: f32, on: bool) -> impl IntoElement {
    canvas(
        |_, _, _| (),
        move |bounds: Bounds<Pixels>, _, window, _| {
            let center = bounds.center();
            let radius = bounds.size.width.min(bounds.size.height) / px(2.0);
            let turn = angle.to_radians();
            // Kąt liczony od góry, zgodnie z ruchem wskazówek zegara.
            let at = |angle: f32, distance: f32| {
                let (sin, cos) = (turn + angle).sin_cos();
                point(
                    center.x + px(sin * distance * radius),
                    center.y - px(cos * distance * radius),
                )
            };
            let mut line = |width: f32, color: u32, points: Vec<gpui::Point<Pixels>>| {
                let mut path = PathBuilder::stroke(px(width));
                for (n, at) in points.into_iter().enumerate() {
                    if n == 0 {
                        path.move_to(at)
                    } else {
                        path.line_to(at)
                    }
                }
                if let Ok(path) = path.build() {
                    window.paint_path(path, rgb(color));
                }
            };
            let arc = |from: f32, to: f32, distance: f32| {
                (0..=48)
                    .map(|n| at(from + (to - from) * n as f32 / 48.0, distance))
                    .collect()
            };
            let (rim, mark) = if on {
                (0x4a505b, ACCENT)
            } else {
                (TRACK, TEXT_FAINT)
            };
            for spoke in [TAU * 0.27, TAU * 0.73, TAU * 0.5] {
                line(14.0, TRACK, vec![at(spoke, 0.24), at(spoke, 0.86)]);
            }
            line(15.0, rim, arc(0.0, TAU + 0.05, 0.9));
            line(15.0, mark, arc(-0.13, 0.13, 0.9));
            line(20.0, TRACK, arc(0.0, TAU + 0.05, 0.16));
        },
    )
    .size_full()
}

/// Mały wykres: w poziomie ruch osi, w pionie to, co widzi gra.
pub fn response_curve(points: [f32; 33]) -> impl IntoElement {
    canvas(
        |_, _, _| (),
        move |bounds: Bounds<Pixels>, _, window, _| {
            let at = |x: f32, y: f32| {
                point(
                    bounds.origin.x + bounds.size.width * ((x + 1.0) / 2.0),
                    bounds.origin.y + bounds.size.height * ((1.0 - y) / 2.0),
                )
            };
            let mut line = |width: f32, color: u32, curve: &[f32; 33]| {
                let mut path = PathBuilder::stroke(px(width));
                path.move_to(at(-1.0, curve[0]));
                for (n, &y) in curve.iter().enumerate().skip(1) {
                    let x = n as f32 / 16.0 - 1.0;
                    path.line_to(at(x, y));
                }
                if let Ok(path) = path.build() {
                    window.paint_path(path, rgb(color));
                }
            };
            line(1.0, TRACK, &std::array::from_fn(|i| i as f32 / 16.0 - 1.0));
            line(2.0, ACCENT, &points);
        },
    )
    .size_full()
}
const DIAL_WIDTH: f32 = 272.0;
const DIAL_HEIGHT: f32 = 200.0;

/// Tarcza: łuk Gry z lewej, Czatu z prawej i wskazówka pokrętła.
pub fn mix_dial(position: Reading<(u8, u8)>, levels: (f32, f32), ducked: bool) -> gpui::Div {
    let balance = position.map(|(game, chat)| (chat as f32 - game as f32) / 100.);
    let drawing = canvas(
        |_, _, _| (),
        move |bounds, _, window, _| draw_dial(bounds, balance, levels, window),
    )
    .w(px(DIAL_WIDTH))
    .h(px(DIAL_HEIGHT));
    let note = match position {
        Err(Missing::Offline) => t!("steel.mix.disconnected"),
        Err(missing) => missing.label(),
        Ok(_) if ducked => t!("steel.mix.ducking"),
        Ok((game, chat)) if game == chat => t!("steel.mix.center"),
        Ok((game, chat)) if game < chat => t!("steel.mix.towards_chat"),
        Ok(_) => t!("steel.mix.towards_game"),
    };
    panel_box()
        .flex_none()
        .w(px(DIAL_WIDTH + 38.))
        .items_center()
        .justify_between()
        .gap_2()
        .child(hint(t!("steel.mix.signal")))
        .child(drawing)
        .child(hint(note))
}

fn draw_dial(
    bounds: Bounds<Pixels>,
    balance: Reading<f32>,
    levels: (f32, f32),
    window: &mut gpui::Window,
) {
    // Łuk ma 220 stopni, a zero stoi na godzinie dwunastej.
    const HALF: f32 = 110.0;
    let center = point(
        bounds.origin.x + bounds.size.width / 2.0,
        bounds.origin.y + px(128.0),
    );
    let at = |degrees: f32, radius: f32| {
        let angle = degrees.to_radians();
        point(
            center.x + px(angle.sin() * radius),
            center.y - px(angle.cos() * radius),
        )
    };
    let mut arc = |from: f32, to: f32, radius: f32, width: f32, color: gpui::Rgba| {
        if (to - from).abs() < 0.5 {
            return;
        }
        let mut path = PathBuilder::stroke(px(width));
        let steps = ((to - from).abs() / 3.0).ceil().max(2.0) as i32;
        path.move_to(at(from, radius));
        for step in 1..=steps {
            path.line_to(at(from + (to - from) * step as f32 / steps as f32, radius));
        }
        if let Ok(path) = path.build() {
            window.paint_path(path, color);
        }
    };
    arc(-HALF, HALF, 100.0, 12.0, rgb(BACKGROUND));
    // Żywy poziom kanałów: rośnie od środka w obie strony.
    let level = |db: f32| ((db + 60.0) / 60.0).clamp(0.0, 1.0) * (HALF - 4.0);
    arc(-3.0, -3.0 - level(levels.0), 100.0, 5.0, rgb(ACCENT));
    arc(3.0, 3.0 + level(levels.1), 100.0, 5.0, rgb(CHAT));
    for tick in -10..=10 {
        let degrees = tick as f32 * HALF / 10.0;
        let passed = balance.is_ok_and(|value| {
            tick != 0
                && (tick as f32 / 10.0) * value > 0.0
                && (tick as f32 / 10.0).abs() <= value.abs() + 0.01
        });
        let color = match (passed, tick < 0) {
            (true, true) => ACCENT,
            (true, false) => CHAT,
            _ => TRACK,
        };
        let long = tick % 5 == 0;
        let mut path = PathBuilder::stroke(px(if long { 2.5 } else { 1.5 }));
        path.move_to(at(degrees, 87.0));
        path.line_to(at(degrees, if long { 76.0 } else { 81.0 }));
        if let Ok(path) = path.build() {
            window.paint_path(path, rgb(color));
        }
    }
    let Ok(balance) = balance else { return };
    let ink = TEXT;
    let needle = balance.clamp(-1.0, 1.0) * HALF;
    let mut path = PathBuilder::stroke(px(4.0));
    path.move_to(at(needle, 14.0));
    path.line_to(at(needle, 68.0));
    if let Ok(path) = path.build() {
        window.paint_path(path, rgb(ink));
    }
    let hub = px(9.0);
    let hub = Bounds::new(
        point(center.x - hub, center.y - hub),
        gpui::size(hub * 2.0, hub * 2.0),
    );
    window.paint_quad(gpui::fill(hub, rgb(ink)).corner_radii(px(9.0)));
}

/// Ustawienie balansu przed wyciszeniem kanałów i pomiarem sygnału.
pub fn mix_levels(position: Reading<(u8, u8)>) -> gpui::Div {
    column()
        .gap_2()
        .child(hint(t!("steel.mix.set_levels")))
        .child(level(
            t!("steel.eq.game"),
            position.map(|(game, _)| f32::from(game) / 100.),
            ACCENT,
        ))
        .child(level(
            t!("steel.eq.chat"),
            position.map(|(_, chat)| f32::from(chat) / 100.),
            CHAT,
        ))
}

/// Ta sama kolejność, której użyje wyjście sterownika. Każdy kolor ma literę.
pub fn channel_order(order: ngine_core::lights::channels::Order) -> gpui::Div {
    row().gap_2().children(order.label().chars().map(|name| {
        let color = match name {
            'R' => 0xff807b,
            'G' => 0x62dea2,
            _ => 0x80b6ff,
        };
        row()
            .justify_center()
            .w(px(36.))
            .h(px(24.))
            .rounded_md()
            .text_color(rgb(color))
            .bg(faded(color, 0.12))
            .font_family(DISPLAY)
            .child(name.to_string())
    }))
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn only_a_real_sample_can_show_zero() {
        assert_eq!(percentage(Ok(0.)), "0%");
        assert_eq!(percentage(Ok(0.7)), "70%");
        assert_eq!(percentage(Ok(1.)), "100%");
        let missing = [
            Missing::Waiting,
            Missing::Stale,
            Missing::Offline,
            Missing::Unsupported,
        ];
        let mut labels = std::collections::BTreeSet::new();
        for reason in missing {
            assert_eq!(percentage(Err(reason)), "—");
            assert!(labels.insert(reason.label()));
        }
    }
}
