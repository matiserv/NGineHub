//! Przyciski kierownicy zamienione na klawisze, mysz, makra i programy.

use std::collections::HashMap;
use std::path::PathBuf;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering::Relaxed};
use std::sync::mpsc::{Receiver, Sender, channel};
use std::thread::{self, JoinHandle};
use std::time::{Duration, Instant};

use lifengine_core::config::{
    Action, MAX_WAIT, Macro, MouseButton, PRESSABLE, Profile, Repeat, Shortcut, Step,
};
use windows::Win32::UI::Input::KeyboardAndMouse::{
    INPUT, INPUT_0, INPUT_KEYBOARD, INPUT_MOUSE, KEYBD_EVENT_FLAGS, KEYBDINPUT,
    KEYEVENTF_EXTENDEDKEY, KEYEVENTF_KEYUP, KEYEVENTF_SCANCODE, MAPVK_VK_TO_VSC_EX,
    MOUSEEVENTF_LEFTDOWN, MOUSEEVENTF_LEFTUP, MOUSEEVENTF_MIDDLEDOWN, MOUSEEVENTF_MIDDLEUP,
    MOUSEEVENTF_RIGHTDOWN, MOUSEEVENTF_RIGHTUP, MOUSEEVENTF_XDOWN, MOUSEEVENTF_XUP, MOUSEINPUT,
    MapVirtualKeyW, SendInput, VIRTUAL_KEY,
};
use windows::Win32::UI::Shell::ShellExecuteW;
use windows::Win32::UI::WindowsAndMessaging::SW_SHOWNORMAL;
use windows::core::{HSTRING, w};

/// Przerwa między powtórzeniami makra. Bez niej makro bez przerw zajęłoby
/// cały procesor.
const BETWEEN_REPEATS: Duration = Duration::from_millis(15);

const CTRL: u16 = 0xa2;
const ALT: u16 = 0xa4;
const SHIFT: u16 = 0xa0;

/// Wciśnięcie klawisza albo przycisku myszy.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Out {
    Key(u16, bool),
    Mouse(MouseButton, bool),
}

type Emit = Arc<dyn Fn(Out) + Send + Sync>;

pub struct Input {
    settings: Sender<Message>,
    shift: Arc<AtomicBool>,
    thread: Option<JoinHandle<()>>,
}

/// Odrzuca identyczne maski w wątku urządzenia, bez dodatkowego wątku
/// i drugiej kolejki dla każdej myszy, klawiatury i kierownicy.
pub struct Presses {
    messages: Sender<Message>,
    last: u32,
}

impl Presses {
    pub fn send(&mut self, pressed: u32) {
        if self.last != pressed {
            self.last = pressed;
            let _ = self.messages.send(Message::Pressed(pressed));
        }
    }
}

enum Message {
    Set(Box<Profile>, Vec<Macro>),
    Pressed(u32),
    Quit,
}

impl Input {
    pub fn new() -> Self {
        Self::with(Arc::new(send))
    }

    fn with(emit: Emit) -> Self {
        let (settings, inbox) = channel();
        let shift = Arc::new(AtomicBool::new(false));
        let mut worker = Worker::new(emit, shift.clone());
        let thread = thread::spawn(move || worker.run(&inbox));
        Self {
            settings,
            shift,
            thread: Some(thread),
        }
    }

    /// Dokąd wysyłać wciśnięte przyciski, bity jak w `config::pressed`.
    pub fn presses(&self) -> Presses {
        Presses {
            messages: self.settings.clone(),
            last: 0,
        }
    }

    pub fn shift(&self) -> Arc<AtomicBool> {
        self.shift.clone()
    }

    pub fn set(&self, profile: Profile, macros: Vec<Macro>) {
        let _ = self.settings.send(Message::Set(Box::new(profile), macros));
    }
}

impl Drop for Input {
    fn drop(&mut self) {
        let _ = self.settings.send(Message::Quit);
        if let Some(thread) = self.thread.take() {
            let _ = thread.join();
        }
    }
}

struct Worker {
    emit: Emit,
    shift: Arc<AtomicBool>,
    profile: Profile,
    macros: Vec<Macro>,
    pressed: u32,
    /// Akcja z chwili naciśnięcia. Puszczenie przycisku kończy właśnie ją,
    /// nawet gdy w międzyczasie zmienił się profil albo G-Shift.
    held: HashMap<u8, Action>,
    /// Makra w toku, według numeru makra.
    playing: HashMap<u32, Playing>,
}

struct Playing {
    stop: Arc<AtomicBool>,
    thread: JoinHandle<()>,
}

impl Worker {
    fn new(emit: Emit, shift: Arc<AtomicBool>) -> Self {
        Self {
            emit,
            shift,
            profile: Profile::default(),
            macros: Vec::new(),
            pressed: 0,
            held: HashMap::new(),
            playing: HashMap::new(),
        }
    }

    fn run(&mut self, inbox: &Receiver<Message>) {
        while let Ok(message) = inbox.recv() {
            match message {
                Message::Set(profile, macros) => {
                    // Zmienione makro nie może grać dalej po staremu.
                    if macros != self.macros {
                        self.stop_macros();
                    }
                    (self.profile, self.macros) = (*profile, macros);
                }
                Message::Pressed(pressed) => self.press(pressed),
                Message::Quit => break,
            }
        }
        self.press(0);
        self.stop_macros();
    }

    fn press(&mut self, pressed: u32) {
        let changed = std::mem::replace(&mut self.pressed, pressed) ^ pressed;
        let buttons = (0..PRESSABLE as u8).filter(|n| changed >> n & 1 == 1);
        let (down, up): (Vec<u8>, Vec<u8>) = buttons.partition(|n| pressed >> n & 1 == 1);
        for button in up {
            if let Some(action) = self.held.remove(&button) {
                self.end(&action);
            }
        }
        for button in down {
            let shifted = self.shift.load(Relaxed);
            if let Some(action) = self.profile.action(button, shifted).cloned() {
                self.begin(&action);
                self.held.insert(button, action);
            }
        }
    }

    fn begin(&mut self, action: &Action) {
        match action {
            Action::Key(shortcut) => {
                for key in keys(*shortcut) {
                    (self.emit)(Out::Key(key, true));
                }
            }
            Action::Mouse(button) => (self.emit)(Out::Mouse(*button, true)),
            Action::Media(media) => {
                (self.emit)(Out::Key(media.key(), true));
                (self.emit)(Out::Key(media.key(), false));
            }
            Action::Macro(id) => self.start_macro(*id),
            Action::Shift => self.shift.store(true, Relaxed),
            Action::Open(path) => open(path.clone()),
            // Czułość zmienia wątek urządzeń, bo to on rozmawia z myszą.
            Action::Dpi(_) => {}
        }
    }

    fn end(&mut self, action: &Action) {
        match action {
            Action::Key(shortcut) => {
                for key in keys(*shortcut).into_iter().rev() {
                    (self.emit)(Out::Key(key, false));
                }
            }
            Action::Mouse(button) => (self.emit)(Out::Mouse(*button, false)),
            Action::Macro(id) => {
                let repeat = self.macros.iter().find(|m| m.id == *id).map(|m| m.repeat);
                if repeat == Some(Repeat::Held) {
                    self.stop_macro(*id);
                }
            }
            Action::Shift => {
                let still = self.held.values().any(|action| *action == Action::Shift);
                self.shift.store(still, Relaxed);
            }
            Action::Media(_) | Action::Open(_) | Action::Dpi(_) => {}
        }
    }

    fn start_macro(&mut self, id: u32) {
        if ngine_core::bindings::recording() {
            return;
        }
        let Some(entry) = self
            .macros
            .iter()
            .find(|m| m.id == id && !m.steps.is_empty())
        else {
            return;
        };
        let (steps, repeat) = (entry.steps.clone(), entry.repeat);
        let running = self
            .playing
            .get(&id)
            .is_some_and(|p| !p.thread.is_finished());
        if running {
            if repeat == Repeat::Toggle {
                self.stop_macro(id);
            }
            return;
        }
        let stop = Arc::new(AtomicBool::new(false));
        let (emit, stopping) = (self.emit.clone(), stop.clone());
        let thread = thread::spawn(move || {
            loop {
                play(&steps, &*emit, &stopping);
                if repeat == Repeat::Once
                    || !pause(BETWEEN_REPEATS, &stopping)
                    || ngine_core::bindings::recording()
                {
                    return;
                }
            }
        });
        self.playing.insert(id, Playing { stop, thread });
    }

    fn stop_macro(&mut self, id: u32) {
        if let Some(playing) = self.playing.remove(&id) {
            playing.stop.store(true, Relaxed);
            let _ = playing.thread.join();
        }
    }

    fn stop_macros(&mut self) {
        let ids: Vec<u32> = self.playing.keys().copied().collect();
        for id in ids {
            self.stop_macro(id);
        }
    }
}

/// Klawisze skrótu w kolejności naciskania.
fn keys(shortcut: Shortcut) -> Vec<u16> {
    let modifiers = [
        (shortcut.ctrl, CTRL),
        (shortcut.alt, ALT),
        (shortcut.shift, SHIFT),
    ];
    let held = modifiers
        .into_iter()
        .filter(|(on, _)| *on)
        .map(|(_, key)| key);
    held.chain((shortcut.key != 0).then_some(shortcut.key))
        .collect()
}

/// Wykonuje kroki i na koniec puszcza wszystko, co makro zostawiło wciśnięte.
fn play(steps: &[Step], emit: &dyn Fn(Out), stop: &AtomicBool) {
    let mut held: Vec<u16> = Vec::new();
    for step in steps {
        if ngine_core::bindings::recording() {
            break;
        }
        match *step {
            Step::Down(key) => {
                emit(Out::Key(key, true));
                if !held.contains(&key) {
                    held.push(key);
                }
            }
            Step::Up(key) => {
                emit(Out::Key(key, false));
                held.retain(|k| *k != key);
            }
            Step::WaitMs(ms) => {
                pause(Duration::from_millis(ms.min(MAX_WAIT).into()), stop);
            }
        }
        if stop.load(Relaxed) {
            break;
        }
    }
    for key in held.into_iter().rev() {
        emit(Out::Key(key, false));
    }
}

/// Czeka i co chwilę sprawdza, czy nie przerwać. `false`, gdy przerwano.
fn pause(time: Duration, stop: &AtomicBool) -> bool {
    let end = Instant::now() + time;
    while !stop.load(Relaxed) {
        let left = end.saturating_duration_since(Instant::now());
        if left.is_zero() {
            return true;
        }
        thread::sleep(left.min(Duration::from_millis(10)));
    }
    false
}

fn open(path: PathBuf) {
    // Windows może przy tym pytać i czekać, więc nie w naszym wątku.
    thread::spawn(move || unsafe {
        ShellExecuteW(
            None,
            w!("open"),
            &HSTRING::from(path.as_path()),
            None,
            None,
            SW_SHOWNORMAL,
        );
    });
}

fn send(out: Out) {
    let input = match out {
        Out::Key(key, down) if ngine_core::bindings::mouse_key(key) => {
            ngine_core::bindings::send_mouse_step(key, down);
            return;
        }
        Out::Key(key, down) => keyboard_input(key, down),
        Out::Mouse(button, down) => mouse_input(button, down),
    };
    unsafe { SendInput(&[input], size_of::<INPUT>() as i32) };
}

fn mouse_input(button: MouseButton, down: bool) -> INPUT {
    let (press, release, which) = match button {
        MouseButton::Left => (MOUSEEVENTF_LEFTDOWN, MOUSEEVENTF_LEFTUP, 0),
        MouseButton::Right => (MOUSEEVENTF_RIGHTDOWN, MOUSEEVENTF_RIGHTUP, 0),
        MouseButton::Middle => (MOUSEEVENTF_MIDDLEDOWN, MOUSEEVENTF_MIDDLEUP, 0),
        MouseButton::Back => (MOUSEEVENTF_XDOWN, MOUSEEVENTF_XUP, 1),
        MouseButton::Forward => (MOUSEEVENTF_XDOWN, MOUSEEVENTF_XUP, 2),
    };
    INPUT {
        r#type: INPUT_MOUSE,
        Anonymous: INPUT_0 {
            mi: MOUSEINPUT {
                mouseData: which,
                dwFlags: if down { press } else { release },
                ..Default::default()
            },
        },
    }
}

/// Gry czytają kod klawisza na klawiaturze, a nie kod Windows, więc wysyłamy
/// ten pierwszy.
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
    use std::sync::Mutex;

    fn worker() -> (Worker, Arc<Mutex<Vec<Out>>>) {
        let log = Arc::new(Mutex::new(Vec::new()));
        let emit = {
            let log = log.clone();
            Arc::new(move |out| log.lock().unwrap().push(out))
        };
        (Worker::new(emit, Arc::new(AtomicBool::new(false))), log)
    }

    fn key(key: u16) -> Action {
        Action::Key(Shortcut {
            key,
            ..Default::default()
        })
    }

    fn macros(repeat: Repeat, steps: Vec<Step>) -> Vec<Macro> {
        vec![Macro {
            id: 7,
            name: "próba".into(),
            repeat,
            steps,
        }]
    }

    #[test]
    fn release_ends_the_action_that_was_pressed() {
        let (mut worker, log) = worker();
        worker.profile.bind(0, false, Some(key(65)));
        worker.profile.bind(0, true, Some(key(66)));
        worker.profile.bind(1, false, Some(Action::Shift));
        worker.press(0b01);
        worker.press(0b11);
        worker.press(0b10);
        worker.press(0b11);
        worker.press(0b00);
        let expected = [(65, true), (65, false), (66, true), (66, false)];
        assert_eq!(*log.lock().unwrap(), expected.map(|(k, d)| Out::Key(k, d)));
        assert!(!worker.shift.load(Relaxed));
    }

    #[test]
    fn modifiers_wrap_the_key() {
        let (mut worker, log) = worker();
        let shortcut = Shortcut {
            key: 67,
            ctrl: true,
            alt: false,
            shift: true,
        };
        worker.profile.bind(2, false, Some(Action::Key(shortcut)));
        worker.press(0b100);
        worker.press(0);
        let expected = [CTRL, SHIFT, 67].map(|k| Out::Key(k, true)).into_iter();
        let expected = expected.chain([67, SHIFT, CTRL].map(|k| Out::Key(k, false)));
        assert_eq!(*log.lock().unwrap(), expected.collect::<Vec<_>>());
    }

    #[test]
    fn a_held_macro_repeats_until_release_and_lets_keys_go() {
        // Czekamy na rzeczywiste powtórzenie, również gdy wątek makra
        // dostanie czas procesora dopiero po zakończeniu innych testów.
        let (send, received) = std::sync::mpsc::channel();
        let emit = Arc::new(move |out| send.send(out).unwrap());
        let mut worker = Worker::new(emit, Arc::new(AtomicBool::new(false)));
        worker.macros = macros(Repeat::Held, vec![Step::Down(65), Step::WaitMs(5)]);
        worker.profile.bind(0, false, Some(Action::Macro(7)));
        worker.press(1);
        let mut log = Vec::new();
        for _ in 0..3 {
            log.push(received.recv_timeout(Duration::from_secs(2)).unwrap());
        }
        worker.press(0);
        log.extend(received.try_iter());
        assert!(log.len() >= 4 && log.len() % 2 == 0, "{log:?}");
        for pair in log.as_chunks::<2>().0 {
            assert_eq!(*pair, [Out::Key(65, true), Out::Key(65, false)]);
        }
        assert!(worker.playing.is_empty());
    }

    #[test]
    fn a_toggled_macro_stops_on_the_second_press() {
        let (mut worker, _) = worker();
        worker.macros = macros(Repeat::Toggle, vec![Step::WaitMs(MAX_WAIT)]);
        worker.profile.bind(0, false, Some(Action::Macro(7)));
        for pressed in [1, 0] {
            worker.press(pressed);
        }
        assert_eq!(worker.playing.len(), 1);
        worker.press(1);
        assert!(worker.playing.is_empty());
    }

    #[test]
    fn stopping_the_program_releases_everything() {
        let log = Arc::new(Mutex::new(Vec::new()));
        let copy = log.clone();
        let input = Input::with(Arc::new(move |out| copy.lock().unwrap().push(out)));
        let mut profile = Profile::default();
        profile.bind(0, false, Some(key(65)));
        input.set(profile, Vec::new());
        let mut presses = input.presses();
        presses.send(1);
        presses.send(1);
        drop(input);
        assert_eq!(
            *log.lock().unwrap(),
            [Out::Key(65, true), Out::Key(65, false)]
        );
    }

    #[test]
    fn repeated_samples_are_not_queued() {
        let (messages, rx) = channel();
        let mut presses = Presses { messages, last: 0 };
        for sample in [0, 1, 1, 1, 0, 0] {
            presses.send(sample);
        }
        assert!(matches!(rx.try_recv(), Ok(Message::Pressed(1))));
        assert!(matches!(rx.try_recv(), Ok(Message::Pressed(0))));
        assert!(rx.try_recv().is_err());
    }

    #[test]
    fn arrows_are_extended_and_letters_are_not() {
        let flags = |key| unsafe { keyboard_input(key, true).Anonymous.ki.dwFlags };
        assert!(flags(0x26).contains(KEYEVENTF_EXTENDEDKEY | KEYEVENTF_SCANCODE));
        assert!(!flags(0x41).contains(KEYEVENTF_EXTENDEDKEY));
    }
}
