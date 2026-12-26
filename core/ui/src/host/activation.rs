//! GPUI 0.3 na Windows przy aktywacji okna wysyła do systemu parę zdarzeń
//! Alt. Odbierają je też globalne skróty, np. przycisk rozmowy w Discordzie.
use gpui::{App, Window};

#[cfg(not(windows))]
pub(super) fn reveal(window: &Window, _: &App) {
    window.activate_window();
}

#[cfg(windows)]
fn hwnd(window: &Window) -> Option<windows::Win32::Foundation::HWND> {
    use raw_window_handle::{HasWindowHandle, RawWindowHandle};
    use windows::Win32::Foundation::HWND;

    match HasWindowHandle::window_handle(window).ok()?.as_raw() {
        RawWindowHandle::Win32(handle) => Some(HWND(handle.hwnd.get() as *mut _)),
        _ => None,
    }
}

#[cfg(any(windows, test))]
fn restore_focus(
    minimized: bool,
    restore: impl FnOnce(),
    foreground: impl FnOnce() -> bool,
    focus: impl FnOnce() -> bool,
) -> bool {
    if minimized {
        restore();
    }
    // Przywrócenie z paska zadań może już samo aktywować okno.
    foreground() || focus()
}

#[cfg(windows)]
pub(super) fn reveal(window: &Window, cx: &App) {
    use windows::Win32::UI::WindowsAndMessaging::{
        GetForegroundWindow, IsIconic, SW_RESTORE, SetForegroundWindow, ShowWindow,
    };

    // Nawigacja wewnątrz aktywnego okna nie powinna ruszać fokusu.
    if window.is_window_active() {
        return;
    }
    // Aktywacja może synchronicznie dostarczyć wiadomości do GPUI.
    // Wywołujemy ją poza aktualizacją okna, na tym samym wątku UI.
    window
        .spawn(cx, async |cx| {
            let Ok(Some(handle)) = cx.update(|window, _| hwnd(window)) else {
                return;
            };
            // SAFETY: uchwyt pochodzi z otwartego okna bieżącego wątku.
            // Nie oddajemy sterowania do pętli zdarzeń między wywołaniami.
            let focused = unsafe {
                restore_focus(
                    IsIconic(handle).as_bool(),
                    || {
                        let _ = ShowWindow(handle, SW_RESTORE);
                    },
                    || GetForegroundWindow() == handle,
                    || SetForegroundWindow(handle).as_bool(),
                )
            };
            // Windows może odmówić aplikacji w tle przejęcia fokusu.
            if !focused {
                let _ = cx.update(|window, _| window.request_attention());
            }
        })
        .detach();
}

#[cfg(test)]
mod tests {
    use super::restore_focus;

    #[test]
    fn navigating_foreground_window_does_not_reactivate_it() {
        assert!(restore_focus(false, || panic!(), || true, || panic!()));
    }

    #[test]
    fn tray_restore_can_already_have_focused_the_window() {
        let visible = std::cell::Cell::new(false);
        assert!(restore_focus(
            true,
            || visible.set(true),
            || visible.get(),
            || panic!()
        ));
    }

    #[test]
    fn background_activation_respects_os_refusal() {
        for allowed in [true, false] {
            assert_eq!(
                restore_focus(false, || panic!(), || false, || allowed),
                allowed
            );
        }
    }
}
