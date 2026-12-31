//! Register only the saved shortcuts of the foreground profile. No global
//! keyboard recording. Keep hotkeys unregistered while sending synthetic input.
use super::{Chord, CommandAction, General, Shortcut, Target};
use crate::bindings::{
    PAUSE_KEY,
    playback::{Player, Source},
    windows as input,
};
use crate::osd_sources::{Engine, Publisher};
use std::{
    io,
    sync::{Arc, Mutex, mpsc},
    thread,
    time::{Duration, Instant},
};
use windows::{
    Win32::{
        Foundation::{HLOCAL, LocalFree},
        UI::{
            Input::KeyboardAndMouse::{
                GetAsyncKeyState, MOD_ALT, MOD_CONTROL, MOD_NOREPEAT, MOD_SHIFT, MOD_WIN,
                RegisterHotKey, UnregisterHotKey,
            },
            Shell::CommandLineToArgvW,
            WindowsAndMessaging::{MSG, PM_REMOVE, PeekMessageW, WM_HOTKEY},
        },
    },
    core::HSTRING,
};

#[derive(Default, Clone)]
pub struct Status {
    pub unavailable: Vec<Chord>,
    pub failed: bool,
}
pub struct Service {
    stop: mpsc::Sender<()>,
    join: Option<thread::JoinHandle<()>>,
    status: Arc<Mutex<Status>>,
}
impl Service {
    pub fn start(config: General) -> io::Result<Self> {
        if !config.enabled || config.validate().is_err() {
            return Err(io::ErrorKind::InvalidInput.into());
        }
        let (stop, rx) = mpsc::channel();
        let status = Arc::new(Mutex::new(Status::default()));
        let report = status.clone();
        let join = thread::Builder::new()
            .name("NGineHub shortcuts".into())
            .spawn(move || run(config, rx, report))?;
        Ok(Self {
            stop,
            join: Some(join),
            status,
        })
    }
    pub fn status(&self) -> Status {
        self.status.lock().unwrap().clone()
    }
}
impl Drop for Service {
    fn drop(&mut self) {
        let _ = self.stop.send(());
        if let Some(t) = self.join.take() {
            let _ = t.join();
        }
    }
}

fn flags(c: Chord) -> windows::Win32::UI::Input::KeyboardAndMouse::HOT_KEY_MODIFIERS {
    let mut flags = MOD_NOREPEAT;
    for (enabled, f) in [
        (c.ctrl, MOD_CONTROL),
        (c.alt, MOD_ALT),
        (c.shift, MOD_SHIFT),
        (c.win, MOD_WIN),
    ] {
        if enabled {
            flags |= f;
        }
    }
    flags
}
fn message() -> Option<usize> {
    let mut msg = MSG::default();
    unsafe { PeekMessageW(&mut msg, None, WM_HOTKEY, WM_HOTKEY, PM_REMOVE) }
        .as_bool()
        .then_some(msg.wParam.0)
}

#[derive(Default)]
struct Registered(Vec<Shortcut>);
impl Registered {
    fn clear(&mut self) {
        for (i, _) in self.0.drain(..).enumerate() {
            let _ = unsafe { UnregisterHotKey(None, i as i32 + 1) };
        }
        while message().is_some() {}
    }
    fn install(&mut self, wanted: &[Shortcut]) -> Vec<Chord> {
        let mut bad = Vec::new();
        for &s in wanted {
            let c = s.chord;
            if unsafe { RegisterHotKey(None, self.0.len() as i32 + 1, flags(c), c.key.into()) }
                .is_ok()
            {
                self.0.push(s);
            } else {
                bad.push(c)
            }
        }
        bad
    }
}
impl Drop for Registered {
    fn drop(&mut self) {
        self.clear();
    }
}

fn arguments(args: &str) -> io::Result<Vec<String>> {
    let line = HSTRING::from(format!("app.exe {args}"));
    let mut count = 0;
    // The returned array and its UTF-16 strings share a single LocalAlloc block.
    unsafe {
        let ptr = CommandLineToArgvW(&line, &mut count);
        if ptr.is_null() {
            return Err(io::Error::last_os_error());
        }
        let values = std::slice::from_raw_parts(ptr, count as usize)
            .iter()
            .skip(1)
            .map(|s| {
                s.to_string()
                    .map_err(|_| io::ErrorKind::InvalidInput.into())
            })
            .collect();
        let _ = LocalFree(Some(HLOCAL(ptr.cast())));
        values
    }
}

fn fire(target: Target, config: &General, player: &mut Player, now: u64) -> bool {
    match target {
        Target::Macro(id) => {
            let Some(sequence) = config.macros.iter().find(|m| m.id == id) else {
                return false;
            };
            player.start(Source { device: 0, key: 0 }, sequence, now);
            true
        }
        Target::Command(id) => {
            let Some(cmd) = config.commands.iter().find(|c| c.id == id) else {
                return false;
            };
            match &cmd.action {
                CommandAction::Text { text, enter } => input::type_text(text, *enter),
                CommandAction::Program { path, args } => {
                    let Ok(argv) = arguments(args) else {
                        return false;
                    };
                    // No shell and no search in PATH. Only a file explicitly selected locally.
                    let path = std::path::Path::new(path);
                    path.is_file() && std::process::Command::new(path).args(argv).spawn().is_ok()
                }
            }
        }
    }
}

fn down(key: u16) -> bool {
    unsafe { GetAsyncKeyState(key.into()) < 0 }
}
fn released(key: u16) -> bool {
    ![key, 0x10, 0x11, 0x12, 0x5b, 0x5c].into_iter().any(down)
}
fn flush(player: &mut Player) -> bool {
    let mut ok = true;
    for (vk, press) in player.events() {
        ok &= input::send(vk, press);
    }
    ok
}
fn cancel(player: &mut Player) {
    player.reset(0);
    flush(player);
}

fn run(config: General, stop: mpsc::Receiver<()>, report: Arc<Mutex<Status>>) {
    let mut keys = Registered::default();
    let mut player = Player::default();
    let mut focus = None;
    let mut pending: Option<(Shortcut, u64)> = None;
    let mut actions = vec![];
    let mut installed = false;
    let mut osd = Publisher::new(Engine::Shortcuts);
    let mut game = None;
    let origin = Instant::now();
    loop {
        osd.refresh();
        let now = origin.elapsed().as_millis() as u64;
        let window = input::foreground().filter(|_| !input::recording() && !down(PAUSE_KEY));
        if window != focus {
            keys.clear();
            pending = None;
            cancel(&mut player);
            installed = false;
            focus = window;
            osd.profile(None);
            game = None;
            actions = if focus.is_some() {
                let exe = input::foreground_exe().unwrap_or_default();
                game = config.game(&exe);
                config.active(&exe)
            } else {
                vec![]
            };
        }
        if window.is_some() {
            if let Some((s, until)) = pending {
                if now >= until {
                    pending = None;
                } else if released(s.chord.key) {
                    pending = None;
                    if input::foreground() == focus
                        && !input::recording()
                        && !fire(s.target, &config, &mut player, now)
                    {
                        report.lock().unwrap().failed = true;
                    }
                }
            }
            player.advance(now);
            if !flush(&mut player) {
                cancel(&mut player);
                report.lock().unwrap().failed = true;
            }
            if player.deadline().is_none() && pending.is_none() {
                if !installed {
                    let bad = keys.install(&actions);
                    osd.profile(
                        game.filter(|g| g.bindings.iter().any(|b| keys.0.contains(b)))
                            .map(|g| (g.app.as_str(), "NGineHub", g.app.as_str())),
                    );
                    report.lock().unwrap().unavailable = bad;
                    installed = true;
                }
                if let Some(s) = message()
                    .and_then(|id| keys.0.get(id.wrapping_sub(1)))
                    .copied()
                {
                    keys.clear();
                    installed = false;
                    // Releasing Alt before playback avoids turning the first step into Alt+key.
                    pending = Some((s, now + 3000));
                }
            }
        }
        let delay = if pending.is_some() || player.deadline().is_some() {
            4
        } else {
            40
        };
        if !matches!(
            stop.recv_timeout(Duration::from_millis(delay)),
            Err(mpsc::RecvTimeoutError::Timeout)
        ) {
            break;
        }
    }
    cancel(&mut player);
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn program_arguments_are_values_without_shell_interpretation() {
        assert_eq!(
            arguments(r#"--title "two words" a&b %TEMP% """#).unwrap(),
            ["--title", "two words", "a&b", "%TEMP%", ""]
        );
        assert!(arguments("").unwrap().is_empty());
    }
    #[test]
    fn alt_three_registers_only_its_modifier_and_no_repeat() {
        assert_eq!(
            flags(Chord {
                key: 0x33,
                alt: true,
                ..Default::default()
            }),
            MOD_ALT | MOD_NOREPEAT
        );
    }
}
