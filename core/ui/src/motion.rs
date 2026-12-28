//! Wspólne tempo ruchu na widocznych stronach. Klatki wyznacza monitor, więc
//! schowane okno niczego nie rysuje, a ruch nie szarpie od ziarna zegara Windows.
use gpui::{Context, Window};
use std::time::{Duration, Instant};

/// Najkrótsza przerwa między klatkami: 60 na sekundę przy 60 i 120 Hz,
/// a najwyżej 80 na szybszych monitorach.
const FRAME: Duration = Duration::from_millis(12);

/// Wywołuje `step` w pierwszej klatce okna po `FRAME`.
pub(crate) fn next<T: 'static>(
    window: &Window,
    cx: &Context<T>,
    step: impl FnOnce(&mut T, &mut Context<T>) + 'static,
) {
    after(FRAME, window, cx, step);
}

/// To samo z dłuższą przerwą, dla małych podglądów na dużych stronach.
pub(crate) fn after<T: 'static>(
    pause: Duration,
    window: &Window,
    cx: &Context<T>,
    step: impl FnOnce(&mut T, &mut Context<T>) + 'static,
) {
    let view = cx.weak_entity();
    wait(window, Instant::now() + pause, move |cx| {
        let _ = view.update(cx, step);
    });
}

fn wait(window: &Window, due: Instant, done: impl FnOnce(&mut gpui::App) + 'static) {
    window.on_next_frame(move |window, cx| {
        if Instant::now() >= due {
            done(cx);
        } else {
            wait(window, due, done);
        }
    });
}
