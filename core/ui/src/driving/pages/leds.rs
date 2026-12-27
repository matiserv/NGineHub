//! Diody nad kierownicą.

use crate::driving::Command;
use gpui::{AnyElement, IntoElement, ParentElement, Styled, div, px, rgb};
use ngine_core::driving::Leds;

use super::profile_select;
use crate::driving::{Cx, Panel};
use crate::widgets::*;

#[derive(Clone, Copy, PartialEq)]
enum Kind {
    Off,
    Rpm,
    Fixed,
}

pub fn page(panel: &Panel, cx: &mut Cx) -> AnyElement {
    column()
        .gap_4()
        .child(heading(
            ngine_core::t!("life.leds.title"),
            ngine_core::t!("life.leds.help"),
        ))
        .child(preview(panel, cx))
        .child(settings(panel, cx))
        .into_any_element()
}

fn preview(panel: &Panel, cx: &mut Cx) -> impl IntoElement + use<> {
    let ready = panel.state.wheel.is_ready();
    let mask = if ready { panel.live.leds } else { 0 };
    let lamps = panel
        .source
        .led_order
        .iter()
        .copied()
        .filter(|n| *n < 8)
        .map(|n| {
            let on = mask >> n & 1 == 1;
            div()
                .size(px(20.0))
                .rounded_full()
                .border_1()
                .border_color(rgb(LINE))
                .bg(faded(ACCENT, if on { 1.0 } else { 0.1 }))
        });
    let source = match (&panel.state.telemetry, panel.live.engine) {
        (Some(game), Some(engine)) => {
            ngine_core::t!("life.leds.rpm", engine.rpm, engine.limit)
        }
        _ => ngine_core::t!("life.leds.no_rpm").into(),
    };
    card_with(
        ngine_core::t!("life.leds.now"),
        button(
            "leds-test",
            ngine_core::t!("life.leds.test"),
            ready,
            cx,
            |panel, _| panel.send(Command::TestLeds),
        ),
    )
    .child(row().justify_center().gap_3().py_3().children(lamps))
    .child(hint(source))
}

fn settings(panel: &Panel, cx: &mut Cx) -> impl IntoElement + use<> {
    let leds = panel.profile().leds;
    let kind = match leds {
        Leds::Off => Kind::Off,
        Leds::Rpm { .. } => Kind::Rpm,
        Leds::Fixed(_) => Kind::Fixed,
    };
    let kinds = [
        (Kind::Off, ngine_core::t!("life.leds.off")),
        (Kind::Rpm, ngine_core::t!("life.leds.engine")),
        (Kind::Fixed, ngine_core::t!("life.leds.fixed")),
    ];
    let body = card(ngine_core::t!("life.settings.title"))
        .child(profile_select("leds-profile", panel, cx))
        .child(choices("leds-kind", kind, &kinds, cx, |panel, kind, cx| {
            let all = u8::MAX
                .checked_shr(8u32.saturating_sub(panel.source.led_groups.len() as u32))
                .unwrap_or_default();
            panel.edit_profile(cx, |p| {
                p.leds = match kind {
                    Kind::Off => Leds::Off,
                    Kind::Rpm => Leds::RPM,
                    Kind::Fixed => Leds::Fixed(all),
                };
            });
        }));
    match leds {
        Leds::Off => body,
        Leds::Rpm { first, flash } => body
            .child(slider(
                "leds-first",
                ngine_core::t!("life.leds.first"),
                f32::from(first) / 100.0,
                ngine_core::t!("life.leds.first_value"),
                ACCENT,
                panel,
                cx,
                move |panel, value, cx| {
                    let first = ((value * 100.0).round() as u8).min(flash - 5);
                    panel.edit_profile(cx, |p| p.leds = Leds::Rpm { first, flash });
                },
            ))
            .child(slider(
                "leds-flash",
                ngine_core::t!("life.leds.flash"),
                f32::from(flash) / 100.0,
                ngine_core::t!("life.leds.flash_value"),
                ACCENT,
                panel,
                cx,
                move |panel, value, cx| {
                    let flash = ((value * 100.0).round() as u8).max(first + 5);
                    panel.edit_profile(cx, |p| p.leds = Leds::Rpm { first, flash });
                },
            ))
            .child(hint(ngine_core::t!("life.leds.sources"))),
        Leds::Fixed(mask) => {
            let pairs: Vec<_> = panel
                .source
                .led_groups
                .iter()
                .take(8)
                .enumerate()
                .map(|(n, name)| {
                    column()
                        .items_center()
                        .gap_2()
                        .child(toggle(format!("leds-pair-{n}"), mask >> n & 1 == 1, cx, {
                            move |panel, cx| {
                                panel.edit_profile(cx, |p| p.leds = Leds::Fixed(mask ^ 1 << n));
                            }
                        }))
                        .child(hint(name()))
                })
                .collect();
            body.child(row().justify_around().children(pairs))
        }
    }
}
