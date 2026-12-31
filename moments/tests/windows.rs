//! Test the actual worker and private protocol with temporary settings only.
//! The opt-in desktop test grants capture only to an owned white rectangle.
//! No desktop source, user game, microphone or user settings are opened.
#![cfg(windows)]

use anyhow::{Context, Result, bail, ensure};
use ngine_core::moments::{
    Clip, Config, Failure, Game, Kind, Marker, library,
    player::decode::{Runtime, Video},
    protocol::{self, Command, Reply, VERSION},
    tick_ms,
};
use ngine_platform::moments::{
    self as platform, Window,
    overlay::{Layer, Placement},
};
use std::{
    io::BufReader,
    path::Path,
    process::{self, Child, Stdio},
    sync::mpsc,
    time::{Duration, Instant},
};
use windows::{
    Win32::{
        Foundation::{FILETIME, HINSTANCE, HWND, LPARAM, LRESULT, POINT, RECT, WPARAM},
        Graphics::Gdi::{GetStockObject, HBRUSH, UpdateWindow, WHITE_BRUSH},
        System::{
            LibraryLoader::GetModuleHandleW,
            StationsAndDesktops::{
                CloseDesktop, CreateDesktopW, DESKTOP_CREATEWINDOW, DESKTOP_READOBJECTS,
                GetThreadDesktop, SetThreadDesktop,
            },
            Threading::{GetCurrentProcess, GetCurrentThreadId, GetProcessTimes},
        },
        UI::WindowsAndMessaging::*,
    },
    core::{BOOL, HSTRING, w},
};

struct TestWindow(HWND);

// The real overlay rejects the hub's own windows. Run it in a second copy
// of the test executable, with only the exact synthetic game as a target.
const LAYER_PID: &str = "MOMENTS_TEST_LAYER_PID";

fn layer_child() -> Result<()> {
    let target = Window {
        hwnd: std::env::var("MOMENTS_TEST_LAYER_HWND")?.parse()?,
        pid: std::env::var(LAYER_PID)?.parse()?,
        started: std::env::var("MOMENTS_TEST_LAYER_STARTED")?.parse()?,
        class: "NGineHubRecorderTest".into(),
        path: std::env::current_exe()?,
        title: String::new(),
    };
    let (closed, stop) = mpsc::channel();
    std::thread::spawn(move || {
        let _ = std::io::stdin().read_line(&mut String::new());
        let _ = closed.send(());
    });
    let mut layer = Layer::default();
    let placement = Placement {
        corner: 0,
        margin: 0,
        ..Default::default()
    };
    while platform::still_active(&target) {
        if !layer.update(&target, placement.clone(), [120, 52], 1, |w, h| {
            [0, 0, 0, 255].repeat((w * h) as usize)
        }) {
            break;
        }
        if stop.recv_timeout(Duration::from_millis(100)).is_ok() {
            break;
        }
    }
    Ok(())
}

struct TestLayer(Child);

impl Drop for TestLayer {
    fn drop(&mut self) {
        self.0.stdin.take();
        let _ = self.0.wait();
    }
}

impl TestLayer {
    fn start(target: &Window) -> Result<Self> {
        ensure!(target.pid == process::id() && target.class == "NGineHubRecorderTest");
        let child = process::Command::new(std::env::current_exe()?)
            .args([
                "--exact",
                "foreground_window_to_indexed_clip",
                "--ignored",
                "--nocapture",
            ])
            .env(LAYER_PID, target.pid.to_string())
            .env("MOMENTS_TEST_LAYER_HWND", target.hwnd.to_string())
            .env("MOMENTS_TEST_LAYER_STARTED", target.started.to_string())
            .stdin(Stdio::piped())
            .stdout(Stdio::null())
            .spawn()?;
        let mut layer = Self(child);
        let start = Instant::now();
        while !layer.covers_test_pixel(HWND(target.hwnd as _))? {
            ensure!(
                layer.0.try_wait()?.is_none() && start.elapsed() < Duration::from_secs(3),
                "test OSD was not displayed"
            );
            pump();
            std::thread::sleep(Duration::from_millis(10));
        }
        Ok(layer)
    }

    fn covers_test_pixel(&self, game: HWND) -> Result<bool> {
        struct Probe {
            pid: u32,
            point: POINT,
            visible: bool,
        }
        unsafe extern "system" fn check(hwnd: HWND, data: LPARAM) -> BOOL {
            // SAFETY: EnumWindows runs synchronously. Inspect rectangles only
            // for the test helper's own layered, input-transparent window.
            unsafe {
                let probe = &mut *(data.0 as *mut Probe);
                let mut pid = 0;
                GetWindowThreadProcessId(hwnd, Some(&mut pid));
                if pid == probe.pid && IsWindowVisible(hwnd).as_bool() {
                    let mask = (WS_EX_LAYERED | WS_EX_TRANSPARENT | WS_EX_NOACTIVATE).0;
                    let mut r = RECT::default();
                    let POINT { x, y } = probe.point;
                    probe.visible |= GetWindowLongW(hwnd, GWL_EXSTYLE) as u32 & mask == mask
                        && GetWindowRect(hwnd, &mut r).is_ok()
                        && (r.left..r.right).contains(&x)
                        && (r.top..r.bottom).contains(&y);
                }
            }
            BOOL(1)
        }
        let mut r = RECT::default();
        // SAFETY: the test owns this borderless game. The pixel at (10%, 10%)
        // lies outside the original black rectangle at the center.
        unsafe {
            GetWindowRect(game, &mut r)?;
            let mut probe = Probe {
                pid: self.0.id(),
                point: POINT {
                    x: r.left + (r.right - r.left) / 10,
                    y: r.top + (r.bottom - r.top) / 10,
                },
                visible: false,
            };
            EnumWindows(Some(check), LPARAM((&raw mut probe) as isize))?;
            Ok(probe.visible)
        }
    }
}

unsafe extern "system" fn default_proc(hwnd: HWND, msg: u32, w: WPARAM, l: LPARAM) -> LRESULT {
    // SAFETY: pass the application's own messages through unchanged.
    unsafe { DefWindowProcW(hwnd, msg, w, l) }
}

impl Drop for TestWindow {
    fn drop(&mut self) {
        // SAFETY: this test is the sole owner of the synthetic window.
        unsafe {
            let _ = DestroyWindow(self.0);
        }
    }
}

fn pump() {
    // SAFETY: this test thread owns only synthetic windows.
    unsafe {
        let mut msg = MSG::default();
        while PeekMessageW(&mut msg, None, 0, 0, PM_REMOVE).as_bool() {
            let _ = DispatchMessageW(&msg);
        }
    }
}

impl TestWindow {
    fn create() -> Result<Self> {
        // SAFETY: use a private class and a white background on the test HWND.
        unsafe {
            let instance = HINSTANCE(GetModuleHandleW(None)?.0);
            let class = WNDCLASSW {
                lpszClassName: w!("NGineHubRecorderTest"),
                lpfnWndProc: Some(default_proc),
                hbrBackground: HBRUSH(GetStockObject(WHITE_BRUSH).0),
                hInstance: instance,
                ..Default::default()
            };
            ensure!(
                RegisterClassW(&class) != 0,
                "test class registration failed"
            );
        }
        let window = Self::white()?;
        window.activate()?;
        Ok(window)
    }

    fn white() -> Result<Self> {
        // SAFETY: creation and destruction on our dedicated test thread.
        unsafe {
            let hwnd = CreateWindowExW(
                WS_EX_APPWINDOW,
                w!("NGineHubRecorderTest"),
                w!("NGineHub recorder test"),
                WS_POPUP,
                40,
                40,
                480,
                270,
                None,
                None,
                Some(HINSTANCE(GetModuleHandleW(None)?.0)),
                None,
            )?;
            let _ = ShowWindow(hwnd, SW_SHOWNOACTIVATE);
            let _ = UpdateWindow(hwnd);
            Ok(Self(hwnd))
        }
    }

    /// The black rectangle covers the center of the test window. Any capture
    /// of the desktop, the overlapping window or the next app will be visible
    /// as a dark region in our independent decode.
    fn black(overlay: bool) -> Result<Self> {
        let style = if overlay {
            WS_EX_NOACTIVATE | WS_EX_TOOLWINDOW
        } else {
            WS_EX_APPWINDOW
        };
        // SAFETY: SS_BLACKRECT is the STATIC control's solid black test pattern.
        unsafe {
            let hwnd = CreateWindowExW(
                style,
                w!("STATIC"),
                w!("NGineHub recorder isolation test"),
                WS_POPUP | WINDOW_STYLE(4),
                170,
                110,
                220,
                130,
                None,
                None,
                None,
                None,
            )?;
            SetWindowPos(
                hwnd,
                Some(HWND_TOP),
                0,
                0,
                0,
                0,
                SWP_NOACTIVATE | SWP_SHOWWINDOW | SWP_NOMOVE | SWP_NOSIZE,
            )?;
            let _ = UpdateWindow(hwnd);
            Ok(Self(hwnd))
        }
    }

    fn activate(&self) -> Result<()> {
        // SAFETY: request ordinary foreground activation of our own HWND.
        // Never synthesize input, switch system desktops or skip the check.
        unsafe {
            let _ = ShowWindow(self.0, SW_SHOWNORMAL);
            let _ = SetForegroundWindow(self.0);
            let _ = UpdateWindow(self.0);
        }
        let start = Instant::now();
        if !self.active() {
            eprintln!(
                "Windows refused activation. Select the white NGineHub recorder test window."
            );
        }
        while !self.active() && start.elapsed() < Duration::from_secs(30) {
            pump();
            std::thread::sleep(Duration::from_millis(10));
        }
        ensure!(self.active(), "test window needs foreground");
        Ok(())
    }

    fn active(&self) -> bool {
        // SAFETY: borrow the foreground handle for comparison only.
        unsafe { GetForegroundWindow() == self.0 }
    }

    fn identity(&self) -> Result<Window> {
        let mut birth = FILETIME::default();
        let mut class = [0u16; 256];
        // SAFETY: the pseudo handle refers only to the current process. The
        // FILETIMEs remain alive until the synchronous query returns.
        let class_len = unsafe {
            GetProcessTimes(
                GetCurrentProcess(),
                &mut birth,
                &mut FILETIME::default(),
                &mut FILETIME::default(),
                &mut FILETIME::default(),
            )?;
            GetClassNameW(self.0, &mut class)
        };
        Ok(Window {
            hwnd: self.0.0 as isize,
            pid: process::id(),
            started: (u64::from(birth.dwHighDateTime) << 32) | u64::from(birth.dwLowDateTime),
            path: std::env::current_exe()?,
            class: String::from_utf16(&class[..class_len as usize])?,
            title: String::new(),
        })
    }
}

struct Recorder {
    child: Child,
    replies: mpsc::Receiver<Reply>,
    root: std::path::PathBuf,
    deadline: Instant,
}

impl Drop for Recorder {
    fn drop(&mut self) {
        if self.child.try_wait().ok().flatten().is_none() {
            let _ = self.child.kill();
            let _ = self.child.wait();
        }
    }
}

impl Recorder {
    fn start(dir: &Path, target: &Window, session: u64) -> Result<Self> {
        let mut child = process::Command::new(env!("CARGO_BIN_EXE_momentsngine"))
            .arg("--record")
            .env("LOCALAPPDATA", dir)
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .spawn()?;
        let mut output = BufReader::new(child.stdout.take().unwrap());
        let (tx, replies) = mpsc::channel();
        std::thread::spawn(move || {
            while let Ok(Some(message)) = protocol::read::<Reply>(&mut output) {
                if tx.send(message).is_err() {
                    break;
                }
            }
        });
        let mut worker = Self {
            child,
            replies,
            root: dir.join("NGineHub/moments"),
            deadline: Instant::now() + Duration::from_secs(24),
        };
        ensure!(
            matches!(worker.next()?, Reply::Hello(VERSION)),
            "protocol mismatch"
        );
        worker.send(Command::StartSession {
            version: VERSION,
            session,
            hwnd: target.hwnd,
            pid: target.pid,
            started: target.started,
            mic_muted: false,
        })?;
        Ok(worker)
    }

    fn send(&mut self, command: Command) -> Result<()> {
        protocol::send(
            self.child.stdin.as_mut().context("closed recorder input")?,
            &command,
        )?;
        Ok(())
    }

    fn next(&self) -> Result<Reply> {
        while Instant::now() < self.deadline {
            pump();
            match self.replies.recv_timeout(Duration::from_millis(10)) {
                Ok(reply) => return Ok(reply),
                Err(mpsc::RecvTimeoutError::Disconnected) => bail!("recorder pipe closed"),
                Err(mpsc::RecvTimeoutError::Timeout) => {}
            }
        }
        bail!("timed out waiting for recorder")
    }

    fn finish(&mut self) -> Result<()> {
        while self.child.try_wait()?.is_none() {
            ensure!(Instant::now() < self.deadline, "recorder did not exit");
            pump();
            std::thread::sleep(Duration::from_millis(10));
        }
        ensure!(
            self.child.wait()?.success(),
            "worker failed to exit cleanly"
        );
        // Verify that the recorder guard was released even on disconnect.
        std::fs::File::open(self.root.join("recorder.lock"))?.try_lock()?;
        Ok(())
    }

    fn rejected(dir: &Path, target: &Window, expected: Failure) -> Result<()> {
        let mut worker = Self::start(dir, target, 11)?;
        let reply = worker.next()?;
        ensure!(
            matches!(reply,Reply::Failed{session:11,error} if error==expected),
            "unexpected result {reply:?}"
        );
        ensure!(matches!(worker.next()?, Reply::Ended { session: 11 }));
        worker.finish()?;
        assert!(library::list(&worker.root).unwrap().is_empty());
        Ok(())
    }
}

// Unit-testing UOI_IO on an inactive, private desktop exercises the same gate
// as locking the computer. Only a short-lived test thread changes desktop.
#[test]
#[ignore = "requires permission to create a private non-input Win32 desktop"]
fn desktop_without_input_is_rejected() -> Result<()> {
    std::thread::spawn(|| -> Result<()> {
        let name = HSTRING::from(format!("NGineTest-{}", process::id()));
        // SAFETY: this dedicated thread has no HWNDs, no hooks, and never
        // changes the user's input desktop. Restore its original association
        // before closing the temporary desktop.
        unsafe {
            let original = GetThreadDesktop(GetCurrentThreadId())?;
            let desk = CreateDesktopW(
                &name,
                None,
                None,
                Default::default(),
                DESKTOP_READOBJECTS.0 | DESKTOP_CREATEWINDOW.0,
                None,
            )?;
            let switched = SetThreadDesktop(desk);
            let accepted = platform::has_input_desktop();
            let restore = SetThreadDesktop(original);
            CloseDesktop(desk)?;
            switched?;
            restore?;
            ensure!(!accepted, "accepted an inactive desktop");
        }
        Ok(())
    })
    .join()
    .unwrap()
}

#[test]
fn desktop_and_null_handles_are_never_valid_recording_targets() -> Result<()> {
    let dir = tempfile::tempdir()?;
    // SAFETY: borrow only the desktop handle, no pixels, title or contents.
    for hwnd in [0, unsafe { GetDesktopWindow() }.0 as isize] {
        let target = Window {
            hwnd,
            pid: process::id(),
            started: 1,
            path: std::env::current_exe()?,
            class: String::new(),
            title: String::new(),
        };
        Recorder::rejected(dir.path(), &target, Failure::Window)?;
    }
    Ok(())
}

#[derive(Clone, Copy, PartialEq, Debug)]
enum End {
    Save,
    Switch,
    Disconnect,
    Pause,
}

fn verify_white(clip: &Clip) -> Result<()> {
    let _runtime = Runtime::new()?;
    let video = Video::open(&clip.movie, false)?;
    ensure!((video.width, video.height) == (1280, 720));
    let mut frames = 0;
    while let Some((_, frame)) = video.read()? {
        // Check the two overlays independently. RGB32 rows can be bottom-up,
        // so inspect both possible orientations of the top-left test pixel.
        // SAFETY: validate the entire buffer, copy only while locked.
        let pixels = unsafe {
            let buffer = frame.ConvertToContiguousBuffer()?;
            let (w, h) = (video.width as usize, video.height as usize);
            ensure!(buffer.GetCurrentLength()? as usize >= w * h * 4);
            let mut addr = std::ptr::null_mut();
            buffer.Lock(&mut addr, None, None)?;
            let pixels = [(w / 2, h / 2), (w / 10, h / 10), (w / 10, h - 1 - h / 10)]
                .map(|(x, y)| addr.add((y * w + x) * 4).cast::<[u8; 4]>().read());
            buffer.Unlock()?;
            pixels
        };
        ensure!(
            pixels.iter().all(|p| p[..3].iter().all(|v| *v > 200)),
            "overlay or other window in frame {frames}: {pixels:?}"
        );
        frames += 1;
    }
    ensure!(frames > 0, "empty movie");
    let thumb = image::open(&clip.poster)?.to_rgb8();
    for divisor in [2, 10] {
        assert!(
            thumb
                .get_pixel(thumb.width() / divisor, thumb.height() / divisor)
                .0
                .iter()
                .all(|v| *v > 200)
        );
    }
    eprintln!(
        "Verified {} ms clip, {frames} white frames, {} bytes",
        clip.duration_ms, clip.bytes
    );
    Ok(())
}

fn record(
    dir: &Path,
    window: &TestWindow,
    layer: &TestLayer,
    session: u64,
    end: End,
) -> Result<()> {
    ensure!(
        layer.covers_test_pixel(window.0)?,
        "missing OSD before capture"
    );
    let before = library::list(&dir.join("NGineHub/moments")).unwrap();
    let mut worker = Recorder::start(dir, &window.identity()?, session)?;
    let Reply::Ready { session: id, epoch } = worker.next()? else {
        bail!("recorder did not become ready")
    };
    ensure!(id == session);
    let mut saved = None;
    let mut marked = false;
    let mut finalizing = false;
    let mut replacement = None;
    let mut last_stats = None;
    loop {
        if replacement.is_none() {
            ensure!(window.active(), "test lost foreground unexpectedly");
        }
        match worker.next()? {
            Reply::Buffering {
                session: id,
                saving,
                performance,
                ..
            } if id == session => {
                let stats = performance.context("missing performance sample")?;
                last_stats = Some(stats);
                if finalizing {
                    continue;
                }
                let at_ms = tick_ms().saturating_sub(epoch);
                if end == End::Pause {
                    worker.send(Command::Pause { session })?;
                    finalizing = true;
                } else if marked && saving && end != End::Save {
                    if end == End::Switch {
                        let black = TestWindow::black(false)?;
                        black.activate()?;
                        replacement = Some(black);
                    } else {
                        // Lose the controller input pipe after the marker has
                        // been accepted, before the one-second post-roll ends.
                        worker.child.stdin.take();
                    }
                    finalizing = true;
                } else {
                    if !marked
                        && stats.elapsed_ms >= 1600
                        && stats.encoded > 0
                        && stats.latency_ms.is_some()
                    {
                        ensure!(layer.covers_test_pixel(window.0)?, "missing OSD at marker");
                        worker.send(Command::Mark {
                            session,
                            marker: Marker {
                                at_ms,
                                kind: Kind::Manual,
                                event_id: 0,
                                router_session: 0,
                                custom_topic: None,
                            },
                        })?;
                        marked = true;
                    }
                    worker.send(Command::Heartbeat { session })?;
                }
            }
            Reply::ClipSaved {
                session: id,
                id: clip,
            } if id == session => {
                ensure!(saved.replace(clip).is_none(), "unexpected second clip");
                if end == End::Save {
                    worker.send(Command::Stop { session })?;
                    finalizing = true;
                }
            }
            Reply::Ended { session: id } if id == session => break,
            other => bail!("unexpected recorder response {other:?}"),
        }
    }
    worker.finish()?;
    let stats = last_stats.context("no buffering")?;
    eprintln!("{end:?}: {stats:?}");
    let clips = library::list(&worker.root).unwrap();
    if end == End::Pause {
        ensure!(saved.is_none() && clips == before);
        return Ok(());
    }
    ensure!(
        stats.encoded > 0 && stats.latency_ms.is_some() && stats.pending < stats.target_fps * 5
    );
    ensure!(finalizing && marked);
    assert_eq!(clips.len(), before.len() + 1);
    let clip = &clips[0];
    assert_eq!(clip.id, saved.context("missing publish result")?);
    assert_eq!(clip.session, session);
    assert_eq!(clip.markers.len(), 1);
    assert_eq!(clip.markers[0].kind, Kind::Manual);
    let tail = clip.duration_ms.saturating_sub(clip.markers[0].at_ms);
    if end == End::Save {
        ensure!(tail >= 1000)
    } else {
        ensure!(tail < 1000, "capture continued after {end:?}")
    }
    assert!(clip.tracks.is_empty() && clip.bytes > 0);
    assert!(clip.movie.is_file() && clip.movie.starts_with(dir));
    assert!(clip.poster.is_file() && clip.poster.starts_with(dir));
    verify_white(clip)
}

#[test]
#[ignore = "opens only private synthetic windows, needs an interactive Windows desktop"]
fn foreground_window_to_indexed_clip() -> Result<()> {
    if std::env::var_os(LAYER_PID).is_some() {
        return layer_child();
    }
    let temp = tempfile::tempdir()?;
    let dir = temp.path();
    let root = dir.join("NGineHub/moments");
    let window = TestWindow::create()?;
    let target = window.identity()?;
    let mut game = Game::from_window(&target);
    game.folder = dir.join("clips");
    game.before = 5;
    game.after = 1;
    game.kill = false; // This scenario exercises manual capture only.
    assert!(game.tracks().is_empty() && !game.automatic());

    Recorder::rejected(dir, &target, Failure::Config)?;
    library::configure(
        &root,
        &Config {
            games: vec![game],
            ..Config::default()
        },
    )
    .unwrap();
    Recorder::rejected(
        dir,
        &Window {
            started: target.started + 1,
            ..target.clone()
        },
        Failure::Window,
    )?;
    {
        let _duplicate = TestWindow::white()?;
        ensure!(window.active());
        Recorder::rejected(dir, &target, Failure::Window)?;
    }
    let overlay = TestWindow::black(true)?;
    ensure!(window.active());
    Recorder::rejected(dir, &overlay.identity()?, Failure::Window)?;
    let layer = TestLayer::start(&target)?;

    // On desktops where activation is granted only briefly, run the
    // controlled hand-off separately from the other termination scenarios.
    if std::env::var_os("MOMENTS_TEST_SWITCH_ONLY").is_none() {
        record(dir, &window, &layer, 143, End::Save)?;
        record(dir, &window, &layer, 144, End::Pause)?;
        record(dir, &window, &layer, 145, End::Disconnect)?;
    }
    record(dir, &window, &layer, 146, End::Switch)?;
    Ok(())
}
