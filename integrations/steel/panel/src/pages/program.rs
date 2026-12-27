//! Katalog urządzeń i polecenia sterownika dla wspólnej strony ustawień.
use crate::link::as_administrator;
use crate::panel::Panel;
use ngine_ui::catalogue::Support;
use ngine_ui::equalizer::EffectHost;
pub(super) use ngine_ui::equalizer::Plug;
pub use ngine_ui::integration_settings::page;
use ngine_ui::integration_settings::{Host, Power};
use ngine_ui::panel::Context;
use steelngine_core::{Command, Device, State, catalog};

impl Power for Panel {
    fn sleep(&self) -> u16 {
        self.config.lights_sleep
    }
    fn set_sleep(&mut self, minutes: u16, cx: &mut Context<Self>) {
        self.edit(cx, |c| c.lights_sleep = minutes);
    }
}

impl Host for Panel {
    fn name(&self) -> &'static str {
        crate::INTEGRATION.name
    }
    fn quit(&self) {
        self.send(Command::Quit);
    }
    fn trusted(&self) -> bool {
        self.config.trust_models
    }
    fn toggle_trust(&mut self, cx: &mut Context<Self>) {
        self.edit(cx, |c| c.trust_models = !c.trust_models);
    }
    fn devices(&self) -> Vec<(String, Support)> {
        let mut devices: Vec<_> = attached(&self.state)
            .into_iter()
            .map(|(pid, name)| {
                (
                    name,
                    if catalog::is_verified(pid) {
                        Support::Checked
                    } else {
                        Support::Expected
                    },
                )
            })
            .collect();
        devices.extend(self.state.unknown.iter().map(|(pid, name)| {
            let name = if name.is_empty() {
                ngine_core::t!("steel.program.device")
            } else {
                name
            };
            (format!("{name} (1038:{pid:04X})"), Support::Recognised)
        }));
        devices
    }
    fn supported(&self) -> String {
        catalog::groups()
            .map(|(kind, names)| format!("{} {}", kind.to_lowercase(), names.len()))
            .join(", ")
    }
}

fn attached(state: &State) -> Vec<(u16, String)> {
    let mut result = Vec::new();
    // Odczyt stanu i oświetlenie mogą zgłaszać te same słuchawki.
    for pid in [
        state.nova.as_ref().map(|n| n.model),
        state.headset.as_ref().map(|h| h.model),
        state.headset_lamp,
        state.keyboard,
        state.lamp,
        state.mouse.filter(|_| state.mice.is_empty()),
    ]
    .into_iter()
    .flatten()
    {
        if !result.iter().any(|(id, _)| *id == pid) {
            let name = catalog::name(pid).unwrap_or(ngine_core::t!("steel.program.device"));
            result.push((pid, name.to_owned()));
        }
    }
    result.extend(
        super::mouse::named(&state.mice)
            .into_iter()
            .map(|(m, name)| (m.pid, name)),
    );
    result
}

/// Identyfikator z konfiguracji musi nadal należeć do dostępnego urządzenia.
/// Przy blokadzie sterownika nie pokazujemy przycisku uruchamiającego UAC.
pub(super) fn effect_command(
    devices: &[Device],
    selected: Option<&str>,
    action: &str,
    missing: &'static str,
    conflict: &'static str,
) -> Result<String, &'static str> {
    let device = devices
        .iter()
        .find(|d| Some(d.id.as_str()) == selected)
        .ok_or(missing)?;
    if device.driver_effects {
        return Err(conflict);
    }
    Ok(format!("{action} {}", device.id))
}

/// Korektor wewnątrz silnika dźwięku Windows.
pub(super) fn effect(panel: &Panel) -> Plug<String> {
    let output = panel.config.channels.output.as_deref();
    Plug {
        id: "effect",
        title: ngine_core::t!("steel.program.separate"),
        about: ngine_core::t!("steel.program.separate_info"),
        enable: effect_command(
            &panel.state.outputs,
            output,
            "--efekt-wlacz",
            ngine_core::t!("steel.program.choose"),
            ngine_core::t!("steel.program.driver_effects"),
        ),
        price: ngine_core::t!("steel.program.warning"),
        disable: "--efekt-usun".into(),
        waiting: ngine_core::t!("steel.program.waiting"),
        working: ngine_core::t!("steel.program.running"),
    }
}

impl EffectHost for Panel {
    type Action = String;

    fn effect_available() -> bool {
        effect_available()
    }

    fn configure(&self, action: &Self::Action) {
        self.with_engine(|_| as_administrator(action));
    }
}

fn effect_available() -> bool {
    static AVAILABLE: std::sync::OnceLock<bool> = std::sync::OnceLock::new();
    *AVAILABLE.get_or_init(|| {
        std::env::current_exe().is_ok_and(|exe| {
            ngine_core::install_file::verified(
                &exe.with_file_name("steelngine_effect.dll"),
                option_env!("NGINE_EFFECT_SHA256"),
            )
            .is_ok()
                && ngine_core::install_file::verified(
                    &exe.with_file_name("audiongine-engine.exe"),
                    option_env!("NGINE_AUDIO_SHA256"),
                )
                .is_ok()
        })
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use steelngine_core::{ConnectedMouse, family::HeadsetState, mice::RIVAL_5, nova};

    #[test]
    fn only_a_present_compatible_endpoint_can_start_effect_setup() {
        let endpoint = |id: &str, driver_effects| Device {
            id: id.into(),
            name: "USB Audio".into(),
            is_virtual: false,
            driver_effects,
        };
        let devices = [endpoint("one", true), endpoint("two", false)];
        for action in ["--efekt-wlacz", "--glos-wlacz"] {
            let command = |id| effect_command(&devices, id, action, "missing", "driver");
            assert_eq!(command(None), Err("missing"));
            assert_eq!(command(Some("gone")), Err("missing"));
            assert_eq!(command(Some("one")), Err("driver"));
            assert_eq!(command(Some("two")), Ok(format!("{action} two")));
        }
    }

    #[test]
    fn support_list_keeps_instances_and_combines_only_the_same_headset() {
        let mouse = |id: &str, session| ConnectedMouse {
            pid: RIVAL_5,
            instance: id.into(),
            session,
            battery: None,
        };
        let state = State {
            mouse: Some(RIVAL_5),
            mice: vec![mouse("b", 1), mouse("a", 2)],
            nova: Some(nova::NovaState {
                model: nova::WIRELESS,
                ..Default::default()
            }),
            headset: Some(HeadsetState {
                model: 0x1250,
                ..Default::default()
            }),
            headset_lamp: Some(0x1250),
            lamp: Some(0x150a),
            ..Default::default()
        };
        let devices = attached(&state);
        assert_eq!(devices.len(), 5);
        assert_eq!(devices[0].0, nova::WIRELESS);
        assert_eq!(devices[1].0, 0x1250);
        assert_eq!(devices[2].0, 0x150a);
        assert_eq!(devices[3].1, "Rival 5 #1");
        assert_eq!(devices[4].1, "Rival 5 #2");
        let names = super::super::mouse::named(&state.mice);
        assert_eq!(names[0].0.instance, "a");
        assert_eq!(names[1].0.instance, "b");
    }
}
