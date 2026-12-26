//! Makra i skróty: klawisz uruchamiający rezerwujemy w Windows (RegisterHotKey), więc
//! nie trzeba podsłuchiwać całej klawiatury.

use std::sync::Arc;
use std::sync::atomic::{AtomicBool, AtomicU32, Ordering::SeqCst};
use std::sync::mpsc::{Receiver, Sender, channel};
use std::thread::{self, JoinHandle};
use std::time::{Duration, Instant};

use steelngine_core::config::{Action, Macro, Shortcut, Step};
use windows::Win32::Foundation::{LPARAM, WPARAM};
use windows::Win32::System::Threading::GetCurrentThreadId;
use windows::Win32::UI::Input::KeyboardAndMouse::{
    GetAsyncKeyState, HOT_KEY_MODIFIERS, INPUT, INPUT_0, INPUT_KEYBOARD, KEYBD_EVENT_FLAGS,
    KEYBDINPUT, KEYEVENTF_EXTENDEDKEY, KEYEVENTF_KEYUP, KEYEVENTF_SCANCODE, MAPVK_VK_TO_VSC_EX,
    MOD_ALT, MOD_CONTROL, MOD_NOREPEAT, MOD_SHIFT, MapVirtualKeyW, RegisterHotKey, SendInput,
    UnregisterHotKey, VIRTUAL_KEY,
};
use windows::Win32::UI::WindowsAndMessaging::{
    GetMessageW, KillTimer, MSG, PM_NOREMOVE, PeekMessageW, PostThreadMessageW, SetTimer, WM_APP,
    WM_HOTKEY, WM_QUIT, WM_TIMER,
};

/// Dłuższa przerwa to raczej pomyłka niż makro.
const MAX_WAIT: u32 = 60_000;

/// Tyle mikrofon działa jeszcze po puszczeniu klawisza, żeby nie uciąć słowa.
const TALK_TAIL: Duration = Duration::from_millis(200);

pub enum Signal {
    /// Nazwy makr i skrótów, których klawisz zajął inny program.
    Taken(Vec<String>),
    Action(Action),
    Talking(bool),
}

#[derive(Clone, Default, PartialEq)]
pub struct Keys {
    pub macros: Vec<Macro>,
    pub shortcuts: Vec<Shortcut>,
}

enum Job {
    Play(Vec<Step>),
    Do(Action),
}

struct Hotkey {
    name: String,
    key: u16,
    modifiers: HOT_KEY_MODIFIERS,
    job: Job,
}

pub struct Runner {
    commands: Sender<Keys>,
    thread_id: u32,
    threads: Vec<JoinHandle<()>>,
    talk: Arc<AtomicU32>,
}

/// Klawisz rozmowy zapisany w jednej liczbie razem z Ctrl, Alt i Shift.
fn packed(shortcut: &Shortcut) -> u32 {
    let flag = |on: bool, bit: u32| (on as u32) << bit;
    shortcut.key as u32
        | flag(shortcut.ctrl, 16)
        | flag(shortcut.alt, 17)
        | flag(shortcut.shift, 18)
}

const STOP: u32 = u32::MAX;

impl Runner {
    pub fn new(emit: impl Fn(Signal) + Clone + Send + 'static) -> Self {
        let (tx, rx) = channel();
        let (id_tx, id_rx) = channel();
        let talk = Arc::new(AtomicU32::new(0));
        let talking = {
            let (talk, emit) = (talk.clone(), emit.clone());
            thread::spawn(move || watch_talk_key(&talk, emit))
        };
        let thread = thread::spawn(move || {
            // Kolejka wiadomości wątku powstaje przy pierwszym zapytaniu.
            let mut message = MSG::default();
            unsafe {
                let _ = PeekMessageW(&mut message, None, 0, 0, PM_NOREMOVE);
                let _ = id_tx.send(GetCurrentThreadId());
            }
            listen(rx, emit);
        });
        Self {
            commands: tx,
            thread_id: id_rx.recv().unwrap_or(0),
            threads: vec![thread, talking],
            talk,
        }
    }

    pub fn set(&self, keys: Keys) {
        let mut shortcuts = keys.shortcuts.iter();
        let talk = shortcuts.find(|s| s.action == Action::PushToTalk && s.key != 0);
        self.talk.store(talk.map_or(0, packed), SeqCst);
        let _ = self.commands.send(keys);
        self.post(WM_APP);
    }

    fn post(&self, message: u32) {
        let _ = unsafe { PostThreadMessageW(self.thread_id, message, WPARAM(0), LPARAM(0)) };
    }
}

impl Drop for Runner {
    fn drop(&mut self) {
        self.talk.store(STOP, SeqCst);
        self.post(WM_QUIT);
        for thread in self.threads.drain(..) {
            let _ = thread.join();
        }
    }
}

/// Klawisza rozmowy nie rezerwujemy: gra też ma go widzieć, a może nim być
/// boczny przycisk myszy.
fn watch_talk_key(talk: &AtomicU32, emit: impl Fn(Signal)) {
    let mut heard = false;
    let mut last = Instant::now();
    loop {
        let wanted = talk.load(SeqCst);
        if wanted == STOP {
            return;
        }
        let down = |key: u32| unsafe { GetAsyncKeyState(key as i32) } < 0;
        let modifier = |bit: u32, key: u32| wanted >> bit & 1 == 0 || down(key);
        let held = wanted != 0
            && down(wanted & 0xffff)
            && modifier(16, 0x11)
            && modifier(17, 0x12)
            && modifier(18, 0x10);
        if held {
            last = Instant::now();
        }
        let talking = held || (heard && wanted != 0 && last.elapsed() < TALK_TAIL);
        if talking != heard {
            heard = talking;
            emit(Signal::Talking(talking));
        }
        thread::sleep(Duration::from_millis(if wanted == 0 { 100 } else { 5 }));
    }
}

fn flags([ctrl, alt, shift]: [bool; 3]) -> HOT_KEY_MODIFIERS {
    let mut modifiers = MOD_NOREPEAT;
    for (on, flag) in [(ctrl, MOD_CONTROL), (alt, MOD_ALT), (shift, MOD_SHIFT)] {
        if on {
            modifiers |= flag;
        }
    }
    modifiers
}

fn hotkeys(keys: Keys) -> Vec<Hotkey> {
    let macros = keys
        .macros
        .into_iter()
        .filter(|m| {
            m.on && ngine_core::bindings::valid_source(m.trigger)
                && m.trigger < 256
                && !m.steps.is_empty()
        })
        .map(|m| Hotkey {
            name: m.name,
            key: m.trigger,
            modifiers: flags(m.modifiers),
            job: Job::Play(m.steps),
        });
    let shortcuts = keys
        .shortcuts
        .into_iter()
        .filter(|s| s.key != 0 && s.action != Action::PushToTalk)
        .map(|s| {
            let modifiers = flags([s.ctrl, s.alt, s.shift]);
            Hotkey {
                name: s.action.name().into(),
                key: s.key,
                modifiers,
                job: Job::Do(s.action),
            }
        });
    macros.chain(shortcuts).collect()
}

fn down(key: u16) -> bool {
    unsafe { GetAsyncKeyState(i32::from(key)) < 0 }
}

fn edge(held: &mut bool, pressed: bool) -> bool {
    !std::mem::replace(held, pressed) && pressed
}

// Only configured mouse buttons are sampled. Their normal Windows action
// stays intact. A held button never fires when resuming or editing a binding.
#[derive(Default)]
struct Registrations {
    keyboard: Vec<usize>,
    mouse: Vec<(usize, bool)>,
}
impl Registrations {
    fn install(active: &[Hotkey], emit: &impl Fn(Signal)) -> Self {
        let mut reg = Self::default();
        let mut taken = Vec::new();
        for (id, h) in active.iter().enumerate() {
            if ngine_core::bindings::mouse_key(h.key) {
                if reg
                    .mouse
                    .iter()
                    .any(|(i, _)| active[*i].key == h.key && active[*i].modifiers == h.modifiers)
                {
                    taken.push(h.name.clone());
                } else {
                    reg.mouse.push((id, down(h.key)));
                }
            } else if unsafe { RegisterHotKey(None, id as i32, h.modifiers, h.key as u32) }.is_ok()
            {
                reg.keyboard.push(id);
            } else {
                taken.push(h.name.clone());
            }
        }
        emit(Signal::Taken(taken));
        reg
    }

    fn mouse_event(&mut self, active: &[Hotkey]) -> Option<usize> {
        let mut first = None;
        for (id, held) in &mut self.mouse {
            let hotkey = &active[*id];
            if edge(held, down(hotkey.key))
                && flags([down(0x11), down(0x12), down(0x10)]) == hotkey.modifiers
            {
                first.get_or_insert(*id);
            }
        }
        first
    }
}
impl Drop for Registrations {
    fn drop(&mut self) {
        for &id in &self.keyboard {
            let _ = unsafe { UnregisterHotKey(None, id as i32) };
        }
    }
}

fn listen(commands: Receiver<Keys>, emit: impl Fn(Signal)) {
    let mut active: Vec<Hotkey> = Vec::new();
    let busy = Arc::new(AtomicBool::new(false));
    let mut registrations: Option<Registrations> = None;
    let mut timer = 0;
    let mut message = MSG::default();
    while unsafe { GetMessageW(&mut message, None, 0, 0) }.0 > 0 {
        match message.message {
            WM_APP => {
                let Some(keys) = commands.try_iter().last() else {
                    continue;
                };
                registrations.take();
                active = hotkeys(keys);
                if timer != 0 {
                    let _ = unsafe { KillTimer(None, timer) };
                    timer = 0;
                }
                if active.is_empty() {
                    emit(Signal::Taken(Vec::new()));
                    continue;
                }
                let ms = if active
                    .iter()
                    .any(|h| ngine_core::bindings::mouse_key(h.key))
                {
                    10
                } else {
                    40
                };
                timer = unsafe { SetTimer(None, 0, ms, None) };
                if timer == 0 {
                    emit(Signal::Taken(
                        active.iter().map(|h| h.name.clone()).collect(),
                    ));
                    active.clear();
                    continue;
                }
            }
            WM_TIMER if timer != 0 && message.wParam.0 == timer => (),
            WM_HOTKEY => (),
            _ => continue,
        }
        // Release reservations before playback and throughout an explicit
        // recording, even when the editor lives in another NGineHub process.
        if busy.load(SeqCst) || ngine_core::bindings::recording() {
            registrations.take();
            continue;
        }
        let Some(reg) = &mut registrations else {
            registrations = Some(Registrations::install(&active, &emit));
            continue;
        };
        let trigger = if message.message == WM_HOTKEY {
            reg.keyboard
                .contains(&message.wParam.0)
                .then_some(message.wParam.0)
        } else {
            reg.mouse_event(&active)
        };
        match trigger.and_then(|id| active.get(id)).map(|h| &h.job) {
            Some(Job::Do(action)) => emit(Signal::Action(*action)),
            Some(Job::Play(steps)) => {
                registrations.take();
                busy.store(true, SeqCst);
                let (steps, busy) = (steps.clone(), busy.clone());
                thread::spawn(move || {
                    play(&steps, press);
                    thread::sleep(Duration::from_millis(30));
                    busy.store(false, SeqCst);
                });
            }
            None => (),
        }
    }
    if timer != 0 {
        let _ = unsafe { KillTimer(None, timer) };
    }
}

/// Wykonuje kroki i na koniec puszcza wszystko, co makro zostawiło wciśnięte.
fn play(steps: &[Step], mut press: impl FnMut(u16, bool)) {
    let mut held: Vec<u16> = Vec::new();
    for step in steps {
        if ngine_core::bindings::recording() {
            break;
        }
        match *step {
            Step::Down(key) => {
                press(key, true);
                if !held.contains(&key) {
                    held.push(key);
                }
            }
            Step::Up(key) => {
                press(key, false);
                held.retain(|k| *k != key);
            }
            Step::WaitMs(ms) => thread::sleep(Duration::from_millis(ms.min(MAX_WAIT) as u64)),
        }
    }
    for key in held.into_iter().rev() {
        press(key, false);
    }
}

/// Gry czytają kod klawisza na klawiaturze, a nie kod Windows, więc wysyłamy
/// ten pierwszy.
fn press(key: u16, down: bool) {
    if ngine_core::bindings::mouse_key(key) {
        ngine_core::bindings::send_mouse_step(key, down);
        return;
    }
    let input = keyboard_input(key, down);
    unsafe { SendInput(&[input], size_of::<INPUT>() as i32) };
}

fn keyboard_input(key: u16, down: bool) -> INPUT {
    let scan = unsafe { MapVirtualKeyW(key as u32, MAPVK_VK_TO_VSC_EX) };
    let mut flags = KEYBD_EVENT_FLAGS(0);
    if scan != 0 {
        flags |= KEYEVENTF_SCANCODE;
    }
    if scan >> 8 == 0xe0 || is_extended(key) {
        flags |= KEYEVENTF_EXTENDEDKEY;
    }
    if !down {
        flags |= KEYEVENTF_KEYUP;
    }
    INPUT {
        r#type: INPUT_KEYBOARD,
        Anonymous: INPUT_0 {
            ki: KEYBDINPUT {
                wVk: VIRTUAL_KEY(if scan == 0 { key } else { 0 }),
                wScan: (scan & 0xff) as u16,
                dwFlags: flags,
                ..Default::default()
            },
        },
    }
}

/// Windows dla tych klawiszy podaje kod klawiatury numerycznej, więc bez
/// oznaczenia strzałka stałaby się cyfrą.
fn is_extended(key: u16) -> bool {
    matches!(key, 0x21..=0x28 | 0x2c..=0x2e | 0x5b..=0x5d | 0x6f | 0x90 | 0xa3 | 0xa5 | 0xa6..=0xb7)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn mouse_trigger_is_one_edge_with_the_selected_modifiers() {
        let mut keys = entry("Mouse", 5, vec![Step::Down(6)]);
        keys.macros[0].modifiers = [true, false, true];
        let h = hotkeys(keys).pop().unwrap();
        assert_eq!(h.modifiers, MOD_NOREPEAT | MOD_CONTROL | MOD_SHIFT);
        let mut held = true;
        assert_eq!(
            [true, false, true, true, false].map(|p| edge(&mut held, p)),
            [false, false, true, false, false]
        );
        for key in [0, 1, 0x7b, 256, 257] {
            assert!(hotkeys(entry("Reserved", key, vec![Step::Down(5)])).is_empty());
        }
    }

    #[test]
    fn keys_left_down_are_released() {
        let mut log = Vec::new();
        let steps = [Step::Down(1), Step::Down(2), Step::Up(1), Step::WaitMs(1)];
        play(&steps, |key, down| log.push((key, down)));
        assert_eq!(log, [(1, true), (2, true), (1, false), (2, false)]);
    }

    #[test]
    fn arrows_are_extended_and_letters_are_not() {
        let flags = |key| unsafe { keyboard_input(key, true).Anonymous.ki.dwFlags };
        assert!(flags(0x26).contains(KEYEVENTF_EXTENDEDKEY | KEYEVENTF_SCANCODE));
        assert!(!flags(0x41).contains(KEYEVENTF_EXTENDEDKEY));
    }

    fn runner(keys: Keys) -> (Runner, Receiver<Signal>, Vec<String>) {
        let (tx, rx) = channel();
        let runner = Runner::new(move |signal| drop(tx.send(signal)));
        runner.set(keys);
        let Ok(Signal::Taken(taken)) = rx.recv_timeout(Duration::from_secs(5)) else {
            panic!("brak odpowiedzi");
        };
        (runner, rx, taken)
    }

    fn entry(name: &str, trigger: u16, steps: Vec<Step>) -> Keys {
        Keys {
            macros: vec![Macro {
                name: name.into(),
                on: true,
                id: 1,
                modifiers: [false; 3],
                trigger,
                steps,
            }],
            ..Default::default()
        }
    }

    fn tap(key: u16) {
        press(key, true);
        press(key, false);
    }

    /// Naprawdę naciska klawisze (F20–F23), więc nie działa razem z resztą.
    #[test]
    #[ignore]
    fn pressed_keys_reach_macros_shortcuts_and_talk() {
        let shortcut = |action, key, ctrl| Shortcut {
            action,
            key,
            ctrl,
            alt: false,
            shift: false,
        };
        let mut keys = entry("próba", 0x86, vec![Step::Down(0x85), Step::WaitMs(300)]);
        keys.shortcuts = vec![
            shortcut(Action::MuteGame, 0x84, true),
            shortcut(Action::PushToTalk, 0x83, false),
        ];
        let (_runner, signals, taken) = runner(keys);
        assert!(taken.is_empty(), "{taken:?}");
        let held = || unsafe { GetAsyncKeyState(0x85) < 0 };
        assert!(!held());
        tap(0x86);
        thread::sleep(Duration::from_millis(150));
        assert!(held(), "makro nie nacisnęło klawisza");
        thread::sleep(Duration::from_millis(400));
        assert!(!held(), "makro zostawiło wciśnięty klawisz");

        tap(0x84);
        thread::sleep(Duration::from_millis(100));
        assert!(signals.try_recv().is_err(), "skrót zadziałał bez Ctrl");
        press(0xa2, true);
        tap(0x84);
        press(0xa2, false);
        let next = || signals.recv_timeout(Duration::from_secs(1)).unwrap();
        assert!(matches!(next(), Signal::Action(Action::MuteGame)));

        press(0x83, true);
        assert!(matches!(next(), Signal::Talking(true)));
        press(0x83, false);
        let released = Instant::now();
        assert!(matches!(next(), Signal::Talking(false)));
        assert!(released.elapsed() >= Duration::from_millis(150));
    }

    #[test]
    fn a_taken_key_is_reported_and_freed_afterwards() {
        // F24 prawie na pewno nie jest zajęte.
        let with = |name: &str| runner(entry(name, 0x87, vec![Step::WaitMs(1)]));
        let (first, _, taken) = with("pierwsze");
        assert!(taken.is_empty(), "{taken:?}");
        let (_second, _, taken) = with("drugie");
        assert_eq!(taken, ["drugie"]);
        drop(first);
        assert!(with("trzecie").2.is_empty());
    }
}
