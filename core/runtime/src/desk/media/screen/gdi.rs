//! Odczyt pulpitu przez GDI. Działa wszędzie, ale czeka na kartę graficzną,
//! więc zostaje na czas, gdy powielanie pulpitu jest niedostępne.
use crate::desk::media::{HEIGHT, ImageFrame, PIXELS, WIDTH};
use windows::Win32::Graphics::Gdi::*;
use windows::Win32::UI::WindowsAndMessaging::{GetSystemMetrics, SM_CXSCREEN, SM_CYSCREEN};

pub(super) fn sample() -> Option<ImageFrame> {
    // GDI od razu skaluje do 64 × 36, nie tworzymy pełnowymiarowej kopii pulpitu.
    // SAFETY: kontekst ekranu oddajemy po odczycie.
    unsafe {
        let screen = GetDC(None);
        if screen.is_invalid() {
            return None;
        }
        let size = (GetSystemMetrics(SM_CXSCREEN), GetSystemMetrics(SM_CYSCREEN));
        let frame = shrink(screen, size);
        ReleaseDC(None, screen);
        frame
    }
}

/// SAFETY: `source` musi być ważnym kontekstem przez cały czas wywołania.
pub(super) unsafe fn shrink(source: HDC, size: (i32, i32)) -> Option<ImageFrame> {
    // SAFETY: nowy kontekst usuwamy po odczycie.
    unsafe {
        let dc = CreateCompatibleDC(Some(source));
        if dc.is_invalid() {
            return None;
        }
        let frame = read_bitmap(source, size, dc);
        let _ = DeleteDC(dc);
        frame
    }
}

unsafe fn read_bitmap(source: HDC, (sw, sh): (i32, i32), dc: HDC) -> Option<ImageFrame> {
    let (w, h) = (WIDTH as i32, HEIGHT as i32);
    let mut bits = std::ptr::null_mut();
    // SAFETY: bitmapa żyje do końca odczytu, a konteksty podaje wywołujący.
    unsafe {
        let info = layout(w, h);
        let bitmap =
            CreateDIBSection(Some(source), &info, DIB_RGB_COLORS, &mut bits, None, 0).ok()?;
        let old = SelectObject(dc, bitmap.into());
        let mut result = None;
        if !old.is_invalid() {
            SetStretchBltMode(dc, HALFTONE);
            let _ = SetBrushOrgEx(dc, 0, 0, None);
            if !bits.is_null()
                && sw > 0
                && sh > 0
                && StretchBlt(dc, 0, 0, w, h, Some(source), 0, 0, sw, sh, SRCCOPY).as_bool()
                && GdiFlush().as_bool()
            {
                // 32 bity na piksel, wiersz ma dokładnie 4 * WIDTH bajtów.
                let mut rgba = std::slice::from_raw_parts(bits.cast::<u8>(), PIXELS).to_vec();
                for pixel in rgba.as_chunks_mut::<4>().0 {
                    pixel.swap(0, 2);
                    pixel[3] = 255;
                }
                result = ImageFrame::from_rgba(rgba).ok();
            }
            SelectObject(dc, old);
        }
        let _ = DeleteObject(bitmap.into());
        result
    }
}

/// Bitmapa BGRA z pierwszym wierszem u góry.
pub(super) fn layout(width: i32, height: i32) -> BITMAPINFO {
    BITMAPINFO {
        bmiHeader: BITMAPINFOHEADER {
            biSize: size_of::<BITMAPINFOHEADER>() as u32,
            biWidth: width,
            biHeight: -height,
            biPlanes: 1,
            biBitCount: 32,
            biCompression: BI_RGB.0,
            ..Default::default()
        },
        ..Default::default()
    }
}
