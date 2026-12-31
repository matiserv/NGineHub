//! Studio diagnostics are a read-only projection of the router's decisions.
use super::{source_name, trigger_name};
use crate::widgets::{GOOD, TEXT, TEXT_DIM, WARNING, column, divider, hint, row, warning};
use gpui::{App, Div, Global, ParentElement, Styled, rgb};
use ngine_core::{
    game::{Diagnostics, EventRecord, EventStats, Outcome, Title, Trigger},
    i18n::decimal,
    t,
};

struct Demo(Diagnostics);
impl Global for Demo {}

/// Only the isolated desktop preview can supply a simulated snapshot.
#[cfg(debug_assertions)]
pub fn preview_game_stats(cx: &mut App, data: Diagnostics) {
    if cx.has_global::<crate::host::Preview>() {
        cx.set_global(Demo(data));
    }
}

pub(crate) fn preview(cx: &App) -> Option<&Diagnostics> {
    cx.try_global::<Demo>().map(|demo| &demo.0)
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum State {
    Preview,
    Waiting,
    Active,
    Ended,
}

pub(crate) struct Panel<'a> {
    state: State,
    game: Title,
    stats: Option<&'a EventStats>,
    demo: bool,
}

impl<'a> Panel<'a> {
    pub(crate) fn new(pin: Title, data: Option<&'a Diagnostics>, demo: bool) -> Self {
        let Some(data) = data else {
            return Self {
                state: State::Preview,
                game: pin,
                stats: None,
                demo: false,
            };
        };
        let selected = Title::from(data.selected.as_str());
        let matches = |game: Title| pin.as_str().is_empty() || pin == game;
        // A retained last-game record is useful after a disconnect. Never
        // present it under a new game or a different layer's pinned title.
        let stats = data.stats.as_ref().filter(|stats| {
            !stats.game.as_str().is_empty()
                && matches(stats.game)
                && (selected.as_str().is_empty() || stats.game == selected)
        });
        let (state, game) =
            if !selected.as_str().is_empty() && matches(selected) && data.active != 0 {
                (State::Active, selected)
            } else if let Some(stats) = stats {
                (State::Ended, stats.game)
            } else {
                (State::Waiting, pin)
            };
        Self {
            state,
            game,
            stats,
            demo,
        }
    }

    pub(crate) fn summary(&self) -> String {
        if self.demo || self.state == State::Preview {
            return t!("hub.sync.stats_demo").to_owned();
        }
        if self.state == State::Ended {
            return t!("hub.sync.stats_ended").to_owned();
        }
        match self.stats {
            Some(s) if s.errors > 0 => format!("{} · {}", t!("hub.sync.stats_errors"), s.errors),
            Some(s) if s.samples > 0 => format!("p95 · {}", duration(s.p95_us)),
            _ => "—".into(),
        }
    }

    pub(crate) fn details(&self) -> Div {
        let mut body = column().min_w_0().gap_3();
        if self.demo {
            body = body.child(warning(t!("hub.sync.stats_simulated")));
        }
        let label = match self.state {
            State::Preview => return body.child(hint(t!("hub.sync.stats_simulated"))),
            State::Waiting => return body.child(hint(t!("hub.sync.game_wait_action"))),
            State::Active => t!("hub.sync.game_active"),
            State::Ended => t!("hub.sync.stats_last_game"),
        };
        body = body.child(hint(format!("{label} · {}", self.game.as_str())).truncate());
        let Some(stats) = self.stats.filter(|s| s.received > 0) else {
            return body.child(hint(t!("hub.sync.stats_empty")));
        };
        let counts = [
            (t!("hub.sync.stats_received"), stats.received, TEXT),
            (t!("hub.sync.stats_accepted"), stats.accepted, GOOD),
            (t!("hub.sync.stats_duplicates"), stats.duplicates, TEXT),
            (t!("hub.sync.stats_standby"), stats.standby, TEXT),
            (t!("hub.sync.stats_errors"), stats.errors, WARNING),
        ];
        body = body.child(
            column()
                .gap_1()
                .children(counts.map(|(label, value, color)| {
                    line(
                        label,
                        value.to_string(),
                        if value > 0 { color } else { TEXT_DIM },
                    )
                })),
        );
        if stats.samples > 0 {
            let times = [
                (t!("hub.sync.stats_last"), stats.last_us),
                ("p50", stats.p50_us),
                ("p95", stats.p95_us),
            ];
            body = body.child(divider()).child(
                column()
                    .gap_1p5()
                    .child(line(
                        t!("hub.sync.stats_time"),
                        format!("n = {}", stats.samples),
                        TEXT_DIM,
                    ))
                    .child(
                        row()
                            .justify_between()
                            .gap_2()
                            .flex_wrap()
                            .children(times.map(|(label, us)| {
                                column()
                                    .child(hint(label))
                                    .child(hint(duration(us)).text_color(rgb(TEXT)))
                            })),
                    )
                    .child(hint(t!("hub.sync.stats_scope"))),
            );
        }
        if !stats.recent.is_empty() {
            body = body.child(divider()).child(
                column()
                    .gap_2()
                    .child(hint(t!("hub.sync.stats_recent")).text_color(rgb(TEXT)))
                    .children(stats.recent.iter().take(4).map(record)),
            );
        }
        body.child(hint(t!("hub.sync.stats_note")))
    }
}

fn line(label: impl Into<gpui::SharedString>, value: String, color: u32) -> Div {
    row()
        .justify_between()
        .gap_2()
        .child(hint(label).min_w_0())
        .child(hint(value).flex_none().text_color(rgb(color)))
}

fn duration(us: u64) -> String {
    if us < 1000 {
        format!("{us} µs")
    } else {
        format!("{} ms", decimal(us as f32 / 1000., 2))
    }
}

fn event_label(event: &EventRecord) -> String {
    let action = match event.trigger {
        Trigger::Any => t!("hub.sync.stats_custom"),
        trigger => trigger_name(trigger),
    };
    if event.event_id == 0 {
        action.to_owned()
    } else {
        format!("#{} · {action}", event.event_id)
    }
}

fn outcome_label(outcome: Outcome) -> (&'static str, u32) {
    match outcome {
        Outcome::Accepted => (t!("hub.sync.stats_new"), GOOD),
        Outcome::Duplicate => (t!("hub.sync.stats_duplicate"), TEXT),
        Outcome::Standby => (t!("hub.sync.stats_skipped"), TEXT_DIM),
        Outcome::Error => (t!("hub.sync.stats_error"), WARNING),
    }
}

fn record(event: &EventRecord) -> Div {
    let (result, color) = outcome_label(event.outcome);
    column()
        .child(line(event_label(event), duration(event.latency_us), TEXT))
        .child(line(source_name(event.source), result.to_owned(), color))
}

#[cfg(test)]
mod tests {
    use super::*;
    use ngine_core::game::Source;

    fn snapshot() -> Diagnostics {
        Diagnostics {
            selected: "orbit".to_owned(),
            active: Source::GameSense.mask(),
            stats: Some(EventStats {
                game: "orbit".into(),
                received: 7,
                accepted: 4,
                duplicates: 1,
                standby: 2,
                samples: 3,
                ..Default::default()
            }),
            ..Default::default()
        }
    }

    #[test]
    fn counters_belong_to_one_game_and_never_leak_into_a_different_layer() {
        let all = Title::default();
        let mut data = snapshot();
        let panel = Panel::new(all, Some(&data), false);
        assert_eq!(panel.state, State::Active);
        assert_eq!(panel.stats.unwrap().received, 7);
        let other = Panel::new("other".into(), Some(&data), false);
        assert_eq!(other.state, State::Waiting);
        assert!(other.stats.is_none());
        data.selected = "other".into();
        assert!(Panel::new(all, Some(&data), false).stats.is_none());
        data.selected.clear();
        data.active = 0;
        let ended = Panel::new("Orbit.EXE".into(), Some(&data), false);
        assert_eq!(ended.state, State::Ended);
        assert_eq!(ended.stats.unwrap().accepted, 4);
        assert!(
            Panel::new("other".into(), Some(&data), false)
                .stats
                .is_none()
        );
        data.stats = None;
        assert_eq!(Panel::new(all, Some(&data), false).state, State::Waiting);
    }

    #[test]
    fn zero_latency_is_a_measurement_and_simulation_is_always_labeled() {
        let mut data = snapshot();
        let all = Title::default();
        let summary = |data: &Diagnostics| Panel::new(all, Some(data), false).summary();
        assert_eq!(summary(&data), "p95 · 0 µs");
        assert_eq!(duration(999), "999 µs");
        assert_eq!(duration(1250), format!("{} ms", decimal(1.25, 2)));
        data.stats.as_mut().unwrap().samples = 0;
        assert_eq!(summary(&data), "—");
        assert_eq!(
            Panel::new(all, Some(&data), true).summary(),
            t!("hub.sync.stats_demo")
        );
        let preview = Panel::new(all, None, false);
        assert_eq!(preview.state, State::Preview);
        assert!(preview.stats.is_none());
    }

    #[test]
    fn replay_and_standby_have_separate_labels_and_zero_is_not_an_event_id() {
        let mut event = EventRecord {
            event_id: 0,
            source: Source::Chroma,
            outcome: Outcome::Standby,
            trigger: Trigger::Any,
            latency_us: 0,
        };
        assert_eq!(event_label(&event), t!("hub.sync.stats_custom"));
        event.event_id = 4;
        event.trigger = Trigger::Kill;
        assert_eq!(
            event_label(&event),
            format!("#4 · {}", trigger_name(Trigger::Kill))
        );
        assert_ne!(
            outcome_label(Outcome::Duplicate).0,
            outcome_label(Outcome::Standby).0
        );
    }
}
