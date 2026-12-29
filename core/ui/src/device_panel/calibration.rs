//! Kalibracja przełączników magnetycznych. Trwa tylko, dopóki widać tę stronę,
//! a jej koniec, także przerwany, zawsze dociera do urządzenia.

use std::time::{Duration, Instant};

use gpui::{AppContext, Context, ParentElement, Styled, div, px, rgb};
use ngine_core::{
    device::{Error, Magnetic, Topic},
    t,
};

use super::{Panel, Tab, restore::listed_by};
use crate::{icons::Icon, widgets::*};

const PAUSE: Duration = Duration::from_millis(30);
/// Zapomniana kalibracja nie może trzymać klawiatury bez końca.
const LONGEST: Duration = Duration::from_secs(15 * 60);
/// Tyle nazw klawiszy wystarcza, żeby wiedzieć, czego szukać.
const NAMED: usize = 12;

#[derive(Default)]
pub(super) enum State {
    #[default]
    Idle,
    /// Pierwsze kliknięcie tylko pokazuje, co trzeba będzie zrobić.
    Asked,
    Running {
        started: Instant,
        progress: Option<Progress>,
    },
    Done,
    Stopped,
    Failed(Error),
}

#[derive(PartialEq)]
pub(super) struct Progress {
    all: usize,
    left: Vec<u16>,
}

impl State {
    pub fn is_running(&self) -> bool {
        matches!(self, Self::Running { .. })
    }

    fn is_from(&self, at: Instant) -> bool {
        matches!(self, Self::Running { started, .. } if *started == at)
    }
}

impl Panel {
    fn start_calibration(&mut self, cx: &mut Context<Self>) {
        if self.busy() || self.is_changed() {
            return;
        }
        let Some(connection) = self.device.connection.clone() else {
            return;
        };
        let started = Instant::now();
        self.travel = None;
        self.calibration = State::Running {
            started,
            progress: None,
        };
        cx.spawn(async move |panel, cx| {
            let opened = cx
                .background_spawn(async move { connection.calibrate() })
                .await;
            let mut stream = match opened {
                Ok(stream) => stream,
                Err(error) => {
                    let _ = panel.update(cx, |panel, cx| {
                        panel.end_calibration(started, State::Failed(error), cx);
                    });
                    return;
                }
            };
            let end = loop {
                let goes_on = panel.read_with(cx, |panel, _| {
                    panel.shown
                        && panel.current_tab() == Some(Tab::Topic(Topic::Response))
                        && panel.calibration.is_from(started)
                });
                if !goes_on.unwrap_or(false) || started.elapsed() > LONGEST {
                    break State::Stopped;
                }
                let (returned, left) = cx
                    .background_spawn(async move {
                        let left = stream.remaining();
                        (stream, left)
                    })
                    .await;
                stream = returned;
                match left {
                    Ok(left) if left.is_empty() => break State::Done,
                    Ok(left) => {
                        let _ =
                            panel.update(cx, |panel, cx| panel.show_progress(started, left, cx));
                    }
                    Err(error) => break State::Failed(error),
                }
                cx.background_executor().timer(PAUSE).await;
            };
            // Porzucenie wysyła polecenie końca, więc też nie w wątku okna.
            cx.background_spawn(async move { drop(stream) }).await;
            let _ = panel.update(cx, |panel, cx| panel.end_calibration(started, end, cx));
        })
        .detach();
    }

    fn show_progress(&mut self, at: Instant, left: Vec<u16>, cx: &mut Context<Self>) {
        let State::Running { started, progress } = &mut self.calibration else {
            return;
        };
        if *started != at {
            return;
        }
        // Pierwsza odpowiedź może już pomijać gotowe klawisze, ale różnica
        // dotyczy tylko licznika.
        let all = progress.as_ref().map_or(left.len(), |shown| shown.all);
        let now = Some(Progress { all, left });
        if *progress != now {
            *progress = now;
            cx.notify();
        }
    }

    fn end_calibration(&mut self, at: Instant, end: State, cx: &mut Context<Self>) {
        if self.calibration.is_from(at) {
            self.calibration = end;
            cx.notify();
        }
    }

    /// `None`, gdy urządzenie nie umie się kalibrować.
    pub(super) fn calibration(&self, cx: &mut Context<Self>) -> Option<gpui::Div> {
        let connection = self.device.connection.as_ref()?;
        if !connection.can_calibrate() {
            return None;
        }
        let ask = |cx: &mut Context<Self>| {
            let is_free = !self.busy() && !self.is_changed();
            row().child(button(
                "calibrate-ask",
                t!("device.calibration"),
                is_free,
                cx,
                |panel, _| panel.calibration = State::Asked,
            ))
        };
        let page = column().gap_2();
        Some(match &self.calibration {
            State::Idle => page.child(ask(cx)),
            State::Asked => {
                let start = primary(
                    "calibrate-start",
                    Icon::Check,
                    t!("device.calibration.start"),
                    cx,
                    Self::start_calibration,
                );
                let cancel = button(
                    "calibrate-cancel",
                    t!("device.history.cancel"),
                    true,
                    cx,
                    |panel, _| {
                        panel.calibration = State::Idle;
                    },
                );
                page.child(hint(t!("device.calibration.hint")))
                    .child(row().gap_2().flex_wrap().child(start).child(cancel))
            }
            State::Running { progress, .. } => {
                let stop = button(
                    "calibrate-stop",
                    t!("device.calibration.stop"),
                    true,
                    cx,
                    |panel, _| panel.calibration = State::Stopped,
                );
                let shown = match progress {
                    None => page.child(hint(t!("device.calibration.waiting"))),
                    Some(Progress { all, left }) => {
                        let done = all - left.len();
                        let names = left.iter().map(|key| key_label(*key));
                        let part = done as f32 / (*all).max(1) as f32;
                        let bar = div().h(px(4.)).w_full().rounded_full().bg(rgb(LINE)).child(
                            div()
                                .h_full()
                                .rounded_full()
                                .bg(rgb(ACCENT))
                                .w(gpui::relative(part)),
                        );
                        // Przecinek też jest klawiszem.
                        let names = listed_by(" · ", names, NAMED);
                        page.child(bar).child(hint(t!(
                            "device.calibration.progress",
                            done,
                            all,
                            names
                        )))
                    }
                };
                shown.child(row().child(stop))
            }
            State::Done => page
                .child(hint(t!("device.calibration.done")).text_color(rgb(GOOD)))
                .child(ask(cx)),
            State::Stopped => page
                .child(warning(t!("device.calibration.stopped")))
                .child(ask(cx)),
            State::Failed(error) => page.child(warning(error.message())).child(ask(cx)),
        })
    }
}

/// Umowny kod klawisza Fn, który nie ma swojego numeru HID.
const FN: u16 = 0xf0;

fn key_label(key: u16) -> String {
    match key {
        FN => "Fn".into(),
        _ => Magnetic::key(key),
    }
}
