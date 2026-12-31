//! Placement in the visible intersection of a game client and a monitor.
use super::Window;
use windows::{
    Win32::{
        Foundation::{HWND, LPARAM, POINT, RECT},
        Graphics::Gdi::*,
        UI::{HiDpi::*, WindowsAndMessaging::GetClientRect},
    },
    core::BOOL,
};

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct Placement {
    /// Empty selects the monitor occupied by the largest part of the window.
    pub monitor: String,
    /// 0 top left, 1 top right, 2 bottom left, 3 bottom right.
    pub corner: u8,
    /// Margin in logical pixels, independent of the content scale.
    pub margin: u16,
    /// Percentage of the logical size supplied to Layer::update.
    pub scale: u16,
}

impl Default for Placement {
    fn default() -> Self {
        Self {
            monitor: String::new(),
            corner: 1,
            margin: 16,
            scale: 100,
        }
    }
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub(super) struct Bounds {
    pub x: i32,
    pub y: i32,
    pub size: [u32; 2],
}

pub(super) fn place(
    client: RECT,
    monitor: RECT,
    dpi: u32,
    [w, h]: [u32; 2],
    p: &Placement,
) -> Option<Bounds> {
    let left = client.left.max(monitor.left);
    let right = client.right.min(monitor.right);
    let top = client.top.max(monitor.top);
    let bottom = client.bottom.min(monitor.bottom);
    let width = right.checked_sub(left)?;
    let height = bottom.checked_sub(top)?;
    if width < 128
        || height < 48
        || p.corner > 3
        || !(1..=400).contains(&p.scale)
        || !(1..=2048).contains(&w)
        || !(1..=2048).contains(&h)
    {
        return None;
    }
    let zoom = f64::from(p.scale) / 100.;
    let margin = f64::from(p.margin);
    // Reduce margin and image proportionally in small and partly off-screen games.
    let scale = (f64::from(dpi.clamp(96, 480)) / 96.)
        .min(f64::from(width) / (f64::from(w) * zoom + 2. * margin))
        .min(f64::from(height) / (f64::from(h) * zoom + 2. * margin))
        .min(4096. / (f64::from(w.max(h)) * zoom));
    let pad = (margin * scale).floor() as i32;
    let px = |n: u32| (f64::from(n) * zoom * scale).round().max(1.) as i32;
    let (w, h) = (px(w), px(h));
    Some(Bounds {
        x: if p.corner & 1 == 0 {
            left + pad
        } else {
            right - pad - w
        },
        y: if p.corner & 2 == 0 {
            top + pad
        } else {
            bottom - pad - h
        },
        size: [w as u32, h as u32],
    })
}

/// Rect [x, y, width, height] in logical pixels relative to the preview
/// viewport. Reuse the live placement rules without querying the desktop.
pub fn preview(area: [u32; 2], size: [u32; 2], placement: &Placement) -> Option<[u32; 4]> {
    let viewport = RECT {
        right: area[0].try_into().ok()?,
        bottom: area[1].try_into().ok()?,
        ..Default::default()
    };
    let at = place(viewport, viewport, 96, size, placement)?;
    Some([at.x as u32, at.y as u32, at.size[0], at.size[1]])
}

pub(super) struct Pixels(DPI_AWARENESS_CONTEXT);

impl Pixels {
    pub(super) fn enter() -> Self {
        // SAFETY: this changes only the calling thread, restored by Drop.
        Self(unsafe { SetThreadDpiAwarenessContext(DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2) })
    }
}
impl Drop for Pixels {
    fn drop(&mut self) {
        // DPI_AWARENESS_CONTEXT_UNAWARE is the valid pseudo-handle -1.
        // The binding's generic is_invalid would prevent restoring it.
        let DPI_AWARENESS_CONTEXT(raw) = self.0;
        if !raw.is_null() {
            // SAFETY: the previous context came from this same thread.
            unsafe {
                let _ = SetThreadDpiAwarenessContext(self.0);
            }
        }
    }
}

fn info(monitor: HMONITOR) -> Option<MONITORINFOEXW> {
    let mut info = MONITORINFOEXW::default();
    info.monitorInfo.cbSize = size_of::<MONITORINFOEXW>() as u32;
    // SAFETY: monitorInfo is the first field of the extended structure.
    unsafe {
        GetMonitorInfoW(monitor, &mut info.monitorInfo).ok().ok()?;
    }
    Some(info)
}

fn name(info: &MONITORINFOEXW) -> String {
    let end = info
        .szDevice
        .iter()
        .position(|&n| n == 0)
        .unwrap_or(info.szDevice.len());
    String::from_utf16_lossy(&info.szDevice[..end])
}

fn displays() -> Vec<(HMONITOR, MONITORINFOEXW)> {
    unsafe extern "system" fn collect(m: HMONITOR, _: HDC, _: *mut RECT, data: LPARAM) -> BOOL {
        if let Some(details) = info(m) {
            // SAFETY: EnumDisplayMonitors invokes this callback synchronously.
            unsafe {
                (&mut *(data.0 as *mut Vec<(HMONITOR, MONITORINFOEXW)>)).push((m, details));
            }
        }
        BOOL(1)
    }
    let mut screens = Vec::new();
    // SAFETY: the output vector is exclusively borrowed during enumeration.
    if !unsafe {
        EnumDisplayMonitors(
            None,
            None,
            Some(collect),
            LPARAM((&raw mut screens) as isize),
        )
    }
    .as_bool()
    {
        screens.clear();
    }
    screens
}

pub fn monitors() -> Vec<String> {
    let mut list: Vec<_> = displays()
        .iter()
        .map(|(_, m)| name(m))
        .filter(|n| !n.is_empty())
        .collect();
    list.sort();
    list.dedup();
    list
}

fn client(hwnd: HWND) -> Option<RECT> {
    let mut origin = POINT::default();
    let mut rect = RECT::default();
    // SAFETY: queries on a borrowed HWND with writable stack outputs.
    unsafe {
        GetClientRect(hwnd, &mut rect).ok()?;
        ClientToScreen(hwnd, &mut origin).ok().ok()?;
    }
    rect.left = origin.x;
    rect.top = origin.y;
    rect.right = origin.x.checked_add(rect.right)?;
    rect.bottom = origin.y.checked_add(rect.bottom)?;
    Some(rect)
}

fn display(hwnd: HWND, requested: &str) -> Option<(RECT, u32)> {
    // SAFETY: monitor handles are borrowed, and no display configuration changes.
    let primary = unsafe { MonitorFromWindow(hwnd, MONITOR_DEFAULTTONULL) };
    let details = info(primary)?;
    let (monitor, details) = if requested.is_empty() || name(&details) == requested {
        (primary, details)
    } else {
        displays().into_iter().find(|(_, m)| name(m) == requested)?
    };
    let (mut x, mut y) = (0, 0);
    // SAFETY: GetDpiForWindow is a fallback when no monitor DPI is provided.
    // The target may be a DPI-unaware game, so prefer the physical display.
    unsafe {
        if GetDpiForMonitor(monitor, MDT_EFFECTIVE_DPI, &mut x, &mut y).is_err() || x == 0 {
            x = GetDpiForWindow(hwnd);
        }
    }
    (x != 0).then_some((details.monitorInfo.rcMonitor, x))
}

/// Logical client width and height, for a preview of a running game's window.
/// The picker may query a non-foreground window. Presentation still requires focus.
pub fn area(window: &Window) -> Option<[u32; 2]> {
    let _scope = Pixels::enter();
    let hwnd = HWND(window.hwnd as _);
    let rect = client(hwnd)?;
    let (_, dpi) = display(hwnd, "")?;
    let logical = |n: i32| (f64::from(n) * 96. / f64::from(dpi)).round() as u32;
    let size = [
        logical(rect.right.checked_sub(rect.left)?),
        logical(rect.bottom.checked_sub(rect.top)?),
    ];
    (!size.contains(&0)).then_some(size)
}

pub(super) fn position(hwnd: HWND, size: [u32; 2]) -> Option<Bounds> {
    locate(hwnd, size, &Placement::default())
}

pub(super) fn locate(hwnd: HWND, size: [u32; 2], p: &Placement) -> Option<Bounds> {
    let (monitor, dpi) = display(hwnd, &p.monitor)?;
    place(client(hwnd)?, monitor, dpi, size, p)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn preview_coordinates_scale_with_the_game_client() {
        let p = Placement {
            corner: 3,
            margin: 20,
            scale: 150,
            ..Default::default()
        };
        assert_eq!(
            preview([960, 540], [240, 80], &p),
            Some([580, 400, 360, 120])
        );
        let game = RECT {
            right: 1920,
            bottom: 1080,
            ..Default::default()
        };
        assert_eq!(
            place(game, game, 192, [240, 80], &p),
            Some(Bounds {
                x: 1160,
                y: 800,
                size: [720, 240]
            })
        );
        assert_eq!(preview([u32::MAX, 540], [240, 80], &p), None);
    }

    #[test]
    fn measuring_the_preview_restores_the_original_dpi_context() {
        std::thread::spawn(|| {
            // SAFETY: this test owns a short-lived thread with no windows.
            unsafe {
                let _ = SetThreadDpiAwarenessContext(DPI_AWARENESS_CONTEXT_UNAWARE);
                let before = GetThreadDpiAwarenessContext();
                let scope = Pixels::enter();
                assert!(
                    AreDpiAwarenessContextsEqual(
                        GetThreadDpiAwarenessContext(),
                        DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2
                    )
                    .as_bool()
                );
                drop(scope);
                assert!(
                    AreDpiAwarenessContextsEqual(GetThreadDpiAwarenessContext(), before).as_bool()
                );
            }
        })
        .join()
        .unwrap();
    }

    #[test]
    fn four_corners_keep_the_dpi_margin_even_when_content_is_magnified() {
        let client = RECT {
            left: -1520,
            top: -50,
            right: 480,
            bottom: 800,
        };
        let display = RECT {
            left: -1920,
            top: 0,
            right: 0,
            bottom: 1080,
        };
        for (corner, (x, y)) in [(-1490, 30), (-630, 30), (-1490, 590), (-630, 590)]
            .into_iter()
            .enumerate()
        {
            let p = Placement {
                corner: corner as u8,
                margin: 20,
                scale: 200,
                ..Default::default()
            };
            assert_eq!(
                place(client, display, 144, [200, 60], &p),
                Some(Bounds {
                    x,
                    y,
                    size: [600, 180]
                })
            );
        }
    }

    #[test]
    fn always_fits_visible_viewport_and_never_uses_an_unrelated_display() {
        let game = RECT {
            left: -10,
            top: 50,
            right: 450,
            bottom: 280,
        };
        let screen = RECT {
            left: 0,
            top: 0,
            right: 1920,
            bottom: 1080,
        };
        let other = RECT {
            left: -1920,
            right: 0,
            ..screen
        };
        for corner in 0..4 {
            for margin in [0, 1, 16, 96, 255] {
                for scale in [50, 100, 150, 240] {
                    let p = Placement {
                        corner,
                        margin,
                        scale,
                        ..Default::default()
                    };
                    for dpi in [96, 120, 144, 192, 288] {
                        for logical in [[244, 68], [300, 300], [560, 350], [700, 740]] {
                            let at = place(game, screen, dpi, logical, &p).unwrap();
                            assert!(at.x >= 0 && at.y >= game.top);
                            assert!(at.x + at.size[0] as i32 <= game.right);
                            assert!(at.y + at.size[1] as i32 <= game.bottom);
                            assert!(place(game, other, dpi, logical, &p).is_none());
                        }
                    }
                }
            }
        }
    }
}
