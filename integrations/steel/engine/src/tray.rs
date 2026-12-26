//! Ikona w zasobniku i ukryte okno, przez które Windows mówi o zamykaniu
//! systemu. Działa w głównym wątku.

use std::process::Command;
use std::sync::OnceLock;
use std::sync::mpsc::{Receiver, Sender, channel};
use std::time::Duration;

use anyhow::Result;
use tray_icon::menu::{Menu, MenuEvent, MenuItem, PredefinedMenuItem};
use tray_icon::{Icon, MouseButton, MouseButtonState, TrayIcon, TrayIconBuilder, TrayIconEvent};
use windows::Win32::Foundation::{HWND, LPARAM, LRESULT, WPARAM};
use windows::Win32::System::Threading::GetCurrentThreadId;
use windows::Win32::UI::WindowsAndMessaging::{
    CreateWindowExW, DefWindowProcW, DispatchMessageW, GetMessageW, MSG, PM_NOREMOVE, PeekMessageW,
    PostThreadMessageW, RegisterClassW, TranslateMessage, WINDOW_EX_STYLE, WINDOW_STYLE, WM_APP,
    WM_ENDSESSION, WM_QUIT, WNDCLASSW,
};
use windows::core::w;

use crate::app::Event;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Status {
    pub audio_enabled: bool,
    pub connected: bool,
    /// Poziom w procentach i informacja o ładowaniu.
    pub battery: Option<(u8, bool)>,
    pub mouse: Option<(u8, bool)>,
    pub muted: bool,
    pub push_to_talk: bool,
    pub hardware_muted: bool,
}

impl Status {
    fn tooltip(self) -> String {
        let level = |(percent, charging)| {
            let charging = if charging {
                ngine_core::t!("steel.tray.charging")
            } else {
                ""
            };
            format!("{percent}%{charging}")
        };
        let headset = match self.battery.filter(|_| self.connected) {
            Some(battery) => level(battery),
            None if self.connected => ngine_core::t!("steel.tray.connected").into(),
            None => ngine_core::t!("steel.tray.offline").into(),
        };
        let mut text = if crate::audio() {
            String::from("AudioNGine")
        } else {
            ngine_core::t!("steel.tray.headset")
        };
        if let Some(mouse) = self.mouse {
            text.push_str(&ngine_core::t!("steel.tray.mouse", level(mouse)));
        }
        if self.muted {
            text.push_str(ngine_core::t!("steel.tray.muted"));
        } else if self.hardware_muted {
            text.push_str(ngine_core::t!("steel.tray.hard_mute"));
        } else if self.push_to_talk {
            text.push_str(ngine_core::t!("steel.tray.talk"));
        }
        text
    }

    fn show_mute_badge(self) -> bool {
        self.muted || self.push_to_talk || self.hardware_muted
    }
}

/// Dostęp do ikony z innych wątków.
#[derive(Clone)]
pub struct Handle {
    thread: u32,
    statuses: Sender<Status>,
}

impl Handle {
    pub fn show(&self, status: Status) {
        let _ = self.statuses.send(status);
        self.post(WM_APP);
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
    // Kolejka wiadomości musi istnieć, zanim ktoś do niej napisze.
    let thread = unsafe {
        let _ = PeekMessageW(&mut message, None, 0, 0, PM_NOREMOVE);
        GetCurrentThreadId()
    };
    (Handle { thread, statuses }, inbox)
}

struct Closing {
    events: Sender<Event>,
    done: std::sync::Mutex<Receiver<()>>,
}

static CLOSING: OnceLock<Closing> = OnceLock::new();

/// Pętla wiadomości. Kończy się po `Handle::close`.
pub fn run(inbox: Receiver<Status>, events: Sender<Event>, done: Receiver<()>) -> Result<()> {
    let _ = CLOSING.set(Closing {
        events: events.clone(),
        done: std::sync::Mutex::new(done),
    });
    unsafe {
        let class = WNDCLASSW {
            lpfnWndProc: Some(window),
            lpszClassName: w!("SteelNGineSilnik"),
            ..Default::default()
        };
        RegisterClassW(&class);
        CreateWindowExW(
            WINDOW_EX_STYLE(0),
            w!("SteelNGineSilnik"),
            if crate::audio() {
                w!("AudioNGine")
            } else {
                w!("SteelNGine")
            },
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
    let mut tray = Tray::new(events);
    let mut message = MSG::default();
    while unsafe { GetMessageW(&mut message, None, 0, 0) }.0 > 0 {
        if message.message == WM_APP && message.hwnd.is_invalid() {
            if let (Some(status), Ok(tray)) = (inbox.try_iter().last(), &mut tray) {
                tray.update(status);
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
        // Po powrocie z tej funkcji Windows zabija program, więc czekamy, aż
        // głośności i urządzenia wrócą do siebie.
        if let Some(closing) = CLOSING.get() {
            let _ = closing.events.send(Event::Quit);
            if let Ok(done) = closing.done.lock() {
                let _ = done.recv_timeout(Duration::from_secs(4));
            }
        }
        return LRESULT(0);
    }
    unsafe { DefWindowProcW(hwnd, message, w, l) }
}

struct Tray {
    icon: TrayIcon,
    mute: MenuItem,
    shown: Option<Status>,
}

impl Tray {
    fn new(events: Sender<Event>) -> Result<Self> {
        let open = MenuItem::with_id("open", ngine_core::t!("steel.tray.open"), true, None);
        let mute = MenuItem::with_id("mute", ngine_core::t!("steel.tray.mute"), true, None);
        let quit = MenuItem::with_id("quit", ngine_core::t!("steel.tray.quit"), true, None);
        let menu = Menu::new();
        menu.append(&open)?;
        if crate::audio() {
            menu.append(&mute)?;
        }
        menu.append_items(&[&PredefinedMenuItem::separator(), &quit])?;

        TrayIconEvent::set_event_handler(Some(|event| {
            if let TrayIconEvent::Click {
                button: MouseButton::Left,
                button_state: MouseButtonState::Up,
                ..
            } = event
            {
                open_panel();
            }
        }));
        let events = std::sync::Mutex::new(events);
        MenuEvent::set_event_handler(Some(std::sync::Arc::new(move |event: MenuEvent| {
            let event = match event.id.as_ref() {
                "open" => return open_panel(),
                "mute" => Event::ToggleMic,
                "quit" => Event::Quit,
                _ => return,
            };
            let _ = events.lock().unwrap().send(event);
        })));
        let icon = TrayIconBuilder::new()
            .with_menu(Box::new(menu))
            .with_menu_on_left_click(false)
            .with_icon(image(Status::default())?)
            .with_tooltip(if crate::audio() {
                "AudioNGine"
            } else {
                "SteelNGine"
            })
            .build()?;
        Ok(Self {
            icon,
            mute,
            shown: None,
        })
    }

    fn update(&mut self, status: Status) {
        if self.shown.replace(status) == Some(status) {
            return;
        }
        let _ = self.icon.set_tooltip(Some(status.tooltip()));
        if let Ok(icon) = image(status) {
            let _ = self.icon.set_icon(Some(icon));
        }
        self.mute.set_enabled(status.audio_enabled);
        self.mute.set_text(if status.muted {
            ngine_core::t!("steel.tray.unmute")
        } else {
            ngine_core::t!("steel.tray.mute")
        });
    }
}

fn image(status: Status) -> Result<Icon> {
    let badge = if crate::audio() {
        ngine_core::badge::Badge::Microphone
    } else {
        ngine_core::badge::Badge::Steel
    };
    let pixels = badge.rgba(
        32,
        status.audio_enabled || status.connected || status.mouse.is_some(),
        status.show_mute_badge(),
    );
    Ok(Icon::from_rgba(pixels, 32, 32)?)
}

/// Panel leży obok silnika. Drugi raz uruchomiony tylko pokazuje okno.
fn open_panel() {
    if let Ok(exe) = std::env::current_exe() {
        let _ = Command::new(exe.with_file_name(if crate::audio() {
            "audiongine.exe"
        } else {
            "steelngine.exe"
        }))
        .spawn();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn wired_headset_is_connected_even_without_a_battery() {
        let status = Status {
            connected: true,
            ..Default::default()
        };
        assert!(
            status
                .tooltip()
                .contains(ngine_core::t!("steel.tray.connected"))
        );
        assert!(!status.show_mute_badge());
    }

    #[test]
    fn tray_keeps_reported_percentages_and_displays_all_mute_sources() {
        let mut status = Status {
            connected: true,
            battery: Some((61, true)),
            mouse: Some((35, false)),
            ..Default::default()
        };
        let text = status.tooltip();
        assert!(
            text.contains(&format!("61%{}", ngine_core::t!("steel.tray.charging")))
                && text.contains(&ngine_core::t!("steel.tray.mouse", "35%"))
        );
        status.push_to_talk = true;
        assert!(
            status.show_mute_badge()
                && status.tooltip().contains(ngine_core::t!("steel.tray.talk"))
        );
        status.hardware_muted = true;
        assert!(
            status.show_mute_badge()
                && status
                    .tooltip()
                    .contains(ngine_core::t!("steel.tray.hard_mute"))
        );
        status.muted = true;
        assert!(
            status.show_mute_badge()
                && status
                    .tooltip()
                    .contains(ngine_core::t!("steel.tray.muted"))
        );
    }
}
