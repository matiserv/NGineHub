//! Próbka głównego monitora tylko na żądanie aktywnego efektu.
//! Kilka integracji w procesie korzysta z jednej ramki. Brak zapisu na dysk.
use super::{HEIGHT, ImageFrame, PIXELS, WIDTH};
use std::sync::{Arc, Mutex, Weak, mpsc};
use std::time::Duration;
use windows::Win32::Graphics::Gdi::*;
use windows::Win32::UI::WindowsAndMessaging::{GetSystemMetrics, SM_CXSCREEN, SM_CYSCREEN};

struct Reader {
    request: mpsc::SyncSender<()>,
    last: Arc<Mutex<Option<ImageFrame>>>,
}

pub(super) struct Feed(Arc<Reader>);

impl Default for Feed {
    fn default() -> Self {
        static SHARED: Mutex<Weak<Reader>> = Mutex::new(Weak::new());
        let mut current = SHARED.lock().unwrap();
        if let Some(reader) = current.upgrade() {
            return Self(reader);
        }
        let (request, inbox) = mpsc::sync_channel(0);
        let last = Arc::new(Mutex::new(None));
        let out = last.clone();
        let _ = std::thread::Builder::new()
            .name("rgb-screen".into())
            .spawn(move || {
                // Bez kolejki zaległych odczytów, maksymalnie 12 próbek na sekundę.
                while inbox.recv().is_ok() {
                    let frame = sample();
                    *out.lock().unwrap() = frame;
                    std::thread::sleep(Duration::from_millis(84));
                }
            });
        let reader = Arc::new(Reader { request, last });
        *current = Arc::downgrade(&reader);
        Self(reader)
    }
}

impl Feed {
    pub(super) fn latest(&self) -> Option<ImageFrame> {
        let _ = self.0.request.try_send(());
        self.0.last.lock().unwrap().clone()
    }
}

fn sample() -> Option<ImageFrame> {
    // GDI od razu skaluje do 64 × 36, nie tworzymy pełnowymiarowej kopii pulpitu.
    unsafe {
        let screen = GetDC(None);
        if screen.is_invalid() {
            return None;
        }
        let dc = CreateCompatibleDC(Some(screen));
        let result = if dc.is_invalid() {
            None
        } else {
            let frame = read_bitmap(screen, dc);
            let _ = DeleteDC(dc);
            frame
        };
        ReleaseDC(None, screen);
        result
    }
}

unsafe fn read_bitmap(screen: HDC, dc: HDC) -> Option<ImageFrame> {
    let (w, h) = (WIDTH as i32, HEIGHT as i32);
    let info = BITMAPINFO {
        bmiHeader: BITMAPINFOHEADER {
            biSize: std::mem::size_of::<BITMAPINFOHEADER>() as u32,
            biWidth: w,
            biHeight: -h,
            biPlanes: 1,
            biBitCount: 32,
            biCompression: BI_RGB.0,
            ..Default::default()
        },
        ..Default::default()
    };
    let mut bits = std::ptr::null_mut();
    unsafe {
        let bitmap =
            CreateDIBSection(Some(screen), &info, DIB_RGB_COLORS, &mut bits, None, 0).ok()?;
        let old = SelectObject(dc, bitmap.into());
        let mut result = None;
        if !old.is_invalid() {
            SetStretchBltMode(dc, HALFTONE);
            let _ = SetBrushOrgEx(dc, 0, 0, None);
            let sw = GetSystemMetrics(SM_CXSCREEN);
            let sh = GetSystemMetrics(SM_CYSCREEN);
            if !bits.is_null()
                && sw > 0
                && sh > 0
                && StretchBlt(dc, 0, 0, w, h, Some(screen), 0, 0, sw, sh, SRCCOPY).as_bool()
                && GdiFlush().as_bool()
            {
                // 32 bity na piksel, wiersz ma dokładnie 4 * WIDTH bajtów.
                let mut rgba = std::slice::from_raw_parts(bits.cast::<u8>(), PIXELS).to_vec();
                for pixel in rgba.chunks_exact_mut(4) {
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
