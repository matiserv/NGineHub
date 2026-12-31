//! Ustawienia integracji, zarządzanie energią i stan urządzeń.
use crate::{catalogue::Support, panel::Content, widgets::*};
use gpui::{Context, IntoElement, ParentElement, Styled, div, rgb};
use ngine_core::t;

pub trait Power: WidgetHost {
    fn sleep(&self) -> u16;
    fn set_sleep(&mut self, minutes: u16, cx: &mut Context<Self>);
}

pub trait Host: Power {
    fn name(&self) -> &'static str;
    fn quit(&self);
    fn trusted(&self) -> bool;
    fn toggle_trust(&mut self, cx: &mut Context<Self>);
    fn devices(&self) -> Vec<(String, Support)>;
    fn supported(&self) -> String;
}

pub fn page<P: Host>(panel: &P, cx: &mut Context<P>) -> Content {
    Content::new(
        column()
            .gap_4()
            .child(heading(panel.name(), ngine_core::t!("steel.program.intro")))
            .child(
                card(ngine_core::t!("steel.program.engine"))
                    .child(hint(ngine_core::t!("steel.program.background")))
                    .child(div().flex().child(button(
                        "quit",
                        ngine_core::t!("steel.program.stop"),
                        true,
                        cx,
                        |panel, _| panel.quit(),
                    )))
                    .child(hint(ngine_core::t!("steel.program.restore"))),
            )
            .child(power(panel, cx))
            .child(devices(panel, cx)),
    )
}

fn devices<P: Host>(panel: &P, cx: &mut Context<P>) -> impl IntoElement + use<P> {
    let lines: Vec<_> = panel
        .devices()
        .into_iter()
        .map(|(name, support)| {
            let (about, color) = match support {
                Support::Checked => (t!("steel.program.tested"), VOICE),
                Support::Expected => (t!("steel.program.docs"), WARNING),
                Support::Recognised => (t!("steel.program.unsupported"), TEXT_FAINT),
            };
            row()
                .justify_between()
                .flex_wrap()
                .gap_4()
                .child(name)
                .child(div().text_sm().text_color(rgb(color)).child(about))
        })
        .collect();
    let empty = lines.is_empty().then(|| hint(t!("steel.program.missing")));
    let counts = panel.supported();
    card(ngine_core::t!("steel.panel.devices"))
        .children(empty)
        .children(lines)
        .child(switch(
            "trust-models",
            ngine_core::t!("steel.program.trust"),
            ngine_core::t!("steel.program.trust_info"),
            panel.trusted(),
            cx,
            |panel, cx| panel.toggle_trust(cx),
        ))
        .child(hint(ngine_core::t!("steel.program.known")))
}

/// Najdłuższy czas na suwaku, w minutach.
const LONGEST: f32 = ngine_core::lights::MAX_IDLE_MINUTES as f32;

pub type IdleWrite = fn(u16, u16, &dyn Fn() -> bool) -> Result<(), ngine_core::device::Error>;

/// Persisted settings for a brand's lighting engine. Reading these must
/// never start the engine. A write only changes the indicated property.
pub struct IdleProvider {
    pub integration: &'static crate::Integration,
    pub read: fn() -> Option<u16>,
    pub write: IdleWrite,
}

static IDLE: std::sync::OnceLock<&'static [IdleProvider]> = std::sync::OnceLock::new();
pub fn register_idle(providers: &'static [IdleProvider]) {
    let _ = IDLE.set(providers);
}
#[cfg(windows)]
pub(crate) fn idle_providers() -> &'static [IdleProvider] {
    IDLE.get().copied().unwrap_or_default()
}

fn power<P: Power>(panel: &P, cx: &mut Context<P>) -> impl IntoElement + use<P> {
    let sleep = panel.sleep();
    let text = match sleep {
        0 => t!("steel.headset.never").into(),
        1 => t!("steel.headset.minute").into(),
        n => t!("steel.keyboard.minutes"),
    };
    card(t!("steel.keyboard.power"))
        .child(slider(
            "lights-sleep",
            t!("steel.keyboard.idle"),
            f32::from(sleep) / LONGEST,
            text,
            ACCENT,
            panel,
            cx,
            |panel, value, cx| {
                panel.set_sleep((value * LONGEST).round() as u16, cx);
            },
        ))
        .child(hint(t!("steel.keyboard.applies_to")))
}
