//! Adapter Windows dla jawnie włączonych przypisań. Tryb globalny może
//! zatrzymać oryginał. Raw Input rozróżnia USB i zawsze pozostawia oryginał.
//! Żaden z odbiorników nie przechowuje historii zdarzeń.
mod output;
mod raw;

pub use output::send;
pub(super) use output::type_text;
pub(super) use raw::Motion;
pub use raw::Raw;

use super::{PAUSE_KEY, WHEEL_DOWN, WHEEL_UP, valid_output};
use std::cell::RefCell;
use std::io;
use std::panic::{AssertUnwindSafe, catch_unwind};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::sync_channel;
use std::thread::{self, JoinHandle};
use windows::Win32::Foundation::{CloseHandle, LPARAM, LRESULT, WPARAM};
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::System::Threading::{
    GetCurrentThreadId, OpenProcess, PROCESS_NAME_WIN32, PROCESS_QUERY_LIMITED_INFORMATION,
    QueryFullProcessImageNameW,
};
use windows::Win32::UI::WindowsAndMessaging::{
    CallNextHookEx, GetForegroundWindow, GetMessageW, GetWindowThreadProcessId, HC_ACTION, HHOOK,
    KBDLLHOOKSTRUCT, LLKHF_EXTENDED, LLKHF_INJECTED, LLKHF_LOWER_IL_INJECTED, LLMHF_INJECTED,
    LLMHF_LOWER_IL_INJECTED, MSG, MSLLHOOKSTRUCT, PM_NOREMOVE, PeekMessageW, PostThreadMessageW,
    SetWindowsHookExW, UnhookWindowsHookEx, WH_KEYBOARD_LL, WH_MOUSE_LL, WM_KEYDOWN, WM_KEYUP,
    WM_LBUTTONDOWN, WM_LBUTTONUP, WM_MBUTTONDOWN, WM_MBUTTONUP, WM_MOUSEWHEEL, WM_NULL,
    WM_RBUTTONDOWN, WM_RBUTTONUP, WM_SYSKEYDOWN, WM_SYSKEYUP, WM_XBUTTONDOWN, WM_XBUTTONUP,
    XBUTTON1, XBUTTON2,
};
use windows::core::PWSTR;

// Session-local presence marker. A crash or the last recorder going out of
// focus closes the handle, so shortcuts cannot remain disabled permanently.
const RECORDING: windows::core::PCWSTR = windows::core::w!(r"Local\NGineHub-Macro-Editing");
pub struct RecordingPause(windows::Win32::Foundation::HANDLE);

impl Drop for RecordingPause {
    fn drop(&mut self) {
        let _ = unsafe { CloseHandle(self.0) };
    }
}

pub fn begin_recording() -> Option<RecordingPause> {
    use windows::Win32::System::Threading::CreateEventW;
    unsafe { CreateEventW(None, true, false, RECORDING) }
        .ok()
        .map(RecordingPause)
}

pub fn recording() -> bool {
    use windows::Win32::System::Threading::{EVENT_MODIFY_STATE, OpenEventW};
    if let Ok(handle) = unsafe { OpenEventW(EVENT_MODIFY_STATE, false, RECORDING) } {
        let _ = unsafe { CloseHandle(handle) };
        return true;
    }
    false
}

// Dodatkowe zabezpieczenie oprócz LL*_INJECTED. Raw Input ma 32-bitowe pole.
const OUR_INPUT: u32 = 0x4e47_494e;

fn source(vk: u16) -> bool {
    vk == PAUSE_KEY || valid_output(vk)
}

/// HWND i PID razem ograniczają ryzyko ponownego użycia uchwytu okna.
pub(super) fn foreground() -> Option<(usize, u32)> {
    let window = unsafe { GetForegroundWindow() };
    if window.is_invalid() {
        return None;
    }
    let mut pid = 0;
    let thread = unsafe { GetWindowThreadProcessId(window, Some(&mut pid)) };
    (thread != 0 && pid != 0 && pid != std::process::id()).then_some((window.0 as usize, pid))
}

pub fn app_focused() -> bool {
    foreground().is_none()
}

/// Wyłącznie dla wątku dopasowującego profile, poza procedurami hooków.
pub fn foreground_exe() -> Option<String> {
    let (_, pid) = foreground()?;
    let mut path = [0u16; 32768];
    let mut len = path.len() as u32;
    unsafe {
        let handle = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, false, pid).ok()?;
        let result = QueryFullProcessImageNameW(
            handle,
            PROCESS_NAME_WIN32,
            PWSTR(path.as_mut_ptr()),
            &mut len,
        );
        let _ = CloseHandle(handle);
        result.ok()?;
    }
    basename(path.get(..len as usize)?)
}

fn basename(path: &[u16]) -> Option<String> {
    let name = path
        .rsplit(|&c| c == b'\\' as u16 || c == b'/' as u16)
        .next()?;
    if name.is_empty() || name.contains(&0) {
        return None;
    }
    String::from_utf16(name).ok()
}

// Oba rodzaje odbiorników potrzebują wątku z kolejką wiadomości. Uchwytów
// Windows nie przenosimy między wątkami. Instalacja i sprzątanie są lokalne.
struct Pump {
    id: u32,
    stop: Arc<AtomicBool>,
    worker: Option<JoinHandle<()>>,
}

impl Pump {
    fn start<T: 'static>(
        name: &str,
        install: impl FnOnce() -> io::Result<T> + Send + 'static,
        mut receive: impl FnMut(&mut T, &MSG) + Send + 'static,
    ) -> io::Result<Self> {
        let (ready, result) = sync_channel(1);
        let stop = Arc::new(AtomicBool::new(false));
        let stopping = stop.clone();
        let worker = thread::Builder::new().name(name.into()).spawn(move || {
            let mut message = MSG::default();
            // PostThreadMessageW wymaga istnienia kolejki jeszcze przed pierwszym GetMessageW.
            let _ = unsafe { PeekMessageW(&mut message, None, 0, 0, PM_NOREMOVE) };
            let mut state = match install() {
                Ok(state) => state,
                Err(error) => {
                    let _ = ready.send(Err(error));
                    return;
                }
            };
            if ready.send(Ok(unsafe { GetCurrentThreadId() })).is_err() {
                return;
            }
            while !stopping.load(Ordering::Acquire)
                && unsafe { GetMessageW(&mut message, None, 0, 0) }.0 > 0
            {
                receive(&mut state, &message);
            }
        })?;
        let id = result.recv().map_err(|_| io::ErrorKind::BrokenPipe)??;
        Ok(Self {
            id,
            stop,
            worker: Some(worker),
        })
    }
}

impl Drop for Pump {
    fn drop(&mut self) {
        self.stop.store(true, Ordering::Release);
        if let Some(worker) = self.worker.take()
            && worker.thread().id() != thread::current().id()
        {
            if !worker.is_finished() {
                let _ = unsafe { PostThreadMessageW(self.id, WM_NULL, WPARAM(0), LPARAM(0)) };
            }
            let _ = worker.join();
        }
    }
}

type Callback = Box<dyn FnMut(u16, bool) -> bool>;

// LowLevelKeyboardProc i LowLevelMouseProc wykonują się na wątku rejestrującym.
// Nie czekamy tu na blokadę, urządzenie USB, odtwarzanie makra ani interfejs.
thread_local! {
    static CALLBACK: RefCell<Option<Callback>> = const { RefCell::new(None) };
}

pub struct Hook {
    _pump: Pump,
}

impl Hook {
    pub fn start(
        keyboard: bool,
        mouse: bool,
        on_input: impl FnMut(u16, bool) -> bool + Send + 'static,
    ) -> io::Result<Self> {
        let pump = Pump::start(
            "bindings-global",
            move || {
                let module = unsafe { GetModuleHandleW(None)? }.into();
                let keyboard = if keyboard {
                    Some(Installed(unsafe {
                        SetWindowsHookExW(WH_KEYBOARD_LL, Some(keyboard_proc), Some(module), 0)?
                    }))
                } else {
                    None
                };
                let mouse = if mouse {
                    Some(Installed(unsafe {
                        SetWindowsHookExW(WH_MOUSE_LL, Some(mouse_proc), Some(module), 0)?
                    }))
                } else {
                    None
                };
                CALLBACK.set(Some(Box::new(on_input)));
                Ok((keyboard, mouse))
            },
            |_, _| {},
        )?;
        Ok(Self { _pump: pump })
    }
}

struct Installed(HHOOK);

impl Drop for Installed {
    fn drop(&mut self) {
        CALLBACK.set(None);
        let _ = unsafe { UnhookWindowsHookEx(self.0) };
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Event {
    Button(u16, bool),
    Wheel(u16),
    Motion(i32, i32),
    Removed,
}

fn wheel(delta: i16) -> Option<Event> {
    match delta.cmp(&0) {
        std::cmp::Ordering::Less => Some(Event::Wheel(WHEEL_DOWN)),
        std::cmp::Ordering::Greater => Some(Event::Wheel(WHEEL_UP)),
        std::cmp::Ordering::Equal => None,
    }
}

impl Event {
    pub(super) fn dispatch(self, callback: &mut dyn FnMut(u16, bool) -> bool) -> bool {
        let vk = match self {
            Self::Button(vk, _) | Self::Wheel(vk) => vk,
            Self::Motion(..) | Self::Removed => return false,
        };
        if !source(vk) {
            return false;
        }
        match self {
            Self::Button(_, down) => callback(vk, down) && vk != PAUSE_KEY,
            Self::Wheel(_) => {
                let block = callback(vk, true);
                callback(vk, false);
                block
            }
            Self::Motion(..) | Self::Removed => false,
        }
    }
}

fn intercept(event: Event) -> bool {
    CALLBACK.with(|cell| {
        let Ok(mut slot) = cell.try_borrow_mut() else {
            return false;
        };
        let Some(callback) = slot.as_mut() else {
            return false;
        };
        // Błąd odbiorcy nie może przerwać procedury systemowej ani zablokować klawisza.
        match catch_unwind(AssertUnwindSafe(|| event.dispatch(callback))) {
            Ok(block) => block,
            Err(_) => {
                *slot = None;
                false
            }
        }
    })
}

fn sided_key(vk: u16, scan: u16, extended: bool) -> u16 {
    match vk {
        0x10 => {
            if scan == 0x36 {
                0xa1
            } else {
                0xa0
            }
        }
        0x11 => {
            if extended {
                0xa3
            } else {
                0xa2
            }
        }
        0x12 => {
            if extended {
                0xa5
            } else {
                0xa4
            }
        }
        _ => vk,
    }
}

fn keyboard_event(message: u32, key: &KBDLLHOOKSTRUCT) -> Option<Event> {
    if key.flags.0 & (LLKHF_INJECTED.0 | LLKHF_LOWER_IL_INJECTED.0) != 0
        || key.dwExtraInfo == OUR_INPUT as usize
        || !(8..=254).contains(&key.vkCode)
    {
        return None;
    }
    let down = match message {
        WM_KEYDOWN | WM_SYSKEYDOWN => true,
        WM_KEYUP | WM_SYSKEYUP => false,
        _ => return None,
    };
    let vk = sided_key(
        key.vkCode as u16,
        key.scanCode as u16,
        key.flags.0 & LLKHF_EXTENDED.0 != 0,
    );
    Some(Event::Button(vk, down))
}

fn mouse_event(message: u32, mouse: &MSLLHOOKSTRUCT) -> Option<Event> {
    if mouse.flags & (LLMHF_INJECTED | LLMHF_LOWER_IL_INJECTED) != 0
        || mouse.dwExtraInfo == OUR_INPUT as usize
    {
        return None;
    }
    let high = (mouse.mouseData >> 16) as u16;
    match message {
        WM_LBUTTONDOWN | WM_LBUTTONUP => Some(Event::Button(1, message == WM_LBUTTONDOWN)),
        WM_RBUTTONDOWN | WM_RBUTTONUP => Some(Event::Button(2, message == WM_RBUTTONDOWN)),
        WM_MBUTTONDOWN | WM_MBUTTONUP => Some(Event::Button(4, message == WM_MBUTTONDOWN)),
        WM_XBUTTONDOWN | WM_XBUTTONUP => {
            let button = match high {
                XBUTTON1 => 5,
                XBUTTON2 => 6,
                _ => return None,
            };
            Some(Event::Button(button, message == WM_XBUTTONDOWN))
        }
        WM_MOUSEWHEEL => wheel(high as i16),
        _ => None,
    }
}

unsafe extern "system" fn keyboard_proc(code: i32, message: WPARAM, data: LPARAM) -> LRESULT {
    if code == HC_ACTION as i32 && data.0 != 0 {
        // SAFETY: dla HC_ACTION Windows udostępnia KBDLLHOOKSTRUCT na czas wywołania.
        let key = unsafe { &*(data.0 as *const KBDLLHOOKSTRUCT) };
        if keyboard_event(message.0 as u32, key).is_some_and(intercept) {
            return LRESULT(1);
        }
    }
    unsafe { CallNextHookEx(None, code, message, data) }
}

unsafe extern "system" fn mouse_proc(code: i32, message: WPARAM, data: LPARAM) -> LRESULT {
    if code == HC_ACTION as i32 && data.0 != 0 {
        // SAFETY: identyczna reguła dla MSLLHOOKSTRUCT w LowLevelMouseProc.
        let mouse = unsafe { &*(data.0 as *const MSLLHOOKSTRUCT) };
        if mouse_event(message.0 as u32, mouse).is_some_and(intercept) {
            return LRESULT(1);
        }
    }
    unsafe { CallNextHookEx(None, code, message, data) }
}

#[cfg(test)]
mod tests {
    use super::*;
    use windows::Win32::UI::WindowsAndMessaging::{WM_MOUSEHWHEEL, WM_MOUSEMOVE};

    #[test]
    fn injection_and_unspecified_messages_bypass_the_callback() {
        let mut key = KBDLLHOOKSTRUCT {
            vkCode: 0x41,
            ..Default::default()
        };
        assert_eq!(
            keyboard_event(WM_KEYDOWN, &key),
            Some(Event::Button(0x41, true))
        );
        assert_eq!(
            keyboard_event(WM_SYSKEYUP, &key),
            Some(Event::Button(0x41, false))
        );
        assert_eq!(keyboard_event(WM_NULL, &key), None);
        for flags in [LLKHF_INJECTED, LLKHF_LOWER_IL_INJECTED] {
            key.flags = flags;
            assert_eq!(keyboard_event(WM_KEYDOWN, &key), None);
        }
        key.flags = Default::default();
        key.dwExtraInfo = OUR_INPUT as usize;
        assert_eq!(keyboard_event(WM_KEYUP, &key), None);

        let mut mouse = MSLLHOOKSTRUCT::default();
        assert_eq!(mouse_event(WM_MOUSEMOVE, &mouse), None);
        assert_eq!(mouse_event(WM_MOUSEHWHEEL, &mouse), None);
        assert_eq!(mouse_event(WM_XBUTTONDOWN, &mouse), None);
        for flags in [LLMHF_INJECTED, LLMHF_LOWER_IL_INJECTED] {
            mouse.flags = flags;
            assert_eq!(mouse_event(WM_RBUTTONUP, &mouse), None);
        }
        mouse.flags = 0;
        mouse.dwExtraInfo = OUR_INPUT as usize;
        assert_eq!(mouse_event(WM_MBUTTONDOWN, &mouse), None);
    }

    #[test]
    fn only_a_configured_source_can_be_blocked_and_f12_always_passes() {
        let mut received = Vec::new();
        let mut route = |vk, down| {
            received.push((vk, down));
            vk == 5 || vk == PAUSE_KEY
        };
        assert!(!Event::Button(1, true).dispatch(&mut route));
        assert!(!Event::Button(0xff, true).dispatch(&mut route));
        for (x, vk) in [(1, 5), (2, 6)] {
            let mouse = MSLLHOOKSTRUCT {
                mouseData: x << 16,
                ..Default::default()
            };
            for message in [WM_XBUTTONDOWN, WM_XBUTTONUP] {
                let event = mouse_event(message, &mouse).unwrap();
                assert_eq!(event.dispatch(&mut route), vk == 5);
            }
        }
        assert!(!Event::Button(PAUSE_KEY, true).dispatch(&mut route));
        assert_eq!(
            received,
            [
                (1, true),
                (5, true),
                (5, false),
                (6, true),
                (6, false),
                (PAUSE_KEY, true)
            ]
        );
    }

    #[test]
    fn both_wheel_directions_are_momentary_even_when_blocked() {
        assert_eq!(wheel(0), None);
        for (delta, vk) in [(120i16, WHEEL_UP), (-120, WHEEL_DOWN)] {
            let input = MSLLHOOKSTRUCT {
                mouseData: (delta as u32) << 16,
                ..Default::default()
            };
            let mut events = Vec::new();
            let block = mouse_event(WM_MOUSEWHEEL, &input)
                .unwrap()
                .dispatch(&mut |key, down| {
                    events.push((key, down));
                    down
                });
            assert!(block);
            assert_eq!(events, [(vk, true), (vk, false)]);
        }
    }

    #[test]
    fn app_matching_exposes_only_the_file_name() {
        let name = |path: &str| basename(&path.encode_utf16().collect::<Vec<_>>());
        assert_eq!(name(r"C:\Gry\Zażółć\Gra.exe").as_deref(), Some("Gra.exe"));
        assert_eq!(name("game.exe").as_deref(), Some("game.exe"));
        assert_eq!(name(r"C:\Games\"), None);
        assert_eq!(name(""), None);
        assert_eq!(name("\0"), None);
    }

    #[test]
    fn modifiers_are_normalized_without_conflating_left_and_right() {
        assert_eq!(sided_key(0x10, 0x2a, false), 0xa0);
        assert_eq!(sided_key(0x10, 0x36, false), 0xa1);
        assert_eq!(sided_key(0x11, 0x1d, false), 0xa2);
        assert_eq!(sided_key(0x11, 0x1d, true), 0xa3);
        assert_eq!(sided_key(0x12, 0x38, false), 0xa4);
        assert_eq!(sided_key(0x12, 0x38, true), 0xa5);
        assert_eq!(sided_key(0xa3, 0, false), 0xa3);
    }
}
