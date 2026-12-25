#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

fn main() -> std::process::ExitCode {
    ngine_ui::standalone(&hyperngine::INTEGRATION)
}
