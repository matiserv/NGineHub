//! Input-transparent notices and status panels above an approved game. The UI
//! supplies an RGBA image at the requested size, never a game or desktop DC.
mod geometry;
mod layer;

use super::{Window, still_active};
use geometry::{Bounds, Pixels, position};
pub use geometry::{Placement, area, monitors, preview};
pub use layer::Layer;
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::{Duration, Instant};
use windows::{
    Win32::{
        Foundation::{COLORREF, HWND, POINT, SIZE},
        Graphics::Gdi::*,
        UI::WindowsAndMessaging::*,
    },
    core::w,
};

static LATEST: AtomicU64 = AtomicU64::new(0);
const LIFETIME: Duration = Duration::from_secs(3);

/// Accept only the original foreground process. A newer notice replaces an
/// older one, and neither can follow the player into another application.
pub fn show(
    target: &Window,
    logical_size: [u32; 2],
    paint: impl Fn(u32, u32) -> Vec<u8> + Send + 'static,
) -> bool {
    {
        let _scope = Pixels::enter();
        if !still_active(target) || position(HWND(target.hwnd as _), logical_size).is_none() {
            return false;
        }
    }
    let id = LATEST.fetch_add(1, Ordering::Relaxed).wrapping_add(1);
    let target = target.clone();
    let expires = Instant::now() + LIFETIME;
    std::thread::Builder::new()
        .name("clip-overlay".into())
        .spawn(move || {
            let _scope = Pixels::enter();
            let valid = || {
                Instant::now() < expires
                    && LATEST.load(Ordering::Relaxed) == id
                    && still_active(&target)
            };
            let Some(popup) = Popup::create() else { return };
            let mut last: Option<Bounds> = None;
            while valid() {
                let Some(at) = position(HWND(target.hwnd as _), logical_size) else {
                    break;
                };
                if last.is_none_or(|old| old.size != at.size) {
                    let rgba = paint(at.size[0], at.size[1]);
                    // Font initialization may overlap a move or DPI change.
                    // Never show a newly painted card at the previous origin.
                    if position(HWND(target.hwnd as _), logical_size) != Some(at) {
                        if !popup.wait() {
                            break;
                        }
                        continue;
                    }
                    if !valid() || !popup.draw(at.size, rgba) {
                        break;
                    }
                }
                if last != Some(at) {
                    if !valid() || !popup.place(at) {
                        break;
                    }
                    last = Some(at);
                }
                if !popup.wait() {
                    break;
                }
            }
        })
        .is_ok()
}

/// Cancel a pending or visible notice when its permission is revoked.
pub fn dismiss() {
    LATEST.fetch_add(1, Ordering::Relaxed);
}

/// Check the visible intersection before subscribing to measurements or
/// claiming a transient clip alert for a specifically selected display.
pub fn available(target: &Window, placement: &Placement) -> bool {
    let _scope = Pixels::enter();
    still_active(target) && geometry::locate(HWND(target.hwnd as _), [328, 70], placement).is_some()
}

struct Popup(HWND);

impl Drop for Popup {
    fn drop(&mut self) {
        // SAFETY: this object exclusively owns the HWND on its creating thread.
        unsafe {
            let _ = DestroyWindow(self.0);
        }
    }
}

impl Popup {
    fn create() -> Option<Self> {
        // SAFETY: use a system class without a parent, hooks or window
        // procedure in the game. LAYERED + TRANSPARENT passes input through.
        unsafe {
            CreateWindowExW(
                WS_EX_LAYERED | WS_EX_TRANSPARENT | WS_EX_NOACTIVATE | WS_EX_TOOLWINDOW,
                w!("STATIC"),
                None,
                WS_POPUP,
                0,
                0,
                0,
                0,
                None,
                None,
                None,
                None,
            )
            .ok()
            .map(Self)
        }
    }

    fn place(&self, at: Bounds) -> bool {
        // SAFETY: the popup is owned here. Size is set by UpdateLayeredWindow.
        unsafe {
            SetWindowPos(
                self.0,
                Some(HWND_TOPMOST),
                at.x,
                at.y,
                0,
                0,
                SWP_NOACTIVATE | SWP_NOSIZE | SWP_SHOWWINDOW,
            )
            .is_ok()
        }
    }

    fn wait(&self) -> bool {
        let mut msg = MSG::default();
        // SAFETY: pump this worker's queue only. Wake on messages and check
        // foreground periodically, without redrawing or touching game input.
        unsafe {
            let _ = MsgWaitForMultipleObjectsEx(None, 25, QS_ALLINPUT, MWMO_INPUTAVAILABLE);
            while PeekMessageW(&mut msg, None, 0, 0, PM_REMOVE).as_bool() {
                if matches!(msg.message, WM_QUIT | WM_CLOSE) {
                    return false;
                }
                let _ = DispatchMessageW(&msg);
            }
            IsWindow(Some(self.0)).as_bool()
        }
    }

    fn draw(&self, [w, h]: [u32; 2], mut rgba: Vec<u8>) -> bool {
        if rgba.len() != (w * h * 4) as usize {
            return false;
        }
        // Layered windows use premultiplied BGRA, one 32-bit value per pixel.
        for pixel in rgba.as_chunks_mut::<4>().0 {
            pixel.swap(0, 2);
            let alpha = u16::from(pixel[3]);
            for channel in &mut pixel[..3] {
                *channel = ((u16::from(*channel) * alpha + 127) / 255) as u8;
            }
        }
        let size = SIZE {
            cx: w as i32,
            cy: h as i32,
        };
        let bitmap = BITMAPINFO {
            bmiHeader: BITMAPINFOHEADER {
                biSize: size_of::<BITMAPINFOHEADER>() as u32,
                biWidth: size.cx,
                biHeight: -size.cy,
                biPlanes: 1,
                biBitCount: 32,
                biCompression: BI_RGB.0,
                ..Default::default()
            },
            ..Default::default()
        };
        let blend = BLENDFUNCTION {
            BlendOp: AC_SRC_OVER as u8,
            SourceConstantAlpha: 255,
            AlphaFormat: AC_SRC_ALPHA as u8,
            ..Default::default()
        };
        let mut pixels = std::ptr::null_mut();
        // SAFETY: the top-down 32-bit DIB has exactly the checked byte count.
        // UpdateLayeredWindow copies the bitmap synchronously. Deselect it
        // before releasing the memory DC and the DIB.
        unsafe {
            let Ok(dib) = CreateDIBSection(None, &bitmap, DIB_RGB_COLORS, &mut pixels, None, 0)
            else {
                return false;
            };
            let dc = CreateCompatibleDC(None);
            let mut ok = false;
            if !dc.is_invalid() {
                let old = SelectObject(dc, dib.into());
                if !old.is_invalid() && !pixels.is_null() {
                    std::ptr::copy_nonoverlapping(rgba.as_ptr(), pixels.cast(), rgba.len());
                    ok = UpdateLayeredWindow(
                        self.0,
                        None,
                        None,
                        Some(&size),
                        Some(dc),
                        Some(&POINT::default()),
                        COLORREF(0),
                        Some(&blend),
                        ULW_ALPHA,
                    )
                    .is_ok();
                }
                if !old.is_invalid() {
                    let _ = SelectObject(dc, old);
                }
                let _ = DeleteDC(dc);
            }
            let _ = DeleteObject(dib.into());
            ok
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use windows::Win32::Foundation::RECT;

    const SIZE: [u32; 2] = [244, 68];
    #[test]
    fn notification_fits_the_visible_client_at_different_scales() {
        let place = |client, monitor, dpi, size| {
            geometry::place(client, monitor, dpi, size, &Placement::default())
        };
        let screen = RECT {
            left: -1920,
            top: -240,
            right: 0,
            bottom: 840,
        };
        assert_eq!(
            place(screen, screen, 192, SIZE),
            Some(Bounds {
                x: -520,
                y: -208,
                size: [488, 136]
            })
        );
        let small = RECT {
            left: -170,
            top: -280,
            right: 90,
            bottom: -134,
        };
        let at = place(small, screen, 192, SIZE).unwrap();
        assert!(at.x >= small.left && at.y >= screen.top);
        assert!(at.x + at.size[0] as i32 <= screen.right);
        assert!(at.y + at.size[1] as i32 <= small.bottom);
        assert!(place(RECT::default(), screen, 96, SIZE).is_none());
        assert!(place(screen, screen, 96, [u32::MAX, 1]).is_none());
    }

    #[test]
    fn a_stale_game_never_receives_or_renders_a_notification() {
        let target = Window {
            hwnd: 0,
            pid: 0,
            started: 0,
            path: Default::default(),
            class: String::new(),
            title: String::new(),
        };
        assert!(!show(&target, SIZE, |_, _| unreachable!()));
    }

    #[test]
    #[ignore = "opens a private synthetic window without stealing foreground or sending input"]
    fn popup_passes_hit_tests_to_the_underlying_window() {
        let _scope = Pixels::enter();
        // SAFETY: the two independent windows belong to the test thread.
        // Only query the OS hit test. No mouse or keyboard events are sent.
        unsafe {
            let foreground = GetForegroundWindow();
            let base = Popup(
                CreateWindowExW(
                    WS_EX_TOOLWINDOW | WS_EX_NOACTIVATE,
                    w!("BUTTON"),
                    None,
                    WS_POPUP,
                    40,
                    40,
                    640,
                    360,
                    None,
                    None,
                    None,
                    None,
                )
                .unwrap(),
            );
            SetWindowPos(
                base.0,
                Some(HWND_TOPMOST),
                0,
                0,
                0,
                0,
                SWP_NOACTIVATE | SWP_NOMOVE | SWP_NOSIZE | SWP_SHOWWINDOW,
            )
            .unwrap();
            let popup = Popup::create().unwrap();
            let at = position(base.0, SIZE).unwrap();
            let point = POINT {
                x: at.x + at.size[0] as i32 / 2,
                y: at.y + at.size[1] as i32 / 2,
            };
            assert_eq!(WindowFromPoint(point), base.0);
            assert!(!popup.draw(at.size, vec![0; 5]));
            assert!(popup.draw(at.size, vec![255; (at.size[0] * at.size[1] * 4) as usize]));
            assert!(popup.place(at));
            assert!(popup.wait());
            assert!(IsWindowVisible(popup.0).as_bool());
            let mut rect = RECT::default();
            GetWindowRect(popup.0, &mut rect).unwrap();
            assert_eq!((rect.left, rect.top), (at.x, at.y));
            assert_eq!(
                (rect.right - rect.left, rect.bottom - rect.top),
                (at.size[0] as i32, at.size[1] as i32)
            );
            assert_eq!(WindowFromPoint(point), base.0);
            assert_eq!(GetForegroundWindow(), foreground);
            let missing = Placement {
                monitor: "DISCONNECTED".into(),
                ..Default::default()
            };
            assert!(geometry::locate(base.0, SIZE, &missing).is_none());
            let monitor = monitors()
                .into_iter()
                .find(|monitor| {
                    let p = Placement {
                        monitor: monitor.clone(),
                        ..Default::default()
                    };
                    geometry::locate(base.0, SIZE, &p) == Some(at)
                })
                .expect("monitor occupied by synthetic window");
            for corner in 0..4 {
                let p = Placement {
                    corner,
                    monitor: monitor.clone(),
                    margin: 8,
                    scale: 120,
                };
                let at = geometry::locate(base.0, [340, 280], &p).unwrap();
                let point = POINT {
                    x: at.x + 5,
                    y: at.y + 5,
                };
                assert!(popup.draw(at.size, vec![127; (at.size[0] * at.size[1] * 4) as usize]));
                assert!(popup.place(at));
                assert!(popup.wait());
                assert_eq!(WindowFromPoint(point), base.0);
                assert_eq!(GetForegroundWindow(), foreground);
            }
            let hwnd = popup.0;
            drop(popup);
            assert!(!IsWindow(Some(hwnd)).as_bool());
        }
    }
}
