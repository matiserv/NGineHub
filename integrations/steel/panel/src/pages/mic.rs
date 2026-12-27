//! Adapter mikrofonu. Weryfikacja sterownika i polecenia pozostają po stronie integracji.
use crate::pages::program::{Plug, effect_command};
use crate::panel::Panel;
use ngine_ui::audio_tools::mic::Host;
pub use ngine_ui::audio_tools::mic::page;
use ngine_ui::panel::Context;
use steelngine_core::{Command, EffectState, Health, Sample, SampleKind, config::Mic};

impl Host for Panel {
    fn mic(&self) -> &Mic {
        &self.config.mic
    }
    fn edit_mic(&mut self, cx: &mut Context<Self>, change: impl FnOnce(&mut Mic)) {
        self.edit(cx, |c| change(&mut c.mic));
    }
    fn health(&self) -> &Health {
        &self.state.mic
    }
    fn has_push_to_talk(&self) -> bool {
        self.config.has_push_to_talk()
    }
    fn voice_state(&self) -> EffectState {
        self.state.voice
    }
    fn voice_effect(&self) -> Plug<Self::Action> {
        let input = self.config.mic.input.as_deref();
        Plug {
            id: "voice",
            title: ngine_core::t!("steel.mic.clean_mic"),
            about: ngine_core::t!("steel.mic.clean_mic_info"),
            enable: effect_command(
                &self.state.inputs,
                input,
                "--glos-wlacz",
                ngine_core::t!("steel.mic.choose"),
                ngine_core::t!("steel.mic.driver_effects"),
            ),
            price: ngine_core::t!("steel.mic.warning"),
            disable: "--glos-usun".into(),
            waiting: ngine_core::t!("steel.mic.waiting"),
            working: ngine_core::t!("steel.mic.activated"),
        }
    }
    fn denoiser(&self) -> &str {
        &self.state.denoiser
    }
    fn denoiser_error(&self) -> Option<&str> {
        self.state.denoiser_error.as_deref()
    }
    fn sample(&self) -> Sample {
        self.state.sample
    }
    fn record(&self) {
        self.send(Command::RecordSample);
    }
    fn play(&self, kind: SampleKind) {
        self.send(Command::PlaySample(kind));
    }
}
