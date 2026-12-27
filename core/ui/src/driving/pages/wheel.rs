//! Kierownica: podgląd na żywo, zakres obrotu i sprężyna.

use gpui::{AnyElement, IntoElement, ParentElement, SharedString, Styled, div, px};

use crate::driving::Report;
use crate::measurements::{self, Missing, Reading};
use ngine_core::driving::Connection;
use ngine_core::driving::{Axis, LINEAR, curved};

use super::profile_select;
use crate::driving::Advice;
use crate::driving::{Cx, Panel};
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
        .children(trouble(panel))
        .child(live(panel))
        .child(settings(panel, cx))
        .children(
            panel
                .state
                .capabilities
                .is_none_or(|model| model.axes)
                .then(|| axes(panel, cx)),
        )
        .into_any_element()
}

/// Stan kierownicy i profil, który teraz działa.
fn status(panel: &Panel) -> gpui::Div {
    let (text, color) = match &panel.state.wheel {
        Connection::Ready { .. } => (ngine_core::t!("life.panel.ready"), GOOD),
        Connection::Switching => (ngine_core::t!("life.panel.switching"), WARNING),
        Connection::Absent => (ngine_core::t!("life.panel.disconnected"), TEXT_DIM),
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

fn trouble(panel: &Panel) -> Option<gpui::Div> {
    let text = match &panel.state.wheel {
        Connection::Ready { live: true, .. } => return None,
        Connection::Ready { .. } => ngine_core::t!("life.wheel.limited").into(),
        Connection::Switching => panel.advice(Advice::Switching).into(),
        Connection::Absent => ngine_core::t!("life.wheel.absent").into(),
        Connection::Failed(reason) => ngine_core::t!("life.wheel.failure"),
    };
    Some(banner(text))
}

fn reading(connection: &Connection, report: Option<Report>, stale: bool) -> Reading<Report> {
    match connection {
        Connection::Absent | Connection::Failed(_) => Err(Missing::Offline),
        Connection::Switching => Err(Missing::Waiting),
        Connection::Ready { live: false, .. } => Err(Missing::Unsupported),
        Connection::Ready { .. } if stale => Err(Missing::Stale),
        Connection::Ready { .. } => report.ok_or(Missing::Waiting),
    }
}

pub(super) fn sample(panel: &Panel) -> Reading<Report> {
    reading(&panel.state.wheel, panel.live.report, panel.stale_report)
}

fn live(panel: &Panel) -> impl IntoElement + use<> {
    // Podgląd pokazuje zakres, który naprawdę działa, a nie edytowany profil.
    let range = panel.config.profile(panel.state.game).range;
    let report = sample(panel);
    let part = |pick: fn(&Report) -> u8| report.map(|r| f32::from(pick(&r)) / 255.0);
    measurements::wheel(
        report.map(|r| r.angle(range)),
        [
            (ngine_core::t!("life.wheel.clutch"), part(|r| r.clutch)),
            (ngine_core::t!("life.wheel.brake"), part(|r| r.brake)),
            (ngine_core::t!("life.wheel.throttle"), part(|r| r.gas)),
        ],
    )
}

fn settings(panel: &Panel, cx: &mut Cx) -> impl IntoElement + use<> {
    let profile = panel.profile();
    let span = panel.source.range;
    let presets = PRESETS
        .into_iter()
        .filter(|(value, _)| {
            (*value >= span.low)
                && (*value <= span.high)
                && span.from_ratio(span.ratio(*value)) == *value
        })
        .collect::<Vec<_>>();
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
            span.ratio(profile.range),
            format!("{}°", profile.range),
            ACCENT,
            panel,
            cx,
            move |panel, value, cx| {
                let range = span.from_ratio(value);
                panel.edit_profile(cx, |p| p.range = range);
            },
        ))
        .child(choices(
            "range-preset",
            profile.range,
            &presets,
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
                .child(
                    div()
                        .flex_none()
                        .size(px(52.0))
                        .child(measurements::response_curve(std::array::from_fn(|n| {
                            curved(n as f32 / 16. - 1., sensitivity)
                        }))),
                )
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
                .then(|| banner(panel.advice(Advice::Calibrate))),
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

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn an_old_or_missing_frame_cannot_release_the_buttons_or_pedals() {
        let ready = |live| Connection::Ready {
            name: "Test".into(),
            live,
        };
        let frame = Some(Report::default());
        assert_eq!(reading(&ready(true), None, false), Err(Missing::Waiting));
        assert_eq!(reading(&ready(true), frame, true), Err(Missing::Stale));
        assert_eq!(
            reading(&Connection::Absent, frame, true),
            Err(Missing::Offline)
        );
        assert_eq!(
            reading(&ready(false), frame, false),
            Err(Missing::Unsupported)
        );
        let sample = reading(&ready(true), frame, false).unwrap();
        assert_eq!((sample.gas, sample.buttons), (0, 0));
    }
}
