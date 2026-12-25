//! Kierownica: podgląd na żywo, zakres obrotu i sprężyna.

use std::f32::consts::TAU;

use gpui::{
    AnyElement, Bounds, IntoElement, ParentElement, PathBuilder, Pixels, SharedString, Styled,
    canvas, div, point, px, relative, rgb,
};
use lifengine_core::command::{MAX_RANGE, MIN_RANGE};
use lifengine_core::config::{Axis, LINEAR, curved};
use lifengine_core::report::Report;
use lifengine_core::{Connection, WHEELS};

use super::profile_select;
use crate::panel::Panel;
use crate::widgets::*;

const PRESETS: [(u16, &str); 6] = [
    (270, "270°"),
    (360, "360°"),
    (540, "540°"),
    (720, "720°"),
    (800, "800°"),
    (900, "900°"),
];

pub fn page(panel: &Panel, cx: &mut Cx) -> AnyElement {
    let name = match &panel.state.wheel {
        Connection::Ready { name, .. } => ngine_core::t!("life.wheel.pedals"),
        _ => ngine_core::t!("life.wheel.help").into(),
    };
    column()
        .gap_4()
        .child(heading(ngine_core::t!("life.wheel.title"), name))
        .child(status(panel))
        .children(trouble(&panel.state.wheel))
        .child(live(panel))
        .child(settings(panel, cx))
        .children(has_axes(&panel.state.wheel).then(|| axes(panel, cx)))
        .into_any_element()
}

/// Stan kierownicy i profil, który teraz działa.
fn status(panel: &Panel) -> gpui::Div {
    let (text, color) = match &panel.state.wheel {
        Connection::Ready { .. } => (ngine_core::t!("life.panel.ready"), GOOD),
        Connection::Switching => (ngine_core::t!("life.panel.switching"), WARNING),
        Connection::Absent => (ngine_core::t!("life.panel.disconnected"), TEXT_FAINT),
        Connection::Failed(_) => (ngine_core::t!("life.panel.error"), WARNING),
    };
    let game = panel.state.game.and_then(|n| panel.config.games.get(n));
    let profile = game.map_or(ngine_core::t!("life.panel.default").into(), |game| {
        game.name.clone()
    });
    let line = |symbol, ink, text: SharedString| {
        row()
            .gap_2()
            .min_w_0()
            .child(icon(symbol, 16.0, ink))
            .child(div().min_w_0().truncate().child(text))
    };
    panel_box().child(
        row()
            .gap_6()
            .child(line(Icon::Wheel, color, text.into()))
            .child(line(Icon::Gamepad, TEXT_DIM, profile.into())),
    )
}

fn trouble(connection: &Connection) -> Option<gpui::Div> {
    let text = match connection {
        Connection::Ready { live: true, .. } => return None,
        Connection::Ready { .. } => ngine_core::t!("life.wheel.limited").into(),
        Connection::Switching => ngine_core::t!("life.wheel.switching").into(),
        Connection::Absent => ngine_core::t!("life.wheel.absent").into(),
        Connection::Failed(reason) => ngine_core::t!("life.wheel.failure"),
    };
    Some(banner(text))
}

fn live(panel: &Panel) -> impl IntoElement + use<> {
    // Podgląd pokazuje zakres, który naprawdę działa, a nie edytowany profil.
    let range = panel.config.profile(panel.state.game).range;
    let ready = panel.state.wheel.is_live();
    let report = panel.live.report.filter(|_| ready);
    let angle = report.map(|r| r.angle(range));
    let text = angle.map_or("–".into(), |angle| {
        format!("{angle:.0}°").replace("-0°", "0°")
    });
    let part = |pick: fn(&Report) -> u8| report.map_or(0.0, |r| f32::from(pick(&r)) / 255.0);
    panel_box().child(
        row()
            .gap(px(36.0))
            .child(
                div()
                    .flex_none()
                    .size(px(190.0))
                    .child(drawing(angle.unwrap_or(0.0), angle.is_some())),
            )
            .child(
                column()
                    .flex_1()
                    .min_w_0()
                    .gap_4()
                    .child(
                        div()
                            .font_family(DISPLAY)
                            .text_size(px(44.0))
                            .line_height(px(48.0))
                            .child(text),
                    )
                    .child(pedal(
                        ngine_core::t!("life.wheel.clutch"),
                        part(|r| r.clutch),
                    ))
                    .child(pedal(ngine_core::t!("life.wheel.brake"), part(|r| r.brake)))
                    .child(pedal(
                        ngine_core::t!("life.wheel.throttle"),
                        part(|r| r.gas),
                    )),
            ),
    )
}

fn pedal(name: &'static str, value: f32) -> gpui::Div {
    row()
        .gap_4()
        .child(
            div()
                .flex_none()
                .w(px(70.0))
                .text_color(rgb(TEXT_DIM))
                .child(name),
        )
        .child(
            div()
                .flex_1()
                .h(px(8.0))
                .rounded_full()
                .bg(rgb(TRACK))
                .child(
                    div()
                        .h_full()
                        .rounded_full()
                        .w(relative(value))
                        .bg(rgb(ACCENT)),
                ),
        )
        .child(
            div()
                .flex_none()
                .w(px(44.0))
                .text_right()
                .font_family(DISPLAY)
                .child(percent(value)),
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

fn settings(panel: &Panel, cx: &mut Cx) -> impl IntoElement + use<> {
    let profile = panel.profile();
    let span = f32::from(MAX_RANGE - MIN_RANGE);
    let spring_note = if panel.game.is_some() {
        ngine_core::t!("life.wheel.spring_game")
    } else {
        ngine_core::t!("life.wheel.spring_desktop")
    };
    card(ngine_core::t!("life.settings.title"))
        .child(profile_select("wheel-profile", panel, cx))
        .child(slider(
            "range",
            ngine_core::t!("life.gadgets.range"),
            f32::from(profile.range - MIN_RANGE) / span,
            format!("{}°", profile.range),
            ACCENT,
            panel,
            cx,
            move |panel, value, cx| {
                let range = MIN_RANGE + (value * span / 10.0).round() as u16 * 10;
                panel.edit_profile(cx, |p| p.range = range);
            },
        ))
        .child(choices(
            "range-preset",
            profile.range,
            &PRESETS,
            cx,
            |panel, range, cx| {
                panel.edit_profile(cx, |p| p.range = range);
            },
        ))
        .child(hint(ngine_core::t!("life.wheel.range_hint")))
        .child(divider())
        .child(slider(
            "spring",
            ngine_core::t!("life.wheel.center"),
            f32::from(profile.spring) / 100.0,
            format!("{}%", profile.spring),
            ACCENT,
            panel,
            cx,
            |panel, value, cx| {
                let spring = (value * 20.0).round() as u8 * 5;
                panel.edit_profile(cx, |p| p.spring = spring);
            },
        ))
        .child(hint(spring_note))
        .child(divider())
        .child(damping(panel, cx))
}

fn damping(panel: &Panel, cx: &mut Cx) -> gpui::Div {
    if panel.game.is_some() {
        return hint(ngine_core::t!("life.wheel.damper_game"));
    }
    let damping = panel.profile().damping;
    column()
        .gap_4()
        .child(slider(
            "damping",
            ngine_core::t!("life.force.damper"),
            f32::from(damping) / 100.0,
            format!("{damping}%"),
            ACCENT,
            panel,
            cx,
            |panel, value, cx| {
                let damping = (value * 20.0).round() as u8 * 5;
                panel.edit_profile(cx, |p| p.damping = damping);
            },
        ))
        .child(hint(ngine_core::t!("life.wheel.damper_desktop")))
}

/// Krzywe liczy sterownik, a zna on tylko niektóre modele.
fn has_axes(connection: &Connection) -> bool {
    match connection {
        Connection::Ready { name, .. } => WHEELS
            .iter()
            .any(|wheel| wheel.name == name && wheel.axes.is_some()),
        _ => true,
    }
}

fn axes(panel: &Panel, cx: &mut Cx) -> impl IntoElement + use<> {
    let profile = panel.profile();
    let rows: Vec<_> = Axis::ALL
        .into_iter()
        .map(|(axis, name)| {
            let sensitivity = profile.curves.of(axis);
            let text = match sensitivity {
                LINEAR => ngine_core::t!("life.wheel.linear").into(),
                other => other.to_string(),
            };
            row()
                .gap_4()
                .child(div().flex_none().size(px(52.0)).child(graph(sensitivity)))
                .child(div().flex_1().min_w_0().child(slider(
                    format!("curve-{axis:?}"),
                    ngine_core::i18n::label(name),
                    f32::from(sensitivity) / 100.0,
                    text,
                    ACCENT,
                    panel,
                    cx,
                    move |panel, value, cx| {
                        let sensitivity = (value * 20.0).round() as u8 * 5;
                        panel.edit_profile(cx, |p| *p.curves.of_mut(axis) = sensitivity);
                    },
                )))
        })
        .collect();
    let curved = profile.curves != Default::default();
    card(ngine_core::t!("life.wheel.sensitivity"))
        .children(
            panel
                .live
                .turn_wheel
                .then(|| banner(ngine_core::t!("life.wheel.turn"))),
        )
        .child(div().grid().grid_cols(2).gap_x_6().gap_y_4().children(rows))
        .child(hint(ngine_core::t!("life.wheel.sensitivity_hint")))
        .children(curved.then(|| hint(ngine_core::t!("life.wheel.calibrate"))))
        .child(divider())
        .child(switch(
            "combined",
            ngine_core::t!("life.wheel.combine"),
            ngine_core::t!("life.wheel.combine_hint"),
            profile.combined_pedals,
            cx,
            |panel, cx| panel.edit_profile(cx, |p| p.combined_pedals = !p.combined_pedals),
        ))
}

/// Mały wykres: w poziomie ruch osi, w pionie to, co widzi gra.
fn graph(sensitivity: u8) -> impl IntoElement {
    canvas(
        |_, _, _| (),
        move |bounds: Bounds<Pixels>, _, window, _| {
            let at = |x: f32, y: f32| {
                point(
                    bounds.origin.x + bounds.size.width * ((x + 1.0) / 2.0),
                    bounds.origin.y + bounds.size.height * ((1.0 - y) / 2.0),
                )
            };
            let mut line = |width: f32, color: u32, curve: &dyn Fn(f32) -> f32| {
                let mut path = PathBuilder::stroke(px(width));
                path.move_to(at(-1.0, curve(-1.0)));
                for n in 1..=32 {
                    let x = n as f32 / 16.0 - 1.0;
                    path.line_to(at(x, curve(x)));
                }
                if let Ok(path) = path.build() {
                    window.paint_path(path, rgb(color));
                }
            };
            line(1.0, TRACK, &|x| x);
            line(2.0, ACCENT, &|x| curved(x, sensitivity));
        },
    )
    .size_full()
}
