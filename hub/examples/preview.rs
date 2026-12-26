//! Izolowany widok okna do testów układu GUI, bez obsługi urządzeń.
#![cfg_attr(windows, windows_subsystem = "windows")]
#[path = "support/device_demo.rs"]
mod device_demo;
#[path = "../src/home.rs"]
mod home;
#[cfg(windows)]
#[path = "../src/update.rs"]
mod live_update;
#[path = "../src/registry.rs"]
mod registry;
use gpui::{AnyView, App, Context, IntoElement, Render, Window, div, prelude::*};
use ngine_ui::{DetectedDevice, DeviceKind, Integration, Navigation};

#[cfg(windows)]
fn panels() -> bool {
    cfg!(debug_assertions) && std::env::args().any(|arg| arg == "--panels")
}

// W tej sesji również przyciski na ekranie głównym działają offline.
#[cfg(windows)]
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

// --layout --desk-demo lub --rgb --desk-demo [--image-demo] [--en].
// Dane i zmiany w katalogu testowym.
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
    let mut profile = SyncProfile {
        mode: SyncMode::Rainbow,
        pc: true,
        ..Default::default()
    };
    if std::env::args().any(|arg| arg == "--image-demo") {
        use ngine_core::desk::media::{Clip, HEIGHT, ImageFrame, WIDTH};
        // Przykładowa klatka bez czytania pulpitu i zdjęć użytkownika.
        let mut pixels = Vec::with_capacity(WIDTH * HEIGHT * 4);
        for y in 0..HEIGHT {
            for x in 0..WIDTH {
                let t = (x + y) as f32 / (WIDTH + HEIGHT - 2) as f32;
                pixels.extend([255, (180. - 150. * t) as u8, (255. * t.powi(2)) as u8, 255]);
            }
        }
        let mut clip = Clip::default();
        clip.push(1000, ImageFrame::from_rgba(pixels).unwrap())
            .unwrap();
        profile.mode = SyncMode::Image;
        profile.image_id = 1;
        // apply zapisuje klatki tylko dla włączonego profilu. Wyłącz go
        // przed utworzeniem okna, tak jak w zwykłym podglądzie tęczy.
        profile.enabled = true;
        profile.apply(Some(&clip), None).unwrap();
        profile.enabled = false;
    }
    profile.save().unwrap();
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
    if std::env::args().nth(1).as_deref() == Some("--hotplug") && !cx.has_global::<Opened>() {
        cx.set_global(Opened);
        nav.device(DeviceKind::Keyboard, None);
    }
    // --panels --open: od razu panel SteelNgine z danymi w pamięci.
    #[cfg(windows)]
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
        std::env::set_var("XDG_CONFIG_HOME", folder.path());
        std::env::set_var("XDG_DATA_HOME", folder.path());
    }
    let mut entries: Vec<_> = registry::INTEGRATIONS.iter().copied().map(sample).collect();
    let index = |id| {
        registry::INTEGRATIONS
            .iter()
            .position(|e| e.id == id)
            .unwrap()
    };
    let nubi = index("nubi");
    let desk = std::env::args().any(|arg| arg == "--desk-demo");
    if desk {
        demo_desk();
    }
    if std::env::args().nth(1).as_deref() == Some("--profiles") {
        entries[index("razer")].mount = |tab, _, cx| {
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
            // Sam edytor z fikcyjnym urządzeniem działa również w podglądzie
            // linuksowym. Nie uruchamiamy obsługi przypisań klawiszy.
            const DEMO: Integration = Integration {
                input_profiles: true,
                ..razer::INTEGRATION
            };
            let view = ngine_ui::bindings::mount(&DEMO, kind, None, cx).unwrap();
            cx.new(|_| Demo(view)).into()
        };
    }
    if std::env::args().nth(1).as_deref() == Some("--profiles") {
        for entry in &mut entries {
            entry.detect = |_| Vec::new();
        }
    } else if desk || std::env::args().any(|arg| arg == "--twins") {
        for entry in &mut entries {
            entry.detect = |_| Vec::new();
        }
        let mice = entries
            .iter_mut()
            .find(|e| e.devices.contains(&DeviceKind::Mouse))
            .unwrap();
        mice.detect = |_| {
            ["left", "right"]
                .map(|id| DetectedDevice {
                    kind: DeviceKind::Mouse,
                    name: "Rival 5".into(),
                    shared_rgb: true,
                    instance: Some(id.into()),
                })
                .into()
        };
    }
    // Pierwszy skan bez urządzenia. Każde F5 symuluje podłączenie lub
    // odłączenie tej samej klawiatury, przez zwykły mechanizm Inventory.
    if std::env::args().nth(1).as_deref() == Some("--hotplug") {
        use std::sync::atomic::{AtomicBool, Ordering};
        static CONNECTED: AtomicBool = AtomicBool::new(true);
        for entry in &mut entries {
            entry.detect = |_| Vec::new();
        }
        entries[nubi].detect = |_| {
            if CONNECTED.fetch_xor(true, Ordering::SeqCst) {
                Vec::new()
            } else {
                device_demo::detected(device_demo::KEYBOARD)
            }
        };
        entries[nubi].mount = |tab, _, cx| {
            ngine_ui::device_panel::mount(
                &nubi::INTEGRATION,
                || {
                    if CONNECTED.load(Ordering::SeqCst) {
                        device_demo::connected(device_demo::KEYBOARD)
                    } else {
                        Vec::new()
                    }
                },
                tab,
                cx,
            )
        };
    }
    if std::env::args().nth(1).as_deref() == Some("--device") {
        for entry in &mut entries {
            entry.detect = |_| Vec::new();
        }
        entries[nubi].detect = |_| device_demo::detected(device_demo::KEYBOARD);
        entries[nubi].mount = |tab, _, cx| device_demo::mount(&nubi::INTEGRATION, tab, cx);
        // The default preview integration only advertises keyboards. Allow
        // mouse panel testing on hosts without the Windows LogiNGine engine.
        if std::env::args().any(|arg| arg == "--mouse") {
            entries[nubi].devices = &[DeviceKind::Mouse];
            entries[nubi].name = "Mouse demo";
            entries[nubi].rgb = None;
        }
        // Rysunki modeli należą do marki, więc G502 pokazuje się pod Logitech.
        #[cfg(windows)]
        if std::env::args().any(|arg| arg == "--logitech") {
            let i = index(lifengine::INTEGRATION.id);
            entries[i].detect = entries[nubi].detect;
            entries[i].mount = |tab, _, cx| device_demo::mount(&lifengine::INTEGRATION, tab, cx);
            entries[nubi].detect = |_| Vec::new();
        }
        if std::env::args().any(|arg| arg == "--gainward") {
            let i = index(gainward::INTEGRATION.id);
            entries[i].detect = entries[nubi].detect;
            entries[i].mount = |tab, _, cx| device_demo::mount(&gainward::INTEGRATION, tab, cx);
            entries[nubi].detect = |_| Vec::new();
        }
        #[cfg(windows)]
        if std::env::args().any(|arg| arg == "--hyperx") {
            let i = index(hyperngine::INTEGRATION.id);
            entries[i].detect = entries[nubi].detect;
            entries[i].mount = |tab, _, cx| device_demo::mount(&hyperngine::INTEGRATION, tab, cx);
            entries[nubi].detect = |_| Vec::new();
        }
    }
    #[cfg(all(windows, debug_assertions))]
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
    #[cfg(all(windows, debug_assertions))]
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
    ngine_ui::run(entries.leak(), Some(landing))
}
