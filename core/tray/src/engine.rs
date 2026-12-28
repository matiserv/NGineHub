//! Message pump for standalone workers. The engine submits domain state
//! and receives typed actions. The native UI and shutdown handshake stay here.
use super::{Action, Icon, Menu, Microphone, Tray, listen};
use anyhow::Result;
use ngine_core::{badge::Badge, t};
use std::process::Command;
use std::sync::{
    Mutex, OnceLock,
    mpsc::{Receiver, Sender, channel},
};
use std::time::Duration;
use windows::Win32::Foundation::{HWND, LPARAM, LRESULT, WPARAM};
use windows::Win32::System::Threading::GetCurrentThreadId;
use windows::Win32::UI::WindowsAndMessaging::{
    CreateWindowExW, DefWindowProcW, DispatchMessageW, GetMessageW, MSG, PM_NOREMOVE, PeekMessageW,
    PostThreadMessageW, RegisterClassW, TranslateMessage, WINDOW_EX_STYLE, WINDOW_STYLE, WM_APP,
    WM_ENDSESSION, WM_QUIT, WNDCLASSW,
};
use windows::core::{HSTRING, PCWSTR};

#[derive(Clone, Copy)]
pub struct Engine {
    pub name: &'static str,
    pub window_class: &'static str,
    pub panel: &'static str,
    pub badge: Badge,
    /// Audio workers must keep processing shutdown messages even if the
    /// shell is unavailable and cannot create the notification icon.
    pub continue_without_icon: bool,
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Audio {
    pub audio_enabled: bool,
    /// Nazwy sprzętu bez własnego wiersza, na przykład klawiatury na kablu.
    pub devices: Vec<String>,
    /// Stacja albo odbiornik słuchawek, także gdy same są wyłączone.
    pub headset: bool,
    /// Włączone słuchawki.
    pub connected: bool,
    pub battery: Option<(u8, bool)>,
    pub mouse: Option<(u8, bool)>,
    pub muted: bool,
    pub push_to_talk: bool,
    pub hardware_muted: bool,
}

#[derive(Debug, PartialEq, Eq)]
pub struct Accessory {
    pub name: String,
    /// The same reading as in the device panel, including voltage-only
    /// and coarse battery levels which cannot be expressed as percentages.
    pub battery: Option<String>,
}

#[derive(Debug, PartialEq, Eq)]
pub enum Status {
    Accessories {
        wheel_ready: bool,
        game: Option<String>,
        devices: Vec<Accessory>,
    },
    Audio(Audio),
}

impl Status {
    fn image(&self, badge: Badge) -> Icon {
        let (connected, muted) = match self {
            Self::Accessories {
                wheel_ready,
                devices,
                ..
            } => (*wheel_ready || !devices.is_empty(), false),
            Self::Audio(a) => (
                a.audio_enabled || a.has_device(),
                a.muted || a.push_to_talk || a.hardware_muted,
            ),
        };
        Icon::Badge {
            badge,
            connected,
            muted,
        }
    }

    fn tooltip(&self, name: &str, mixer: bool) -> String {
        match self {
            Self::Accessories {
                wheel_ready,
                game,
                devices,
            } => {
                if !*wheel_ready && devices.is_empty() {
                    return t!("service.disconnected", name);
                }
                let mut lines = vec![name.to_owned()];
                if *wheel_ready {
                    lines.push(game.as_deref().unwrap_or(t!("life.panel.ready")).to_owned());
                }
                for device in devices {
                    let name = short(&device.name);
                    lines.push(match &device.battery {
                        Some(level) => format!("{name} · {level}"),
                        None => name,
                    });
                }
                lines.join("\n")
            }
            Self::Audio(audio) => audio.tooltip(name, mixer),
        }
    }
}

fn short(name: &str) -> String {
    name.chars().filter(|c| !c.is_control()).take(28).collect()
}

impl Audio {
    fn has_device(&self) -> bool {
        self.connected || self.mouse.is_some() || !self.devices.is_empty()
    }

    fn tooltip(&self, name: &str, mixer: bool) -> String {
        let level = |(percent, charging)| {
            let suffix = if charging { t!("service.charging") } else { "" };
            format!("{percent}%{suffix}")
        };
        if !mixer && !self.headset && !self.has_device() {
            return t!("service.disconnected", name);
        }
        let mut text = if mixer || !(self.headset || self.connected) {
            name.to_owned()
        } else {
            let headset = match self.battery.filter(|_| self.connected) {
                Some(battery) => level(battery),
                None if self.connected => t!("service.connected").into(),
                None => t!("service.offline").into(),
            };
            t!("service.headset")
        };
        for device in &self.devices {
            text.push('\n');
            text.push_str(&short(device));
        }
        if let Some(mouse) = self.mouse {
            text.push_str(&t!("service.mouse", level(mouse)));
        }
        if self.muted {
            text.push_str(t!("service.muted"));
        } else if self.hardware_muted {
            text.push_str(t!("service.hard_mute"));
        } else if self.push_to_talk {
            text.push_str(t!("service.talk"));
        }
        text
    }
}

#[derive(Clone)]
pub struct Handle {
    thread: u32,
    statuses: Sender<Status>,
}

impl Handle {
    pub fn show(&self, status: Status) {
        if self.statuses.send(status).is_ok() {
            self.post(WM_APP);
        }
    }

    pub fn close(&self) {
        self.post(WM_QUIT);
    }

    fn post(&self, message: u32) {
        let _ = unsafe { PostThreadMessageW(self.thread, message, WPARAM(0), LPARAM(0)) };
    }
}

pub fn prepare() -> (Handle, Receiver<Status>) {
    let (statuses, inbox) = channel();
    let mut message = MSG::default();
    // Have a message queue before the worker can post its first update.
    let thread = unsafe {
        let _ = PeekMessageW(&mut message, None, 0, 0, PM_NOREMOVE);
        GetCurrentThreadId()
    };
    (Handle { thread, statuses }, inbox)
}

struct Closing {
    quit: Box<dyn Fn() + Send + Sync>,
    done: Mutex<Receiver<()>>,
}

static CLOSING: OnceLock<Closing> = OnceLock::new();

pub fn run<E: Send + 'static>(
    engine: Engine,
    inbox: Receiver<Status>,
    done: Receiver<()>,
    events: Sender<E>,
    quit: fn() -> E,
    toggle_mic: Option<fn() -> E>,
) -> Result<()> {
    let shutdown = events.clone();
    let _ = CLOSING.set(Closing {
        quit: Box::new(move || {
            let _ = shutdown.send(quit());
        }),
        done: Mutex::new(done),
    });
    let class_name = HSTRING::from(engine.window_class);
    unsafe {
        let class = WNDCLASSW {
            lpfnWndProc: Some(window),
            lpszClassName: PCWSTR(class_name.as_ptr()),
            ..Default::default()
        };
        RegisterClassW(&class);
        CreateWindowExW(
            WINDOW_EX_STYLE(0),
            &class_name,
            &HSTRING::from(engine.name),
            WINDOW_STYLE(0),
            0,
            0,
            0,
            0,
            None,
            None,
            None,
            None,
        )?;
    }
    let _listener = listen(engine.name, move |action| {
        let event = match action {
            Action::Open => {
                if let Ok(exe) = std::env::current_exe() {
                    let _ = Command::new(exe.with_file_name(engine.panel)).spawn();
                }
                return;
            }
            Action::Quit => quit(),
            Action::ToggleMic => match toggle_mic {
                Some(toggle) => toggle(),
                None => return,
            },
            _ => return,
        };
        let _ = events.send(event);
    });
    let microphone = toggle_mic.map(|_| Microphone::Application);
    let mut tray = Tray::new(
        engine.name,
        Menu::Service { microphone },
        engine.name,
        Icon::Badge {
            badge: engine.badge,
            connected: false,
            muted: false,
        },
    );
    if !engine.continue_without_icon && tray.is_err() {
        return tray.map(drop);
    }
    let mut shown = None;
    let mut message = MSG::default();
    while unsafe { GetMessageW(&mut message, None, 0, 0) }.0 > 0 {
        if message.message == WM_APP && message.hwnd.is_invalid() {
            if let (Some(status), Ok(tray)) = (inbox.try_iter().last(), &mut tray)
                && shown.as_ref() != Some(&status)
            {
                let title = status.tooltip(engine.name, microphone.is_some());
                let _ = tray.update(&title, status.image(engine.badge));
                if let Status::Audio(audio) = &status {
                    tray.microphone(audio.audio_enabled, audio.muted);
                }
                shown = Some(status);
            }
            continue;
        }
        unsafe {
            let _ = TranslateMessage(&message);
            DispatchMessageW(&message);
        }
    }
    tray.map(drop)
}

unsafe extern "system" fn window(hwnd: HWND, message: u32, w: WPARAM, l: LPARAM) -> LRESULT {
    if message == WM_ENDSESSION && w.0 != 0 {
        // Windows can terminate the process on return. Give the worker
        // a bounded opportunity to persist settings and release devices.
        if let Some(closing) = CLOSING.get() {
            (closing.quit)();
            if let Ok(done) = closing.done.lock() {
                let _ = done.recv_timeout(Duration::from_secs(4));
            }
        }
        return LRESULT(0);
    }
    unsafe { DefWindowProcW(hwnd, message, w, l) }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn one_accessory_activates_the_icon_and_preserves_a_coarse_reading() {
        let status = Status::Accessories {
            wheel_ready: false,
            game: None,
            devices: vec![Accessory {
                name: "G\n502".into(),
                battery: Some("3.70 V".into()),
            }],
        };
        assert!(status.image(Badge::Life) == Icon::active(Badge::Life));
        assert!(status.tooltip("Hardware", false).contains("G502 · 3.70 V"));
    }

    #[test]
    fn wired_headsets_work_without_battery_and_audio_has_no_fake_headset() {
        let audio = Audio {
            connected: true,
            ..Default::default()
        };
        assert!(
            audio
                .tooltip("Headset", false)
                .contains(t!("service.connected"))
        );
        assert_eq!(audio.tooltip("Mixer", true), "Mixer");
        let offline = Audio {
            headset: true,
            ..Default::default()
        };
        assert!(
            offline
                .tooltip("Headset", false)
                .contains(t!("service.offline"))
        );
        assert!(Status::Audio(audio).image(Badge::Steel) == Icon::active(Badge::Steel));
    }

    #[test]
    fn a_wired_keyboard_alone_activates_the_icon_and_is_named() {
        let mut audio = Audio::default();
        assert_eq!(
            audio.tooltip("Steel", false),
            t!("service.disconnected", "Steel")
        );
        assert!(Status::Audio(audio.clone()).image(Badge::Steel) != Icon::active(Badge::Steel));
        audio.devices = vec!["Apex 7\n TKL".into(), "Rival 5".into()];
        assert_eq!(audio.tooltip("Steel", false), "Steel\nApex 7 TKL\nRival 5");
        assert!(Status::Audio(audio).image(Badge::Steel) == Icon::active(Badge::Steel));
    }

    #[test]
    fn tray_keeps_readings_and_prioritizes_active_mute_over_push_to_talk() {
        let mut audio = Audio {
            connected: true,
            battery: Some((61, true)),
            mouse: Some((0, false)),
            ..Default::default()
        };
        let text = audio.tooltip("Headset", false);
        assert!(text.contains(&format!("61%{}", t!("service.charging"))));
        assert!(text.contains(&t!("service.mouse", "0%")));
        audio.push_to_talk = true;
        assert!(audio.tooltip("Mixer", true).contains(t!("service.talk")));
        audio.hardware_muted = true;
        assert!(
            audio
                .tooltip("Mixer", true)
                .contains(t!("service.hard_mute"))
        );
        audio.muted = true;
        assert!(audio.tooltip("Mixer", true).contains(t!("service.muted")));
        assert!(matches!(
            Status::Audio(audio).image(Badge::Microphone),
            Icon::Badge { muted: true, .. }
        ));
    }
}
