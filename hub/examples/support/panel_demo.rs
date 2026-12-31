//! Offline, debug-only screenshots. Use one flag, optionally followed by
//! --pl, --en, --de or --fr. These examples never enter the normal host.
use ngine_core::{driving::Connection, i18n::Language, t};
use ngine_ui::{
    DeviceKind, Integration,
    driving::{self as wheel, Advice},
    network::{self as lights, Failure},
    panel::{
        App,
        preview::{self, View},
    },
};
use std::{io, path::PathBuf, process::ExitCode};

pub(super) fn run(language: Language) -> ExitCode {
    let args: Vec<_> = std::env::args().skip(1).collect();
    let Some(flag) = args.first() else {
        return ExitCode::FAILURE;
    };
    if !super::READ_ONLY.contains(&flag.as_str())
        || args
            .iter()
            .skip(1)
            .any(|arg| arg.strip_prefix("--").and_then(Language::parse).is_none())
    {
        return ExitCode::FAILURE;
    }
    ngine_core::i18n::preview_language(language);
    let flag = flag.clone();
    #[cfg(not(windows))]
    if matches!(flag.as_str(), "--equalizer" | "--mix" | "--microphone") {
        return ExitCode::FAILURE;
    }
    preview::run(move |cx| match flag.as_str() {
        "--network-error" => error(Failure::Read(io::ErrorKind::InvalidData.into()), cx),
        "--network-search" => error(Failure::Search, cx),
        "--network-pair" => error(Failure::Credentials, cx),
        "--network-save" => error(Failure::Write(io::ErrorKind::PermissionDenied.into()), cx),
        #[cfg(windows)]
        "--equalizer" => audio("steel-equalizer", cx),
        #[cfg(windows)]
        "--mix" => audio("steel-mix", cx),
        #[cfg(windows)]
        "--microphone" => audio("steel-microphone", cx),
        _ => steering(&flag, cx),
    })
}

#[cfg(windows)]
fn audio(section: &str, cx: &mut App) -> View {
    let editor = steelngine::preview_sound(cx)
        .into_iter()
        .find(|editor| editor.id == section)
        .expect("missing preview audio editor");
    View::Editor(editor.view)
}

// Even the descriptor has no real detector, background service or launcher.
static WHEEL: Integration = Integration {
    id: "wheel-preview",
    devices: &[DeviceKind::Wheel],
    detect: |_| Vec::new(),
    catalogue: Vec::new,
    name: "G29",
    vendor: "Logitech",
    description: || t!("life.wheel.title"),
    icon: ngine_ui::icons::Icon::Wheel,
    accent: 0x37bad9,
    controls: None,
    mount: |_, _, _| unreachable!("no nested panels in the read-only preview"),
    background: None,
    isolated: || true,
    startup: None,
    rgb: None,
    game_events: false,
    input_profiles: false,
    sound: None,
    settings: None,
    batteries: None,
    artwork: &[],
};

fn steering(flag: &str, cx: &mut App) -> View {
    let source = wheel::Source {
        notice,
        plugin_notice: |games| t!("life.games.plugin_hint", games),
        games: &[],
        max_profile_name: 23,
        led_groups: &[
            || t!("life.leds.outer"),
            || t!("life.leds.second"),
            || t!("life.leds.third"),
            || t!("life.leds.fourth"),
            || t!("life.leds.inner"),
        ],
        integration: &WHEEL,
        software: "G HUB",
        modifier: "G-Shift",
        start: || {},
        has_wheel: || true,
        connected: Vec::new,
        known: Vec::new,
        range: wheel::Rotation {
            low: 40,
            high: 900,
            step: 10,
        },
        force_limits: (10, 35),
        led_order: &[0, 1, 2, 3, 4, 4, 3, 2, 1, 0],
        button_count: 0,
        button_name: |_| "",
        special: &[],
    };
    let state = wheel::State {
        wheel: if flag == "--wheel-offline" {
            Connection::Absent
        } else {
            Connection::Ready {
                name: "G29".into(),
                live: true,
            }
        },
        capabilities: Some(wheel::Wheel {
            axes: true,
            leds: true,
        }),
        force_library: true,
        ..Default::default()
    };
    let live = wheel::Live {
        report: matches!(flag, "--wheel" | "--wheel-stale").then_some(wheel::Report {
            wheel: 36_845,
            gas: 184,
            brake: 34,
            clutch: 0,
            buttons: 0,
        }),
        ..Default::default()
    };
    View::Page(wheel::preview(
        source,
        state,
        live,
        flag == "--wheel-stale",
        cx,
    ))
}

fn notice(advice: Advice) -> &'static str {
    use Advice::*;
    match advice {
        ShiftLayer => t!("life.buttons.shift"),
        ShiftHint => t!("life.buttons.shift_hint"),
        ForceLibrary => t!("life.force.library"),
        MissingLibrary => t!("life.force.library_missing"),
        ForceLimits => t!("life.force.limit"),
        AssignableKeys => t!("life.gadgets.gkeys"),
        KeyOwnership => t!("life.gadgets.gkeys_hint"),
        Managed => t!("life.gadgets.manage_hint"),
        Backup => t!("life.memory.backup"),
        Onboard => t!("life.memory.help"),
        NoProfiles => t!("life.memory.locked_empty"),
        LockedFormat => t!("life.memory.locked_format"),
        Conflict => t!("life.panel.conflict"),
        StartupConflict => t!("life.program.hub_hint"),
        FirmwareUpdates => t!("life.program.hub_keep"),
        Startup => t!("life.program.hub_start"),
        WheelStartup => t!("life.wheel.autostart_hint"),
        Drivers => t!("life.wheel.hub_keep"),
        Switching => t!("life.wheel.switching"),
        Calibrate => t!("life.wheel.turn"),
    }
}

fn error(failure: Failure, cx: &mut App) -> View {
    View::Page(lights::preview::<Offline>("LumiNGine", failure, cx))
}

struct Offline;

impl lights::Provider for Offline {
    type Addition = ();
    type Scan = ();
    const METHODS: &'static [(lights::Manual, &'static str)] = &[
        (lights::Manual::Wled, "WLED"),
        (lights::Manual::Govee, "Govee"),
        (lights::Manual::Nanoleaf, "Nanoleaf"),
        (lights::Manual::E131, "E1.31"),
    ];

    fn load() -> io::Result<lights::Config> {
        Ok(lights::Config {
            lights: Vec::new(),
            bridges: Vec::new(),
        })
    }

    fn path() -> io::Result<PathBuf> {
        Ok("preview/network.json".into())
    }

    fn troubles() -> lights::Troubles {
        Default::default()
    }

    fn change(_: lights::Change<()>) -> Result<lights::Config, Failure> {
        Err(Failure::Write(io::ErrorKind::PermissionDenied.into()))
    }

    fn search(_: bool) -> Result<(), Failure> {
        Err(Failure::Search)
    }
    fn accept(_: ()) -> Result<lights::Discovery<()>, Failure> {
        Err(Failure::Search)
    }
    fn pair(_: &lights::Partner) -> Result<Option<()>, Failure> {
        Err(Failure::Credentials)
    }
    fn identify(_: lights::Manual, _: &str) -> Result<lights::Target<()>, Failure> {
        Err(Failure::Silent)
    }
    fn stream(_: lights::Stream) -> Result<lights::Candidate<()>, Failure> {
        Err(Failure::Sender)
    }
}
