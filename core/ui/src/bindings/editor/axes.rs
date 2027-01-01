//! Per-profile, per-keyboard Xbox axes. No driver is started by the editor.
use super::{Cx, Editor};
use crate::widgets::*;
use gpui::{div, prelude::*, px, relative, rgb};
use ngine_core::{
    analog::{self, Frame, Mapping},
    keys, t,
};
#[cfg(windows)]
use std::time::{Duration, Instant};

#[derive(Default)]
pub(super) struct EditorState {
    group: usize,
    #[cfg(windows)]
    test: Option<(Instant, analog::Feed)>,
    #[cfg(windows)]
    failed: bool,
}

fn name(key: u8) -> String {
    if key == 0 {
        return t!("analog.none").into();
    }
    keys::hid_name(key)
}

fn bars(frame: Frame) -> gpui::Div {
    let labels = ["LX", "LY", "RX", "RY", "LT", "RT"];
    let mut meters = row().gap_3().flex_wrap();
    for (i, label) in labels.into_iter().enumerate() {
        let v = if i < 4 {
            f32::from(frame.sticks[i]) / 32768.
        } else {
            f32::from(frame.triggers[i - 4]) / 255.
        };
        let (start, length) = if i < 4 {
            (0.5 + v.min(0.) / 2., v.abs() / 2.)
        } else {
            (0., v)
        };
        let track = div()
            .relative()
            .h(px(6.))
            .rounded_sm()
            .bg(rgb(TRACK))
            .child(
                div()
                    .absolute()
                    .h_full()
                    .left(relative(start))
                    .w(relative(length))
                    .rounded_sm()
                    .bg(rgb(ACCENT)),
            )
            .when(i < 4, |b| {
                b.child(
                    div()
                        .absolute()
                        .left(relative(0.5))
                        .w(px(1.))
                        .h_full()
                        .bg(rgb(TEXT_DIM)),
                )
            });
        meters = meters.child(
            column()
                .flex_1()
                .min_w(px(88.))
                .gap_1()
                .child(
                    row()
                        .justify_between()
                        .child(label)
                        .child(hint(format!("{:.0}%", v * 100.))),
                )
                .child(track),
        );
    }
    meters
}

impl Editor {
    fn set_axes(&mut self, map: Option<Mapping>, cx: &mut Cx<'_>) {
        self.axes = EditorState {
            group: self.axes.group,
            ..Default::default()
        };
        self.profile.axes = map;
        self.changed(cx);
    }

    pub(super) fn axes(&self, cx: &mut Cx<'_>) -> Option<gpui::Div> {
        if self.mouse {
            return None;
        }
        let source = analog::source(&self.device);
        let demo = self.device.instance.is_empty() && cx.has_global::<crate::host::Preview>();
        let current = self.profile.axes;
        if current.is_none() && source.is_none() && !demo {
            return None;
        }
        let mut panel = card_with(
            t!("analog.title"),
            toggle("axis-enable", current.is_some(), cx, |view, cx| {
                view.set_axes(view.profile.axes.is_none().then(Mapping::default), cx);
            }),
        )
        .gap_3()
        .child(hint(t!("analog.guide")));
        if let Some(note) = source.as_ref().and_then(|board| board.note()) {
            panel = panel.child(hint(note));
        }
        let Some(map) = current else {
            return Some(panel);
        };
        let keys: Vec<u8> = if demo {
            keys::KEYS.iter().map(|k| k.hid).collect()
        } else if let Some(board) = source {
            board.keys().to_vec()
        } else {
            return Some(panel.child(warning(t!("analog.missing"))));
        };
        let group = self.axes.group;
        panel = panel.child(tiles(
            "axis-group",
            group,
            &[
                (0, t!("analog.left")),
                (1, t!("analog.right")),
                (2, t!("analog.triggers")),
            ],
            cx,
            |view, g, cx| {
                view.menu = None;
                view.axes.group = g;
                cx.notify();
            },
        ));
        let labels = [
            "← LX", "→ LX", "↓ LY", "↑ LY", "← RX", "→ RX", "↓ RY", "↑ RY", "LT", "RT",
        ];
        let mut inputs = row().flex_wrap().gap_2();
        for (i, &label) in labels.iter().enumerate().skip(group * 4).take(4) {
            let code = map.keys[i];
            let choices: Vec<u8> = std::iter::once(0)
                .chain(
                    keys.iter()
                        .copied()
                        .filter(|&k| k != 0 && (k == code || !map.keys.contains(&k))),
                )
                .collect();
            inputs = inputs.child(div().flex_1().min_w(px(124.)).child(select(
                format!("axis-key-{i}"),
                label,
                name(code),
                choices.iter().map(|&k| name(k).into()).collect(),
                self,
                cx,
                move |view, choice, cx| {
                    let Some(mut map) = view.profile.axes else {
                        return;
                    };
                    map.keys[i] = choices[choice];
                    view.set_axes(Some(map), cx);
                },
            )));
        }
        panel = panel.child(inputs);
        let mut limits = row().gap_3().flex_wrap();
        for (low, label, value) in [
            (true, t!("analog.dead"), map.dead),
            (false, t!("analog.full"), map.full),
        ] {
            limits = limits.child(div().flex_1().min_w(px(216.)).child(slider(
                format!("axis-limit-{low}"),
                label,
                f32::from(value) / 100.,
                format!("{value}%"),
                ACCENT,
                self,
                cx,
                move |view, value, cx| {
                    let Some(mut map) = view.profile.axes else {
                        return;
                    };
                    let percent = (100. * value.clamp(0., 1.)).round() as u8;
                    if low {
                        map.dead = percent.min(map.full - 1)
                    } else {
                        map.full = percent.max(map.dead + 1)
                    }
                    view.set_axes(Some(map), cx);
                },
            )));
        }
        panel = panel.child(limits);
        if !map.valid() {
            return Some(panel.child(warning(t!("analog.invalid"))));
        }
        if !map.supported(&keys) {
            return Some(panel.child(warning(t!("analog.missing"))));
        }
        if demo {
            return Some(
                panel
                    .child(hint(t!("analog.draft")))
                    .child(bars(map.frame([0, 20000, 0, 49000, 0, 0, 0, 0, 0, 0]))),
            );
        }
        #[cfg(windows)]
        {
            panel = panel.child(button(
                "axis-test",
                if self.axes.test.is_some() {
                    t!("analog.stop")
                } else {
                    t!("analog.preview")
                },
                true,
                cx,
                Self::test_axes,
            ));
            if let Some((_, input)) = &self.axes.test {
                panel = panel
                    .child(hint(t!("analog.draft")))
                    .child(match input.current() {
                        Ok(Some(frame)) => bars(frame),
                        Ok(None) => hint(t!("analog.idle")),
                        Err(_) => warning(t!("analog.missing")),
                    });
            } else if self.axes.failed {
                panel = panel.child(warning(t!("analog.missing")));
            }
        }
        Some(panel)
    }

    #[cfg(windows)]
    fn test_axes(&mut self, cx: &mut Cx<'_>) {
        self.axes.failed = false;
        cx.notify();
        if self.axes.test.take().is_some() {
            return;
        }
        let Some(map) = self.profile.axes else { return };
        let end = Instant::now() + Duration::from_secs(10);
        let Ok(input) = analog::Feed::start(&self.device, map, Some(end)) else {
            self.axes.failed = true;
            return;
        };
        self.axes.test = Some((end, input));
        cx.spawn(async move |entity, cx| {
            loop {
                cx.background_executor()
                    .timer(Duration::from_millis(40))
                    .await;
                let active = entity
                    .update(cx, |v, cx| {
                        if v.axes.test.as_ref().is_none_or(|(t, _)| *t != end) {
                            return false;
                        }
                        if Instant::now() >= end
                            || v.show_macros
                            || !ngine_core::bindings::windows_focused()
                        {
                            v.axes.test = None;
                        }
                        cx.notify();
                        v.axes.test.is_some()
                    })
                    .unwrap_or(false);
                if !active {
                    break;
                }
            }
        })
        .detach();
    }
}
