//! Podgląd i kalibracja kontrolera. Stan czytamy tylko wtedy, gdy widać tę
//! zakładkę, a przerwana kalibracja zawsze dociera do urządzenia.

use std::time::{Duration, Instant};

use gpui::{
    AnyElement, AppContext, Context, IntoElement, ParentElement, PathBuilder, Styled, canvas, div,
    point, px, relative, rgb,
};
use ngine_core::{
    device::{Error, Hand, Setting, Topic},
    gamepad::{Buttons, Marks, Motor, Reach, State, Step, Tilt, Tuning, Undo},
    i18n::decimal,
    t, trace,
};

use super::{
    Panel, Tab,
    view::{BOX, Controls},
};
use crate::{icons::Icon, widgets::*};

const FRAME: Duration = Duration::from_millis(8);
/// Tyle ciszy oznacza, że pad zasnął albo ktoś go wyłączył.
const SILENCE: Duration = Duration::from_secs(3);
/// Zapomniana kalibracja nie może trzymać pada bez końca.
const LONGEST: Duration = Duration::from_secs(10 * 60);
const STICK: f32 = 148.;
const DOT: f32 = 14.;
/// Od tej szerokości lewa i prawa strona stoją obok siebie.
const SIDE_BY_SIDE: f32 = 720.;
/// Najwęższa lista, w której mieści się nazwa przycisku.
const KEY_LIST: f32 = 165.;

/// Rzędy o równej liczbie miejsc, więc te same pary stoją zawsze razem.
fn grid(items: Vec<AnyElement>, columns: usize) -> Option<gpui::Div> {
    if items.is_empty() {
        return None;
    }
    let mut rows = column().gap_3();
    let mut items = items.into_iter().peekable();
    while items.peek().is_some() {
        let places = (0..columns).map(|_| {
            let place = div().flex_1().min_w_0();
            place.children(items.next())
        });
        rows = rows.child(div().flex().items_start().gap_4().children(places));
    }
    Some(rows)
}

#[derive(Default)]
pub(super) struct Pad {
    watch: Watch,
    state: State,
    /// Zasięg obu gałek od początku podglądu.
    reach: [Reach; 2],
    /// Przyciski, które już zadziałały.
    tried: Buttons,
    pulsing: Option<Motor>,
    tune: Tune,
}

#[derive(Default)]
enum Watch {
    #[default]
    Off,
    On {
        started: Instant,
        heard: bool,
    },
    Failed(Error),
}

#[derive(Default)]
enum Tune {
    #[default]
    Idle,
    /// Pierwsze kliknięcie tylko pokazuje, co trzeba będzie zrobić.
    Asked(Tuning),
    Running {
        tuning: Tuning,
        started: Instant,
        step: Option<Step>,
        /// Pad przyjmie trwały zapis wyniku.
        lasts: bool,
        order: Order,
    },
    AskedReset(Undo),
    Resetting,
    Ended(Result<&'static str, Error>),
}

/// Kliknięcie, które czeka na wątek rozmawiający z padem.
#[derive(Clone, Copy, Default, PartialEq)]
enum Order {
    #[default]
    Wait,
    Advance,
    Keep,
    Stop,
}

impl Pad {
    pub fn is_tuning(&self) -> bool {
        matches!(self.tune, Tune::Running { .. } | Tune::Resetting)
    }

    fn show(&mut self, state: State) -> bool {
        for (reach, tilt) in self.reach.iter_mut().zip(state.sticks) {
            if let Some(tilt) = tilt {
                reach.add(tilt);
            }
        }
        self.tried = self.tried.union(state.buttons);
        let is_new = self.state != state;
        self.state = state;
        is_new
    }

    fn order(&mut self, at: Instant) -> Option<Order> {
        match &mut self.tune {
            Tune::Running { started, order, .. } if *started == at => Some(std::mem::take(order)),
            _ => None,
        }
    }

    /// Nowy krok ocenia gałki od początku.
    fn enter(&mut self, step: Step, is_lasting: bool) -> bool {
        let Tune::Running {
            step: shown, lasts, ..
        } = &mut self.tune
        else {
            return false;
        };
        *lasts = is_lasting;
        if shown.replace(step) == Some(step) {
            return false;
        }
        if matches!(step, Step::Check | Step::Rotate) {
            self.reach = Default::default();
        }
        true
    }

    fn give(&mut self, new: Order) {
        if let Tune::Running { order, .. } = &mut self.tune {
            *order = new;
        }
    }

    fn end(&mut self, at: Instant, result: Result<&'static str, Error>) {
        if matches!(&self.tune, Tune::Running { started, .. } if *started == at) {
            self.tune = Tune::Ended(result);
            self.reach = Default::default();
            self.watch = Watch::Off;
        }
    }
}

impl Panel {
    pub(super) fn has_pad(&self) -> bool {
        let connection = self.device.connection.as_ref();
        connection.is_some_and(|connection| connection.gamepad().is_some())
    }

    fn sees(&self, wanted: &[Topic]) -> bool {
        let Some(Tab::Topic(topic)) = self.current_tab() else {
            return false;
        };
        self.shown && !self.show_preview && wanted.contains(&topic)
    }

    fn sees_pad(&self) -> bool {
        self.sees(&[Topic::Sticks, Topic::Calibration])
    }

    /// Woła to każde rysowanie strony, więc drugi podgląd nie może ruszyć.
    pub(super) fn watch_pad(&mut self, cx: &mut Context<Self>) {
        let is_wanted = matches!(self.pad.watch, Watch::Off)
            && !self.busy()
            && !self.pad.is_tuning()
            && self.pad.pulsing.is_none();
        if !is_wanted || !self.sees_pad() {
            return;
        }
        let Some(connection) = self.device.connection.clone() else {
            return;
        };
        let started = Instant::now();
        self.pad.watch = Watch::On {
            started,
            heard: false,
        };
        cx.spawn(async move |panel, cx| {
            let opened = cx
                .background_spawn(async move {
                    let pad = connection.gamepad().ok_or(Error::Unavailable)?;
                    pad.watch()
                })
                .await;
            let mut live = match opened {
                Ok(live) => live,
                Err(error) => {
                    let _ = panel.update(cx, |panel, cx| panel.stop_pad(started, Some(error), cx));
                    return;
                }
            };
            let mut heard = Instant::now();
            let end = loop {
                let goes_on = panel.read_with(cx, |panel, _| {
                    let is_ours =
                        matches!(panel.pad.watch, Watch::On { started: at, .. } if at == started);
                    is_ours && panel.sees_pad() && !panel.busy() && !panel.pad.is_tuning()
                });
                if !goes_on.unwrap_or(false) {
                    break None;
                }
                let (returned, state) = cx
                    .background_spawn(async move {
                        let state = live.state();
                        (live, state)
                    })
                    .await;
                live = returned;
                match state {
                    Ok(Some(state)) => {
                        heard = Instant::now();
                        let _ = panel.update(cx, |panel, cx| {
                            let is_first = match &mut panel.pad.watch {
                                Watch::On { heard, .. } => !std::mem::replace(heard, true),
                                _ => false,
                            };
                            if panel.pad.show(state) || is_first {
                                cx.notify();
                            }
                        });
                    }
                    Ok(None) if heard.elapsed() > SILENCE => break Some(Error::Asleep),
                    Ok(None) => {}
                    Err(error) => break Some(error),
                }
                cx.background_executor().timer(FRAME).await;
            };
            // Zamknięcie urządzenia też nie w wątku okna.
            cx.background_spawn(async move { drop(live) }).await;
            let _ = panel.update(cx, |panel, cx| panel.stop_pad(started, end, cx));
        })
        .detach();
    }

    fn stop_pad(&mut self, at: Instant, error: Option<Error>, cx: &mut Context<Self>) {
        if matches!(self.pad.watch, Watch::On { started, .. } if started == at) {
            self.pad.watch = error.map_or(Watch::Off, Watch::Failed);
            self.pad.state = State::default();
            cx.notify();
        }
    }

    fn pulse_pad(&mut self, motor: Motor, cx: &mut Context<Self>) {
        let is_free = !self.busy() && !self.pad.is_tuning() && self.pad.pulsing.is_none();
        let Some(connection) = self.device.connection.clone().filter(|_| is_free) else {
            return;
        };
        self.pad.pulsing = Some(motor);
        cx.spawn(async move |panel, cx| {
            let done = cx
                .background_spawn(async move {
                    let pad = connection.gamepad().ok_or(Error::Unavailable)?;
                    pad.pulse(motor)
                })
                .await;
            let _ = panel.update(cx, |panel, cx| {
                panel.pad.pulsing = None;
                if let Err(error) = done {
                    panel.pad.watch = Watch::Failed(error);
                }
                cx.notify();
            });
        })
        .detach();
    }

    fn start_tuning(&mut self, tuning: Tuning, cx: &mut Context<Self>) {
        if self.busy() || self.is_changed() || self.pad.is_tuning() {
            return;
        }
        let Some(connection) = self.device.connection.clone() else {
            return;
        };
        let started = Instant::now();
        self.pad.watch = Watch::Off;
        self.pad.reach = Default::default();
        self.pad.state = State::default();
        self.pad.tune = Tune::Running {
            tuning,
            started,
            step: None,
            lasts: true,
            order: Order::Wait,
        };
        let address = crate::report::address(&self.device.instance, self.device.kind).to_owned();
        let note = move |outcome: Result<&str, Error>| match outcome {
            Ok(text) => trace::note(
                "device",
                format_args!("{address} calibration {tuning:?} {text}"),
            ),
            Err(error) => trace::error(
                "device",
                format_args!("{address} calibration {tuning:?} failed with {error:?}"),
            ),
        };
        cx.spawn(async move |panel, cx| {
            let opened = cx
                .background_spawn(async move {
                    let pad = connection.gamepad().ok_or(Error::Unavailable)?;
                    pad.tune(tuning)
                })
                .await;
            let mut session = match opened {
                Ok(session) => session,
                Err(error) => {
                    note(Err(error));
                    let _ = panel.update(cx, |panel, cx| {
                        panel.pad.end(started, Err(error));
                        cx.notify();
                    });
                    return;
                }
            };
            let end = loop {
                let order = panel.update(cx, |panel, cx| {
                    if panel.pad.enter(session.step(), session.lasts()) {
                        cx.notify();
                    }
                    // Wyjście z zakładki przerywa kalibrację.
                    match panel.sees(&[Topic::Calibration]) && started.elapsed() < LONGEST {
                        true => panel.pad.order(started),
                        false => None,
                    }
                });
                match order.ok().flatten() {
                    None | Some(Order::Stop) => {
                        cx.background_spawn(async move { drop(session) }).await;
                        note(Ok("stopped"));
                        break Ok(t!("pad.tune.abandoned"));
                    }
                    Some(Order::Keep) => {
                        let text = match session.lasts() {
                            true => t!("pad.tune.kept"),
                            false => t!("pad.tune.kept_for_now"),
                        };
                        let kept = cx.background_spawn(async move { session.keep() }).await;
                        note(kept.map(|()| "kept"));
                        break kept.map(|()| text);
                    }
                    Some(Order::Advance) => {
                        let (returned, step) = cx
                            .background_spawn(async move {
                                let step = session.advance();
                                (session, step)
                            })
                            .await;
                        session = returned;
                        if let Err(error) = step {
                            note(Err(error));
                            cx.background_spawn(async move { drop(session) }).await;
                            break Err(error);
                        }
                    }
                    Some(Order::Wait) => {
                        let (returned, state) = cx
                            .background_spawn(async move {
                                let state = session.state();
                                (session, state)
                            })
                            .await;
                        session = returned;
                        match state {
                            Ok(Some(state)) => {
                                let _ = panel.update(cx, |panel, cx| {
                                    if panel.pad.show(state) {
                                        cx.notify();
                                    }
                                });
                            }
                            Ok(None) => {}
                            Err(error) => {
                                note(Err(error));
                                cx.background_spawn(async move { drop(session) }).await;
                                break Err(error);
                            }
                        }
                        cx.background_executor().timer(FRAME).await;
                    }
                }
            };
            let _ = panel.update(cx, |panel, cx| {
                panel.pad.end(started, end);
                cx.notify();
            });
        })
        .detach();
    }

    fn reset_tuning(&mut self, cx: &mut Context<Self>) {
        let is_free = !self.busy() && !self.is_changed() && !self.pad.is_tuning();
        let Some(connection) = self.device.connection.clone().filter(|_| is_free) else {
            return;
        };
        self.pad.watch = Watch::Off;
        self.pad.tune = Tune::Resetting;
        cx.spawn(async move |panel, cx| {
            let done = cx
                .background_spawn(async move {
                    let pad = connection.gamepad().ok_or(Error::Unavailable)?;
                    pad.undo_tuning()
                })
                .await;
            let _ = panel.update(cx, |panel, cx| {
                panel.pad.tune = Tune::Ended(done.map(|()| t!("pad.tune.reset.done")));
                panel.pad.reach = Default::default();
                cx.notify();
            });
        })
        .detach();
    }

    /// Podgląd i próba wibracji. Zwykłe ustawienia gałek stoją pod nimi, na tej
    /// samej zakładce.
    pub(super) fn pad_page(&self, cx: &mut Context<Self>) -> gpui::Div {
        let connection = self.device.connection.as_ref();
        let Some(pad) = connection.and_then(|connection| connection.gamepad()) else {
            return column();
        };
        let marks = pad.marks();
        let page = column()
            .gap_4()
            .child(self.pad_state(marks, Some(pad.buttons()), cx));
        page.children(self.pad_motors(pad.motors(), cx))
    }

    /// Ma ją każdy pad. Bez kalibracji zakładka mówi, czemu jej nie ma.
    pub(super) fn pad_calibration(&self, cx: &mut Context<Self>) -> gpui::Div {
        let connection = self.device.connection.as_ref();
        let Some(pad) = connection.and_then(|connection| connection.gamepad()) else {
            return column();
        };
        let can_tune = !pad.tunings().is_empty() && pad.tuning_blocked().is_none();
        column()
            .gap_4()
            .child(self.pad_tuning(pad, cx))
            .children(can_tune.then(|| self.pad_state(pad.marks(), None, cx)))
    }

    /// Ustawienia gałek i spustów, osobno dla każdej strony.
    pub(super) fn pad_settings(
        &self,
        controls: Controls,
        cx: &mut Context<Self>,
    ) -> Option<gpui::Div> {
        if controls.is_empty() {
            return None;
        }
        let of = |setting: Setting| match setting {
            Setting::Stick(hand, _) => Some((0, hand)),
            Setting::Travel(hand, _) | Setting::Trigger(hand, _) => Some((1, hand)),
            _ => None,
        };
        let mut cards = |row: usize, hand: Hand| {
            let own: Vec<_> = controls
                .iter()
                .filter(|(setting, _)| of(*setting) == Some((row, hand)))
                .map(|&(setting, input)| self.control(setting, input, cx))
                .collect();
            let title = match row {
                0 => hand.stick(),
                _ => hand.trigger(),
            };
            (!own.is_empty()).then(|| card(title).children(own))
        };
        // Pusty rząd zostawiłby na stronie podwójny odstęp.
        let pairs: Vec<_> = (0..2)
            .map(|row| Hand::ALL.map(|hand| cards(row, hand)))
            .filter(|pair| pair.iter().any(Option::is_some))
            .collect();
        let is_wide = self.width >= SIDE_BY_SIDE;
        let pairs = pairs.into_iter().map(|pair| {
            let own = pair.into_iter().flatten();
            match is_wide {
                true => div()
                    .flex()
                    .items_start()
                    .gap_4()
                    .children(own.map(|card| card.flex_1().min_w_0())),
                false => column().gap_4().children(own),
            }
        });
        let page = column().gap_4().children(pairs);
        let common: Vec<_> = controls
            .iter()
            .filter(|(setting, _)| of(*setting).is_none())
            .map(|&(setting, input)| self.control(setting, input, cx))
            .collect();
        let common = (!common.is_empty()).then(|| card(t!("pad.settings.common")).children(common));
        Some(page.children(common))
    }

    /// Czynność każdego przycisku na jednej stronie, bo pad to zwykle
    /// dwadzieścia krótkich wyborów.
    pub(super) fn pad_buttons(&self, controls: Controls, cx: &mut Context<Self>) -> gpui::Div {
        let mut groups = [Vec::new(), Vec::new(), Vec::new()];
        for (setting, input) in controls {
            let group = match setting {
                Setting::PadExtra(_) => 0,
                Setting::PadButton(_) => 1,
                _ => 2,
            };
            groups[group].push(self.control(setting, input, cx));
        }
        let [extra, plain, rest] = groups;
        // Cztery w rzędzie trzymają razem krzyżak i przyciski z literami.
        let width = self.width - BOX;
        let columns = [4, 2]
            .into_iter()
            .find(|&columns| width >= columns as f32 * (KEY_LIST + 16.))
            .unwrap_or(1);
        let has_both = !extra.is_empty() && !plain.is_empty();
        let has_keys = !extra.is_empty() || !plain.is_empty();
        let keys = has_keys.then(|| {
            card(t!("pad.topic.buttons"))
                .child(hint(t!("pad.buttons.hint")))
                .children(grid(extra, columns))
                .children(has_both.then(divider))
                .children(grid(plain, columns))
        });
        let rest = (!rest.is_empty()).then(|| card(t!("device.general")).children(rest));
        column().gap_4().children(keys).children(rest)
    }

    /// Bez `all` pokazuje same gałki, bo tylko one są potrzebne przy kalibracji.
    fn pad_state(&self, marks: Marks, all: Option<Buttons>, cx: &mut Context<Self>) -> gpui::Div {
        let is_checking = matches!(
            self.pad.tune,
            Tune::Running {
                step: Some(Step::Check),
                ..
            }
        );
        let page = card(match all {
            Some(_) => t!("pad.test"),
            None => t!("pad.tune.live"),
        });
        let (is_heard, trouble) = match &self.pad.watch {
            _ if self.pad.is_tuning() => (self.pad.state.sticks.iter().any(Option::is_some), None),
            Watch::On { heard, .. } => (*heard, None),
            Watch::Off => (false, None),
            Watch::Failed(error) => (false, Some(*error)),
        };
        if let Some(error) = trouble {
            let again = button("pad-again", t!("pad.test.again"), true, cx, |panel, _| {
                panel.pad.watch = Watch::Off;
            });
            return page
                .child(warning(error.message()))
                .child(row().child(again));
        }
        let state = &self.pad.state;
        let names = [t!("pad.stick.left"), t!("pad.stick.right")];
        let sticks = (0..2).filter_map(|side| {
            let tilt = state.sticks[side]?;
            Some(stick(names[side], tilt, &self.pad.reach[side]))
        });
        let sides = [
            ngine_core::gamepad::Button::LeftTrigger,
            ngine_core::gamepad::Button::RightTrigger,
        ];
        let triggers = (0..2).filter_map(|side| {
            let value = state.triggers[side].filter(|_| all.is_some())?;
            Some(trigger(sides[side].label(marks), value))
        });
        let buttons = all.into_iter().flat_map(Buttons::iter).map(|button| {
            let is_down = state.buttons.has(button);
            let was_down = self.pad.tried.has(button);
            let (back, text) = if is_down {
                (ACCENT, BACKGROUND)
            } else {
                (RAISED, if was_down { TEXT } else { TEXT_DIM })
            };
            div()
                .px_2()
                .py_1()
                .min_w(px(34.))
                .text_center()
                .text_xs()
                .rounded_md()
                .border_1()
                .border_color(rgb(if was_down { GOOD } else { LINE }))
                .bg(rgb(back))
                .text_color(rgb(text))
                .child(button.label(marks))
        });
        let has_reach = self.pad.reach.iter().any(|reach| reach.covered() > 0.);
        let again = (has_reach && !self.pad.is_tuning()).then(|| {
            row().child(button(
                "pad-clear",
                t!("pad.test.clear"),
                true,
                cx,
                |panel, _| {
                    panel.pad.reach = Default::default();
                    panel.pad.tried = Buttons::default();
                },
            ))
        });
        // Kalibracja ma własne polecenia, więc te tylko by z nimi kolidowały.
        let advice = match is_heard {
            true => t!("pad.test.hint"),
            false => t!("pad.test.waiting"),
        };
        let has_advice = match is_heard && all.is_none() {
            true => false,
            false => is_checking || !self.pad.is_tuning(),
        };
        page.children(has_advice.then(|| hint(advice)))
            .children(is_heard.then(|| {
                row()
                    .flex_wrap()
                    .items_start()
                    .gap_5()
                    .children(sticks)
                    .child(column().flex_1().min_w(px(180.)).gap_2().children(triggers))
            }))
            .child(row().flex_wrap().gap_1p5().children(buttons))
            .children(again)
    }

    fn pad_motors(&self, motors: &'static [Motor], cx: &mut Context<Self>) -> Option<gpui::Div> {
        let is_free = self.pad.pulsing.is_none() && !self.busy() && !self.pad.is_tuning();
        let buttons = motors.iter().map(|&motor| {
            button(
                format!("pad-motor-{motor:?}"),
                motor.label(),
                is_free,
                cx,
                move |panel, cx| panel.pulse_pad(motor, cx),
            )
        });
        let buttons: Vec<_> = buttons.collect();
        (!motors.is_empty()).then(|| {
            card(t!("pad.motors"))
                .child(hint(t!("pad.motors.hint")))
                .child(row().flex_wrap().gap_2().children(buttons))
        })
    }

    fn pad_tuning(
        &self,
        pad: &dyn ngine_core::gamepad::Gamepad,
        cx: &mut Context<Self>,
    ) -> gpui::Div {
        let tunings = pad.tunings();
        let blocked = pad.tuning_blocked();
        let page = card(t!("pad.tune"));
        if let Some(reason) = blocked.or_else(|| tunings.is_empty().then(|| t!("pad.tune.none"))) {
            return page.child(hint(reason));
        }
        let is_changed = self.is_changed();
        let is_free = !self.busy() && !is_changed && self.pad.pulsing.is_none();
        let choose = |page: gpui::Div, cx: &mut Context<Self>| {
            let mut buttons: Vec<_> = tunings
                .iter()
                .map(|&tuning| {
                    let id = format!("pad-tune-{tuning:?}");
                    button(id, tuning.label(), is_free, cx, move |panel, _| {
                        panel.pad.tune = Tune::Asked(tuning);
                    })
                })
                .collect();
            if let Some(undo) = pad.undo() {
                let ask = move |panel: &mut Self, _: &mut Context<Self>| {
                    panel.pad.tune = Tune::AskedReset(undo);
                };
                buttons.push(button("pad-reset", undo.label(), is_free, cx, ask));
            }
            page.children(is_changed.then(|| hint(t!("pad.tune.unsaved"))))
                .child(row().flex_wrap().gap_2().children(buttons))
        };
        let cancel = |cx: &mut Context<Self>| {
            let label = t!("device.history.cancel");
            button("pad-cancel", label, true, cx, |panel, _| {
                panel.pad.tune = Tune::Idle;
            })
        };
        let stop = |cx: &mut Context<Self>| {
            let label = t!("pad.tune.stop");
            button("pad-stop", label, true, cx, |panel, _| {
                panel.pad.give(Order::Stop);
            })
        };
        let next = |label: &'static str, order: Order, cx: &mut Context<Self>| {
            primary("pad-next", Icon::Check, label, cx, move |panel, _| {
                panel.pad.give(order);
            })
        };
        match &self.pad.tune {
            Tune::Idle => choose(page.child(hint(t!("pad.tune.intro"))), cx),
            Tune::Asked(tuning) => {
                let tuning = *tuning;
                let start = primary(
                    "pad-start",
                    Icon::Check,
                    t!("device.calibration.start"),
                    cx,
                    move |panel, cx| panel.start_tuning(tuning, cx),
                );
                page.child(card_title(tuning.label()))
                    .child(hint(tuning.hint()))
                    .child(row().flex_wrap().gap_2().child(start).child(cancel(cx)))
            }
            Tune::Running {
                tuning,
                step,
                lasts,
                ..
            } => {
                let page = page.child(card_title(tuning.label()));
                match step {
                    None => page
                        .child(hint(t!("pad.tune.opening")))
                        .child(row().child(stop(cx))),
                    Some(Step::Release { sample, of }) => {
                        let corner = [
                            t!("pad.corner.top_left"),
                            t!("pad.corner.top_right"),
                            t!("pad.corner.bottom_left"),
                            t!("pad.corner.bottom_right"),
                        ][usize::from(sample.saturating_sub(1)) % 4];
                        page.child(hint(t!("pad.tune.release", corner)).text_color(rgb(TEXT)))
                            .child(progress(f32::from(*sample - 1) / f32::from((*of).max(1))))
                            .child(row().flex_wrap().gap_2().children([
                                next(t!("pad.tune.next"), Order::Advance, cx),
                                stop(cx),
                            ]))
                    }
                    Some(Step::Rotate) => {
                        // Joy-Con ma jedną gałkę, a nie każdy pad podaje wtedy
                        // jej położenie.
                        let sticks = self.pad.state.sticks.iter().zip(&self.pad.reach);
                        let covered = sticks
                            .filter(|(tilt, _)| tilt.is_some())
                            .map(|(_, reach)| reach.covered())
                            .reduce(f32::min);
                        page.child(hint(t!("pad.tune.rotate")).text_color(rgb(TEXT)))
                            .children(covered.map(progress))
                            .child(row().flex_wrap().gap_2().children([
                                next(t!("pad.tune.rotated"), Order::Advance, cx),
                                stop(cx),
                            ]))
                    }
                    Some(Step::Check) => {
                        let (text, keep) = match lasts {
                            true => (t!("pad.tune.check"), t!("pad.tune.keep")),
                            false => (t!("pad.tune.check_for_now"), t!("pad.tune.keep_for_now")),
                        };
                        page.child(hint(text).text_color(rgb(TEXT))).child(
                            row()
                                .flex_wrap()
                                .gap_2()
                                .children([next(keep, Order::Keep, cx), stop(cx)]),
                        )
                    }
                }
            }
            Tune::AskedReset(undo) => {
                let start = primary(
                    "pad-reset-yes",
                    Icon::Undo,
                    undo.label(),
                    cx,
                    Self::reset_tuning,
                );
                page.child(hint(undo.hint()))
                    .child(row().flex_wrap().gap_2().child(start).child(cancel(cx)))
            }
            Tune::Resetting => page.child(hint(t!("pad.tune.opening"))),
            Tune::Ended(Ok(text)) => choose(page.child(hint(*text).text_color(rgb(GOOD))), cx),
            Tune::Ended(Err(error)) => {
                let text = match error {
                    Error::OtherModel => t!("pad.tune.other"),
                    error => error.message(),
                };
                choose(page.child(warning(text)), cx)
            }
        }
    }
}

fn progress(part: f32) -> gpui::Div {
    div().h(px(4.)).w_full().rounded_full().bg(rgb(LINE)).child(
        div()
            .h_full()
            .rounded_full()
            .bg(rgb(ACCENT))
            .w(relative(part.clamp(0., 1.))),
    )
}

fn trigger(name: &'static str, value: f32) -> gpui::Div {
    column()
        .gap_1()
        .child(
            row()
                .justify_between()
                .child(hint(name))
                .child(hint(percent(value)).text_color(rgb(TEXT))),
        )
        .child(progress(value))
}

fn stick(name: &'static str, tilt: Tilt, reach: &Reach) -> gpui::Div {
    let outline: Vec<_> = reach.outline().collect();
    let place = |axis: f32| px((axis.clamp(-1., 1.) + 1.) / 2. * STICK - DOT / 2.);
    let field = div()
        .relative()
        .flex_none()
        .size(px(STICK))
        .rounded_full()
        .border_1()
        .border_color(rgb(TRACK))
        .bg(rgb(BACKGROUND))
        .child(
            canvas(
                |_, _, _| (),
                move |bounds, _, window, _| {
                    let middle = bounds.center();
                    let half = f32::from(bounds.size.width) / 2.;
                    let mut line = PathBuilder::stroke(px(1.));
                    line.move_to(point(middle.x - px(half), middle.y));
                    line.line_to(point(middle.x + px(half), middle.y));
                    line.move_to(point(middle.x, middle.y - px(half)));
                    line.line_to(point(middle.x, middle.y + px(half)));
                    if let Ok(path) = line.build() {
                        window.paint_path(path, rgb(LINE));
                    }
                    if outline.len() < 3 {
                        return;
                    }
                    let mut edge = PathBuilder::stroke(px(1.5));
                    for (index, tilt) in outline.iter().enumerate() {
                        let at = point(middle.x + px(tilt.x * half), middle.y + px(tilt.y * half));
                        match index {
                            0 => edge.move_to(at),
                            _ => edge.line_to(at),
                        }
                    }
                    if outline.len() == Reach::PARTS {
                        edge.close();
                    }
                    if let Ok(path) = edge.build() {
                        window.paint_path(path, rgb(GOOD));
                    }
                },
            )
            .absolute()
            .size_full(),
        )
        .child(
            div()
                .absolute()
                .left(place(tilt.x))
                .top(place(tilt.y))
                .size(px(DOT))
                .rounded_full()
                .bg(rgb(ACCENT)),
        );
    let number = |value: f32| {
        // Zaokrąglone zero bez minusa nie skacze przy spoczywającej gałce.
        let value = if value.abs() < 0.005 { 0. } else { value };
        decimal(value, 2)
    };
    let shape = match reach.error() {
        Some(error) => t!("pad.stick.error", decimal(error, 1)),
        None => t!("pad.stick.turn").into(),
    };
    column()
        .gap_2()
        .w(px(STICK))
        .child(hint(name).text_color(rgb(TEXT)))
        .child(field)
        .child(
            hint(format!("X {}   Y {}", number(tilt.x), number(tilt.y)))
                .font_family(MONO_FONT)
                .into_any_element(),
        )
        // Dwa wiersze, żeby przyciski niżej nie skakały po pełnym obrocie.
        .child(hint(shape).min_h(px(34.)))
}
