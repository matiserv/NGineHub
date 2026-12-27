//! Pomiary na prawdziwym pulpicie, uruchamiane ręcznie:
//! `cargo test -p ngine-core --lib screen::tests::timing -- --ignored --nocapture --test-threads=1`.
//! Wypisują tylko czasy i formaty, nigdy treści ekranu.
use super::super::color::tests::linear;
use super::*;
use std::sync::atomic::{AtomicBool, Ordering};
use std::thread;
use windows::Win32::Foundation::{COLORREF, FILETIME, HANDLE};
use windows::Win32::System::Threading::{
    GetCurrentProcess, GetCurrentThread, GetProcessTimes, GetThreadTimes,
};
use windows::Win32::UI::WindowsAndMessaging::*;
use windows::core::w;

const LENGTH: Duration = Duration::from_secs(5);

/// Okno 2 × 2 punkty, praktycznie przezroczyste i bez wpływu na mysz. Zmiana
/// jego krycia zmusza Windows do składania nowych klatek nieruchomego pulpitu.
pub struct Stir(&'static AtomicBool, Option<thread::JoinHandle<()>>);

impl Stir {
    pub fn start() -> Self {
        static ON: AtomicBool = AtomicBool::new(false);
        ON.store(true, Ordering::Relaxed);
        let worker = thread::spawn(|| {
            let style = WS_EX_LAYERED
                | WS_EX_TRANSPARENT
                | WS_EX_NOACTIVATE
                | WS_EX_TOOLWINDOW
                | WS_EX_TOPMOST;
            // SAFETY: okno żyje i znika na tym samym wątku.
            unsafe {
                let window = CreateWindowExW(
                    style,
                    w!("Static"),
                    None,
                    WS_POPUP,
                    0,
                    0,
                    2,
                    2,
                    None,
                    None,
                    None,
                    None,
                )
                .unwrap();
                let _ = SetLayeredWindowAttributes(window, COLORREF(0), 1, LWA_ALPHA);
                let _ = ShowWindow(window, SW_SHOWNOACTIVATE);
                let mut alpha = 1;
                while ON.load(Ordering::Relaxed) {
                    alpha = 3 - alpha;
                    let _ = SetLayeredWindowAttributes(window, COLORREF(0), alpha, LWA_ALPHA);
                    let mut message = MSG::default();
                    while PeekMessageW(&mut message, None, 0, 0, PM_REMOVE).as_bool() {
                        DispatchMessageW(&message);
                    }
                    thread::sleep(Duration::from_millis(2));
                }
                let _ = DestroyWindow(window);
            }
        });
        Self(&ON, Some(worker))
    }
}

impl Drop for Stir {
    fn drop(&mut self) {
        self.0.store(false, Ordering::Relaxed);
        let _ = self.1.take().unwrap().join();
    }
}

type Times = unsafe fn(
    HANDLE,
    *mut FILETIME,
    *mut FILETIME,
    *mut FILETIME,
    *mut FILETIME,
) -> windows::core::Result<()>;

fn spent(read: Times, whose: HANDLE) -> Duration {
    let mut times = [FILETIME::default(); 4];
    let [born, ended, kernel, user] = &mut times;
    // SAFETY: miejsca na wyniki żyją do końca wywołania.
    unsafe { read(whose, born, ended, kernel, user).unwrap() };
    let ticks =
        |time: FILETIME| u64::from(time.dwHighDateTime) << 32 | u64::from(time.dwLowDateTime);
    Duration::from_nanos((ticks(times[2]) + ticks(times[3])) * 100)
}

fn thread_cpu() -> Duration {
    // SAFETY: pseudouchwyt bieżącego wątku.
    spent(GetThreadTimes, unsafe { GetCurrentThread() })
}

pub fn process_cpu() -> Duration {
    // SAFETY: pseudouchwyt bieżącego procesu.
    spent(GetProcessTimes, unsafe { GetCurrentProcess() })
}

/// Z posortowanych wartości.
pub fn percentile(sorted: &[f64], share: f64) -> f64 {
    let index = (sorted.len() as f64 * share) as usize;
    let last = sorted.len().saturating_sub(1);
    sorted.get(index.min(last)).copied().unwrap_or(f64::NAN)
}

/// Pętla `step` przez kilka sekund. `None` oznacza, że nie było nowego obrazu.
fn measure(name: &str, mut step: impl FnMut() -> Option<Duration>) {
    let (thread, process, start) = (thread_cpu(), process_cpu(), Instant::now());
    let mut took = Vec::new();
    while start.elapsed() < LENGTH {
        took.extend(step());
    }
    let seconds = start.elapsed().as_secs_f64();
    let (thread, process) = (thread_cpu() - thread, process_cpu() - process);
    took.sort();
    let took: Vec<f64> = took.iter().map(|time| time.as_secs_f64() * 1e3).collect();
    let at = |share| percentile(&took, share);
    println!(
        "{name}: {:.1}/s, capture p50 {:.2} p99 {:.2} max {:.2} ms, CPU thread {:.2}% process {:.2}% of one core",
        took.len() as f64 / seconds,
        at(0.5),
        at(0.99),
        at(1.),
        thread.as_secs_f64() / seconds * 100.,
        process.as_secs_f64() / seconds * 100.,
    );
}

fn is_same(a: &Option<ImageFrame>, b: &Option<ImageFrame>) -> bool {
    match (a, b) {
        (Some(a), Some(b)) => std::sync::Arc::ptr_eq(&a.0, &b.0),
        (a, b) => a.is_none() && b.is_none(),
    }
}

fn gdi_step(pause: Duration) -> impl FnMut() -> Option<Duration> {
    move || {
        let start = Instant::now();
        let picture = gdi::sample();
        let took = start.elapsed();
        thread::sleep(pause);
        picture.map(|_| took)
    }
}

/// Czas od pytania o czekającą klatkę do gotowego obrazu, z pracą karty.
fn duplication_step(session: &mut duplication::Session, pace: &mut Pace) -> Option<Duration> {
    thread::sleep(pace.wait(Instant::now()));
    let start = Instant::now();
    session.send(Duration::ZERO).unwrap();
    let mut picture = None;
    while session.is_busy() {
        picture = session.collect(PERIOD).unwrap().or(picture);
    }
    if picture.is_none() {
        thread::sleep(Duration::from_micros(500));
        return None;
    }
    let took = start.elapsed();
    pace.mark(Instant::now());
    Some(took)
}

fn measure_duplication(name: &str) {
    let start = Instant::now();
    let mut session = match duplication::Session::open() {
        Ok(session) => session,
        Err(error) => return println!("{name}: refused, {}", error.code()),
    };
    let opened = start.elapsed();
    let mut pace = Pace::default();
    measure(&format!("{name}, up to 120/s"), || {
        duplication_step(&mut session, &mut pace)
    });
    println!(
        "  opened in {:.0} ms: {}, white level query {:?} nits",
        opened.as_secs_f64() * 1e3,
        session.describe().unwrap(),
        session.white_nits(),
    );
}

#[test]
#[ignore = "czyta prawdziwy pulpit"]
fn real_desktop_timings() {
    let stir = Stir::start();
    measure("only the test window, subtract its CPU below", || {
        thread::sleep(Duration::from_millis(100));
        None
    });
    // Bez zgody z `use_real_pixels` zostaje starsza droga, a przy HDR żadna.
    measure_duplication("older duplication");
    monitor::use_real_pixels();
    measure("GDI, 84 ms pause as before", gdi_step(GDI_PERIOD));
    measure("GDI, no pause", gdi_step(Duration::ZERO));

    measure_duplication("duplication");

    for asks in [25, 60, 120, 240] {
        let feed = Feed::default();
        feed.latest();
        thread::sleep(Duration::from_millis(500));
        let mut last = feed.latest();
        let every = Duration::from_secs(1) / asks;
        let mut due = Instant::now();
        let mut fresh_at = Instant::now();
        measure(
            &format!("whole path, {asks} questions/s, time between pictures"),
            || {
                due += every;
                thread::sleep(due.saturating_duration_since(Instant::now()));
                let picture = feed.latest();
                let is_new = !is_same(&picture, &last);
                last = picture;
                is_new.then(|| std::mem::replace(&mut fresh_at, Instant::now()).elapsed())
            },
        );
    }
    drop(stir);

    let feed = Feed::default();
    feed.latest();
    thread::sleep(Duration::from_millis(500));
    let mut last = None;
    measure("whole path, 60 questions/s, desktop left alone", || {
        let start = Instant::now();
        thread::sleep(Duration::from_millis(16));
        let picture = feed.latest();
        let is_new = !is_same(&picture, &last);
        last = picture;
        is_new.then(|| start.elapsed())
    });
    drop(feed);
    // Tyle wątek czeka jeszcze na pytania innych programów.
    thread::sleep(IDLE + STILL * 2);
    assert!(
        !THIS.state().is_running,
        "the worker outlived its consumers"
    );
    measure("nobody asks", || {
        thread::sleep(Duration::from_millis(100));
        None
    });
}

/// Cały pulpit przez GDI, zmniejszony tą samą średnią co obraz z karty. Znika
/// więc różnica sposobu uśredniania, a zostaje błąd bieli, barw i położenia.
fn desktop_through_gdi() -> ImageFrame {
    use windows::Win32::Graphics::Gdi::*;
    // SAFETY: bitmapa ma `w * h` pikseli po 4 bajty, a obiekty zwalniamy
    // w odwrotnej kolejności.
    unsafe {
        let (w, h) = (GetSystemMetrics(SM_CXSCREEN), GetSystemMetrics(SM_CYSCREEN));
        let screen = GetDC(None);
        let dc = CreateCompatibleDC(Some(screen));
        let info = gdi::layout(w, h);
        let mut bits = std::ptr::null_mut();
        let bitmap = CreateDIBSection(Some(dc), &info, DIB_RGB_COLORS, &mut bits, None, 0).unwrap();
        let old = SelectObject(dc, bitmap.into());
        BitBlt(dc, 0, 0, w, h, Some(screen), 0, 0, SRCCOPY).unwrap();
        let _ = GdiFlush();
        let (w, h) = (w as usize, h as usize);
        let bytes = std::slice::from_raw_parts(bits.cast::<u8>(), w * h * 4);
        let rgba = Reducer::new(Pixels::Bgra8, w, h, Turn::None).run(bytes, w * 4, 1.);
        SelectObject(dc, old);
        let _ = DeleteObject(bitmap.into());
        let _ = DeleteDC(dc);
        ReleaseDC(None, screen);
        ImageFrame::from_rgba(rgba).unwrap()
    }
}

/// Średnie światło pól 4 × 4. Rozlane krawędzie się w nich znoszą, a zły poziom
/// bieli, zła krzywa albo przesunięcie zostają.
fn blocks(frame: &ImageFrame) -> Vec<[f32; 3]> {
    let block = |i: usize| {
        let (left, top) = (i % 16 * 4, i / 16 * 4);
        let mut sum = [0.; 3];
        for (x, y) in (0..16).map(|i| (left + i % 4, top + i / 4)) {
            let color = frame.pixel(x, y).0;
            for (sum, value) in sum.iter_mut().zip([color.0, color.1, color.2]) {
                *sum += linear(value) / 16.;
            }
        }
        sum
    };
    (0..16 * 9).map(block).collect()
}

/// Porównuje tylko pola, które nie zmieniły się między odczytami. Wynik to
/// sama zgodność, bez żadnych wartości z ekranu.
#[test]
#[ignore = "czyta prawdziwy pulpit"]
fn both_paths_see_the_same_desktop() {
    monitor::use_real_pixels();
    let mut session = duplication::Session::open().unwrap();
    let _stir = Stir::start();
    let mut grab = || loop {
        session.send(STILL).unwrap();
        let mut picture = None;
        while session.is_busy() {
            picture = session.collect(PERIOD).unwrap().or(picture);
        }
        if let Some(picture) = picture {
            return blocks(&picture);
        }
    };
    let mut ratios = Vec::new();
    for _ in 0..5 {
        let before = grab();
        let old = blocks(&desktop_through_gdi());
        let after = grab();
        for ((before, after), old) in before.iter().zip(&after).zip(&old) {
            for ((before, after), old) in before.iter().zip(after).zip(old) {
                // W ciemniejszych polach stosunek psuje zaokrąglenie do 8 bitów.
                if *old > 0.005 && (before - after).abs() < 0.01 * after {
                    ratios.push(after / old);
                }
            }
        }
    }
    assert!(ratios.len() > 200, "nothing still and bright to compare");
    ratios.sort_by(f32::total_cmp);
    let at = |percent: usize| ratios[ratios.len() * percent / 100];
    assert!((at(50) - 1.).abs() < 0.03, "the white level is wrong");
    assert!(at(10) > 0.8 && at(90) < 1.25, "the pictures do not line up");
}

#[test]
#[ignore = "wymaga karty graficznej"]
fn the_real_card_averages_light_like_the_software_one() {
    monitor::use_real_pixels();
    let mut card = duplication::Session::open().unwrap().into_card();
    assert!(card.priority() < 0, "{}", card.priority());
    check_gpu(&mut card);
}

/// Drugie powielanie w tym samym procesie Windows odrzuca, więc bez zmiany
/// ustawień ekranu widać całą drogę: odmowa, GDI i powrót.
#[test]
#[ignore = "czyta prawdziwy pulpit"]
fn gdi_takes_over_while_windows_refuses_and_duplication_comes_back() {
    monitor::use_real_pixels();
    let _stir = Stir::start();
    let until = |source: &mut Source, wanted: fn(&Path) -> bool| {
        let start = Instant::now();
        while !wanted(&source.path) {
            assert!(
                start.elapsed() < Duration::from_secs(5),
                "{:?}",
                source.path
            );
            source.look();
            while source.is_busy() {
                source.collect();
            }
            thread::sleep(PERIOD);
        }
        println!("{:?} after {:?}", source.path, start.elapsed());
    };
    let is_gdi = |path: &Path| *path == Path::Gdi;
    let is_fast = |path: &Path| matches!(path, Path::Duplication(_));

    let mut source = Source::default();
    let blocker = duplication::Session::open().unwrap();
    until(&mut source, is_gdi);
    drop(blocker);
    until(&mut source, is_fast);
    // Tak wygląda zerwanie sesji przez zmianę trybu ekranu.
    source.lose(
        windows::Win32::Graphics::Dxgi::DXGI_ERROR_ACCESS_LOST.into(),
        true,
    );
    until(&mut source, is_gdi);
    until(&mut source, is_fast);
}
