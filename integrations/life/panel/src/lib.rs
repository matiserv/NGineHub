//! LogiNGine – ten sam widok dla programu samodzielnego i NGineHub.
mod art;
mod battery;
mod connection;
mod detect;
mod link;
mod provider;
pub use lifengine_device::game_keys;
pub use lifengine_device::game_panel::{screens_start, screens_stop};

use icons::Icon;
use lifengine_core::{
    WHEELS,
    catalog::{self, Protocol},
};
use ngine_ui::catalogue::{Listed, Support};
use ngine_ui::game_profiles::{Game, Source, read_config};
use ngine_ui::{DeviceKind, Integration, driving, icons};

pub const GAME_PROFILES: Source = Source {
    id: INTEGRATION.id,
    kind: DeviceKind::Wheel,
    section: "Gry",
    read: || {
        use lifengine_core::config::Config;
        let path = Config::path();
        let config = read_config::<Config>(&path)?.or_else(|| Config::legacy(&path));
        Ok(config
            .unwrap_or_default()
            .checked()
            .games
            .into_iter()
            .map(game_summary)
            .collect())
    },
};

fn game_summary(game: lifengine_core::config::Game) -> Game {
    Game {
        exe: game.exe,
        name: game.name,
        enabled: game.on,
        summary: ngine_core::t!(
            "game_profiles.wheel",
            game.profile.range,
            game.profile.bindings.len()
        ),
        audio: false,
    }
}

#[test]
fn game_profiles_keep_wheel_title_angle_and_disabled_state() {
    use lifengine_core::config::{Game, Profile};
    let game = game_summary(Game {
        name: "Racer".into(),
        exe: "racer.exe".into(),
        on: false,
        profile: Profile {
            range: 720,
            ..Profile::default()
        },
    });
    assert_eq!(game.exe, "racer.exe");
    assert_eq!(game.name, "Racer");
    assert!(game.summary.contains("720°"));
    assert!(!game.enabled && !game.audio);
}

pub fn chatmix_sources() -> Vec<(String, String)> {
    ngine_core::adapters::HardwareSnapshot::default()
        .usb()
        .iter()
        .filter(|usb| usb.vid == lifengine_core::VENDOR && usb.pid == 0x0b1c && !usb.id.is_empty())
        .map(|usb| (usb.id.clone(), "Logitech ASTRO A50 Gen 5".into()))
        .collect()
}

/// Pozycja urządzenia od −100 (gra) do +100 (czat). Nie zmienia ustawień.
pub fn chatmix_reader(instance: &str) -> Option<ngine_core::device::balance::Reader> {
    lifengine_device::audio::Headset::new(0x0b1c, instance.into())?.chatmix_reader()
}
pub fn chatmix(instance: &str) -> Option<i16> {
    lifengine_device::audio::Headset::new(0x0b1c, instance.into())?
        .chatmix()
        .ok()
}

pub const INTEGRATION: Integration = Integration {
    catalogue,
    id: "lifengine",
    devices: &[
        ngine_ui::DeviceKind::Keyboard,
        ngine_ui::DeviceKind::Mouse,
        ngine_ui::DeviceKind::Headset,
        ngine_ui::DeviceKind::Wheel,
        ngine_ui::DeviceKind::Speakers,
    ],
    detect: detect::connected,
    name: "LogiNGine",
    vendor: "Logitech G",
    icon: Icon::Wheel,
    accent: ngine_core::badge::Badge::Life.accent(),
    description: || ngine_core::t!("life.info.subtitle"),
    controls: None,
    mount: |tab, _, cx| driving::mount::<provider::Driver>(tab, cx),
    startup: Some(lifengine_core::STARTUP),
    rgb: Some(ngine_ui::RgbSupport::Engine(link::ensure_lights)),
    input_profiles: cfg!(windows),
    game_events: false,
    sound: None,
    settings: Some(driving::settings::<provider::Driver>),
    batteries: Some(|cx| {
        let usb = cx.global::<ngine_ui::Inventory>().usb.clone();
        Box::new(move || Box::new(battery::read(&usb).into_iter()))
    }),
    artwork: art::ALL,
    background: None,
    isolated: lifengine_core::ipc::is_apart,
};

/// Modele do listy w `checked.md`.
pub fn catalogue() -> Vec<Listed> {
    let wheels = WHEELS.iter().map(|wheel| {
        let support = match wheel.name {
            "Logitech G29" => Support::Checked,
            _ => Support::Expected,
        };
        Listed::new(DeviceKind::Wheel, wheel.name, support)
    });
    let products = catalog::PRODUCTS.iter().filter_map(|product| {
        let has_settings = product.protocol != Protocol::Unknown;
        let kind = detect::device_kind(product.kind)?;
        // Przewodowy G502 HERO sprawdzony w Windows (046D:C08B).
        if product.pid == 0xc08b && has_settings {
            return Some(
                Listed::new(kind, product.name, Support::Checked).usb(0x046d, product.pid),
            );
        }
        Some(Listed::unchecked(kind, product.name, has_settings).usb(0x046d, product.pid))
    });
    let radio = catalog::PAIRED_KEYBOARDS
        .iter()
        .map(|(_, name)| Listed::unchecked(DeviceKind::Keyboard, *name, true));
    wheels.chain(products).chain(radio).collect()
}

#[test]
fn hardware_report_covers_only_the_wired_g502_hero() {
    let models = catalogue();
    let checked: Vec<_> = models
        .iter()
        .filter(|item| item.name.contains("G502") && item.support == Support::Checked)
        .map(|item| item.name.as_str())
        .collect();
    assert_eq!(checked, ["Logitech G502 HERO"]);
}

pub const MACROS: ngine_ui::macro_page::Source = ngine_ui::macro_page::Source {
    id: INTEGRATION.id,
    mount: driving::macro_page::<provider::Driver>,
};

#[cfg(test)]
mod language {
    use std::collections::BTreeMap;
    /// Tych tekstów nie zobaczy nikt, kto nie ma kierownicy.
    fn is_about_wheel(key: &str) -> bool {
        const PAGES: [&str; 4] = ["life.wheel.", "life.force.", "life.games.", "life.leds."];
        const STATES: [&str; 6] = [
            "life.buttons.help",
            "life.panel.ready",
            "life.panel.disconnected",
            "life.panel.error",
            "life.error.no_wheel",
            "life.error.multiple",
        ];
        // Sterownik osi, DirectInput i tryb PS4 mówią tylko o kierownicy.
        const ERRORS: [&str; 6] = ["wheel_", "force_", "direct_", "filter_", "axes_", "ps4"];
        let error = key.strip_prefix("life.error.").unwrap_or_default();
        PAGES.iter().any(|page| key.starts_with(page))
            || STATES.contains(&key)
            || ERRORS.iter().any(|start| error.starts_with(start))
            // Rolka myszy to po angielsku też „wheel”.
            || key == "life.button.mode"
    }

    #[test]
    fn texts_for_other_devices_do_not_mention_a_wheel() {
        let folder = concat!(env!("CARGO_MANIFEST_DIR"), "/../../../core/runtime/i18n");
        for (language, word) in [
            ("pl", "kierownic"),
            ("en", "wheel"),
            ("de", "lenkrad"),
            ("fr", "volant"),
        ] {
            let path = format!("{folder}/{language}/life.json");
            let text = std::fs::read_to_string(path).unwrap();
            let texts: BTreeMap<String, String> = serde_json::from_str(&text).unwrap();
            for (key, text) in &texts {
                let mentions = text.to_lowercase().contains(word);
                assert!(!mentions || is_about_wheel(key), "{language} {key}: {text}");
            }
        }
    }
}
