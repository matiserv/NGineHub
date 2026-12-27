use super::color::{Pixels, Reducer, Turn, tests::half_pixel};
use super::gpu::{Card, Shape, Shrinker};
use super::*;
use crate::desk::media::{HEIGHT, PIXELS, WIDTH};
use windows::Win32::Graphics::Direct3D11::*;
use windows::Win32::Graphics::Dxgi::Common::*;

mod processes;
mod programs;
mod timing;

#[test]
fn denial_suppresses_gdi_on_startup_retry_and_session_loss() {
    use std::cell::Cell;
    use windows::Win32::Graphics::Dxgi::{DXGI_ERROR_ACCESS_LOST, DXGI_ERROR_UNSUPPORTED};
    let start = Instant::now();
    let mut source = Source::default();
    let samples = Cell::new(0);
    let sample = || {
        samples.set(samples.get() + 1);
        Some(ImageFrame::from_rgba(vec![17; PIXELS]).unwrap())
    };
    let no_gpu = || Err(DXGI_ERROR_UNSUPPORTED.into());
    let denied = || false;
    let allowed = || true;
    assert!(matches!(
        source.look_with(start, denied, || panic!("DXGI"), sample),
        Step::New(None)
    ));
    assert_eq!(source.path, Path::Secure);
    assert!(matches!(
        source.look_with(start + GDI_PERIOD, allowed, no_gpu, sample),
        Step::Same
    ));
    assert_eq!(samples.get(), 0);
    let now = start + Retry::FIRST;
    assert!(matches!(
        source.look_with(now, allowed, no_gpu, sample),
        Step::New(Some(_))
    ));
    assert_eq!(source.path, Path::Gdi);
    assert!(matches!(
        source.look_with(now + GDI_PERIOD, denied, no_gpu, sample),
        Step::New(None)
    ));
    assert_eq!(samples.get(), 1);

    source.path = Path::Duplication("fake".into());
    assert!(matches!(
        source.lose(DXGI_ERROR_ACCESS_LOST.into(), false),
        Step::New(None)
    ));
    assert!(matches!(
        source.look_with(Instant::now(), denied, no_gpu, sample),
        Step::Same
    ));
    assert_eq!(samples.get(), 1);
    let now = Instant::now() + Retry::FIRST;
    assert!(matches!(
        source.look_with(now, allowed, no_gpu, sample),
        Step::New(Some(_))
    ));
    assert_eq!(samples.get(), 2);
}

#[test]
fn a_desktop_switch_during_gdi_discards_the_sample() {
    let readable = std::cell::Cell::new(true);
    let mut source = Source::default();
    let step = source.look_with(
        Instant::now(),
        || readable.get(),
        || Err(windows::Win32::Graphics::Dxgi::DXGI_ERROR_UNSUPPORTED.into()),
        || {
            readable.set(false);
            Some(ImageFrame::from_rgba(vec![17; PIXELS]).unwrap())
        },
    );
    assert!(matches!(step, Step::New(None)));
    assert_eq!(source.path, Path::Secure);
}

#[test]
fn pace_keeps_120_per_second_despite_late_wakeups_and_never_bursts() {
    let start = Instant::now();
    let mut now = start;
    let mut pace = Pace::default();
    let mut count = 0;
    while now - start < Duration::from_secs(1) {
        // Budzenie o pół milisekundy za późno i milisekunda pracy.
        now += pace.wait(now) + Duration::from_micros(500);
        count += 1;
        pace.mark(now + Duration::from_millis(1));
    }
    assert!((118..=121).contains(&count), "{count}");

    // Po długim bezruchu wolno od razu zrobić jeden odczyt, a nie zaległe.
    now += Duration::from_secs(5);
    pace.mark(now);
    assert_eq!(pace.wait(now), Duration::ZERO);
    pace.mark(now);
    assert_eq!(pace.wait(now), PERIOD);
}

#[test]
fn retry_pauses_grow_and_only_a_stable_session_resets_them() {
    let pauses: Vec<_> = (1..=9)
        .map(|failures| Retry::pause(failures).as_millis())
        .collect();
    assert_eq!(
        pauses,
        [250, 500, 1000, 2000, 4000, 8000, 16_000, 30_000, 30_000]
    );
    assert_eq!(Retry::pause(u32::MAX), Retry::LONGEST);

    let now = Instant::now();
    let mut retry = Retry::default();
    assert!(retry.is_due(now));
    retry.failed(now);
    assert!(!retry.is_due(now) && retry.is_due(now + Retry::FIRST));
    // Sesje, które od razu padają, też są awariami.
    retry.lost(now, Duration::from_secs(1));
    assert!(!retry.is_due(now + Retry::FIRST) && retry.is_due(now + Retry::FIRST * 2));
    // Ekran blokady trwa godzinami i nie może wydłużać przerw.
    for _ in 0..100 {
        retry.wait(now);
    }
    assert_eq!(retry.failures, 2);
    assert!(retry.is_due(now + Retry::FIRST));
    retry.lost(now, Retry::STABLE);
    assert!(retry.is_due(now) && retry.failures == 0);
}

#[test]
fn the_mipmap_stays_finer_than_the_frame() {
    let level = |width, height, turn| {
        Shape {
            width,
            height,
            pixels: Pixels::Bgra8,
            turn,
        }
        .level()
    };
    for (width, height, wanted) in [
        (2560, 1440, 4),
        (3840, 2160, 4),
        (1920, 1080, 3),
        (5120, 1440, 4),
        (640, 480, 2),
        (100, 60, 0),
        (32, 20, 0),
    ] {
        assert_eq!(level(width, height, Turn::None), wanted);
        assert_eq!(level(width, height, Turn::Half), wanted);
    }
    // Pionowy pulpit to na powierzchni 36 na 64 punkty.
    assert_eq!(level(1920, 1080, Turn::Right), 3);
    assert_eq!(level(2560, 1440, Turn::Left), 3);
}

/// Łagodny obraz, taki jak zdjęcie albo gra, bez drobnego wzoru.
fn smooth(w: usize, h: usize) -> Vec<u8> {
    (0..w * h)
        .flat_map(|i| {
            let (x, y) = ((i % w) as f32 / w as f32, (i / w) as f32 / h as f32);
            let wave = 0.5 + 0.5 * (x * 5. + y * 3.).sin();
            [x, y, wave, 0.].map(|value| (value * 255.) as u8)
        })
        .collect()
}

fn farthest(a: &ImageFrame, b: &ImageFrame) -> u8 {
    let far = |(a, b): (&u8, &u8)| a.abs_diff(*b);
    a.0.iter().zip(b.0.iter()).map(far).max().unwrap()
}

#[test]
fn an_sdr_picture_looks_the_same_through_gdi_and_through_linear_averaging() {
    use windows::Win32::Graphics::Gdi::*;
    let (w, h) = (1280, 720);
    let bytes = smooth(w, h);
    // SAFETY: bitmapa ma dokładnie `w * h` pikseli po 4 bajty, a obiekty
    // zwalniamy w odwrotnej kolejności.
    let old = unsafe {
        let dc = CreateCompatibleDC(None);
        let info = gdi::layout(w as i32, h as i32);
        let mut bits = std::ptr::null_mut();
        let bitmap = CreateDIBSection(Some(dc), &info, DIB_RGB_COLORS, &mut bits, None, 0).unwrap();
        std::ptr::copy_nonoverlapping(bytes.as_ptr(), bits.cast(), bytes.len());
        let previous = SelectObject(dc, bitmap.into());
        let frame = gdi::shrink(dc, (w as i32, h as i32)).unwrap();
        SelectObject(dc, previous);
        let _ = DeleteObject(bitmap.into());
        let _ = DeleteDC(dc);
        frame
    };
    let new = Reducer::new(Pixels::Bgra8, w, h, Turn::None).run(&bytes, w * 4, 1.);
    let far = farthest(&old, &ImageFrame::from_rgba(new).unwrap());
    assert!(far <= 4, "{far}");
}

/// Cała droga przez kartę na wymyślonym obrazie, bez pulpitu.
fn through_gpu(card: &mut Card, pixels: Pixels, w: usize, h: usize, bytes: &[u8]) -> ImageFrame {
    let texture = card
        .texture(&D3D11_TEXTURE2D_DESC {
            Width: w as u32,
            Height: h as u32,
            MipLevels: 1,
            ArraySize: 1,
            Format: match pixels {
                Pixels::Bgra8 => DXGI_FORMAT_B8G8R8A8_UNORM,
                Pixels::Half => DXGI_FORMAT_R16G16B16A16_FLOAT,
            },
            SampleDesc: DXGI_SAMPLE_DESC {
                Count: 1,
                Quality: 0,
            },
            Usage: D3D11_USAGE_DEFAULT,
            BindFlags: D3D11_BIND_SHADER_RESOURCE.0 as u32,
            ..Default::default()
        })
        .unwrap();
    // SAFETY: `bytes` ma `h` wierszy po `w` pikseli.
    unsafe {
        let context = card.device.GetImmediateContext().unwrap();
        let pitch = (w * pixels.size()) as u32;
        context.UpdateSubresource(&texture, 0, None, bytes.as_ptr().cast(), pitch, 0);
    }
    let mut shrinker = Shrinker::new(card, Shape::of(&texture, Turn::None).unwrap()).unwrap();
    // Również przy pojedynczych zleceniach kolejne odbiory muszą się udać.
    let mut last = None;
    for _ in 0..8 {
        shrinker.send(card, &texture).unwrap();
        assert!(shrinker.is_busy());
        let rgba = shrinker.collect(card, Duration::from_secs(30), 1.).unwrap();
        last = Some(rgba.expect("the card finished in time"));
        assert!(!shrinker.is_busy());
    }
    ImageFrame::from_rgba(last.unwrap()).unwrap()
}

fn check_gpu(card: &mut Card) {
    let (w, h) = (1920, 1080);
    let bytes = smooth(w, h);
    let shown = through_gpu(card, Pixels::Bgra8, w, h, &bytes);
    let exact = Reducer::new(Pixels::Bgra8, w, h, Turn::None).run(&bytes, w * 4, 1.);
    let far = farthest(&shown, &ImageFrame::from_rgba(exact).unwrap());
    assert!(far <= 4, "{far}");

    let checker: Vec<u8> = (0..1280 * 720)
        .flat_map(|i| {
            [if (i % 1280 + i / 1280) % 2 == 0 {
                0
            } else {
                255
            }; 4]
        })
        .collect();
    let shown = through_gpu(card, Pixels::Bgra8, 1280, 720, &checker);
    for (x, y) in [(0, 0), (31, 17), (WIDTH - 1, HEIGHT - 1)] {
        let red = shown.pixel(x, y).0.0;
        assert!(red.abs_diff(188) <= 1, "averaged as numbers: {red}");
    }

    let (left, right) = (half_pixel([0.5, 0.25, 0.]), half_pixel([8., 4., 0.]));
    let row = [left.repeat(320), right.repeat(320)].concat();
    let shown = through_gpu(card, Pixels::Half, 640, 360, &row.repeat(360));
    let (dim, bright) = (shown.pixel(4, 18).0, shown.pixel(60, 18).0);
    assert_eq!((dim.0, dim.1, dim.2), (188, 137, 0));
    assert_eq!((bright.0, bright.1, bright.2), (255, 188, 0));
}

#[test]
fn the_gpu_path_averages_light_in_both_formats() {
    check_gpu(&mut Card::software().unwrap());
}

#[test]
fn a_denial_from_either_duplication_api_cannot_fall_back_to_gdi() {
    use windows::Win32::Foundation::{E_ACCESSDENIED, E_NOINTERFACE};
    use windows::Win32::Graphics::Dxgi::DXGI_ERROR_ACCESS_DENIED;
    for modern in [true, false] {
        let open = || {
            duplication::with_legacy(
                Err(if modern {
                    E_ACCESSDENIED
                } else {
                    E_NOINTERFACE
                }
                .into()),
                80.0,
                || {
                    assert!(!modern);
                    Err(DXGI_ERROR_ACCESS_DENIED.into())
                },
            )
        };
        let mut source = Source::default();
        assert!(matches!(
            source.look_with(Instant::now(), || true, open, || panic!("GDI")),
            Step::New(None)
        ));
        assert_eq!(source.path, Path::Secure);
    }
}
