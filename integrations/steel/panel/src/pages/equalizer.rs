//! Software EQ settings and the audio engine's frequency response.
use crate::panel::Panel;
use ngine_core::{
    device::Error,
    equalizer::{EffectState, Equalizer},
};
use ngine_ui::equalizer::{Host, Plug};
pub use ngine_ui::equalizer::{Target, page};
use ngine_ui::panel::Context;
use steelngine_core::eq;

impl Host for Panel {
    fn target(&self) -> Target {
        self.target
    }

    fn select_target(&mut self, target: Target) {
        self.target = target;
    }

    fn band(&self) -> usize {
        self.band
    }

    fn select_band(&mut self, index: usize) {
        self.band = index;
    }

    fn eq(&self, target: Target) -> &Equalizer {
        match target {
            Target::Game => &self.config.channels.game.eq,
            Target::Chat => &self.config.channels.chat.eq,
            Target::Mic => &self.config.mic.eq,
        }
    }

    fn edit_eq(
        &mut self,
        cx: &mut Context<Self>,
        target: Target,
        edit: impl FnOnce(&mut Equalizer),
    ) {
        self.edit(cx, |c| {
            edit(match target {
                Target::Game => &mut c.channels.game.eq,
                Target::Chat => &mut c.channels.chat.eq,
                Target::Mic => &mut c.mic.eq,
            })
        });
    }

    fn presets(&self) -> &[Equalizer] {
        &self.config.presets
    }

    fn edit_presets(&mut self, cx: &mut Context<Self>, edit: impl FnOnce(&mut Vec<Equalizer>)) {
        self.edit(cx, |c| edit(&mut c.presets));
    }

    fn builtins() -> Vec<Equalizer> {
        eq::ready_made()
    }

    fn export(eq: &Equalizer) -> String {
        eq::to_text(eq)
    }

    fn import(text: &str) -> Option<Equalizer> {
        eq::from_text(text)
    }

    fn response(eq: &Equalizer, frequencies: impl Iterator<Item = f32>) -> Vec<f32> {
        eq::response(eq, frequencies)
    }

    fn spectrum(&self) -> &[u8] {
        &self.live.spectrum
    }

    fn direct(&self, target: Target) -> bool {
        match target {
            Target::Game => self.config.channels.game.device.is_none(),
            Target::Chat => self.config.channels.chat.device.is_none(),
            Target::Mic => false,
        }
    }

    fn effect(&self) -> (EffectState, Plug<Self::Action>) {
        (self.state.effect, super::program::effect(self))
    }

    fn can_transfer(&self) -> bool {
        self.state
            .nova
            .as_ref()
            .is_some_and(|n| self.shows_headset(n.model))
    }

    fn transfer(&mut self, eq: &Equalizer, cx: &mut Context<Self>) {
        self.transfer_equaliser(eq::for_station(eq), cx);
    }

    fn transferred(&self) -> Option<Result<(), Error>> {
        self.transferred
    }
}
