//! Ikona w zasobniku systemowym.

use tray_icon::menu::{Menu, MenuEvent, MenuItem, PredefinedMenuItem};
use tray_icon::{Icon, MouseButton, MouseButtonState, TrayIcon, TrayIconBuilder, TrayIconEvent};

use windows::Win32::UI::WindowsAndMessaging::{GetSystemMetrics, SM_CXSMICON};

use crate::{Event, icon};

/// To, co widać w zasobniku.
#[derive(Clone, Copy, Default, PartialEq)]
pub struct Shown {
    pub connected: bool,
    /// `None`, jeśli nie ma mikrofonu, którym można sterować.
    pub muted: Option<bool>,
    pub battery: Option<(u8, bool)>,
}

pub struct Tray {
    icon: TrayIcon,
    mute: MenuItem,
    shown: Option<Shown>,
}

impl Tray {
    pub fn new(events: async_channel::Sender<Event>) -> anyhow::Result<Self> {
        let open = MenuItem::with_id("open", ngine_core::t!("hyper.open"), true, None);
        let mute = MenuItem::with_id("mute", ngine_core::t!("hyper.mute_mic"), false, None);
        let quit = MenuItem::with_id("quit", ngine_core::t!("hyper.quit"), true, None);
        let menu = Menu::new();
        menu.append_items(&[&open, &mute, &PredefinedMenuItem::separator(), &quit])?;

        let clicks = events.clone();
        TrayIconEvent::set_event_handler(Some(move |event| {
            if let TrayIconEvent::Click {
                button: MouseButton::Left,
                button_state: MouseButtonState::Up,
                ..
            } = event
            {
                let _ = clicks.send_blocking(Event::Show);
            }
        }));
        MenuEvent::set_event_handler(Some(std::sync::Arc::new(move |event: MenuEvent| {
            let event = match event.id.as_ref() {
                "open" => Event::Show,
                "mute" => Event::ToggleMute,
                "quit" => Event::Quit,
                _ => return,
            };
            let _ = events.send_blocking(event);
        })));

        let icon = TrayIconBuilder::new()
            .with_menu(Box::new(menu))
            .with_menu_on_left_click(false)
            .with_icon(image(Shown::default())?)
            .with_tooltip("HyperNgine")
            .build()?;
        Ok(Self {
            icon,
            mute,
            shown: None,
        })
    }

    pub fn update(&mut self, shown: Shown) {
        if self.shown.replace(shown) == Some(shown) {
            return;
        }
        let tooltip = match (shown.connected, shown.muted) {
            (false, _) => ngine_core::t!("hyper.disconnected"),
            (true, None) => "HyperNgine",
            (true, Some(true)) => ngine_core::t!("hyper.tray_off"),
            (true, Some(false)) => ngine_core::t!("hyper.tray_on"),
        };
        let _ = self.icon.set_icon(image(shown).ok());
        let tooltip = match shown.battery {
            Some((level, true)) => format!("{tooltip} · {level}% ⚡"),
            Some((level, false)) => format!("{tooltip} · {level}%"),
            None => tooltip.to_string(),
        };
        let _ = self.icon.set_tooltip(Some(tooltip));
        self.mute.set_enabled(shown.muted.is_some());
        self.mute.set_text(if shown.muted == Some(true) {
            ngine_core::t!("hyper.unmute")
        } else {
            ngine_core::t!("hyper.mute_mic")
        });
    }
}

/// Jasnoszary mikrofon, przekreślony po wyciszeniu, ciemniejszy bez połączenia.
fn image(shown: Shown) -> anyhow::Result<Icon> {
    let color = if shown.connected {
        [0xdc, 0xde, 0xe2]
    } else {
        [0x7c, 0x80, 0x88]
    };
    let size = unsafe { GetSystemMetrics(SM_CXSMICON) }.max(16) as u32;
    let crossed = shown.muted == Some(true);
    Ok(Icon::from_rgba(
        icon::tray(size, color, crossed),
        size,
        size,
    )?)
}
