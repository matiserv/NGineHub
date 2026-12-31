//! Opt-in desktop test. One process owns the synthetic game, the other owns
//! the Layer and a second application window. No capture, hooks or input events.
use super::*;
use crate::moments;
use std::{
    cell::Cell,
    io::{BufRead, Write},
    process::{self, Command, Stdio},
    sync::{
        atomic::{AtomicIsize, AtomicU32, Ordering},
        mpsc,
    },
};
use windows::{
    Win32::{
        Foundation::{FILETIME, POINT, RECT},
        System::Threading::{GetCurrentProcess, GetProcessTimes},
        UI::WindowsAndMessaging::*,
    },
    core::w,
};

static HWND_OSD: AtomicIsize = AtomicIsize::new(0);
static PRESENTED: AtomicU32 = AtomicU32::new(0);

pub(super) fn drawn(popup: &Popup) {
    HWND_OSD.store(popup.0.0 as isize, Ordering::SeqCst);
    PRESENTED.fetch_add(1, Ordering::SeqCst);
}

fn wait_for<T>(why: &str, mut condition: impl FnMut() -> Option<T>) -> T {
    let start = Instant::now();
    loop {
        if let Some(v) = condition() {
            return v;
        }
        assert!(start.elapsed() < Duration::from_secs(3), "{why}");
        thread::sleep(Duration::from_millis(10));
    }
}

fn app(style: WINDOW_STYLE) -> Popup {
    // SAFETY: this test owns both the HWND and its message loop.
    unsafe {
        let hwnd = CreateWindowExW(
            WS_EX_APPWINDOW,
            w!("BUTTON"),
            w!("NGineHub OSD test"),
            style,
            32,
            32,
            800,
            480,
            None,
            None,
            None,
            None,
        )
        .unwrap();
        let _ = ShowWindow(hwnd, SW_SHOWNORMAL);
        let _ = SetForegroundWindow(hwnd);
        Popup(hwnd)
    }
}

fn game(parent: u32) {
    let window = app(WS_OVERLAPPEDWINDOW);
    let (tx, rx) = mpsc::channel();
    thread::spawn(move || {
        for line in std::io::stdin().lock().lines().map_while(Result::ok) {
            if tx.send(line).is_err() {
                break;
            }
        }
    });
    let start = Instant::now();
    while start.elapsed() < Duration::from_secs(12) && window.wait() {
        let (w, h) = match rx.try_recv() {
            Ok(cmd) if cmd == "move" => (800, 480),
            Ok(cmd) if cmd == "resize" => (350, 210),
            Ok(cmd) if cmd == "switch" => {
                // SAFETY: the foreground scene lets the test parent activate
                // its own window, without changing focus in any other process.
                unsafe {
                    AllowSetForegroundWindow(parent).unwrap();
                }
                continue;
            }
            Err(mpsc::TryRecvError::Empty) => continue,
            _ => break,
        };
        // SAFETY: only the synthetic child itself can move its own window.
        unsafe {
            SetWindowPos(
                window.0,
                None,
                100,
                100,
                w,
                h,
                SWP_NOACTIVATE | SWP_NOZORDER,
            )
            .unwrap();
        }
    }
}

fn cpu_ms() -> f64 {
    let (mut kernel, mut user) = (FILETIME::default(), FILETIME::default());
    // SAFETY: pseudo-handle for this test process only.
    unsafe {
        GetProcessTimes(
            GetCurrentProcess(),
            &mut FILETIME::default(),
            &mut FILETIME::default(),
            &mut kernel,
            &mut user,
        )
        .unwrap();
    }
    let ticks = |f: FILETIME| (u64::from(f.dwHighDateTime) << 32) | u64::from(f.dwLowDateTime);
    (ticks(kernel) + ticks(user)) as f64 / 10000.
}

#[test]
#[ignore = "requires an interactive desktop for two temporary foreground test windows"]
fn game_move_resize_and_focus_loss() {
    const CHILD: &str = "NGINE_OSD_TEST_PARENT";
    const SIZE: [u32; 2] = [400, 200];
    let _scope = Pixels::enter();
    if let Ok(pid) = std::env::var(CHILD) {
        return game(pid.parse().unwrap());
    }
    let mut child = Command::new(std::env::current_exe().unwrap())
        .args([
            "--exact",
            thread::current().name().unwrap(),
            "--ignored",
            "--nocapture",
        ])
        .env(CHILD, process::id().to_string())
        .stdin(Stdio::piped())
        .stdout(Stdio::null())
        .spawn()
        .unwrap();
    let mut control = child.stdin.take().unwrap();
    let target = wait_for("game did not acquire foreground", || {
        let mut pid = 0;
        // SAFETY: match the test child before describing the active window.
        unsafe {
            GetWindowThreadProcessId(GetForegroundWindow(), Some(&mut pid));
        }
        (pid == child.id())
            .then(moments::active)
            .flatten()
            .filter(|w| w.pid == child.id())
    });
    let hwnd = HWND(target.hwnd as _);
    let bounds = || locate(hwnd, SIZE, &Placement::default());
    let shown = |at: super::super::Bounds| {
        let overlay = HWND(HWND_OSD.load(Ordering::SeqCst) as _);
        let mut r = RECT::default();
        // SAFETY: only inspect the test's own Layer and check hit-testing
        // without injecting clicks or moving the mouse.
        unsafe {
            if !IsWindowVisible(overlay).as_bool()
                || GetWindowRect(overlay, &mut r).is_err()
                || [r.left, r.top, r.right - r.left, r.bottom - r.top]
                    != [at.x, at.y, at.size[0] as i32, at.size[1] as i32]
            {
                return None;
            }
            assert_eq!(
                WindowFromPoint(POINT {
                    x: at.x + 8,
                    y: at.y + 8
                }),
                hwnd
            );
        }
        Some(overlay)
    };
    let mut layer = Layer::default();
    let paints = Cell::new(0);
    let active_since = Instant::now();
    let refresh = |layer: &mut Layer| {
        assert!(
            still_active(&target),
            "lost foreground after {:?}",
            active_since.elapsed()
        );
        assert!(
            layer.update(&target, Placement::default(), SIZE, 1, |w, h| {
                paints.set(paints.get() + 1);
                vec![127; (w * h * 4) as usize]
            })
        );
    };
    let initial = bounds().unwrap();
    refresh(&mut layer);
    wait_for("initial layer", || shown(initial));
    let before = cpu_ms();
    let start = Instant::now();
    for _ in 0..20 {
        thread::sleep(Duration::from_millis(100));
        refresh(&mut layer);
    }
    let draws = PRESENTED.load(Ordering::SeqCst);
    eprintln!(
        "20 unchanged refreshes in {:?}, process CPU {:.3}ms, total renders {}, native draws {draws}",
        start.elapsed(),
        cpu_ms() - before,
        paints.get()
    );
    assert_eq!((paints.get(), draws), (1, 1));
    writeln!(control, "move").unwrap();
    let moved = wait_for("game did not move", || bounds().filter(|v| *v != initial));
    assert_eq!(initial.size, moved.size);
    wait_for("layer did not move", || shown(moved));
    refresh(&mut layer);
    assert_eq!(PRESENTED.load(Ordering::SeqCst), 1);
    writeln!(control, "resize").unwrap();
    let small = wait_for("game did not shrink", || {
        bounds().filter(|v| v.size != moved.size)
    });
    refresh(&mut layer);
    let popup = wait_for("layer did not resize", || shown(small));
    assert_eq!((paints.get(), PRESENTED.load(Ordering::SeqCst)), (2, 2));
    writeln!(control, "switch").unwrap();
    thread::sleep(Duration::from_millis(60));
    assert_eq!(shown(small), Some(popup));
    let lost = Instant::now();
    let other = app(WS_POPUP);
    // SAFETY: both handles are test windows. Do not call Layer::clear until
    // its watchdog has independently removed the stale overlay.
    unsafe {
        assert_eq!(GetForegroundWindow(), other.0);
        wait_for("layer survived app switch", || {
            (!IsWindow(Some(popup)).as_bool()).then_some(())
        });
        eprintln!(
            "created and activated second app, closed overlay in {:?}",
            lost.elapsed()
        );
        assert!(lost.elapsed() < Duration::from_millis(500));
    }
    assert!(!layer.update(
        &target,
        Placement::default(),
        SIZE,
        1,
        |_, _| unreachable!()
    ));
    drop(control);
    assert!(child.wait().unwrap().success());
}
