//! Izolowany widok okna do testów układu GUI na Windows, bez obsługi urządzeń.
#![windows_subsystem = "windows"]
#[path = "../src/home.rs"]
mod home;
#[path = "../src/update.rs"]
mod live_update;
use gpui::{AnyView, App, Context, IntoElement, Render, Window, div, prelude::*};
use ngine_ui::{DetectedDevice, DeviceKind, Integration, Navigation};

fn panels() -> bool {
    cfg!(debug_assertions) && std::env::args().any(|arg| arg == "--panels")
}

// W tej sesji również przyciski na ekranie głównym działają offline.
mod update {
    pub use super::live_update::{Error, Release, Status};

    pub fn check() -> Result<Status, Error> {
        if super::panels() {
            Ok(Status::Empty)
        } else {
            super::live_update::check()
        }
    }

    pub fn install(release: &Release) -> Result<(), Error> {
        if super::panels() {
            Err(Error::Other)
        } else {
            super::live_update::install(release)
        }
    }
}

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
        razer::INTEGRATION,
        ngine_ui::extensions::INTEGRATION,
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
    #[cfg(debug_assertions)]
    if std::env::args().nth(1).as_deref() == Some("--sdk") {
        for entry in &mut entries {
            entry.detect = |_| Vec::new();
        }
        let sdk = entries.last_mut().unwrap();
        sdk.detect = ngine_ui::extensions::INTEGRATION.detect;
        sdk.mount = ngine_ui::extensions::INTEGRATION.mount;
        let sample = std::path::Path::new("target/sdk/sample-light");
        let slot = folder.path().join("NGineHub/integrations/sample-light");
        std::fs::create_dir_all(&slot).unwrap();
        for name in ["integration.json", "provider.exe"] {
            std::fs::copy(sample.join(name), slot.join(name)).unwrap();
        }
    }
    #[cfg(debug_assertions)]
    if panels() {
        // Nie przekazuj poleceń sterujących zwykłym hubem, np. --quit.
        if std::env::args().nth(1).as_deref() != Some("--panels") {
            return std::process::ExitCode::FAILURE;
        }
        for entry in &mut entries {
            entry.detect = |_| Vec::new();
            entry.rgb = None;
        }
        entries[0].mount = steelngine::preview;
        entries[0].devices = &[DeviceKind::Keyboard];
        entries[0].detect = |_| {
            vec![DetectedDevice {
                kind: DeviceKind::Keyboard,
                name: "Apex 7 TKL".into(),
                shared_rgb: true,
                instance: Some("preview-apex".into()),
            }]
        };
    }
    ngine_ui::run(Box::leak(Box::new(entries)), Some(home::mount))
}
