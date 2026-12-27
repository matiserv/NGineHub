//! Dane słuchawek i stacji przypisane do wybranego modelu.
use crate::panel::Panel;
pub use ngine_ui::audio_tools::headset::page;
use ngine_ui::audio_tools::headset::{Headset, Host, Station, Status};
use steelngine_core::nova;

impl Host for Panel {
    fn status(&self) -> Status {
        let station = self
            .state
            .nova
            .as_ref()
            .filter(|n| self.shows_headset(n.model));
        let headset = self
            .state
            .headset
            .as_ref()
            .filter(|h| self.shows_headset(h.model));
        Status {
            wired: station.is_some_and(|n| nova::is_wired(n.model)),
            station: station
                .filter(|n| !nova::is_wired(n.model))
                .map(|n| Station {
                    connected: n.connected,
                    level: n.battery_level(),
                    charging: n.charging,
                    spare: n.spare_level(),
                    mic_muted: n.mic_muted,
                }),
            headset: headset.map(|h| Headset {
                connected: h.connected,
                charging: h.charging,
                level: h.battery_level(),
                muted: h.muted,
                dial: h.dial,
            }),
        }
    }
}
