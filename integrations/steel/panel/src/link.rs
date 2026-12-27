pub use ngine_ui::link::open_https as open_page;
pub fn as_administrator(arguments: &str) {
    ngine_ui::link::run_audio_setup(arguments, |file| {
        ngine_core::install_file::verified(file, option_env!("NGINE_AUDIO_SHA256"))
            .inspect_err(|err| ngine_core::trace::error("AudioNGine package integrity", err))
    })
}

pub fn start_engine() {
    ngine_ui::link::start_engine_with("steelngine-engine.exe", &["--panel"]);
}

pub fn start_audio() {
    ngine_ui::link::start_engine("audiongine-engine.exe");
}
