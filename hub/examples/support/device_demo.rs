//! Wspólna strona urządzenia ze sprzętem udawanym w pamięci (`--device`).

use std::sync::{Arc, Mutex};

use ngine_core::{
    config::Rgb,
    device::{
        Choice, Connection, Error, Input, LightZone, Magnetic, MouseButton, Origin, Profiles,
        Setting, Settings, SnapPair, Storage, Unit,
    },
    layout::Element,
    lights::{Shape, Spot},
    protocols::onboard::{
        functions::{self, Functions},
        pairs,
    },
};
use ngine_ui::panel::{App, PanelView};
use ngine_ui::{
    DetectedDevice, DeviceKind, Integration,
    device_panel::{self, Device, Lights},
};

/// Udawany sprzęt pamięta zapis tylko do zamknięcia okna.
struct Memory {
    settings: Mutex<Settings>,
    factory: Settings,
    keyboard: Option<Shape>,
}

impl Memory {
    fn connect(settings: Settings) -> Option<Arc<dyn Connection>> {
        Some(Arc::new(Self {
            factory: settings.clone(),
            settings: Mutex::new(settings),
            keyboard: None,
        }))
    }
}

/// Klawiatura, której diodami program nie steruje. Mapę klawiszy podaje wtedy
/// samo połączenie. Model wybiera np. `--device "--onboard=ALU104 V2"`.
pub fn onboard() -> Option<(&'static Integration, Device)> {
    #[cfg(windows)]
    if std::env::args().any(|arg| arg == "--wooting") {
        return Some((&wooting::INTEGRATION, wooting::simulated_keyboard()));
    }
    use ngine_core::protocols::sonix::Layout;
    const MODELS: &[(&Integration, &str, Layout)] = &[
        (&dark::INTEGRATION, "ALU104 V2", Layout::FULL),
        (&dark::INTEGRATION, "ALU104 Fuji V2 ISO", Layout::FULL_ISO),
        (&dark::INTEGRATION, "ALU87B Gamma", Layout::TKL),
        (&dark::INTEGRATION, "ALU85A", Layout::KEYS_85),
        (&dark::INTEGRATION, "Terra Nostra V2", Layout::KEYS_81),
        (
            &dark::INTEGRATION,
            "ALU68A Zenith ISO",
            Layout::PERCENT_65_HOME_ISO,
        ),
        (&nubi::INTEGRATION, "NK68 Pro", Layout::PERCENT_65),
        (&nubi::INTEGRATION, "NK84 ISO", Layout::PERCENT_75_ISO),
    ];
    let wanted =
        std::env::args().find_map(|arg| Some(arg.strip_prefix("--onboard=")?.to_owned()))?;
    let &(integration, name, layout) = MODELS.iter().find(|model| model.1 == wanted)?;
    let shape = layout.shape();
    let keys = choices(&["Fabryczne", "Głośniej"]);
    let mut settings = settings(Origin::Device)
        .with(
            Setting::Effect,
            Input::choice(
                0,
                &choices(&[
                    ngine_core::t!("device.light.static"),
                    ngine_core::t!("hub.effect.wave"),
                ]),
            ),
        )
        .with(Setting::Colour(1), Input::Colour(Rgb(255, 90, 0)));
    // Fn ma miejsce na rysunku, ale nie wolno go zmienić.
    for code in (shape.spots().iter().filter_map(|spot| spot.key)).filter(|code| *code != 240) {
        settings = settings.with(Setting::Key(code), Input::choice(0, &keys));
    }
    let device = Device {
        kind: DeviceKind::Keyboard,
        name: format!("{} {name}", integration.vendor),
        instance: format!("preview-{name}"),
        connection: Some(Arc::new(Memory {
            factory: settings.clone(),
            settings: Mutex::new(settings),
            keyboard: Some(shape),
        })),
        lights: None,
        note: String::new(),
    };
    Some((integration, device))
}

impl Connection for Memory {
    fn keyboard_shape(&self) -> Option<Shape> {
        self.keyboard.clone()
    }

    fn read(&self) -> Result<Settings, Error> {
        Ok(self.settings.lock().unwrap().clone())
    }

    fn write(&self, _: &Settings, after: &Settings) -> Result<Settings, Error> {
        *self.settings.lock().unwrap() = after.clone();
        self.read()
    }

    fn reshape_from(&self, stored: &Settings, setting: Setting, draft: Settings) -> Settings {
        if stored
            .input(Setting::Magnetic(4, Magnetic::Actuation))
            .is_none()
        {
            return draft;
        }
        let draft = sample_functions().reshape(stored, setting, draft, Setting::Key);
        pairs::reshape(stored, setting, draft)
    }

    fn select_profile(&self, number: u8) -> Result<Settings, Error> {
        let mut settings = self.settings.lock().unwrap();
        settings.profiles = settings.profiles.map(|profiles| Profiles {
            active: number,
            ..profiles
        });
        Ok(settings.clone())
    }

    fn restore_factory(&self) -> Result<Settings, Error> {
        *self.settings.lock().unwrap() = self.factory.clone();
        self.read()
    }
}

fn choices(names: &[&'static str]) -> Arc<[Choice]> {
    let numbered = (0..).zip(names);
    numbered
        .map(|(value, label)| Choice { value, label })
        .collect()
}

fn settings(origin: Origin) -> Settings {
    let mut settings = Settings::new(Storage::Device, origin);
    settings.can_restore_factory = true;
    settings
}

fn actions() -> Arc<[Choice]> {
    choices(&[
        "Lewy przycisk myszy",
        "Prawy przycisk myszy",
        "Środkowy przycisk myszy",
        "Wstecz",
        "Dalej",
        "Następny poziom DPI",
        "Głośniej",
        "Ciszej",
    ])
}

fn sample_functions() -> Functions {
    Functions {
        kinds: &[functions::DKS, functions::MOD_TAP, functions::TOGGLE],
        keys: &[
            4, 5, 6, 7, 8, 9, 10, 11, 12, 13, 14, 15, 16, 17, 18, 19, 20, 21, 22, 23, 24, 25, 26,
            27, 28, 29, 44, 225,
        ],
        time: 40,
        has_toggle_delay: false,
        points: Some(([10, 30, 30, 10], 400)),
        hides_travel: false,
    }
}

fn keyboard() -> Settings {
    let actions = choices(&["Fabryczne", "Głośniej", "Ciszej", "Odtwarzaj lub wstrzymaj"]);
    let mut settings = settings(Origin::Device)
        .with(
            Setting::PollingRate,
            Input::choice(2, &choices(&["1000 Hz", "4000 Hz", "8000 Hz"])),
        )
        .with(
            Setting::ActuationPoint,
            Input::range(120, 10..=400, 5, Unit::Travel),
        )
        .with(Setting::RapidTrigger, Input::Toggle(true))
        .with(
            Setting::RapidTriggerPress,
            Input::range(30, 5..=200, 5, Unit::Travel),
        )
        .with(
            Setting::RapidTriggerRelease,
            Input::range(45, 5..=200, 5, Unit::Travel),
        )
        .with(
            Setting::TopDeadZone,
            Input::range(20, 0..=100, 5, Unit::Travel),
        )
        .with(
            Setting::BottomDeadZone,
            Input::range(25, 0..=100, 5, Unit::Travel),
        )
        .with(Setting::LockWindowsKey, Input::Toggle(true))
        .with(Setting::SnapTap(SnapPair::LeftRight), Input::Toggle(false))
        .with(Setting::SnapTap(SnapPair::ForwardBack), Input::Toggle(true));
    settings = pairs::reshape(
        &settings,
        Setting::SnapTap(SnapPair::ForwardBack),
        settings.clone(),
    );
    let functions = sample_functions();
    for &code in functions.keys {
        let own = |field| Setting::Magnetic(code.into(), field);
        settings = settings
            .with(
                own(Magnetic::Actuation),
                Input::range(if code == 26 { 80 } else { 120 }, 10..=400, 5, Unit::Travel),
            )
            .with(own(Magnetic::Rapid), Input::Toggle(code != 7))
            .with(
                own(Magnetic::Press),
                Input::range(30, 5..=200, 5, Unit::Travel),
            )
            .with(
                own(Magnetic::Release),
                Input::range(45, 5..=200, 5, Unit::Travel),
            );
        if !SnapPair::ForwardBack.keys().contains(&code) {
            settings = functions.describe(settings, code, functions::NONE, &Default::default());
        }
    }
    for code in (0x04..=0x31).chain(0x33..=0x45).chain([0x49, 0x68, 0x69]) {
        settings = settings
            .with(Setting::Key(code), Input::choice(0, &actions))
            .with(Setting::FnKey(code), Input::choice(0, &actions));
    }
    settings.profiles = Some(Profiles {
        active: 1,
        count: 3,
    });
    settings
}

/// Tak wygląda mysz, której nie da się odczytać.
fn mouse() -> Settings {
    let actions = actions();
    let buttons = [
        (MouseButton::Left, 0),
        (MouseButton::Right, 1),
        (MouseButton::Middle, 2),
        (MouseButton::Back, 3),
        (MouseButton::Forward, 4),
        (MouseButton::Dpi, 5),
        (MouseButton::WheelUp, 6),
        (MouseButton::WheelDown, 7),
        (MouseButton::Extra(6), 6),
        (MouseButton::Extra(7), 7),
    ];
    let mut settings = settings(Origin::Assumed)
        .with(
            Setting::PollingRate,
            Input::choice(1, &choices(&["500 Hz", "1000 Hz"])),
        )
        .with(Setting::WheelAcceleration, Input::Toggle(false))
        .with(
            Setting::LiftOff,
            Input::choice(0, &choices(&["1 mm", "2 mm"])),
        );
    for (button, action) in buttons {
        settings = settings.with(Setting::Button(button), Input::choice(action, &actions));
    }
    let stages = [
        (400, Rgb(255, 60, 0)),
        (800, Rgb(0, 200, 90)),
        (1600, Rgb(0, 120, 255)),
        (3200, Rgb(220, 0, 200)),
    ];
    for (number, (dpi, colour)) in (1..).zip(stages) {
        settings = settings
            .with(
                Setting::DpiStage(number),
                Input::range(dpi, 100..=18_000, 100, Unit::Dpi),
            )
            .with(Setting::DpiStageColour(number), Input::Colour(colour));
    }
    settings
}

/// Mysz z panelem bocznym i efektami tylko we własnej pamięci.
fn many_buttons() -> Settings {
    let actions = actions();
    let mut settings = settings(Origin::Device)
        .with(
            Setting::Effect,
            Input::choice(1, &choices(&["Wyłączony", "Stały kolor", "Oddychanie"])),
        )
        .with(Setting::Brightness, Input::range(4, 0..=5, 1, Unit::Level))
        .with(
            Setting::ZoneColour(LightZone::Logo),
            Input::Colour(Rgb(0, 200, 255)),
        )
        .with(
            Setting::ZoneColour(LightZone::Wheel),
            Input::Colour(Rgb(255, 60, 0)),
        );
    for button in [
        MouseButton::Left,
        MouseButton::Right,
        MouseButton::Middle,
        MouseButton::TiltLeft,
        MouseButton::TiltRight,
    ] {
        settings = settings.with(Setting::Button(button), Input::choice(0, &actions));
    }
    for number in 1..=12 {
        settings = settings.with(
            Setting::Button(MouseButton::Side { panel: 12, number }),
            Input::choice(3, &actions),
        );
    }
    settings.battery_percent = Some(64);
    settings
}

fn headset() -> Settings {
    let percent = |value| Input::range(value, 0..=100, 1, Unit::Percent);
    let mut settings = settings(Origin::Device)
        .with(Setting::Volume, percent(70))
        .with(Setting::Sidetone, percent(20))
        .with(
            Setting::NoiseCancelling,
            Input::choice(
                1,
                &choices(&["Wyłączone", "Redukcja hałasu", "Słychać otoczenie"]),
            ),
        )
        .with(Setting::NoiseCancellingLevel, percent(80))
        .with(Setting::MicrophoneVolume, percent(90))
        .with(Setting::MicrophoneMute, Input::Toggle(false))
        .with(Setting::WearDetection, Input::Toggle(true))
        .with(Setting::VolumeLimiter, Input::Toggle(false))
        .with(
            Setting::EqualiserPreset,
            Input::choice(0, &choices(&["Płaskie", "Więcej basu", "Własne"])),
        )
        .with(Setting::ScreenBrightness, percent(60))
        .with(
            Setting::ScreenTimeout,
            Input::range(5, 0..=60, 5, Unit::MinutesOrOff),
        )
        .with(
            Setting::SleepTime,
            Input::range(30, 0..=90, 5, Unit::MinutesOrOff),
        );
    let levels = [30, 28, 25, 22, 22, 24, 27, 30, 32, 29];
    for (hertz, level) in [32, 64, 125, 250, 500, 1000, 2000, 4000, 8000, 16_000]
        .into_iter()
        .zip(levels)
    {
        settings = settings.with(
            Setting::EqualiserBand(hertz),
            Input::range(level, 0..=48, 1, Unit::HalfDecibels { zero: 24 }),
        );
    }
    settings.battery_percent = Some(80);
    settings
}

fn microphone() -> Settings {
    settings(Origin::Device)
        .with(
            Setting::MicrophoneVolume,
            Input::range(60, 0..=100, 1, Unit::Percent),
        )
        .with(Setting::MicrophoneMute, Input::Toggle(false))
        .with(
            Setting::PolarPattern,
            Input::choice(0, &choices(&["Kardioida", "Dookólna", "Ósemka", "Stereo"])),
        )
        .with(Setting::HighPassFilter, Input::Toggle(true))
}

/// Po jednym urządzeniu na każdy sposób edycji. `keyboard` to nazwa klawiatury.
pub fn connected(keyboard_name: &str) -> Vec<Device> {
    // The switches below combine capabilities of several manufacturers.
    // Keep the existing identity for the OLED, dashboard and RGB fixtures.
    let keyboard_name =
        if keyboard_name == KEYBOARD && std::env::args().nth(1).as_deref() == Some("--device") {
            "HE Demo TKL"
        } else {
            keyboard_name
        };
    let device = |kind: DeviceKind, name: &str, settings, lights: Option<Shape>| Device {
        kind,
        name: name.into(),
        instance: format!("preview-{name}"),
        connection: Memory::connect(settings),
        lights: lights.map(Lights::from),
        note: String::new(),
    };
    #[cfg(windows)]
    if std::env::args().any(|arg| arg == "--steel-mice")
        && std::env::args().nth(1).as_deref() == Some("--device")
        && std::env::args().any(|arg| arg == "--mouse")
    {
        use steelngine_core::mice;
        // Rival 5, Aerox 3 i Rival 310 z geometrią sterownika i ustawieniami w pamięci.
        return [mice::RIVAL_5, 0x1836, 0x1720]
            .into_iter()
            .map(|pid| {
                let profile = mice::find(pid).expect("known preview mouse");
                device(
                    DeviceKind::Mouse,
                    mice::name(pid).unwrap(),
                    mouse(),
                    Some(Shape::zones(profile.spots())),
                )
            })
            .collect();
    }
    let mouse_zones = Shape::zones([
        Spot::new(0.5, 0.25).named(LightZone::Wheel),
        Spot::new(0.5, 0.72).named(LightZone::Logo),
        Spot::new(0.06, 0.65).named(LightZone::Left),
        Spot::new(0.94, 0.65).named(LightZone::Right),
    ]);
    vec![
        device(
            DeviceKind::Keyboard,
            keyboard_name,
            keyboard(),
            Some(Shape::Keys { full: false }),
        ),
        device(DeviceKind::Mouse, "Rival 5", mouse(), Some(mouse_zones)),
        device(DeviceKind::Mouse, "Naga X", many_buttons(), None),
        device(
            DeviceKind::Mouse,
            "Logitech G502 HERO",
            mouse()
                .with(
                    Setting::Button(MouseButton::Sniper),
                    Input::choice(5, &actions()),
                )
                .with(
                    Setting::Button(MouseButton::TiltLeft),
                    Input::choice(3, &actions()),
                )
                .with(
                    Setting::Button(MouseButton::TiltRight),
                    Input::choice(4, &actions()),
                ),
            Some(Shape::zones([
                Spot::new(0.5, 0.2),
                Spot::new(0.5, 0.8).named(LightZone::Logo),
            ])),
        ),
        device(
            DeviceKind::Headset,
            "Arctis Nova",
            headset(),
            Some(Shape::zones([
                Spot::new(0.09, 0.64).named(LightZone::Left),
                Spot::new(0.91, 0.64).named(LightZone::Right),
            ])),
        ),
        device(
            DeviceKind::Headset,
            "Arctis Nova Pro Wireless",
            headset(),
            None,
        ),
        device(
            DeviceKind::Wheel,
            "Logitech G29",
            Settings::new(Storage::Device, Origin::Device),
            None,
        ),
        device(
            DeviceKind::Microphone,
            "QuadCast 2",
            microphone(),
            Some(Shape::line(Element::Microphone, 6)),
        ),
        device(
            DeviceKind::Gpu,
            "RTX 5080",
            Settings::new(Storage::Device, Origin::Device),
            Some(Shape::line(Element::Gpu, 20)),
        ),
    ]
}

pub fn detected(keyboard: &str) -> Vec<DetectedDevice> {
    connected(keyboard)
        .into_iter()
        .map(|device| DetectedDevice {
            kind: device.kind,
            name: device.name,
            instance: Some(device.instance),
            shared_rgb: device.lights.is_some(),
        })
        .collect()
}

pub const KEYBOARD: &str = "Apex 7 TKL";

pub fn mount(integration: &'static Integration, category: Option<&str>, cx: &mut App) -> PanelView {
    device_panel::mount(integration, || connected(KEYBOARD), category, cx)
}

/// Trzy poziomy, żeby na pasku było widać każdy kolor.
#[cfg(all(windows, debug_assertions))]
pub fn batteries() -> Vec<ngine_ui::Reading> {
    use ngine_core::device::Battery;
    use ngine_ui::Reading;
    let reading = |kind, name: &str, percent, charging| Reading {
        kind,
        name: name.into(),
        instance: format!("preview-{name}"),
        battery: Battery { percent, charging },
    };
    vec![
        reading(
            DeviceKind::Headset,
            "Arctis Nova Pro Wireless",
            74,
            Some(false),
        ),
        reading(DeviceKind::Mouse, "Aerox 5 Wireless", 9, Some(false)),
        reading(
            DeviceKind::Keyboard,
            "Apex Pro Mini Wireless",
            42,
            Some(true),
        ),
    ]
}
