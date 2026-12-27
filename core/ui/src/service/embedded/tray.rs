//! Native tray surface for a worker with microphone and battery status.
use super::{DeviceService, Integration, Navigation, Sender, TrayState};
use crate::tray;
use ngine_core::{badge::Badge, t};
use tray::{Action, Icon, Menu, Microphone};

pub(super) struct Tray {
    entry: &'static Integration,
    _listener: tray::Listener,
    icon: tray::Tray,
    shown: Option<TrayState>,
}

impl Tray {
    pub fn new<S: DeviceService>(
        entry: &'static Integration,
        nav: Navigation,
        events: Sender<S::Event>,
    ) -> anyhow::Result<Self> {
        let id = entry.id;
        let listener = tray::listen(id, move |action| match action {
            Action::Open => nav.show(id),
            Action::ToggleMic => {
                let _ = events.try_send(S::toggle_mute());
            }
            Action::Quit => nav.quit(),
            _ => {}
        });
        let menu = Menu::Service {
            microphone: Some(Microphone::Device),
        };
        let icon = tray::Tray::new(id, menu, entry.name, image(entry, TrayState::default()))?;
        Ok(Self {
            entry,
            _listener: listener,
            icon,
            shown: None,
        })
    }

    pub fn update(&mut self, shown: TrayState) {
        if self.shown.replace(shown) == Some(shown) {
            return;
        }
        let name = self.entry.name;
        let tooltip = match (shown.connected, shown.muted) {
            (false, _) => t!("service.disconnected", name),
            (true, None) => name.to_owned(),
            (true, Some(true)) => t!("service.tray_off", name),
            (true, Some(false)) => t!("service.tray_on", name),
        };
        let tooltip = match shown.battery {
            Some((level, true)) => format!("{tooltip} · {level}% ⚡"),
            Some((level, false)) => format!("{tooltip} · {level}%"),
            None => tooltip,
        };
        let _ = self.icon.update(&tooltip, image(self.entry, shown));
        self.icon.microphone(
            shown.can_toggle && shown.muted.is_some(),
            shown.muted == Some(true),
        );
    }
}

fn image(entry: &Integration, shown: TrayState) -> Icon {
    let badge = if shown.muted.is_some() {
        Badge::Microphone
    } else {
        Badge::of_brand(entry.id)
    };
    Icon::Badge {
        badge,
        connected: shown.connected,
        muted: shown.muted == Some(true),
    }
}
