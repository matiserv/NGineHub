//! Report the active engine state, never a profile inferred by the overlay.
use super::{App, ChatMixSource, Config, Scene, State};
use ngine_core::audio_tools::Health;
use ngine_core::chatmix;
use ngine_core::osd_sources::{Engine, Publisher};
use std::collections::BTreeMap;

pub(super) fn publisher() -> Publisher {
    if steelngine_core::ipc::is_apart() {
        return Publisher::default();
    }
    Publisher::new(if crate::audio() {
        Engine::Audio
    } else {
        Engine::Headset
    })
}

impl App {
    pub(super) fn publish_profile(&mut self) {
        self.osd.profile(active(
            &self.config,
            &self.state,
            &self.scene,
            &self.mouse_sent,
            crate::audio(),
        ));
    }

    pub(super) fn publish_sound(&mut self) {
        if crate::audio() {
            let mic = audio_mic(
                &self.config,
                &self.state,
                self.software_muted(),
                self.confirmed_mute(),
            );
            self.osd.sound(mic, mix(&self.config, &self.state));
        } else if self.state.nova != self.sent.nova || self.state.headset != self.sent.headset {
            self.osd
                .microphones("steelngine", headset_mics(&self.state));
        } else {
            self.osd.refresh();
        }
    }
}

fn active<'a>(
    config: &'a Config,
    state: &State,
    scene: &Scene,
    applied: &BTreeMap<u64, Vec<u16>>,
    audio: bool,
) -> Option<(&'a str, &'static str, &'a str)> {
    let profile = config.profile_for(state.game.as_deref())?;
    let exe = profile.exe.as_str();
    if audio {
        let eq = profile.game_eq.as_ref()?;
        return (config.audio_enabled && state.channels == Health::Running).then_some((
            exe,
            "AudioNGine",
            if eq.name.is_empty() { exe } else { &eq.name },
        ));
    }
    let macros = profile.macros_off && !config.macros.is_empty();
    let light = scene.lights.iter().any(|l| l.game.is_some());
    // A queued or disconnected mouse is not yet a running profile.
    let mouse = state.mice.iter().any(|m| {
        if !config
            .mouse_for(&m.instance)
            .is_some_and(|s| s.has_known_dpi())
        {
            return false;
        }
        let primary = config.mouse_instance.as_ref() == Some(&m.instance);
        profile
            .other_dpi
            .get(&m.instance)
            .or_else(|| profile.dpi.as_ref().filter(|_| primary))
            .is_some_and(|wanted| applied.get(&m.session) == Some(wanted))
    });
    (macros || light || mouse).then_some((exe, "SteelNGine", exe))
}

fn headset_mics(state: &State) -> impl Iterator<Item = (&str, &str, Option<bool>)> {
    let station = state.nova.as_ref().filter(|s| s.connected).and_then(|s| {
        Some((
            s.instance.as_deref()?,
            steelngine_core::nova::name(s.model).unwrap_or("Arctis Nova"),
            s.mic_reported.then_some(s.mic_muted),
        ))
    });
    let headset = state
        .headset
        .as_ref()
        .filter(|s| s.connected)
        .and_then(|s| {
            Some((
                s.instance.as_deref()?,
                steelngine_core::headsets::find(s.model).map_or("Arctis", |m| m.name),
                s.muted,
            ))
        });
    station.into_iter().chain(headset)
}

fn audio_mic(config: &Config, state: &State, muted: bool, confirmed: bool) -> Option<bool> {
    if !config.audio_enabled || config.mic.input.is_none() {
        return None;
    }
    // A failed endpoint mute must not be reported as either success or
    // a known open microphone. PTT uses this same confirmed state.
    if muted && !confirmed {
        return None;
    }
    let endpoint_confirmed = muted && confirmed && config.mic.output.is_none();
    (endpoint_confirmed || state.mic == Health::Running).then_some(muted)
}

fn mix(config: &Config, state: &State) -> Option<chatmix::State> {
    if !config.audio_enabled {
        return None;
    }
    let source = match config.channels.mix_source {
        ChatMixSource::Slider => chatmix::Source::Slider,
        ChatMixSource::Dial => {
            // A missing receiver leaves an internal fallback (100, 100).
            // It is not a measurement of a centred dial.
            if !state.nova.as_ref().map_or_else(
                || {
                    state
                        .headset
                        .as_ref()
                        .is_some_and(|h| h.connected && h.dial.is_some())
                },
                |n| n.connected && n.dial_report,
            ) {
                return None;
            }
            chatmix::Source::Dial
        }
    };
    // The applied pair includes temporary adjustments from other clients.
    let (game, chat) = state.chatmix;
    Some(chatmix::State {
        audio_enabled: true,
        source,
        balance: i16::from(chat) - i16::from(game),
        game,
        chat,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use steelngine_core::{config::GameProfile, family::HeadsetState, nova::NovaState};

    #[test]
    fn dial_disconnect_and_disabled_audio_are_not_centre() {
        let mut config = Config::default();
        config.channels.mix_source = ChatMixSource::Dial;
        let mut state = State {
            chatmix: (100, 100),
            nova: Some(NovaState {
                connected: true,
                ..Default::default()
            }),
            ..Default::default()
        };
        assert_eq!(mix(&config, &state), None);
        state.nova.as_mut().unwrap().dial_report = true;
        assert_eq!(mix(&config, &state).unwrap().balance, 0);
        for value in [-100, -45, 0, 25, 100] {
            state.chatmix = ((100 - value.max(0)) as u8, (100 + value.min(0)) as u8);
            let actual = mix(&config, &state).unwrap();
            assert_eq!(actual.source, chatmix::Source::Dial);
            assert_eq!(actual.balance, value);
        }
        state.nova.as_mut().unwrap().connected = false;
        assert!(mix(&config, &state).is_none());
        config.channels.mix_source = ChatMixSource::Slider;
        // A temporary value sent by a client takes precedence over saved balance.
        config.channels.balance = 12;
        state.chatmix = (100, 94);
        let actual = mix(&config, &state).unwrap();
        assert_eq!(actual.source, chatmix::Source::Slider);
        assert_eq!(actual.balance, -6);
        config.audio_enabled = false;
        assert!(mix(&config, &state).is_none());
    }

    #[test]
    fn mute_is_separate_for_audio_and_the_connected_headset() {
        let mut config = Config::default();
        config.mic.input = Some("input".into());
        let mut state = State {
            headset: Some(HeadsetState {
                instance: Some("left".into()),
                connected: true,
                ..Default::default()
            }),
            ..Default::default()
        };
        assert_eq!(headset_mics(&state).next().unwrap().2, None);
        assert_eq!(audio_mic(&config, &state, false, false), None);
        state.headset.as_mut().unwrap().muted = Some(true);
        state.mic = Health::Running;
        assert_eq!(headset_mics(&state).next().unwrap().2, Some(true));
        assert_eq!(audio_mic(&config, &state, false, false), Some(false));
        assert_eq!(audio_mic(&config, &state, true, false), None);
        assert_eq!(audio_mic(&config, &state, true, true), Some(true));
        state.headset.as_mut().unwrap().connected = false;
        config.audio_enabled = false;
        assert!(headset_mics(&state).next().is_none());
        assert_eq!(audio_mic(&config, &state, true, true), None);
    }

    #[test]
    fn mouse_profile_requires_the_dpi_receipt_from_this_connection() {
        let mut config = Config {
            mouse_instance: Some("left".into()),
            ..Default::default()
        };
        config.mouse.dpi_saved = true;
        config.profiles.push(GameProfile {
            exe: "orbit.exe".into(),
            on: true,
            dpi: Some(vec![1200]),
            ..Default::default()
        });
        let state = State {
            game: Some("orbit.exe".into()),
            mice: vec![steelngine_core::ConnectedMouse {
                session: 21,
                pid: steelngine_core::mice::RIVAL_5,
                instance: "left".into(),
                battery: None,
            }],
            ..Default::default()
        };
        let scene = super::super::scene(&config, &state);
        let confirmed =
            |received: &BTreeMap<_, _>| active(&config, &state, &scene, received, false).is_some();
        let mut receipts = BTreeMap::from([(20, vec![1200])]);
        assert!(!confirmed(&receipts));
        receipts.insert(21, vec![800]);
        assert!(!confirmed(&receipts));
        receipts.insert(21, vec![1200]);
        assert!(confirmed(&receipts));
    }

    #[test]
    fn profile_appears_only_with_the_running_module_and_matching_game() {
        let mut config = Config::default();
        config.profiles.push(GameProfile {
            exe: "Orbit.exe".into(),
            on: true,
            game_eq: Some(Default::default()),
            lighting: Some(Default::default()),
            ..Default::default()
        });
        let mut state = State {
            game: Some("ORBIT.exe".into()),
            ..Default::default()
        };
        let applied = BTreeMap::new();
        let selected = |state: &State, audio| {
            active(
                &config,
                state,
                &super::super::scene(&config, state),
                &applied,
                audio,
            )
        };
        assert_eq!(selected(&state, false), None);
        assert_eq!(selected(&state, true), None);
        state.channels = Health::Running;
        state.keyboard = Some(steelngine_core::keyboards::APEX_7_TKL);
        state.keyboard_id = Some("board".into());
        assert_eq!(selected(&state, true).unwrap().1, "AudioNGine");
        assert_eq!(selected(&state, false).unwrap().1, "SteelNGine");
        state.game = Some("launch.exe".into());
        assert_eq!(selected(&state, true), None);
        assert_eq!(selected(&state, false), None);
    }
}
