//! Izolowany widok okna do testów układu GUI, bez obsługi urządzeń.
#![cfg_attr(windows, windows_subsystem = "windows")]
#[path = "support/device_demo.rs"]
mod device_demo;
#[path = "support/pad_demo.rs"]
mod pad_demo;
#[cfg(debug_assertions)]
#[path = "support/panel_demo.rs"]
mod panel_demo;
#[path = "../src/registry.rs"]
mod registry;
use ngine_ui::panel::{App, Global, PanelView};
use ngine_ui::{DetectedDevice, DeviceKind, Integration, Navigation};

const READ_ONLY: &[&str] = &[
    "--wheel",
    "--wheel-missing",
    "--wheel-stale",
    "--wheel-offline",
    "--network-error",
    "--network-search",
    "--network-pair",
    "--network-save",
    "--equalizer",
    "--mix",
    "--microphone",
];

#[cfg(windows)]
fn panels() -> bool {
    cfg!(debug_assertions) && std::env::args().any(|arg| arg == "--panels")
}

fn page(tab: Option<&str>, _: Navigation, cx: &mut App) -> PanelView {
    ngine_ui::device_panel::mount(&nubi::INTEGRATION, Vec::new, tab, cx)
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
        controls: None,
        mount: page,
        ..entry
    }
}

// The SteelSeries integration is only registered on Windows.
#[cfg(windows)]
const DESK_KIT: (&str, &str, &str, &str) = (
    "steelngine",
    "Apex 7 TKL",
    "Rival 5",
    "Arctis Nova Pro Wireless",
);
#[cfg(not(windows))]
const DESK_KIT: (&str, &str, &str, &str) = ("razer", "Huntsman Mini", "Basilisk V3", "Kraken V3");

// --device --mouse --steel-mice --map-focus. Only the first demo mouse
// belongs to this group. Publish a fixed colour under its synthetic ID.
fn demo_focus() -> ngine_core::live::Publisher {
    use ngine_core::{
        config::Rgb,
        desk::{SyncMode, SyncProfile, studio::Library},
        lights, live,
    };
    let mouse = device_demo::connected(device_demo::KEYBOARD)
        .into_iter()
        .find(|d| d.kind == DeviceKind::Mouse)
        .unwrap();
    let part = mouse.kind.art();
    let mut lib = Library::load().unwrap();
    lib.active_mut().sync.enabled = true;
    let layout = &mut lib.active_mut().layout;
    layout.assign(part, &mouse.instance, &mouse.name);
    let slot = layout.slots(part).next().unwrap();
    layout.set_visible(slot, true);
    let group = lib.add_group("Aurora").unwrap();
    lib.toggle_group(group);
    lib.toggle_member(group, slot);
    let color = Rgb(40, 211, 255);
    lib.active_mut().effects.insert(
        group,
        SyncProfile {
            mode: SyncMode::Solid,
            color,
            brightness: 1.,
            ..Default::default()
        },
    );
    lib.apply(None, None).unwrap();
    let mut output = live::Publisher::new(&lights::key(part, &mouse.instance));
    output.publish(&live::Frame {
        keys: Vec::new(),
        zones: vec![color; mouse.lights.unwrap().shape.spots().len()],
    });
    output
}

// --layout --desk-demo lub --rgb --desk-demo [--image-demo] [--en].
// Dane i zmiany w katalogu testowym.
fn demo_desk() {
    use ngine_core::{
        desk::{SyncMode, SyncProfile},
        layout::{Element, Layout},
    };
    let mut layout = Layout::default();
    let (_, _, mouse, _) = DESK_KIT;
    layout.assign(Element::Mouse, "left", &format!("{mouse} #1"));
    layout.assign(Element::Mouse, "right", &format!("{mouse} #2"));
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
    if std::env::args().any(|arg| {
        matches!(
            arg.as_str(),
            "--game-demo" | "--game-actions" | "--game-low" | "--game-stats"
        )
    }) {
        use ngine_core::game::{Source, Trigger, View};
        profile.mode = SyncMode::Game;
        profile.game_source = if std::env::args().any(|arg| arg == "--chroma") {
            Source::Chroma
        } else if std::env::args().any(|arg| arg == "--lightsync") {
            Source::Lightsync
        } else {
            Source::Auto
        };
        profile.game_view = if std::env::args().any(|arg| arg == "--game-actions") {
            profile.game_trigger = Trigger::Kill;
            View::Action
        } else if profile.game_source.supports(View::Low)
            && std::env::args().any(|arg| arg == "--game-low")
        {
            profile.game_threshold = 25;
            View::Low
        } else {
            View::Lighting
        };
    }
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

/// --rgb --desk-demo --game-stats [--disconnected | --empty]
/// UI fixture only. No listener, shared memory publisher or live events.
#[cfg(debug_assertions)]
fn game_stats(cx: &mut App) {
    use ngine_core::game::{Diagnostics, EventRecord, EventStats, Outcome, Source, Trigger};
    let game = "orbit";
    let mut data = Diagnostics::default();
    if !std::env::args().any(|arg| arg == "--disconnected") {
        data.selected = game.into();
        data.active = Source::GameSense.mask() | Source::Lightsync.mask() | Source::Chroma.mask();
    }
    if !std::env::args().any(|arg| arg == "--empty") {
        let record = |source, outcome, event_id, latency_us| EventRecord {
            event_id,
            source,
            outcome,
            latency_us,
            trigger: Trigger::Kill,
        };
        data.stats = Some(EventStats {
            game: game.into(),
            received: 80,
            accepted: 47,
            duplicates: 23,
            standby: 9,
            errors: 1,
            samples: 64,
            last_us: 72,
            p50_us: 184,
            p95_us: 1420,
            recent: vec![
                record(Source::Chroma, Outcome::Duplicate, 47, 72),
                record(Source::Lightsync, Outcome::Standby, 47, 19),
                record(Source::GameSense, Outcome::Accepted, 47, 1210),
                record(Source::Ngine, Outcome::Error, 0, 8),
            ],
        });
    }
    ngine_ui::lighting::preview_game_stats(cx, data);
}

fn landing(nav: Navigation, cx: &mut App) -> PanelView {
    struct Opened;
    impl Global for Opened {}
    #[cfg(windows)]
    if std::env::args().nth(1).as_deref() == Some("--overlay") && !cx.has_global::<Opened>() {
        cx.set_global(Opened);
        nav.show("hub-overlay");
    }
    #[cfg(windows)]
    if std::env::args().nth(1).as_deref() == Some("--clips") && !cx.has_global::<Opened>() {
        cx.set_global(Opened);
        nav.show("hub-moments");
    }
    if std::env::args().nth(1).as_deref() == Some("--rgb") && !cx.has_global::<Opened>() {
        cx.set_global(Opened);
        #[cfg(debug_assertions)]
        if std::env::args().any(|arg| arg == "--game-stats") {
            game_stats(cx);
        }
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
        let flag = |name: &str| std::env::args().any(|arg| arg == name);
        let mut provider = "nubi";
        #[cfg(windows)]
        if flag("--logitech") {
            provider = lifengine::INTEGRATION.id;
        }
        #[cfg(windows)]
        if flag("--hyperx") {
            provider = hyperngine::INTEGRATION.id;
        }
        if flag("--gainward") {
            provider = gainward::INTEGRATION.id;
        }
        if let Some((integration, _)) = device_demo::onboard() {
            provider = integration.id;
        }
        if flag("--gamepad") {
            provider = padngine::INTEGRATION.id;
        }
        let kind = if flag("--mouse") {
            DeviceKind::Mouse
        } else if flag("--gamepad") {
            DeviceKind::Gamepad
        } else if flag("--gainward") {
            DeviceKind::Gpu
        } else {
            DeviceKind::Keyboard
        };
        nav.device(kind, Some(provider));
    }
    if std::env::args().nth(1).as_deref() == Some("--hotplug") && !cx.has_global::<Opened>() {
        cx.set_global(Opened);
        nav.device(DeviceKind::Keyboard, None);
    }
    if !cx.has_global::<Opened>() && std::env::args().any(|a| a == "--settings" || a == "--outputs")
    {
        cx.set_global(Opened);
        if std::env::args().any(|a| a == "--outputs") {
            nav.show_section("hub-settings", "Wyjścia RGB");
        } else {
            nav.settings();
        }
    }
    if !cx.has_global::<Opened>() && std::env::args().any(|a| a == "--screens") {
        cx.set_global(Opened);
        nav.screens();
    }
    if !cx.has_global::<Opened>() && std::env::args().any(|a| a == "--audio") {
        cx.set_global(Opened);
        nav.audio();
    }
    #[cfg(windows)]
    if panels()
        && !cx.has_global::<Opened>()
        && std::env::args().any(|a| a == "--bindings" || a == "--mouse")
    {
        cx.set_global(Opened);
        let mouse = std::env::args().any(|a| a == "--mouse");
        let device = device_demo::detected(device_demo::KEYBOARD)
            .into_iter()
            .find(|dev| {
                dev.name
                    == if mouse {
                        "Rival 5"
                    } else {
                        device_demo::KEYBOARD
                    }
            })
            .unwrap();
        let report = ngine_ui::Report {
            entry: &steelngine::INTEGRATION,
            device,
        };
        nav.manage_section(&report, ngine_ui::bindings::SECTION);
    }
    // --panels --open: od razu panel SteelNGine z danymi w pamięci.
    #[cfg(windows)]
    if panels() && std::env::args().any(|arg| arg == "--open") && !cx.has_global::<Opened>() {
        cx.set_global(Opened);
        nav.device(DeviceKind::Keyboard, Some("steelngine"));
    }
    #[cfg(debug_assertions)]
    if std::env::args().any(|arg| matches!(arg.as_str(), "--dashboard-edit" | "--dashboard-data")) {
        let edit = std::env::args().any(|a| a == "--dashboard-edit");
        let data = std::env::args().any(|a| a == "--dashboard-data").then(|| {
            let readings = ngine_core::telemetry::Snapshot {
                cpu: Some(31.),
                gpu: Some(67.),
                ram: Some(48.),
                ..Default::default()
            };
            let profile = ngine_core::desk::SyncProfile {
                mode: ngine_core::desk::SyncMode::Rainbow,
                pc: true,
                enabled: true,
                ..Default::default()
            };
            (readings, profile, ngine_core::layout::Layout::default())
        });
        return ngine_ui::home::preview_dashboard(nav, cx, edit, data);
    }
    ngine_ui::home::mount(nav, cx)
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
    use ngine_core::i18n::{Language, set_language};
    let language = Language::ALL
        .into_iter()
        .find(|lang| std::env::args().any(|a| a == format!("--{}", lang.code())))
        .unwrap_or(Language::Pl);
    // These flags never enter the normal host, even if they are combined
    // accidentally with other examples or supplied in the wrong order.
    if std::env::args()
        .skip(1)
        .any(|arg| READ_ONLY.contains(&arg.as_str()))
    {
        #[cfg(debug_assertions)]
        return panel_demo::run(language);
        #[cfg(not(debug_assertions))]
        return std::process::ExitCode::FAILURE;
    }
    set_language(language).unwrap();
    let mut entries: Vec<_> = registry::INTEGRATIONS.iter().copied().map(sample).collect();
    let index = |id| {
        registry::INTEGRATIONS
            .iter()
            .position(|e| e.id == id)
            .unwrap()
    };
    let nubi = index("nubi");
    let _focus = (std::env::args().nth(1).as_deref() == Some("--device")
        && std::env::args().any(|arg| arg == "--map-focus"))
    .then(demo_focus);
    let desk = std::env::args().any(|arg| arg == "--desk-demo");
    if desk {
        demo_desk();
    }
    if std::env::args().nth(1).as_deref() == Some("--profiles") {
        entries[index("razer")].mount = |tab, _, cx| {
            let kind = tab
                .and_then(DeviceKind::from_id)
                .unwrap_or(DeviceKind::Keyboard);
            ngine_ui::bindings::preview_page(&razer::INTEGRATION, kind, cx)
        };
        for entry in &mut entries {
            entry.detect = |_| Vec::new();
        }
    } else if desk
        || std::env::args()
            .any(|arg| matches!(arg.as_str(), "--twins" | "--settings" | "--outputs"))
    {
        for entry in &mut entries {
            entry.detect = |_| Vec::new();
        }
        if desk {
            entries[index(DESK_KIT.0)].detect = |_| {
                let (_, keyboard, mouse, headset) = DESK_KIT;
                let device = |kind, name: &str, id: &str| DetectedDevice {
                    kind,
                    name: name.into(),
                    shared_rgb: true,
                    instance: Some(id.into()),
                };
                vec![
                    device(DeviceKind::Keyboard, keyboard, "board"),
                    device(DeviceKind::Mouse, mouse, "left"),
                    device(DeviceKind::Mouse, mouse, "right"),
                    device(DeviceKind::Headset, headset, "headset"),
                ]
            };
            // Podzespoły stoją na mapie bez obudowy, bo jej żaden sterownik nie widzi.
            if std::env::args().any(|arg| arg == "--pc") {
                entries[index("gigabyte")].detect = |_| {
                    vec![DetectedDevice {
                        kind: DeviceKind::Motherboard,
                        name: "B550 GAMING X V2".into(),
                        shared_rgb: true,
                        instance: None,
                    }]
                };
                entries[index(gainward::INTEGRATION.id)].detect = |_| {
                    vec![DetectedDevice {
                        kind: DeviceKind::Gpu,
                        name: "Gainward RTX 3060 Ti".into(),
                        shared_rgb: true,
                        instance: None,
                    }]
                };
            }
        } else {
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
            #[cfg(windows)]
            if std::env::args().any(|arg| arg == "--steel-mice") {
                const MICE: Integration = Integration {
                    artwork: steelngine::INTEGRATION.artwork,
                    rgb: None,
                    ..nubi::INTEGRATION
                };
                entries[nubi].artwork = MICE.artwork;
                entries[nubi].mount = |tab, _, cx| device_demo::mount(&MICE, tab, cx);
            }
        }
        if let Some((integration, _)) = device_demo::onboard() {
            entries[nubi].detect = |_| Vec::new();
            let i = index(integration.id);
            entries[i].detect = |_| {
                let found = device_demo::onboard().into_iter();
                let found = found.map(|(_, device)| DetectedDevice {
                    kind: device.kind,
                    name: device.name,
                    instance: Some(device.instance),
                    shared_rgb: false,
                });
                found.collect()
            };
            entries[i].mount = |tab, _, cx| {
                let (integration, _) = device_demo::onboard().expect("checked above");
                let devices = || {
                    device_demo::onboard()
                        .into_iter()
                        .map(|one| one.1)
                        .collect()
                };
                ngine_ui::device_panel::mount(integration, devices, tab, cx)
            };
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
        if std::env::args().any(|arg| arg == "--gamepad") {
            let i = index(padngine::INTEGRATION.id);
            entries[i].detect = |_| pad_demo::detected();
            entries[i].mount = |tab, _, cx| {
                let pads = pad_demo::connected;
                ngine_ui::device_panel::mount(&padngine::INTEGRATION, pads, tab, cx)
            };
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
        entries[0].batteries = Some(|_| {
            Box::new(|| {
                Box::new(
                    device_demo::batteries()
                        .into_iter()
                        .filter(|r| r.kind == DeviceKind::Headset),
                )
            })
        });
        entries[0].mount = |tab, _, cx| {
            let mut editors = steelngine::preview_editors(cx);
            if let Some(kind @ (DeviceKind::Mouse | DeviceKind::Keyboard)) =
                tab.and_then(DeviceKind::from_id)
            {
                editors.push(ngine_ui::device_panel::Editor {
                    id: "profiles",
                    title: ngine_ui::bindings::SECTION,
                    kinds: &[DeviceKind::Keyboard, DeviceKind::Mouse],
                    joins: None,
                    group: Some(ngine_ui::device_panel::TaskGroup::Input),
                    icon: ngine_ui::icons::Icon::Buttons,
                    view: ngine_ui::bindings::preview(&steelngine::INTEGRATION, kind, cx),
                });
            }
            ngine_ui::device_panel::mount_with(
                &steelngine::INTEGRATION,
                || device_demo::connected(device_demo::KEYBOARD),
                tab,
                editors,
                cx,
            )
        };
        ngine_ui::screens::sources(&[ngine_ui::screens::Source {
            legacy: |_| {
                Some(ngine_core::oled::Display {
                    on: true,
                    pages: ngine_core::oled::templates(ngine_core::oled::KEYBOARD)
                        .into_iter()
                        .filter(|page| {
                            page.name == ngine_core::t!("oled.template.clock")
                                || page.items.iter().any(|item| {
                                    matches!(
                                        item.kind,
                                        ngine_core::oled::Kind::Motion(
                                            ngine_core::oled::Scene::Eyes
                                                | ngine_core::oled::Scene::Cube
                                        )
                                    )
                                })
                        })
                        .take(3)
                        .collect(),
                    ..Default::default()
                })
            },
            ..steelngine::OLED
        }]);
        use ngine_core::screen::{self, Kind, Widget};
        if std::env::args().any(|a| matches!(a.as_str(), "--lcd" | "--round" | "--multi")) {
            for id in ["preview-lcd", "preview-round"] {
                let clock = Widget {
                    height: 240,
                    width: 800,
                    x: 100,
                    y: 240,
                    ..Widget::new(Kind::Clock)
                };
                let date = Widget {
                    height: 130,
                    width: 650,
                    x: 175,
                    y: 510,
                    color: [144, 255, 235],
                    ..Widget::new(Kind::Date)
                };
                let graph = Widget {
                    height: 150,
                    width: 650,
                    x: 175,
                    y: 675,
                    color: [105, 218, 250],
                    ..Widget::new(Kind::CpuGraph)
                };
                let layout = screen::Layout {
                    page_name: ngine_core::t!("screenui.clock").into(),
                    widgets: vec![
                        Widget {
                            color: [32, 60, 130],
                            ..Widget::new(Kind::Gradient)
                        },
                        clock,
                        date,
                        graph,
                    ],
                    other_pages: vec![screen::Page {
                        name: ngine_core::t!("screenui.aurora").into(),
                        widgets: vec![Widget {
                            color: [15, 198, 181],
                            ..Widget::new(Kind::Aurora)
                        }],
                        ..Default::default()
                    }],
                    ..Default::default()
                };
                screen::save(id, &layout).unwrap();
            }
        }
        entries[0].detect = |_| {
            let flag = |name| std::env::args().any(|a| a == name);
            let multi = flag("--multi");
            if multi || !(flag("--lcd") || flag("--round")) {
                let id = (steelngine::OLED.id)("preview-Apex 7 TKL");
                screen::register_for(
                    &id,
                    "preview-Apex 7 TKL",
                    "Apex 7 TKL OLED",
                    screen::Display {
                        width: 128,
                        height: 40,
                        mono: true,
                        round: false,
                    },
                );
            }
            if multi || flag("--lcd") {
                screen::register(
                    "preview-lcd",
                    "LCD",
                    screen::Display {
                        width: 320,
                        height: 240,
                        mono: false,
                        round: false,
                    },
                );
            }
            if multi || flag("--round") {
                screen::register(
                    "preview-round",
                    "LCD",
                    screen::Display {
                        width: 480,
                        height: 480,
                        mono: false,
                        round: true,
                    },
                );
            }
            let mut found = device_demo::detected(device_demo::KEYBOARD);
            found.retain(|d| {
                matches!(
                    d.name.as_str(),
                    "Rival 5" | "Arctis Nova Pro Wireless" | device_demo::KEYBOARD
                )
            });
            found
        };
        use ngine_core::{config::Effect, layout::Element, lights};
        let mut look = lights::Look::default();
        look.lighting.effect = Effect::Rainbow;
        lights::save(&lights::key(Element::Keyboard, "preview-Apex 7 TKL"), &look).unwrap();
    }
    #[cfg(debug_assertions)]
    if std::env::args().any(|arg| matches!(arg.as_str(), "--dashboard-edit" | "--dashboard-data"))
        && !std::env::args().any(|arg| arg == "--panels")
    {
        for entry in &mut entries {
            entry.detect = |_| Vec::new();
            entry.rgb = None;
        }
        #[cfg(windows)]
        let owner = index(steelngine::INTEGRATION.id);
        #[cfg(not(windows))]
        let owner = nubi;
        entries[owner].detect = |_| {
            device_demo::detected(device_demo::KEYBOARD)
                .into_iter()
                .filter(|d| {
                    matches!(
                        d.name.as_str(),
                        "Rival 5" | "Arctis Nova Pro Wireless" | device_demo::KEYBOARD
                    )
                })
                .collect()
        };
        entries[owner].mount = |tab, _, cx| {
            #[cfg(windows)]
            let integration = &steelngine::INTEGRATION;
            #[cfg(not(windows))]
            let integration = &nubi::INTEGRATION;
            device_demo::mount(integration, tab, cx)
        };
        #[cfg(windows)]
        if std::env::args().any(|arg| arg == "--dashboard-data") {
            entries[owner].batteries =
                Some(|_| Box::new(|| Box::new(device_demo::batteries().into_iter())));
        }
    }
    ngine_ui::run(entries.leak(), Some(landing))
}
