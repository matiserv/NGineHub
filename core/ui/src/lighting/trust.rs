//! Zgoda na certyfikat `chromasdk.io` dla gier Chroma łączących się przez TLS.
//! Dotyczy konta Windows, więc nie należy do profilu ani grupy. O każdą zmianę
//! system pyta we własnym oknie, dlatego praca odbywa się poza wątkiem okna.
use crate::widgets::*;
use gpui::{AnyElement, AppContext, Context};
use ngine_core::{
    game::{
        Source,
        chroma::trust::{self, Status},
    },
    t,
};
use std::{
    sync::{Mutex, MutexGuard},
    time::{Duration, Instant},
};

const PAUSE: Duration = Duration::from_secs(3);

#[derive(Clone, Copy, PartialEq)]
struct State {
    status: Status,
    /// Czytanie stanu w tle.
    reading: bool,
    /// Czekamy na odpowiedź w oknie Windows.
    asking: bool,
    failed: bool,
    checked: Option<Instant>,
}

static STATE: Mutex<State> = Mutex::new(State {
    status: Status::Missing,
    reading: false,
    asking: false,
    failed: false,
    checked: None,
});

fn state() -> MutexGuard<'static, State> {
    STATE.lock().unwrap_or_else(|e| e.into_inner())
}

/// `None` tylko odczytuje stan. Zwraca, czy jest co odświeżyć na ekranie.
fn work(change: Option<bool>) -> bool {
    let changed = change.map(|on| {
        if on {
            trust::enable()
        } else {
            trust::disable()
        }
    });
    let status = trust::status();
    let mut state = state();
    let before = *state;
    state.reading = false;
    state.asking &= change.is_none();
    // Odmowa w oknie Windows to decyzja, a nie błąd.
    match changed {
        Some(result) => state.failed = result.is_err() || status.is_err(),
        None => state.failed |= status.is_err(),
    }
    state.status = status.unwrap_or(Status::Missing);
    state.checked = Some(Instant::now());
    before.checked.is_none()
        || (before.status, before.asking, before.failed)
            != (state.status, state.asking, state.failed)
}

fn run<P: 'static>(change: Option<bool>, cx: &mut Context<P>) {
    {
        let mut state = state();
        if state.reading || state.asking {
            return;
        }
        state.reading = change.is_none();
        state.asking = change.is_some();
    }
    cx.spawn(async move |view, cx| {
        if cx.background_spawn(async move { work(change) }).await {
            let _ = view.update(cx, |_, cx| cx.notify());
        }
        // Serwer tworzy certyfikat dopiero po włączeniu wspólnego RGB.
        if state().status == Status::Missing {
            cx.background_executor().timer(PAUSE).await;
            let _ = view.update(cx, |_, cx| cx.notify());
        }
    })
    .detach();
}

fn note(state: &State) -> &'static str {
    match state.status {
        _ if state.asking => t!("hub.sync.chroma_ask"),
        _ if state.failed => t!("hub.sync.chroma_failed"),
        Status::Missing => t!("hub.sync.chroma_missing"),
        Status::Untrusted => t!("hub.sync.chroma_off"),
        Status::Trusted => t!("hub.sync.chroma_on"),
    }
}

pub(super) fn control<P: WidgetHost>(
    id: String,
    source: Source,
    cx: &mut Context<P>,
) -> Option<AnyElement> {
    if !matches!(source, Source::Auto | Source::Chroma) {
        return None;
    }
    let now = *state();
    if now.checked.is_none_or(|at| at.elapsed() >= PAUSE) {
        run(None, cx);
    }
    let on = now.status == Status::Trusted;
    Some(switch_enabled(
        id,
        t!("hub.sync.chroma_trust"),
        note(&now),
        on,
        now.status != Status::Missing && !now.asking,
        cx,
        move |_, cx| run(Some(!on), cx),
    ))
}

#[test]
fn every_state_is_explained_and_a_question_in_progress_comes_first() {
    let mut state = State {
        status: Status::Missing,
        reading: false,
        asking: false,
        failed: false,
        checked: None,
    };
    let mut seen = std::collections::HashSet::new();
    for status in [Status::Missing, Status::Untrusted, Status::Trusted] {
        state.status = status;
        assert!(seen.insert(note(&state)));
    }
    state.failed = true;
    assert!(seen.insert(note(&state)));
    state.asking = true;
    assert!(seen.insert(note(&state)));
}
