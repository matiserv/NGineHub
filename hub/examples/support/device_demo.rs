//! Wspólny panel ustawień z klawiaturą udawaną w pamięci (`--device`).

use std::sync::{Arc, Mutex};

use gpui::{AnyView, App};
use ngine_core::{
    config::Rgb,
    device::{
        Choice, Connection, Error, Input, Origin, Profiles, Setting, Settings, SnapPair, Storage,
        Unit,
    },
};
use ngine_ui::{
    DetectedDevice, DeviceKind,
    device_panel::{self, Device},
};

const NAME: &str = "Nubi NK68 HE";
pub const INSTANCE: &str = "preview-keyboard";

struct Keyboard(Mutex<Settings>);

impl Connection for Keyboard {
    fn read(&self) -> Result<Settings, Error> {
        Ok(self.0.lock().unwrap().clone())
    }

    fn write(&self, _: &Settings, after: &Settings) -> Result<Settings, Error> {
        *self.0.lock().unwrap() = after.clone();
        self.read()
    }

    fn select_profile(&self, number: u8) -> Result<Settings, Error> {
        let mut settings = self.0.lock().unwrap();
        settings.profiles = settings.profiles.map(|profiles| Profiles {
            active: number,
            ..profiles
        });
        Ok(settings.clone())
    }

    fn restore_factory(&self) -> Result<Settings, Error> {
        *self.0.lock().unwrap() = settings();
        self.read()
    }
}

fn choices(names: &[&'static str]) -> Arc<[Choice]> {
    let numbered = (0..).zip(names);
    numbered
        .map(|(value, label)| Choice { value, label })
        .collect()
}

fn settings() -> Settings {
    let effects = choices(&[
        "Off",
        "Static",
        "Breathing",
        "Waves",
        "Rain",
        "Fire",
        "Stars",
    ]);
    let actions = choices(&["Factory", "Volume up", "Volume down", "Play"]);
    let mut settings = Settings::new(Storage::Device, Origin::Device)
        .with(Setting::Effect, Input::choice(3, &effects))
        .with(Setting::Brightness, Input::range(4, 1..=5, 1, Unit::Level))
        .with(Setting::RandomColour, Input::Toggle(false))
        .with(Setting::Colour(1), Input::Colour(Rgb(63, 208, 194)))
        .with(
            Setting::PollingRate,
            Input::choice(2, &choices(&["1000 Hz", "4000 Hz", "8000 Hz"])),
        )
        .with(
            Setting::ActuationPoint,
            Input::range(120, 10..=320, 5, Unit::Travel),
        )
        .with(Setting::RapidTrigger, Input::Toggle(true))
        .with(Setting::LockWindowsKey, Input::Toggle(true))
        .with(Setting::SnapTap(SnapPair::LeftRight), Input::Toggle(false));
    for code in 0x04..=0x1d {
        settings = settings
            .with(Setting::Key(code), Input::choice(0, &actions))
            .with(Setting::FnKey(code), Input::choice(0, &actions));
    }
    settings.battery_percent = Some(80);
    settings.can_restore_factory = true;
    settings.profiles = Some(Profiles {
        active: 1,
        count: 3,
    });
    settings
}

pub fn detected() -> Vec<DetectedDevice> {
    vec![DetectedDevice {
        kind: DeviceKind::Keyboard,
        name: NAME.into(),
        instance: Some(INSTANCE.into()),
        shared_rgb: false,
    }]
}

pub fn mount(category: Option<&str>, cx: &mut App) -> AnyView {
    device_panel::mount(&nubi::INTEGRATION, || connected(NAME), category, cx)
}

/// Ta sama udawana klawiatura pod wskazaną nazwą.
pub fn connected(name: &str) -> Vec<Device> {
    vec![Device {
        kind: DeviceKind::Keyboard,
        name: name.into(),
        instance: INSTANCE.into(),
        connection: Some(Arc::new(Keyboard(Mutex::new(settings())))),
    }]
}
