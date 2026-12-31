//! Udawany pad (`--device --gamepad`): gałki same się obracają, a kalibracja
//! przechodzi przez wszystkie kroki. Dodatkowe `--bare` usuwa ustawienia, jak
//! w padach Xbox, a `--own-memory` pokazuje pada, który ma w sobie profile
//! i przypisania przycisków.

use std::{
    sync::{Arc, Mutex},
    time::{Duration, Instant},
};

use ngine_core::{
    config::Rgb,
    device::{
        Choice, Connection, Error, Hand, Input, Origin, Profiles, Setting, Settings, StickPart,
        Storage, TravelPart, TriggerPart, Unit,
    },
    gamepad::{
        Button, Buttons, Extra, Gamepad, Live, Marks, Motor, Session, State, Step, Tilt, Tuning,
        Undo,
    },
    t,
};
use ngine_ui::{DetectedDevice, DeviceKind, device_panel::Device};

const TURN: Duration = Duration::from_secs(3);

struct Demo(Mutex<Settings>);

/// Zegar podglądu.
#[derive(Clone, Copy)]
struct Moving(Instant);

impl Moving {
    fn now(self) -> State {
        let turn = self.0.elapsed().as_secs_f32() / TURN.as_secs_f32() * std::f32::consts::TAU;
        let tilt = |turn: f32| Tilt {
            x: turn.cos() * 0.97,
            y: turn.sin(),
        };
        State {
            sticks: [Some(tilt(turn)), Some(tilt(-turn))],
            triggers: [Some((turn.sin() + 1.) / 2.), Some((turn.cos() + 1.) / 2.)],
            buttons: Buttons::default()
                .with(Button::South, turn.sin() > 0.)
                .with(Button::Up, turn.cos() > 0.),
        }
    }
}

impl Live for Moving {
    fn state(&mut self) -> Result<Option<State>, Error> {
        std::thread::sleep(Duration::from_millis(8));
        Ok(Some(self.now()))
    }
}

struct Calibration(Moving, Step);

impl Session for Calibration {
    fn step(&self) -> Step {
        self.1
    }

    fn state(&mut self) -> Result<Option<State>, Error> {
        self.0.state()
    }

    fn advance(&mut self) -> Result<Step, Error> {
        self.1 = match self.1 {
            Step::Release { sample, of } if sample < of => Step::Release {
                sample: sample + 1,
                of,
            },
            _ => Step::Check,
        };
        Ok(self.1)
    }

    fn keep(self: Box<Self>) -> Result<(), Error> {
        Ok(())
    }
}

impl Gamepad for Demo {
    fn marks(&self) -> Marks {
        match has_memory() {
            true => Marks::Letters,
            false => Marks::Shapes,
        }
    }

    fn buttons(&self) -> Buttons {
        let shown = if has_memory() { 17 } else { 24 };
        Button::ALL.into_iter().take(shown).collect()
    }

    fn watch(&self) -> Result<Box<dyn Live>, Error> {
        Ok(Box::new(Moving(Instant::now())))
    }

    fn motors(&self) -> &'static [Motor] {
        &[
            Motor::Strong,
            Motor::Weak,
            Motor::LeftTrigger,
            Motor::RightTrigger,
        ]
    }

    fn pulse(&self, _: Motor) -> Result<(), Error> {
        std::thread::sleep(Duration::from_millis(500));
        Ok(())
    }

    fn tunings(&self) -> &'static [Tuning] {
        match has_memory() {
            true => &[],
            false => &[Tuning::Centre, Tuning::Range],
        }
    }

    fn tune(&self, tuning: Tuning) -> Result<Box<dyn Session>, Error> {
        let step = match tuning {
            Tuning::Centre => Step::Release { sample: 1, of: 4 },
            Tuning::Range => Step::Rotate,
        };
        Ok(Box::new(Calibration(Moving(Instant::now()), step)))
    }

    fn undo(&self) -> Option<Undo> {
        Some(Undo::Previous)
    }

    fn undo_tuning(&self) -> Result<(), Error> {
        Ok(())
    }
}

impl Connection for Demo {
    fn gamepad(&self) -> Option<&dyn Gamepad> {
        Some(self)
    }

    fn read(&self) -> Result<Settings, Error> {
        Ok(self.0.lock().unwrap().clone())
    }

    fn write(&self, _: &Settings, after: &Settings) -> Result<Settings, Error> {
        *self.0.lock().unwrap() = after.clone();
        self.read()
    }
}

fn has_memory() -> bool {
    std::env::args().any(|arg| arg == "--own-memory")
}

fn name() -> &'static str {
    match has_memory() {
        true => "Flydigi Vader 5 Pro",
        false => "Sony DualSense",
    }
}

fn choice(value: u32, names: &[(u32, &'static str)]) -> Input {
    Input::choice(value, &Choice::list(names))
}

fn own_memory() -> Settings {
    let percent = |value| Input::range(value, 0..=100, 1, Unit::Percent);
    let mut settings = Settings::new(Storage::Device, Origin::Device);
    settings.battery_percent = Some(80);
    settings.charging = Some(false);
    settings.profiles = Some(Profiles {
        active: 2,
        count: 4,
    });
    let curves = [
        (0, t!("pad.curve.linear")),
        (1, t!("pad.curve.fast")),
        (2, t!("pad.curve.slow")),
        (3, t!("pad.curve.own")),
    ];
    let shapes = [(0, t!("pad.shape.round")), (1, t!("pad.shape.raw"))];
    for hand in Hand::ALL {
        let stick = |part| Setting::Stick(hand, part);
        let travel = |part| Setting::Travel(hand, part);
        settings = settings
            .with(stick(StickPart::Start), percent(5))
            .with(stick(StickPart::End), percent(100))
            .with(stick(StickPart::Curve), choice(3, &curves))
            .with(stick(StickPart::Shape), choice(0, &shapes))
            .with(stick(StickPart::InvertX), Input::Toggle(false))
            .with(stick(StickPart::InvertY), Input::Toggle(false))
            .with(travel(TravelPart::Start), percent(5))
            .with(travel(TravelPart::End), percent(95))
            .with(travel(TravelPart::Hair), Input::Toggle(true));
    }
    let rates = [(0, "250 Hz"), (1, "500 Hz"), (2, "1000 Hz")];
    let bits = [(1, "8 bit"), (2, "10 bit"), (3, "12 bit")];
    let sleep = [(5, "5 min"), (15, "15 min"), (0, t!("device.off"))];
    let effects = [
        (0, t!("device.light.off")),
        (1, t!("device.light.static")),
        (2, t!("device.light.breathing")),
        (3, t!("device.light.spectrum")),
        (4, t!("pad.light.rainbow")),
    ];
    settings = settings
        .with(Setting::PollingRate, choice(2, &rates))
        .with(Setting::AutoCalibration, Input::Toggle(true))
        .with(Setting::StickResolution, choice(3, &bits))
        .with(Setting::SwapSticks, Input::Toggle(false))
        .with(Setting::SwapTriggers, Input::Toggle(false))
        .with(Setting::SleepTime, choice(15, &sleep))
        .with(Setting::Effect, choice(1, &effects))
        .with(Setting::Colour(1), Input::Colour(Rgb(0, 160, 255)))
        .with(Setting::Brightness, percent(80))
        .with(Setting::SwapStickAndDpad, Input::Toggle(false))
        .with(Setting::NoDiagonals, Input::Toggle(true))
        .with(Setting::PadProfile(1), Input::Toggle(true))
        .with(Setting::PadProfile(2), Input::Toggle(false));
    for motor in [
        Motor::Strong,
        Motor::Weak,
        Motor::LeftTrigger,
        Motor::RightTrigger,
    ] {
        settings = settings.with(Setting::Motor(motor), percent(75));
    }
    let mut targets: Vec<_> = (0..)
        .zip(Button::ALL.into_iter().take(18))
        .map(|(value, button)| (value, button.label(Marks::Letters)))
        .collect();
    targets.push((99, t!("device.key.disabled")));
    for (value, button) in (0..).zip(Button::ALL.into_iter().take(17)) {
        settings = settings.with(Setting::PadButton(button), choice(value, &targets));
    }
    use Extra::{C, LM, M1, M2, M3, M4, RM, Z};
    for (value, button) in (0..).zip([C, Z, M1, M2, M3, M4, LM, RM]) {
        let value = if value < 5 { 99 } else { value };
        settings = settings.with(Setting::PadExtra(button), choice(value, &targets));
    }
    settings
}

fn settings() -> Settings {
    if has_memory() {
        return own_memory();
    }
    let mut settings = Settings::new(Storage::UntilReconnected, Origin::Assumed);
    settings.battery_percent = Some(70);
    settings.charging = Some(false);
    if std::env::args().any(|arg| arg == "--bare") {
        return settings;
    }
    let level = |value| Input::range(value, 1..=8, 1, Unit::Level);
    settings = settings
        .with(Setting::LightBar, Input::Colour(Rgb(0, 80, 255)))
        .with(
            Setting::PlayerLights,
            choice(1, &[(0, "0"), (1, "1"), (2, "2"), (3, "3")]),
        )
        .with(Setting::VibrationStrength, level(8))
        .with(Setting::TriggerForce, level(5));
    for hand in [Hand::Left, Hand::Right] {
        let part = |part| Setting::Trigger(hand, part);
        let effects = [(0, t!("pad.effect.off")), (1, t!("pad.effect.weapon"))];
        settings = settings
            .with(part(TriggerPart::Effect), choice(1, &effects))
            .with(part(TriggerPart::Start), level(2))
            .with(part(TriggerPart::End), level(4))
            .with(part(TriggerPart::Strength), level(4));
    }
    settings
}

pub fn connected() -> Vec<Device> {
    vec![Device {
        kind: DeviceKind::Gamepad,
        name: name().into(),
        instance: "preview-pad".into(),
        connection: Some(Arc::new(Demo(Mutex::new(settings())))),
        lights: None,
        note: String::new(),
    }]
}

pub fn detected() -> Vec<DetectedDevice> {
    vec![DetectedDevice {
        kind: DeviceKind::Gamepad,
        name: name().into(),
        instance: Some("preview-pad".into()),
        shared_rgb: false,
    }]
}
