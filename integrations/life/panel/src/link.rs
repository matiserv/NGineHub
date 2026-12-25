const ENGINE: &str = "lifengine-engine.exe";

pub fn start_engine() {
    ngine_ui::link::start_engine(ENGINE);
}

pub fn ensure_engine() -> bool {
    ngine_ui::link::ensure_engine_with(lifengine_core::ipc::connect, ENGINE, &[])
}

/// Profil jest już zapisany przez hub. Działający silnik sam go odczyta,
/// a nowy proces wystartuje bez kierownicy i profili gier.
pub fn ensure_lights() -> bool {
    ngine_ui::link::ensure_engine_with(lifengine_core::ipc::connect, ENGINE, &["--rgb-only"])
}
