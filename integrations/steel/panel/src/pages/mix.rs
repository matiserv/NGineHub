//! Stan miksera i adapter poleceń silnika audio.
use crate::link;
use crate::panel::Panel;
pub use ngine_ui::audio_tools::mix::{audio_toggle, page};
use ngine_ui::audio_tools::{Routing, mix::Host};
use ngine_ui::measurements::{Missing, Reading};
use ngine_ui::panel::Context;
use steelngine_core::{
    Command, Device, Health, Meters,
    cable::{self, Cable, Use},
    config::{Channels, ChatMixSource, Config},
};

impl Routing for Panel {
    fn outputs(&self) -> &[Device] {
        &self.state.outputs
    }
    fn inputs(&self) -> &[Device] {
        &self.state.inputs
    }
    fn meters(&self) -> &Meters {
        &self.meters
    }
    fn cables(&self) -> Vec<Cable> {
        cable::find(self.outputs(), self.inputs())
            .into_iter()
            .filter(|c| Some(&c.entrance.id) != self.config.channels.output.as_ref())
            .collect()
    }
    fn role(&self, id: &str) -> Use {
        cable::use_of(&self.config, id)
    }
    fn route(&mut self, id: &str, role: Use, cx: &mut Context<Self>) {
        self.edit(cx, |c| cable::assign(c, id, role));
    }
}

impl Host for Panel {
    fn audio_enabled(&self) -> bool {
        self.config.audio_enabled
    }
    fn toggle_audio(&mut self, cx: &mut Context<Self>) {
        Panel::toggle_audio(self, cx);
    }
    fn channels(&self) -> &Channels {
        &self.config.channels
    }
    fn edit_channels(&mut self, cx: &mut Context<Self>, change: impl FnOnce(&mut Channels)) {
        self.edit(cx, |config| change(&mut config.channels));
    }
    fn position(&self) -> Reading<(u8, u8)> {
        mix_position(&self.config, &self.state)
    }
    fn health(&self) -> &Health {
        &self.state.channels
    }
    fn programs(&self) -> &[String] {
        &self.state.programs
    }
    fn volume_review(&self) -> &ngine_core::audio_tools::VolumeReview {
        &self.state.volume_review
    }
    fn resolve_volume(&self, choice: ngine_core::audio_tools::VolumeChoice) {
        self.send(Command::ReviewVolume(choice));
    }
    fn import_source(&self) -> Option<&'static str> {
        Some("SteelSeries Sonar")
    }
    fn import(&self) {
        self.send(Command::ImportSonar);
    }
    fn refresh(&self) {
        self.with_engine(|link| link.send(Command::Refresh));
    }
    fn cable_site(&self) {
        self.with_engine(|_| link::open_page("https://vb-audio.com/Cable/"));
    }
}

/// Nie wyświetlamy wartości zastępczej silnika jako odczytu z urządzenia.
/// Przy braku raportu stacji czekamy, nawet jeśli silnik nie tłumi kanałów.
fn mix_position(config: &Config, state: &steelngine_core::State) -> Reading<(u8, u8)> {
    if !config.audio_enabled {
        return Err(Missing::Offline);
    }
    if config.channels.mix_source == ChatMixSource::Dial {
        if let Some(station) = &state.nova {
            if !station.dial_report {
                return Err(Missing::Waiting);
            }
        } else if !state
            .headset
            .as_ref()
            .is_some_and(|h| h.connected && h.dial.is_some())
        {
            return Err(Missing::Offline);
        }
    }
    Ok(config.chatmix(state.chatmix))
}

#[cfg(test)]
mod tests {
    use super::*;
    use steelngine_core::{State, nova::NovaState};

    #[test]
    fn balance_uses_config_levels_and_only_reports_a_measured_dial() {
        let mut config = Config {
            audio_enabled: true,
            ..Default::default()
        };
        let mut state = State {
            chatmix: (100, 100),
            ..Default::default()
        };
        config.channels.mix_source = ChatMixSource::Slider;
        for (balance, levels) in [
            (0, (100, 100)),
            (30, (70, 100)),
            (-70, (100, 30)),
            (100, (0, 100)),
        ] {
            config.channels.balance = balance;
            assert_eq!(mix_position(&config, &state), Ok(levels));
        }
        config.channels.mix_source = ChatMixSource::Dial;
        assert_eq!(mix_position(&config, &state), Err(Missing::Offline));
        state.nova = Some(NovaState::default());
        assert_eq!(mix_position(&config, &state), Err(Missing::Waiting));
        state.nova.as_mut().unwrap().dial_report = true;
        assert_eq!(mix_position(&config, &state), Ok((100, 100)));
        state.chatmix = (40, 100);
        assert_eq!(mix_position(&config, &state), Ok((40, 100)));
        config.audio_enabled = false;
        assert_eq!(mix_position(&config, &state), Err(Missing::Offline));
    }
}
