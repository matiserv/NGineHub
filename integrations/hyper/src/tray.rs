//! Ikona w zasobniku systemowym.

use ngine_ui::tray;
use tray_icon::menu::{Menu, MenuItem, PredefinedMenuItem};
use tray_icon::{Icon, TrayIcon, TrayIconBuilder};

use crate::Event;

/// To, co widać w zasobniku.
#[derive(Clone, Copy, Default, PartialEq)]
pub struct Shown {
    pub connected: bool,
    /// `None`, jeśli nie ma mikrofonu, którym można sterować.
    pub muted: Option<bool>,
    pub battery: Option<(u8, bool)>,
}

pub struct Tray {
    _listener: tray::Listener,
    icon: TrayIcon,
    mute: MenuItem,
    shown: Option<Shown>,
}

impl Tray {
    pub fn new(events: async_channel::Sender<Event>) -> anyhow::Result<Self> {
        let open = MenuItem::with_id("hyper/open", ngine_core::t!("hyper.open"), true, None);
        let mute = MenuItem::with_id("hyper/mute", ngine_core::t!("hyper.mute_mic"), false, None);
        let quit = MenuItem::with_id("hyper/quit", ngine_core::t!("hyper.quit"), true, None);
        let menu = Menu::new();
        menu.append_items(&[&open, &mute, &PredefinedMenuItem::separator(), &quit])?;

        let listener = tray::listen("hyper", move |action| {
            let event = match action {
                "open" => Event::Show,
                "mute" => Event::ToggleMute,
                "quit" => Event::Quit,
                _ => return,
            };
            let _ = events.try_send(event);
        });

        let icon = TrayIconBuilder::new()
            .with_id("hyper")
            .with_menu(Box::new(menu))
            .with_menu_on_left_click(false)
            .with_icon(image(Shown::default())?)
            .with_tooltip("HyperNGine")
            .build()?;
        Ok(Self {
            _listener: listener,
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
            (true, None) => "HyperNGine",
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

fn image(shown: Shown) -> anyhow::Result<Icon> {
    use ngine_core::badge::Badge;
    let badge = if shown.muted.is_some() {
        Badge::Microphone
    } else {
        Badge::Hyper
    };
    tray::icon(badge, shown.connected, shown.muted == Some(true))
}
