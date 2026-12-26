//! Ustawienia samego programu.

use gpui::{AnyElement, IntoElement, ParentElement, Styled, div, rgb};
use steelngine_core::{Command, Device, EffectState, State, catalog};

use crate::icons::Icon;
use crate::link::as_administrator;
use crate::panel::Panel;
use crate::widgets::*;

pub fn page(panel: &Panel, cx: &mut Cx) -> AnyElement {
    column()
        .gap_4()
        .child(heading("SteelNgine", ngine_core::t!("steel.program.intro")))
        .child(
            card(ngine_core::t!("steel.program.engine"))
                .child(hint(ngine_core::t!("steel.program.background")))
                .child(div().flex().child(button(
                    "quit",
                    ngine_core::t!("steel.program.stop"),
                    true,
                    cx,
                    |panel, _| panel.send(Command::Quit),
                )))
                .child(hint(ngine_core::t!("steel.program.restore"))),
        )
        .child(super::power::page(panel, cx))
        .child(devices(panel, cx))
        .into_any_element()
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

/// Co jest podłączone i skąd wiemy, jak z tym rozmawiać.
fn devices(panel: &Panel, cx: &mut Cx) -> impl IntoElement + use<> {
    let state = &panel.state;
    let line = |name: String, about: &'static str, color: u32| {
        row()
            .justify_between()
            .gap_4()
            .child(name)
            .child(div().text_sm().text_color(rgb(color)).child(about))
    };
    let mut lines: Vec<_> = attached(state)
        .into_iter()
        .map(|(pid, name)| match catalog::is_verified(pid) {
            true => line(name, ngine_core::t!("steel.program.tested"), VOICE),
            false => line(name, ngine_core::t!("steel.program.docs"), WARNING),
        })
        .collect();
    lines.extend(state.unknown.iter().map(|(pid, name)| {
        let name = if name.is_empty() {
            ngine_core::t!("steel.program.device")
        } else {
            name
        };
        line(
            format!("{name} (1038:{pid:04X})"),
            ngine_core::t!("steel.program.unsupported"),
            TEXT_FAINT,
        )
    }));
    let empty = lines
        .is_empty()
        .then(|| hint(ngine_core::t!("steel.program.missing")));
    let counts = catalog::groups()
        .map(|(kind, names)| format!("{} {}", kind.to_lowercase(), names.len()))
        .join(", ");
    card(ngine_core::t!("steel.panel.devices"))
        .children(empty)
        .children(lines)
        .child(switch(
            "trust-models",
            ngine_core::t!("steel.program.trust"),
            ngine_core::t!("steel.program.trust_info"),
            panel.config.trust_models,
            cx,
            |panel, cx| panel.edit(cx, |c| c.trust_models = !c.trust_models),
        ))
        .child(hint(ngine_core::t!("steel.program.known")))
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
pub(super) fn effect(panel: &Panel, cx: &mut Cx) -> impl IntoElement + use<> {
    let output = panel.config.channels.output.as_deref();
    let plug = Plug {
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
        disable: "--efekt-usun",
        waiting: ngine_core::t!("steel.program.waiting"),
        working: ngine_core::t!("steel.program.running"),
    };
    plug.show(panel.state.effect, cx)
}

/// Efekt wpinany w Windows: co robi, co zmienia i jak to cofnąć.
pub struct Plug {
    pub id: &'static str,
    pub title: &'static str,
    pub about: &'static str,
    /// Polecenie włączenia albo wyjaśnienie, dlaczego opcja jest niedostępna.
    pub enable: Result<String, &'static str>,
    pub price: &'static str,
    pub disable: &'static str,
    pub waiting: &'static str,
    pub working: &'static str,
}

impl Plug {
    pub fn show(self, state: EffectState, cx: &mut Cx) -> gpui::Div {
        let disable = self.disable;
        let off = format!("{}-off", self.id);
        let turn_off = button(
            off,
            ngine_core::t!("steel.program.disable"),
            true,
            cx,
            move |panel, _| panel.with_engine(|_| as_administrator(disable)),
        );
        let body = card(self.title).child(hint(self.about));
        match (state, self.enable) {
            (EffectState::Absent, Err(reason)) => body.child(warning(reason)),
            (EffectState::Absent, Ok(_)) if !effect_available() => {
                body.child(warning(ngine_core::t!("steel.program.missing_dll")))
            }
            (EffectState::Absent, Ok(command)) => body
                .child(hint(self.price))
                .child(hint(ngine_core::t!("steel.program.account")))
                .child(div().flex().child(primary(
                    format!("{}-on", self.id),
                    Icon::Bolt,
                    ngine_core::t!("steel.program.enable"),
                    cx,
                    move |panel, _| panel.with_engine(|_| as_administrator(&command)),
                ))),
            (EffectState::Waiting, _) => {
                body.child(self.waiting).child(div().flex().child(turn_off))
            }
            (EffectState::Working, _) => {
                body.child(self.working).child(div().flex().child(turn_off))
            }
            (EffectState::Refused, _) => body
                .child(warning(ngine_core::t!("steel.program.rejected")))
                .child(div().flex().child(turn_off)),
        }
    }
}

fn effect_available() -> bool {
    static AVAILABLE: std::sync::OnceLock<bool> = std::sync::OnceLock::new();
    *AVAILABLE.get_or_init(|| {
        std::env::current_exe()
            .is_ok_and(|exe| exe.with_file_name("steelngine_effect.dll").is_file())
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
