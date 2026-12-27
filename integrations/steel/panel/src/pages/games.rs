//! Adapter ustawień gier, myszy i GameSense.
use crate::panel::Panel;
pub use ngine_ui::game_editor::page;
use ngine_ui::{
    DeviceKind,
    game_editor::{Host, Mouse},
    lighting::Samples,
    panel::Context,
};
use steelngine_core::config::{Equalizer, GameProfile};

impl Host for Panel {
    fn profiles(&self) -> &[GameProfile] {
        &self.config.profiles
    }
    fn edit_profiles(
        &mut self,
        cx: &mut Context<Self>,
        change: impl FnOnce(&mut Vec<GameProfile>),
    ) {
        self.edit(cx, |c| change(&mut c.profiles))
    }
    fn audio(&self) -> bool {
        self.is_audio()
    }
    fn game_eq(&self) -> &Equalizer {
        &self.config.channels.game.eq
    }
    fn samples(&self) -> &Samples {
        &self.samples
    }
    fn has_mouse(&self) -> bool {
        self.device() != Some(DeviceKind::Keyboard)
    }
    fn mouse_dpi(&self) -> u16 {
        self.config.mouse.dpi.first().copied().unwrap_or(800)
    }
    fn known_dpi(&self) -> bool {
        self.config.mouse.has_known_dpi()
    }
    fn mouse(&self) -> Mouse {
        super::mouse::selection(self)
    }
    fn select_mouse(&mut self, id: &str, cx: &mut Context<Self>) {
        self.pick_mouse(id, cx);
    }
    fn events(&self) -> bool {
        self.config.gamesense
    }
    fn toggle_events(&mut self, cx: &mut Context<Self>) {
        self.edit(cx, |c| c.gamesense = !c.gamesense)
    }
    fn events_error(&self) -> Option<&str> {
        self.state.gamesense_error.as_deref()
    }
    fn event_sources(&self) -> &[String] {
        &self.state.gamesense_games
    }
    fn recent(&self) -> &[String] {
        &self.state.recent
    }
    fn active(&self) -> Option<&str> {
        self.state.game.as_deref()
    }
}
