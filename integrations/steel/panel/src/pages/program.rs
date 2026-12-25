//! Ustawienia samego programu.

use gpui::{AnyElement, IntoElement, ParentElement, Styled, div, rgb};
use steelngine_core::{Command, EffectState, catalog};

use crate::icons::Icon;
use crate::link::as_administrator;
use crate::panel::Panel;
use crate::widgets::*;

pub fn page(panel: &Panel, cx: &mut Cx) -> AnyElement {
    let autostart = panel.state.autostart;
    column()
        .gap_4()
        .child(heading(
            ngine_core::t!("steel.panel.app"),
            ngine_core::t!("steel.program.intro"),
        ))
        .child(
            card(ngine_core::t!("steel.program.engine"))
                .child(hint(ngine_core::t!("steel.program.background")))
                .child(switch(
                    "autostart",
                    ngine_core::t!("steel.program.startup"),
                    ngine_core::t!("steel.program.hidden"),
                    autostart,
                    cx,
                    move |panel, _| panel.send(Command::Autostart(!autostart)),
                ))
                .child(div().flex().child(button(
                    "quit",
                    ngine_core::t!("steel.program.stop"),
                    true,
                    cx,
                    |panel, _| panel.send(Command::Quit),
                )))
                .child(hint(ngine_core::t!("steel.program.restore"))),
        )
        .child(devices(panel, cx))
        .child(effect(panel, cx))
        .child(
            card("SteelSeries Sonar")
                .child(hint(ngine_core::t!("steel.program.sonar_info")))
                .child(div().flex().child(button(
                    "import",
                    ngine_core::t!("steel.program.import"),
                    true,
                    cx,
                    |panel, _| panel.send(Command::ImportSonar),
                ))),
        )
        .into_any_element()
}

/// Co jest podłączone i skąd wiemy, jak z tym rozmawiać.
fn devices(panel: &Panel, cx: &mut Cx) -> impl IntoElement + use<> {
    let state = &panel.state;
    let headset = state.nova.as_ref().map(|n| n.model);
    let headset = headset.or(state.headset.as_ref().map(|h| h.model));
    let line = |name: String, about: &'static str, color: u32| {
        row()
            .justify_between()
            .gap_4()
            .child(name)
            .child(div().text_sm().text_color(rgb(color)).child(about))
    };
    let mut known: Vec<u16> = Vec::new();
    for pid in [headset, state.mouse, state.keyboard, state.lamp]
        .into_iter()
        .flatten()
    {
        if !known.contains(&pid) {
            known.push(pid);
        }
    }
    let mut lines: Vec<_> = known
        .iter()
        .map(|pid| {
            let name = catalog::name(*pid)
                .unwrap_or(ngine_core::t!("steel.program.device"))
                .to_string();
            match catalog::is_verified(*pid) {
                true => line(name, ngine_core::t!("steel.program.tested"), VOICE),
                false => line(name, ngine_core::t!("steel.program.docs"), WARNING),
            }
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

/// Korektor wewnątrz silnika dźwięku Windows.
fn effect(panel: &Panel, cx: &mut Cx) -> impl IntoElement + use<> {
    let output = panel.config.channels.output.as_ref();
    let plug = Plug {
        id: "effect",
        title: ngine_core::t!("steel.program.separate"),
        about: ngine_core::t!("steel.program.separate_info"),
        enable: output.map(|id| format!("--efekt-wlacz {id}")),
        missing: ngine_core::t!("steel.program.choose"),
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
    /// Polecenie włączenia albo `None`, gdy nie wybrano urządzenia.
    pub enable: Option<String>,
    pub missing: &'static str,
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
            move |_, _| as_administrator(disable),
        );
        let body = card(self.title).child(hint(self.about));
        match (state, self.enable) {
            (EffectState::Absent, None) => body.child(warning(self.missing)),
            (EffectState::Absent, Some(_)) if !effect_available() => {
                body.child(warning(ngine_core::t!("steel.program.missing_dll")))
            }
            (EffectState::Absent, Some(command)) => body
                .child(hint(self.price))
                .child(hint(ngine_core::t!("steel.program.account")))
                .child(div().flex().child(primary(
                    format!("{}-on", self.id),
                    Icon::Bolt,
                    ngine_core::t!("steel.program.enable"),
                    cx,
                    move |_, _| as_administrator(&command),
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
