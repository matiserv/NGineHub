mod discord;
use super::Window;
pub use discord::DiscordProcess;
use std::{
    cell::RefCell,
    ffi::OsString,
    marker::PhantomData,
    os::windows::{
        ffi::OsStringExt,
        io::{AsRawHandle, FromRawHandle, OwnedHandle},
    },
    path::{Path, PathBuf},
    rc::Rc,
};
use windows::{
    Win32::{
        Foundation::{FILETIME, HANDLE, HWND, LPARAM, SYSTEMTIME, WAIT_TIMEOUT},
        Graphics::Dwm::{DWMWA_CLOAKED, DwmGetWindowAttribute},
        System::{
            Com::CoTaskMemFree,
            StationsAndDesktops::{GetThreadDesktop, GetUserObjectInformationW, UOI_IO},
            Threading::{
                GetCurrentThreadId, GetProcessTimes, OpenProcess, PROCESS_NAME_WIN32,
                PROCESS_QUERY_LIMITED_INFORMATION, PROCESS_SYNCHRONIZE, QueryFullProcessImageNameW,
                WaitForSingleObject,
            },
            Time::{FileTimeToSystemTime, SystemTimeToTzSpecificLocalTimeEx},
        },
        UI::{
            Input::KeyboardAndMouse::{
                HOT_KEY_MODIFIERS, MOD_ALT, MOD_CONTROL, MOD_NOREPEAT, MOD_SHIFT, RegisterHotKey,
                UnregisterHotKey, VK_F1, VK_M,
            },
            Shell::{FOLDERID_Videos, KF_FLAG_DEFAULT, SHGetKnownFolderPath, ShellExecuteW},
            WindowsAndMessaging::{
                EnumWindows, GA_ROOT, GWL_EXSTYLE, GetAncestor, GetClassNameW, GetDesktopWindow,
                GetForegroundWindow, GetShellWindow, GetWindowLongW, GetWindowTextW,
                GetWindowThreadProcessId, IsIconic, IsWindowVisible, MSG, PM_REMOVE, PeekMessageW,
                SW_SHOWNORMAL, WM_HOTKEY, WS_EX_NOACTIVATE, WS_EX_TOOLWINDOW,
            },
        },
    },
    core::{BOOL, HSTRING, PWSTR, w},
};

/// A process handle stays bound to its original process, including after PID
/// reuse. Cache only the recorder's last verified handle, never a title.
struct Process {
    handle: OwnedHandle,
    pid: u32,
    started: u64,
}

impl Process {
    fn open(pid: u32) -> Option<Self> {
        let mut creation = FILETIME::default();
        // SAFETY: the returned process handle has a single RAII owner. Separate
        // FILETIMEs are valid until the synchronous query returns.
        let handle = unsafe {
            let raw = OpenProcess(
                PROCESS_QUERY_LIMITED_INFORMATION | PROCESS_SYNCHRONIZE,
                false,
                pid,
            )
            .ok()?;
            let owned = OwnedHandle::from_raw_handle(raw.0);
            GetProcessTimes(
                raw,
                &mut creation,
                &mut FILETIME::default(),
                &mut FILETIME::default(),
                &mut FILETIME::default(),
            )
            .ok()?;
            owned
        };
        let started = u64::from(creation.dwHighDateTime) << 32 | u64::from(creation.dwLowDateTime);
        (started != 0).then_some(Self {
            handle,
            pid,
            started,
        })
    }

    fn alive(&self) -> bool {
        // SAFETY: a zero-time wait checks liveness on a handle with SYNCHRONIZE.
        unsafe { WaitForSingleObject(HANDLE(self.handle.as_raw_handle()), 0) == WAIT_TIMEOUT }
    }

    fn image(&self) -> Option<PathBuf> {
        let mut buffer = vec![0u16; 32768];
        let mut len = buffer.len() as u32;
        // SAFETY: the buffer capacity is given in UTF-16 code units.
        unsafe {
            QueryFullProcessImageNameW(
                HANDLE(self.handle.as_raw_handle()),
                PROCESS_NAME_WIN32,
                PWSTR(buffer.as_mut_ptr()),
                &mut len,
            )
            .ok()?;
        }
        let path = PathBuf::from(OsString::from_wide(buffer.get(..len as usize)?));
        path.is_absolute().then_some(path)
    }
}

/// A locked desktop or a secure prompt must suspend both video and audio,
/// even if Windows still reports the last game as foreground on our desktop.
pub fn has_input_desktop() -> bool {
    let mut receives_input = BOOL::default();
    // SAFETY: GetThreadDesktop returns a borrowed desktop handle. UOI_IO
    // returns a BOOL indicating whether this is the current input desktop.
    unsafe {
        let Ok(desk) = GetThreadDesktop(GetCurrentThreadId()) else {
            return false;
        };
        GetUserObjectInformationW(
            HANDLE(desk.0),
            UOI_IO,
            Some((&raw mut receives_input).cast()),
            size_of::<BOOL>() as u32,
            None,
        )
        .is_ok()
            && receives_input.as_bool()
    }
}

fn owner(hwnd: HWND) -> Option<u32> {
    let mut pid = 0;
    // SAFETY: Windows fills pid only on success. A stale HWND fails closed.
    let thread = unsafe { GetWindowThreadProcessId(hwnd, Some(&mut pid)) };
    (thread != 0 && pid != 0 && pid != std::process::id()).then_some(pid)
}

fn class_name(hwnd: HWND, buf: &mut [u16; 256]) -> Option<&[u16]> {
    // SAFETY: the binding passes the full buffer size to Windows.
    let len = unsafe { GetClassNameW(hwnd, buf) };
    (len > 0).then(|| &buf[..len as usize])
}

fn visible_application(hwnd: HWND) -> bool {
    let mut cloaked = 0u32;
    // SAFETY: HWNDs are borrowed. DWMWA_CLOAKED writes a single DWORD.
    unsafe {
        !hwnd.is_invalid()
            && hwnd != GetDesktopWindow()
            && hwnd != GetShellWindow()
            && hwnd == GetAncestor(hwnd, GA_ROOT)
            && IsWindowVisible(hwnd).as_bool()
            && GetWindowLongW(hwnd, GWL_EXSTYLE) as u32 & (WS_EX_TOOLWINDOW | WS_EX_NOACTIVATE).0
                == 0
            && DwmGetWindowAttribute(
                hwnd,
                DWMWA_CLOAKED,
                (&raw mut cloaked).cast(),
                size_of::<u32>() as u32,
            )
            .is_ok()
            && cloaked == 0
    }
}

fn describe(hwnd: HWND, read_title: bool) -> Option<Window> {
    let pid = owner(hwnd)?;
    if !visible_application(hwnd) {
        return None;
    }
    let class = String::from_utf16(class_name(hwnd, &mut [0; 256])?).ok()?;
    if matches!(
        class.as_str(),
        "WorkerW"
            | "Progman"
            | "Shell_TrayWnd"
            | "Shell_SecondaryTrayWnd"
            | "#32770"
            | "ApplicationFrameWindow"
    ) {
        return None;
    }
    let process = Process::open(pid)?;
    let path = process.image()?;
    let title = if read_title {
        let mut caption = [0; 512];
        // SAFETY: owner() excluded our own process. For other processes this
        // only reads the window caption, without invoking their message loop.
        let len = unsafe { GetWindowTextW(hwnd, &mut caption) };
        String::from_utf16_lossy(&caption[..len as usize])
    } else {
        String::new()
    };
    (process.alive() && owner(hwnd) == Some(pid)).then_some(Window {
        hwnd: hwnd.0 as isize,
        pid,
        started: process.started,
        path,
        class,
        title,
    })
}

fn handles() -> Vec<HWND> {
    unsafe extern "system" fn collect(hwnd: HWND, data: LPARAM) -> BOOL {
        // SAFETY: EnumWindows runs this callback synchronously with a pointer
        // to the caller's Vec, exclusively borrowed for this enumeration.
        unsafe { (&mut *(data.0 as *mut Vec<HWND>)).push(hwnd) };
        BOOL(1)
    }
    if !has_input_desktop() {
        return Vec::new();
    }
    let mut handles = Vec::<HWND>::new();
    // SAFETY: collect borrows handles for the duration of this call only.
    if unsafe { EnumWindows(Some(collect), LPARAM((&raw mut handles) as isize)) }.is_err() {
        return Vec::new();
    }
    handles
}

pub fn windows() -> Vec<Window> {
    handles()
        .into_iter()
        .filter_map(|hwnd| describe(hwnd, true))
        .collect()
}

pub fn active() -> Option<Window> {
    // SAFETY: GetForegroundWindow returns a borrowed HWND, possibly null.
    let hwnd = unsafe { GetForegroundWindow() };
    let window = describe(hwnd, false)?;
    still_active(&window).then_some(window)
}

/// Validate the exact target supplied by the supervisor. Never inspect a
/// replacement window's caption or resolve a stale request to a new HWND.
/// A saved path and class must identify a single visible application window.
pub fn recording_target(handle: isize, pid: u32, started: u64) -> Option<Window> {
    let hwnd = HWND(handle as _);
    // SAFETY: no ownership of this HWND is transferred.
    if !has_input_desktop() || unsafe { GetForegroundWindow() } != hwnd || owner(hwnd) != Some(pid)
    {
        return None;
    }
    let window = describe(hwnd, false)?;
    if window.pid != pid || window.started != started {
        return None;
    }
    let mut found = false;
    for candidate in handles() {
        if candidate == hwnd {
            found = true;
        } else if class_matches(candidate, &window)
            && let Some(other) = describe(candidate, false)
            && other.path == window.path
            && other.class == window.class
        {
            return None;
        }
    }
    (found && still_active(&window)).then_some(window)
}

fn class_matches(hwnd: HWND, window: &Window) -> bool {
    class_name(hwnd, &mut [0; 256])
        .is_some_and(|class| class.iter().copied().eq(window.class.encode_utf16()))
}

pub fn still_active(window: &Window) -> bool {
    thread_local! {
        static CACHE: RefCell<Option<(Process, PathBuf)>> = const { RefCell::new(None) };
    }
    let hwnd = HWND(window.hwnd as _);
    // SAFETY: a null or stale HWND cannot pass the PID/creation-time checks.
    if unsafe { GetForegroundWindow() != hwnd || IsIconic(hwnd).as_bool() }
        || owner(hwnd) != Some(window.pid)
        || !has_input_desktop()
        || !class_matches(hwnd, window)
        || !visible_application(hwnd)
    {
        CACHE.with_borrow_mut(|cache| *cache = None);
        return false;
    }
    CACHE.with_borrow_mut(|cache| {
        if let Some((process, path)) = cache
            && process.pid == window.pid
            && process.started == window.started
            && *path == window.path
            && process.alive()
        {
            return true;
        }
        *cache = Process::open(window.pid).and_then(|process| {
            let path = process.image()?;
            (process.started == window.started && path == window.path && process.alive())
                .then_some((process, path))
        });
        cache.is_some()
    })
}

// The hub uses a dedicated thread for this registration. UnregisterHotKey and
// PeekMessage must both be invoked on the thread that owns the registration.
pub struct Hotkey {
    slot: usize,
    _thread: PhantomData<Rc<()>>,
}

const KEY_BASE: usize = 0x4d00;
// Slot zero is Ctrl+Shift+M, slots 1..=12 are Ctrl+Shift+F1..F12 for
// clips, slots 13..=24 are Ctrl+Alt+F1..F12 for the overlay.
// All bindings share the thread's message queue. Keep each action pending
// until its own caller polls it, independently of registration order.
thread_local! {
    static PRESSES: RefCell<[u8; 25]> = const { RefCell::new([0; 25]) };
}

fn pump_keys() {
    let mut msg = MSG::default();
    // SAFETY: this dedicated thread has only windowless NGine hotkeys.
    while unsafe { PeekMessageW(&mut msg, None, WM_HOTKEY, WM_HOTKEY, PM_REMOVE).as_bool() } {
        PRESSES.with_borrow_mut(|presses| {
            if let Some(count) = presses.get_mut(msg.wParam.0.wrapping_sub(KEY_BASE)) {
                *count = count.saturating_add(1);
            }
        });
    }
}

impl Hotkey {
    pub fn register(fkey: u8) -> Option<Self> {
        Self::function(fkey, 0, MOD_SHIFT)
    }

    pub fn register_overlay(fkey: u8) -> Option<Self> {
        Self::function(fkey, 12, MOD_ALT)
    }

    fn function(fkey: u8, offset: usize, modifier: HOT_KEY_MODIFIERS) -> Option<Self> {
        if !(1..=12).contains(&fkey) {
            return None;
        }
        let key = u32::from(VK_F1.0) + u32::from(fkey) - 1;
        Self::bind(offset + usize::from(fkey), key, modifier)
    }

    pub fn register_mic() -> Option<Self> {
        Self::bind(0, u32::from(VK_M.0), MOD_SHIFT)
    }

    fn bind(slot: usize, key: u32, modifier: HOT_KEY_MODIFIERS) -> Option<Self> {
        pump_keys();
        let id = (KEY_BASE + slot) as i32;
        // SAFETY: a thread-local, windowless hotkey. No keyboard hooks.
        unsafe {
            RegisterHotKey(None, id, MOD_CONTROL | modifier | MOD_NOREPEAT, key).ok()?;
        }
        // Ignore leftover actions from a previous registration of this
        // combination. A failed registration never clears another binding.
        PRESSES.with_borrow_mut(|presses| presses[slot] = 0);
        Some(Self {
            slot,
            _thread: PhantomData,
        })
    }

    pub fn pressed(&self) -> bool {
        pump_keys();
        PRESSES.with_borrow_mut(|presses| {
            let count = &mut presses[self.slot];
            let pressed = *count != 0;
            *count = count.saturating_sub(1);
            pressed
        })
    }
}

impl Drop for Hotkey {
    fn drop(&mut self) {
        // SAFETY: same thread and identifier as the successful registration.
        let _ = unsafe { UnregisterHotKey(None, (KEY_BASE + self.slot) as i32) };
    }
}

pub fn videos() -> PathBuf {
    // SAFETY: the shell allocates the UTF-16 path for the caller. Copy it
    // before freeing the allocation, including when the path is redirected.
    let root = unsafe {
        SHGetKnownFolderPath(&FOLDERID_Videos, KF_FLAG_DEFAULT, None)
            .ok()
            .map(|p| {
                let dir = PathBuf::from(OsString::from_wide(p.as_wide()));
                CoTaskMemFree(Some(p.0.cast()));
                dir
            })
    };
    root.or_else(|| crate::absolute("USERPROFILE").map(|p| p.join("Videos")))
        .map(|p| p.join("NGineHub"))
        .unwrap_or_default()
}

fn open(path: &Path) -> bool {
    let file = HSTRING::from(path);
    if !path.is_absolute() || file.contains(&0) {
        return false;
    }
    // SAFETY: specify the exact file as its own argument to the shell.
    // No command string or file-supplied arguments are evaluated.
    unsafe { ShellExecuteW(None, w!("open"), &file, None, None, SW_SHOWNORMAL).0 as isize > 32 }
}

pub fn play(movie: &Path) -> bool {
    movie
        .extension()
        .is_some_and(|ext| ext.eq_ignore_ascii_case("mp4"))
        && movie.is_file()
        && open(movie)
}

pub fn folder(dir: &Path) -> bool {
    dir.is_dir() && open(dir)
}

pub fn local_time(ms: u64) -> Option<[u16; 5]> {
    // FILETIME is in 100 ns units since 1601, Unix timestamps start in 1970.
    let stamp = ms.checked_add(11_644_473_600_000)?.checked_mul(10_000)?;
    let file = FILETIME {
        dwHighDateTime: (stamp >> 32) as u32,
        dwLowDateTime: stamp as u32,
    };
    let (mut utc, mut local) = (SYSTEMTIME::default(), SYSTEMTIME::default());
    // SAFETY: both operations use distinct input and output buffers.
    unsafe {
        FileTimeToSystemTime(&file, &mut utc).ok()?;
        SystemTimeToTzSpecificLocalTimeEx(None, &utc, &mut local).ok()?;
    }
    Some([
        local.wYear,
        local.wMonth,
        local.wDay,
        local.wHour,
        local.wMinute,
    ])
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn polling_one_hotkey_preserves_other_pending_actions() {
        use windows::Win32::{Foundation::WPARAM, UI::WindowsAndMessaging::PostThreadMessageW};
        // Test in a separate thread with a private message queue. Exercise
        // WM_HOTKEY delivery without registering any system shortcuts.
        std::thread::spawn(|| {
            let key = |slot| {
                std::mem::ManuallyDrop::new(Hotkey {
                    slot,
                    _thread: PhantomData,
                })
            };
            let (mic, save, overlay, perf) = (key(0), key(8), key(20), key(24));
            pump_keys();
            for slot in [0, 20, 8, 24, 0, 20] {
                // SAFETY: target this thread's own initialized queue.
                unsafe {
                    PostThreadMessageW(
                        GetCurrentThreadId(),
                        WM_HOTKEY,
                        WPARAM(KEY_BASE + slot),
                        LPARAM(0),
                    )
                    .unwrap()
                };
            }
            assert!(save.pressed());
            assert!(!save.pressed());
            assert!(mic.pressed() && mic.pressed());
            assert!(!mic.pressed());
            assert!(perf.pressed() && !perf.pressed());
            assert!(overlay.pressed() && overlay.pressed() && !overlay.pressed());
        })
        .join()
        .unwrap();
    }

    #[test]
    fn process_birth_and_full_path_match_an_owned_live_handle() {
        let process = Process::open(std::process::id()).unwrap();
        assert!(process.started > 0 && process.alive());
        assert_eq!(process.image(), std::env::current_exe().ok());
    }

    #[test]
    fn absent_window_and_invalid_hotkeys_never_authorize_recording() {
        let stale = Window {
            hwnd: 0,
            pid: std::process::id(),
            started: 0,
            path: PathBuf::new(),
            class: String::new(),
            title: String::new(),
        };
        assert!(!still_active(&stale));
        assert!(Hotkey::register(0).is_none());
        assert!(Hotkey::register(13).is_none());
        assert!(Hotkey::register_overlay(0).is_none());
        assert!(Hotkey::register_overlay(13).is_none());
        assert!(!play(Path::new("other.exe")));
    }

    #[test]
    fn converts_unix_milliseconds_without_wrapping() {
        let [year, month, day, hour, minute] = local_time(1_705_276_800_000).unwrap();
        assert_eq!((year, month), (2024, 1));
        assert!((14..=16).contains(&day) && hour < 24 && minute < 60);
        assert!(local_time(u64::MAX).is_none());
    }
}
