//! SteelNGine – ten sam widok dla programu samodzielnego i NGineHub.
mod art;
mod battery;
mod capture;
mod device;
mod link;
mod pages;
mod panel;
mod screens;
pub use screens::{screens_start, screens_stop};

#[cfg(debug_assertions)]
pub use panel::{preview_editors, preview_settings, preview_sound};

pub const OLED: ngine_ui::screens::Source = ngine_ui::screens::Source {
    provider: "steelngine",
    id: steelngine_core::screens::id,
    app_content: true,
    legacy: |kind| {
        use steelngine_core::config::Config;
        if !matches!(kind, DeviceKind::Keyboard | DeviceKind::Headset) {
            return None;
        }
        let path = Config::path();
        let config = read_config::<Config>(&path)
            .ok()?
            .or_else(|| Config::legacy(&path))?;
        let display = match kind {
            DeviceKind::Keyboard => config.screens.keyboard,
            DeviceKind::Headset => config.screens.station,
            _ => return None,
        };
        (!display.pages.is_empty()).then_some(display)
    },
};

use icons::Icon;
use ngine_core::adapters::UsbInstance;
use ngine_ui::catalogue::{Listed, Support};
use ngine_ui::game_profiles::{Game, Source, read_config};
use ngine_ui::{DetectedDevice, DeviceKind, Integration, icons};
use steelngine_core::keyboards::Model;
use steelngine_core::{catalog, gadgets, headsets, keyboards, lamps, mice, nova};

pub const IDLE: ngine_ui::integration_settings::IdleProvider =
    ngine_ui::integration_settings::IdleProvider {
        integration: &INTEGRATION,
        read: || {
            use steelngine_core::config::Config;
            read_config::<Config>(&Config::path())
                .ok()
                .flatten()
                .map(|config| config.lights_sleep)
        },
        write: device::set_idle,
    };

pub const GAME_PROFILES: Source = Source {
    id: INTEGRATION.id,
    kind: DeviceKind::Mouse,
    section: "Gry",
    read: || {
        use steelngine_core::config::Config;
        let path = Config::path();
        let config = read_config::<Config>(&path)?.or_else(|| Config::legacy(&path));
        let Some(config) = config else {
            return Ok(Vec::new());
        };
        Ok(config
            .profiles
            .into_iter()
            .filter_map(|mut p| {
                let sound_only = p.game_eq.take().is_some()
                    && p.lighting.is_none()
                    && p.dpi.is_none()
                    && p.other_dpi.is_empty()
                    && !p.macros_off;
                (!sound_only).then(|| game_summary(p, false))
            })
            .collect())
    },
};

pub const AUDIO_PROFILES: Source = Source {
    id: AUDIO.id,
    kind: DeviceKind::Speakers,
    section: "Gry",
    read: || {
        use steelngine_core::config::Config;
        let config = read_config::<Config>(&Config::audio_path())?.or_else(Config::previous_audio);
        let Some(config) = config else {
            return Ok(Vec::new());
        };
        Ok(config
            .profiles
            .into_iter()
            .map(|p| game_summary(p, config.audio_enabled))
            .collect())
    },
};

fn game_summary(p: steelngine_core::config::GameProfile, audio_enabled: bool) -> Game {
    use ngine_core::{desk::catalogue, t};
    let mut details = Vec::new();
    if let Some(eq) = &p.game_eq {
        details.push(t!("game_profiles.eq", eq.name));
        if !audio_enabled {
            details.push(t!("game_profiles.eq_off").to_owned());
        }
    }
    if let Some(light) = &p.lighting {
        let name = catalogue::effect_name(light.profile().mode);
        details.push(format!("RGB {name}"));
    }
    for levels in p
        .dpi
        .iter()
        .chain(p.other_dpi.values())
        .filter(|v| !v.is_empty())
    {
        let values = levels
            .iter()
            .map(u16::to_string)
            .collect::<Vec<_>>()
            .join("/");
        details.push(format!("{values} DPI"));
    }
    if p.macros_off {
        details.push(t!("game_profiles.macros_off").to_string());
    }
    Game {
        exe: p.exe,
        name: String::new(),
        enabled: p.on,
        summary: if details.is_empty() {
            t!("game_profiles.no_overrides").to_owned()
        } else {
            details.join(" · ")
        },
        audio: p.game_eq.is_some(),
    }
}

/// AudioNGine has its own launcher, IPC endpoint and configuration. It is
/// registered as a system service rather than a USB hardware vendor.
pub static AUDIO: Integration = Integration {
    catalogue: Vec::new,
    id: "audiongine",
    name: "Audio",
    vendor: "NGineHub",
    icon: Icon::Volume,
    accent: ngine_core::badge::Badge::Microphone.accent(),
    description: || ngine_core::t!("steel.audio.hint"),
    controls: None,
    mount: |_, nav, cx| ngine_ui::audio_page(std::slice::from_ref(&AUDIO), nav, cx),
    startup: Some(steelngine_core::AUDIO_STARTUP),
    devices: &[],
    detect: |_| Vec::new(),
    rgb: None,
    input_profiles: false,
    game_events: false,
    sound: Some(panel::sound),
    settings: None,
    batteries: None,
    artwork: &[],
    background: None,
    isolated: steelngine_core::ipc::is_apart,
};

/// Dzięki temu silnik Audio nie potrzebuje drugiego procesu. Wraca dopiero
/// z działającym strażnikiem, żeby uruchamiany zaraz silnik już go zastał.
pub fn guard_audio() {
    if steelngine_core::ipc::is_apart() {
        return;
    }
    let kept = steelngine_core::keeper::serve(|| {
        ngine_ui::link::start_engine_with("audiongine-engine.exe", &["--audio-recover"]);
    });
    if let Err(error) = kept {
        ngine_core::trace::error("audio recovery", format_args!("{error}"));
    }
}

pub fn start_saved_audio() {
    if !steelngine_core::ipc::is_apart() {
        std::thread::spawn(|| {
            if steelngine_core::config::Config::audio_requested() {
                ngine_ui::link::ensure_engine(
                    steelngine_core::ipc::connect_audio,
                    "audiongine-engine.exe",
                );
            }
        });
    }
}

pub const INTEGRATION: Integration = Integration {
    catalogue,
    id: "steelngine",
    name: "SteelNGine",
    vendor: "SteelSeries",
    icon: Icon::Headphones,
    accent: ngine_core::badge::Badge::Steel.accent(),
    description: || ngine_core::t!("hub.steel.summary"),
    controls: Some(|_| device::connected()),
    mount: |tab, _, cx| panel::mount(tab, cx),
    startup: Some(steelngine_core::STARTUP),
    devices: &[
        DeviceKind::Keyboard,
        DeviceKind::Mouse,
        DeviceKind::Mousepad,
        DeviceKind::Headset,
        DeviceKind::Microphone,
        DeviceKind::Speakers,
    ],
    detect: connected,
    rgb: Some(ngine_ui::RgbSupport::Engine(|| {
        ngine_ui::link::ensure_engine_with(
            steelngine_core::ipc::connect,
            "steelngine-engine.exe",
            &["--panel"],
        )
    })),
    input_profiles: cfg!(windows),
    game_events: true,
    sound: None,
    settings: Some(panel::settings),
    batteries: Some(|_| Box::new(|| Box::new(battery::read().into_iter()))),
    artwork: art::ALL,
    background: None,
    isolated: steelngine_core::ipc::is_apart,
};

/// Modele do listy w `checked.md`.
pub fn catalogue() -> Vec<Listed> {
    let listed = |pid| {
        let model = identify(0x1038, pid, String::new())?;
        let support = if catalog::is_verified(pid) {
            Support::Checked
        } else {
            Support::Expected
        };
        let name = format!("SteelSeries {}", catalog::without_link(&model.name));
        Some(Listed::new(model.kind, name, support).usb(0x1038, pid))
    };
    (0..=u16::MAX).filter_map(listed).collect()
}

/// Samo rozpoznanie nie otwiera HID i nie uruchamia silnika. Odbiornik radiowy świadczy
/// o obecności odbiornika, stan połączenia pokazuje dopiero panel.
pub fn connected(scan: &ngine_core::adapters::HardwareSnapshot) -> Vec<DetectedDevice> {
    ngine_core::analog::register(
        INTEGRATION.id,
        units(scan.usb()).filter_map(steelngine_core::switches::axes::source),
    );
    ngine_core::dpi_shift::register(
        INTEGRATION.id,
        units(scan.usb()).filter_map(|usb| {
            if usb.vid != 0x1038 {
                return None;
            }
            let range = mice::find(usb.pid)?.shift_range()?;
            let instance = usb.id.clone();
            let source = ngine_core::dpi_shift::Source::new(range, move |dpi, held| {
                use ngine_core::device::Error;
                // A new engine would not know the active resolution. Use only a
                // running session, and close the pipe on release, even on failure.
                let (mut tx, _rx) =
                    steelngine_core::ipc::connect().map_err(|_| Error::Unavailable)?;
                if held.down() {
                    tx.send(&steelngine_core::Command::DpiShift {
                        instance: instance.clone(),
                        dpi,
                    })
                    .map_err(|_| Error::Unavailable)?;
                    held.wait();
                }
                tx.finish().map_err(|_| Error::Unavailable)
            })
            .require_single_stage();
            Some((usb.id.clone(), source))
        }),
    );
    units(scan.usb())
        .filter_map(|usb| {
            let device = identify(usb.vid, usb.pid, usb.id.clone())?;
            if !usb.id.is_empty()
                && let Some(area) = steelngine_core::screens::area(usb.pid)
            {
                ngine_core::screen::register_for(
                    &steelngine_core::screens::id(&usb.id),
                    &usb.id,
                    &format!("SteelSeries {} OLED", device.name),
                    steelngine_core::screens::display(area),
                );
            }
            Some(device)
        })
        .collect()
}

/// Słuchawki, które Windows widzi jako dwa urządzenia, mają jedną kartę.
pub(crate) fn units(usb: &[UsbInstance]) -> impl Iterator<Item = &UsbInstance> {
    let is = |usb: &UsbInstance, pid| (usb.vid, usb.pid) == (0x1038, pid);
    let has_station = usb.iter().any(|usb| is(usb, headsets::ARCTIS_9_STATION));
    usb.iter()
        .filter(move |usb| !(has_station && is(usb, headsets::ARCTIS_9_SOUND)))
}

fn identify(vid: u16, pid: u16, id: String) -> Option<DetectedDevice> {
    if vid != 0x1038 {
        return None;
    }
    let (kind, name) = if let Some(model) = keyboards::find(pid) {
        (DeviceKind::Keyboard, model.name)
    } else if let Some(name) = mice::name(pid) {
        (DeviceKind::Mouse, name)
    } else if let Some(name) = nova::name(pid).or_else(|| headsets::find(pid).map(|m| m.name)) {
        (DeviceKind::Headset, name)
    } else if let Some(model) = gadgets::find(pid) {
        let kind = match model.kind {
            gadgets::Kind::Mouse => DeviceKind::Mouse,
            gadgets::Kind::Microphone => DeviceKind::Microphone,
            gadgets::Kind::Speakers => DeviceKind::Speakers,
        };
        (kind, model.name)
    } else {
        let model = lamps::find(pid)?;
        let kind = if model.is_headset() {
            DeviceKind::Headset
        } else {
            DeviceKind::Mousepad
        };
        (kind, model.name)
    };
    Some(DetectedDevice {
        kind,
        name: name.to_owned(),
        instance: Some(id),
        shared_rgb: match kind {
            DeviceKind::Keyboard => keyboards::find(pid).is_some_and(Model::has_lights),
            DeviceKind::Mousepad => true,
            DeviceKind::Mouse => mice::find(pid).is_some_and(|profile| !profile.zones.is_empty()),
            _ => false,
        },
    })
}

pub const MACROS: ngine_ui::macro_page::Source = ngine_ui::macro_page::Source {
    id: INTEGRATION.id,
    mount: panel::macro_page,
};

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn two_usb_devices_of_one_headset_have_one_card() {
        let usb = |pid| UsbInstance {
            vid: 0x1038,
            pid,
            id: format!("{pid:04x}"),
        };
        let pids = |list: &[UsbInstance]| units(list).map(|usb| usb.pid).collect::<Vec<_>>();
        assert_eq!(
            pids(&[usb(0x12c4), usb(0x12c2), usb(0x12ad)]),
            [0x12c2, 0x12ad]
        );
        // Samej drugiej części nie ukrywamy.
        assert_eq!(pids(&[usb(0x12c4)]), [0x12c4]);
    }

    #[test]
    fn game_profiles_include_actual_overrides_and_audio() {
        use steelngine_core::config::{Equalizer, GameProfile, Lighting};
        let profile = GameProfile {
            exe: "racer.exe".into(),
            on: true,
            game_eq: Some(Equalizer {
                name: "Race EQ".into(),
                ..Equalizer::default()
            }),
            lighting: Some(Lighting::default()),
            dpi: Some(vec![800, 1600]),
            macros_off: true,
            ..GameProfile::default()
        };
        let game = game_summary(profile, false);
        assert!(game.enabled && game.audio);
        assert_eq!(game.exe, "racer.exe");
        for expected in [
            "800/1600 DPI",
            "Race EQ",
            "RGB",
            ngine_core::t!("game_profiles.eq_off"),
            ngine_core::t!("game_profiles.macros_off"),
        ] {
            assert!(game.summary.contains(expected));
        }
        let empty = game_summary(GameProfile::default(), true);
        assert!(!empty.audio && !empty.enabled);
        assert_eq!(empty.summary, ngine_core::t!("game_profiles.no_overrides"));
    }

    #[test]
    fn identifies_all_steel_catalogues_including_headsets_with_lighting() {
        for (pid, kind, name) in [
            (keyboards::APEX_7_TKL, DeviceKind::Keyboard, "Apex 7 TKL"),
            (mice::RIVAL_5, DeviceKind::Mouse, "Rival 5"),
            (0x150a, DeviceKind::Mousepad, "QcK Prism Cloth M"),
            (0x1250, DeviceKind::Headset, "Arctis 5"),
            (0x12ec, DeviceKind::Headset, "Arctis Nova 3"),
            (0x1b04, DeviceKind::Microphone, "Alias"),
            (0x1a00, DeviceKind::Speakers, "Arena 7"),
            (0x1890, DeviceKind::Mouse, "Aerox 3 Wireless Gen 2"),
            (
                nova::WIRELESS,
                DeviceKind::Headset,
                "Arctis Nova Pro Wireless",
            ),
        ] {
            let model = identify(0x1038, pid, "test".into()).unwrap();
            assert_eq!(model.kind, kind);
            assert_eq!(model.name, name);
            assert_eq!(model.instance.as_deref(), Some("test"));
        }
        let shared = |pid| identify(0x1038, pid, "a".into()).unwrap().shared_rgb;
        assert!(shared(keyboards::APEX_7_TKL) && !shared(0x1624) && !shared(0x1890));
        assert!(identify(0x1234, mice::RIVAL_5, "a".into()).is_none());
        assert!(identify(0x1038, 0xffff, "a".into()).is_none());
    }
}
