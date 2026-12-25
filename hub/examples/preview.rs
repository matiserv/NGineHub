//! Izolowany widok okna do testów układu GUI na Windows, bez obsługi urządzeń.
#![windows_subsystem = "windows"]
#[path = "../src/home.rs"]
mod home;
#[path = "../src/update.rs"]
mod update;
use gpui::{AnyView, App, Context, IntoElement, Render, Window, div, prelude::*};
use ngine_ui::{DetectedDevice, DeviceKind, Integration, Navigation};

struct Selection(String);
impl Render for Selection {
    fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        div().p_6().child(self.0.clone())
    }
}
fn page(tab: Option<&str>, _: Navigation, cx: &mut App) -> AnyView {
    use gpui::AppContext;
    let message = format!(
        "{} · {}",
        tab.unwrap_or_default(),
        ngine_ui::selected_device(cx).unwrap_or_default()
    );
    cx.new(|_| Selection(message)).into()
}
fn sample(entry: Integration) -> Integration {
    Integration {
        isolated: || true,
        background: None,
        startup: None,
        mount: page,
        ..entry
    }
}

fn main() -> std::process::ExitCode {
    // Wszystkie pliki próbne trafiają do target, a zmiany autostartu są wyłączone.
    let folder = tempfile::Builder::new()
        .prefix("test-")
        .tempdir_in(std::env::current_dir().unwrap().join("target"))
        .unwrap();
    unsafe {
        std::env::set_var("LOCALAPPDATA", folder.path());
    }
    let mut entries = [
        steelngine::INTEGRATION,
        hyperngine::INTEGRATION,
        lifengine::INTEGRATION,
        gigabyte::INTEGRATION,
        gainward::INTEGRATION,
    ]
    .map(sample);
    if std::env::args().any(|arg| arg == "--twins") {
        entries[0].detect = |_| {
            ["left", "right"]
                .map(|id| DetectedDevice {
                    kind: DeviceKind::Mouse,
                    name: "Rival 5".into(),
                    shared_rgb: true,
                    instance: Some(id.into()),
                })
                .into()
        };
        for entry in &mut entries[1..] {
            entry.detect = |_| Vec::new();
        }
    }
    ngine_ui::run(Box::leak(Box::new(entries)), Some(home::mount))
}
