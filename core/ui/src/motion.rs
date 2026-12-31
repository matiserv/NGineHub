//! Wspólne tempo ruchu na widocznych stronach. Klatki wyznacza monitor, więc
//! schowane okno niczego nie rysuje, a ruch nie szarpie od ziarna zegara Windows.
use gpui::{Context, Window};
use std::time::{Duration, Instant};

/// Najkrótsza przerwa między klatkami: 60 na sekundę przy 60 i 120 Hz,
/// a najwyżej 80 na szybszych monitorach.
const FRAME: Duration = Duration::from_millis(12);

/// Wywołuje `step` w pierwszej klatce okna po upływie podanego czasu.
pub(crate) fn after<T: 'static>(
    pause: Duration,
    window: &Window,
    cx: &Context<T>,
    step: impl FnOnce(&mut T, &mut Context<T>) + 'static,
) {
    let view = cx.weak_entity();
    wait(window, Instant::now() + pause, move |_, cx| {
        let _ = view.update(cx, step);
    });
}

/// Podgląd sprzętu może potrzebować kolejnej próbki bez przerysowania
/// identycznej klatki. Zachowujemy wtedy ten sam zegar okna.
pub(crate) fn preview<T: 'static>(
    window: &Window,
    cx: &Context<T>,
    step: impl FnOnce(&mut T, &Window, &mut Context<T>) + 'static,
) {
    let pause = if window.is_window_active() {
        FRAME
    } else {
        Duration::from_millis(66)
    };
    let view = cx.weak_entity();
    wait(window, Instant::now() + pause, move |window, cx| {
        let _ = view.update(cx, |panel, cx| step(panel, window, cx));
    });
}

fn wait(window: &Window, due: Instant, done: impl FnOnce(&Window, &mut gpui::App) + 'static) {
    window.on_next_frame(move |window, cx| {
        if Instant::now() >= due {
            done(window, cx);
        } else {
            wait(window, due, done);
        }
    });
}
