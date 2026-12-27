//! Tożsamość okien na pasku zadań. Hub i osobne panele działają w nginehub.exe.

mod taskbar;

use gpui::Window;
use ngine_core::{badge::Badge, ico};
use raw_window_handle::{HasWindowHandle, RawWindowHandle};
use windows::{
    Win32::{
        Foundation::{HWND, LPARAM, WPARAM},
        UI::{
            Shell::SetCurrentProcessExplicitAppUserModelID,
            WindowsAndMessaging::{
                CreateIconFromResourceEx, GetSystemMetrics, ICON_BIG, ICON_SMALL, LR_DEFAULTCOLOR,
                SM_CXICON, SM_CXSMICON, SendMessageW, WM_SETICON,
            },
        },
    },
    core::HSTRING,
};

/// Wywołaj przed otwarciem pierwszego okna.
pub(crate) fn separate(id: &str) {
    let name = HSTRING::from(format!("NGineHub.{id}"));
    // SAFETY: napis żyje do końca wywołania.
    let _ = unsafe { SetCurrentProcessExplicitAppUserModelID(&name) };
}

pub(crate) fn set_icon(window: &Window, standalone: Option<Badge>) {
    let Ok(handle) = HasWindowHandle::window_handle(window) else {
        return;
    };
    let RawWindowHandle::Win32(handle) = handle.as_raw() else {
        return;
    };
    let window = HWND(handle.hwnd.get() as *mut _);
    let Some(badge) = standalone else {
        if let Err(error) = taskbar::configure(window) {
            ngine_core::trace::error("window", format_args!("taskbar: {error}"));
        }
        return;
    };
    for (kind, metric) in [(ICON_BIG, SM_CXICON), (ICON_SMALL, SM_CXSMICON)] {
        // SAFETY: okno należy do tego wątku, a `image` ma kształt zasobu ikony.
        // Ikona zostaje do końca procesu, tak jak okno.
        unsafe {
            let size = GetSystemMetrics(metric).max(16);
            let image = ico::image(size as u32, &badge.rgba(size as u32, true, false));
            let icon =
                CreateIconFromResourceEx(&image, true, 0x0003_0000, size, size, LR_DEFAULTCOLOR);
            if let Ok(icon) = icon {
                let icon = LPARAM(icon.0 as isize);
                SendMessageW(window, WM_SETICON, Some(WPARAM(kind as usize)), Some(icon));
            }
        }
    }
}
