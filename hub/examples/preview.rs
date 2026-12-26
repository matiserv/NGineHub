//! Izolowany widok okna do testów układu GUI na Windows, bez obsługi urządzeń.
#![windows_subsystem = "windows"]
#[path = "support/device_demo.rs"]
mod device_demo;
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
        // Prawdziwe zakładki połączyłyby się z silnikiem użytkownika.
        sound: None,
        settings: None,
        // Baterie też czyta się z prawdziwych urządzeń.
        batteries: None,
        mount: page,
        ..entry
    }
}

// --layout --desk-demo lub --rgb --desk-demo [--en]. Dane i zmiany w katalogu testowym.
fn demo_desk() {
    use ngine_core::{
        desk::{SyncMode, SyncProfile},
        i18n::{Language, set_language},
        layout::{Element, Layout},
    };
    let lang = if std::env::args().any(|arg| arg == "--en") {
        Language::En
    } else {
        Language::Pl
    };
    set_language(lang).unwrap();
    let mut layout = Layout::default();
    layout.assign(Element::Mouse, "left", "Rival 5 #1");
    layout.assign(Element::Mouse, "right", "Rival 5 #2");
    let mice: Vec<_> = layout.slots(Element::Mouse).collect();
    layout.move_to(mice[0], 10.5, 28.5);
    layout.move_to(mice[1], 39.5, 28.5);
    layout.set_visible(Element::Strip, true);
    layout.set_visible(Element::Ram, true);
    layout.save().unwrap();
    SyncProfile {
        mode: SyncMode::Rainbow,
        pc: true,
        ..Default::default()
    }
    .save()
    .unwrap();
}

fn landing(nav: Navigation, cx: &mut App) -> AnyView {
    struct Opened;
    impl gpui::Global for Opened {}
    if std::env::args().nth(1).as_deref() == Some("--rgb") && !cx.has_global::<Opened>() {
        cx.set_global(Opened);
        nav.shared_rgb();
    }
    if std::env::args().nth(1).as_deref() == Some("--profiles") && !cx.has_global::<Opened>() {
        cx.set_global(Opened);
        let kind = if std::env::args().any(|arg| arg == "--keyboard") {
            DeviceKind::Keyboard
        } else {
            DeviceKind::Mouse
        };
        nav.device(kind, Some("razer"));
    }
    if std::env::args().nth(1).as_deref() == Some("--device") && !cx.has_global::<Opened>() {
        cx.set_global(Opened);
        nav.device(DeviceKind::Keyboard, Some("nubi"));
    }
    // --panels --open: od razu panel SteelNgine z danymi w pamięci.
    if panels() && std::env::args().any(|arg| arg == "--open") && !cx.has_global::<Opened>() {
        cx.set_global(Opened);
        nav.device(DeviceKind::Keyboard, Some("steelngine"));
    }
    home::mount(nav, cx)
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
        nubi::INTEGRATION,
        dark::INTEGRATION,
        genesis::INTEGRATION,
        asus::INTEGRATION,
        corsair::INTEGRATION,
        network::INTEGRATION,
        wooting::INTEGRATION,
        via::INTEGRATION,
        roccat::INTEGRATION,
        endorfy::INTEGRATION,
        coolermaster::INTEGRATION,
        msi::INTEGRATION,
        aim::INTEGRATION,
        ngine_ui::extensions::INTEGRATION,
    ]
    .map(sample);
    let desk = std::env::args().any(|arg| arg == "--desk-demo");
    if desk {
        demo_desk();
    }
    if std::env::args().nth(1).as_deref() == Some("--profiles") {
        entries[5].mount = |tab, _, cx| {
            use ngine_ui::widgets::{device_page, heading, panel_page};
            struct Demo(AnyView);
            impl Render for Demo {
                fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
                    let body = panel_page()
                        .child(heading("RazeNGine", (razer::INTEGRATION.description)()))
                        .child(self.0.clone());
                    device_page("profile-demo", body)
                }
            }
            let kind = tab.and_then(DeviceKind::from_id);
            let view = ngine_ui::bindings::mount(&razer::INTEGRATION, kind, None, cx).unwrap();
            cx.new(|_| Demo(view)).into()
        };
    }
    if std::env::args().nth(1).as_deref() == Some("--profiles") {
        for entry in &mut entries {
            entry.detect = |_| Vec::new();
        }
    } else if desk || std::env::args().any(|arg| arg == "--twins") {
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
    if std::env::args().nth(1).as_deref() == Some("--device") {
        for entry in &mut entries {
            entry.detect = |_| Vec::new();
        }
        entries[6].detect = |_| device_demo::detected(device_demo::KEYBOARD);
        entries[6].mount = |tab, _, cx| device_demo::mount(&nubi::INTEGRATION, tab, cx);
        // Rysunki modeli należą do marki, więc G502 pokazuje się pod Logitech.
        if std::env::args().any(|arg| arg == "--logitech") {
            entries[2].detect = entries[6].detect;
            entries[2].mount = |tab, _, cx| device_demo::mount(&lifengine::INTEGRATION, tab, cx);
            entries[2].isolated = || true;
            entries[6].detect = |_| Vec::new();
        }
        if std::env::args().any(|arg| arg == "--gainward") {
            entries[4].detect = entries[6].detect;
            entries[4].mount = |tab, _, cx| device_demo::mount(&gainward::INTEGRATION, tab, cx);
            entries[4].isolated = || true;
            entries[6].detect = |_| Vec::new();
        }
        if std::env::args().any(|arg| arg == "--hyperx") {
            entries[1].detect = entries[6].detect;
            entries[1].mount = |tab, _, cx| device_demo::mount(&hyperngine::INTEGRATION, tab, cx);
            entries[1].isolated = || true;
            entries[6].detect = |_| Vec::new();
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
        sdk.batteries = ngine_ui::extensions::INTEGRATION.batteries;
        let samples = [
            ("target/sdk", "sample-light"),
            ("target/sdk", "sample-mouse"),
            // Paczka bez programu niczego nie kompiluje.
            ("sdk", "sample-device"),
        ];
        for (from, sample) in samples {
            let source = std::path::Path::new(from).join(sample);
            let slot = folder.path().join("NGineHub/integrations").join(sample);
            std::fs::create_dir_all(&slot).unwrap();
            for file in std::fs::read_dir(source).unwrap().flatten() {
                std::fs::copy(file.path(), slot.join(file.file_name())).unwrap();
            }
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
        // Jak w programie: wspólna strona, a na niej zakładki marki.
        entries[0].sound = Some(steelngine::preview_sound);
        entries[0].settings = Some(steelngine::preview_settings);
        entries[0].batteries = Some(|_| Box::new(device_demo::batteries));
        entries[0].mount = |tab, _, cx| {
            let editors = steelngine::preview_editors(cx);
            ngine_ui::device_panel::mount_with(
                &steelngine::INTEGRATION,
                || device_demo::connected(device_demo::KEYBOARD),
                tab,
                editors,
                cx,
            )
        };
        entries[0].detect = |_| device_demo::detected(device_demo::KEYBOARD);
    }
    ngine_ui::run(Box::leak(Box::new(entries)), Some(landing))
}
