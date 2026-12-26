//! Ikona w zasobniku i ukryte okno, przez które Windows mówi o zamykaniu
//! systemu. Działa w głównym wątku.

use std::process::Command;
use std::sync::OnceLock;
use std::sync::mpsc::{Receiver, Sender, channel};
use std::time::Duration;

use anyhow::Result;
use lifengine_core::State;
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

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Status {
    connected: bool,
    tooltip: String,
}

impl Status {
    pub fn from_state(state: &State, game: Option<&str>) -> Self {
        let connected = state.wheel.is_ready() || !state.gadgets.is_empty();
        let mut lines = vec!["LogiNGine".to_owned()];
        if state.wheel.is_ready() {
            lines.push(
                game.unwrap_or(ngine_core::t!("life.panel.ready"))
                    .to_owned(),
            );
        } else if !connected {
            lines.push(ngine_core::t!("life.tray.none").into());
        }
        for gadget in &state.gadgets {
            let name: String = gadget
                .name
                .chars()
                .filter(|c| !c.is_control())
                .take(28)
                .collect();
            lines.push(match gadget.battery {
                Some(battery) => format!("{name} · {}", battery.label()),
                None => name,
            });
        }
        // NOTIFYICONDATAW mieści 127 jednostek UTF-16 i końcowe zero.
        let mut tooltip = lines.join("\n");
        if tooltip.encode_utf16().count() > 127 {
            let mut used = 0;
            tooltip = tooltip
                .chars()
                .take_while(|c| {
                    used += c.len_utf16();
                    used <= 126
                })
                .collect();
            tooltip.push('…');
        }
        Self { connected, tooltip }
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
            lpszClassName: w!("LogiNGineSilnik"),
            ..Default::default()
        };
        RegisterClassW(&class);
        CreateWindowExW(
            WINDOW_EX_STYLE(0),
            w!("LogiNGineSilnik"),
            w!("LogiNGine"),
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
    let mut tray = Tray::new(events)?;
    let mut message = MSG::default();
    while unsafe { GetMessageW(&mut message, None, 0, 0) }.0 > 0 {
        if message.message == WM_APP && message.hwnd.is_invalid() {
            if let Some(status) = inbox.try_iter().last() {
                tray.update(status);
            }
            continue;
        }
        unsafe {
            let _ = TranslateMessage(&message);
            DispatchMessageW(&message);
        }
    }
    Ok(())
}

unsafe extern "system" fn window(hwnd: HWND, message: u32, w: WPARAM, l: LPARAM) -> LRESULT {
    if message == WM_ENDSESSION && w.0 != 0 {
        // Po powrocie z tej funkcji Windows zabija program, więc czekamy, aż
        // ustawienia trafią na dysk, a kierownica wróci do siebie.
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
    shown: Option<Status>,
}

impl Tray {
    fn new(events: Sender<Event>) -> Result<Self> {
        let open = MenuItem::with_id("open", ngine_core::t!("life.tray.open"), true, None);
        let quit = MenuItem::with_id("quit", ngine_core::t!("life.tray.quit"), true, None);
        let menu = Menu::new();
        menu.append_items(&[&open, &PredefinedMenuItem::separator(), &quit])?;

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
                "quit" => Event::Quit,
                _ => return,
            };
            let _ = events.lock().unwrap().send(event);
        })));
        let icon = TrayIconBuilder::new()
            .with_menu(Box::new(menu))
            .with_menu_on_left_click(false)
            .with_icon(image(false)?)
            .with_tooltip("LogiNGine")
            .build()?;
        Ok(Self { icon, shown: None })
    }

    fn update(&mut self, status: Status) {
        if self.shown.as_ref() == Some(&status) {
            return;
        }
        let _ = self.icon.set_tooltip(Some(&status.tooltip));
        if self
            .shown
            .as_ref()
            .is_none_or(|old| old.connected != status.connected)
        {
            let _ = self.icon.set_icon(image(status.connected).ok());
        }
        self.shown = Some(status);
    }
}

fn image(active: bool) -> Result<Icon> {
    Ok(Icon::from_rgba(
        lifengine_core::icon::rgba(32, active),
        32,
        32,
    )?)
}

/// Panel leży obok silnika. Drugi raz uruchomiony tylko pokazuje okno.
fn open_panel() {
    if let Ok(exe) = std::env::current_exe() {
        let _ = Command::new(exe.with_file_name("logingine.exe")).spawn();
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use lifengine_core::gadget::{Battery, Gadget};

    #[test]
    fn a_mouse_is_enough_to_activate_the_icon_and_show_its_battery() {
        let mut state = State::default();
        assert!(!Status::from_state(&state, None).connected);
        let battery = Battery {
            percent: Some(57),
            ..Battery::default()
        };
        state.gadgets.push(Gadget {
            name: "G502".into(),
            battery: Some(battery),
            ..Gadget::default()
        });
        let status = Status::from_state(&state, None);
        assert!(status.connected);
        assert!(status.tooltip.contains("G502 · Bateria 57%"));
        state.gadgets.extend(vec![
            Gadget {
                name: "🎮".repeat(30),
                ..Gadget::default()
            };
            4
        ]);
        let tooltip = Status::from_state(&state, None).tooltip;
        assert!(tooltip.ends_with('…') && tooltip.encode_utf16().count() <= 127);
    }
}
