//! DualShock 4, DualSense i DualSense Edge. Opis i źródła: docs/review-pads.md.
//!
//! Raport wyjściowy ma osobną flagę dla każdej części, więc zmieniamy tylko
//! to, o co prosi użytkownik. Reszta zostaje taka, jaką ustawiła gra.

mod output;
mod tuning;

use std::{
    collections::HashMap,
    sync::{Mutex, MutexGuard, PoisonError},
    time::Duration,
};

use ngine_core::{
    adapters::UsbInstance,
    config::Rgb,
    device::{
        Battery, Choice, Connection, Error, Hand, Input, Origin, Setting, Settings, Storage,
        TriggerPart, Unit, exclusive,
    },
    gamepad::{
        self, Button, Buttons, Gamepad, Live, Marks, Motor, Session, State, Tilt, Tuning, Undo,
    },
    protocols::reports::{HidPort, Place, Port},
    t,
};

use output::{Effect, Output};

/// Pad i jego przejściówka mają jedną kolekcję: kontroler do gier.
const PLACE: Place = Place {
    interface: None,
    usages: &[(1, Some(5))],
};
/// Pad wysyła stan co najmniej sto razy na sekundę, gdy nie śpi.
const PATIENCE: Duration = Duration::from_millis(250);
/// Po zmianie trybu pierwszy pełny raport przychodzi z opóźnieniem.
const SWITCHING: Duration = Duration::from_secs(1);
/// Miejsce na najdłuższy raport kolekcji. Krótszego bufora Windows nie przyjmie.
const REPLY: usize = 64;
const PULSE: Duration = Duration::from_millis(500);

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Kind {
    DualShock4,
    /// Oficjalna przejściówka radiowa. Sama nie wie nic o kalibracji.
    Adapter,
    DualSense,
    Edge,
}

impl Kind {
    fn is_dualsense(self) -> bool {
        matches!(self, Self::DualSense | Self::Edge)
    }

    /// Raport pełny przez Bluetooth i miejsce, w którym zaczyna się stan.
    fn radio_report(self) -> (u8, usize) {
        match self.is_dualsense() {
            true => (0x31, 2),
            false => (0x11, 3),
        }
    }
}

/// Ostatnie ustawienia z programu. Pad nie pozwala ich odczytać i zapomina je
/// po wyłączeniu, więc nie zapisujemy ich też na dysku.
static LAST: Mutex<Option<HashMap<String, Settings>>> = Mutex::new(None);
/// Polecenia fabryczne odpowiadają jednym wspólnym raportem.
static TURN: Mutex<()> = Mutex::new(());

fn turn() -> MutexGuard<'static, ()> {
    TURN.lock().unwrap_or_else(PoisonError::into_inner)
}

#[derive(Clone)]
pub struct Sony {
    pub kind: Kind,
    pub usb: UsbInstance,
    pub is_bluetooth: bool,
}

/// Jeden raport wejściowy po rozpoznaniu.
#[derive(Clone, Copy, Debug, PartialEq)]
struct Reading {
    state: State,
    power: Power,
}

#[derive(Clone, Copy, Debug, PartialEq)]
enum Power {
    Known(Battery),
    /// Krótki raport nie ma baterii.
    Missing,
    /// Za przejściówką nie ma włączonego pada.
    Absent,
    /// Błąd ładowania albo temperatury. Poziom jest wtedy bez znaczenia.
    Fault,
}

impl Sony {
    fn open(&self) -> Result<HidPort, Error> {
        PLACE.open(&self.usb)
    }

    fn parse(&self, report: &[u8]) -> Option<Reading> {
        let (full, radio_start) = self.kind.radio_report();
        let start = match (self.is_bluetooth, report.first()?) {
            (false, 0x01) => 1,
            (true, id) if *id == full => {
                let (body, sum) = report.get(..78)?.split_at(74);
                (sum == output::crc(output::INPUT, body)).then_some(radio_start)?
            }
            (true, 0x01) => return short(report),
            _ => return None,
        };
        let common = report.get(start..)?;
        match self.kind.is_dualsense() {
            true => dualsense(common, self.kind == Kind::Edge),
            false => dualshock(common, self.kind == Kind::Adapter),
        }
    }

    fn next(&self, port: &mut dyn Port, wait: Duration) -> Result<Option<Reading>, Error> {
        let report = port.stream(&[], wait)?;
        Ok(report.and_then(|report| self.parse(&report)))
    }

    /// Najpierw sprawdza, co pad już wysyła. Dopiero gdy przez Bluetooth
    /// przychodzą same krótkie raporty, a na pełnym ekranie nic nie działa,
    /// odczyt danych czujników przełącza go na pełne. Zapisu to nie wymaga.
    fn reading(&self, port: &mut dyn Port, is_game_likely: bool) -> Result<Reading, Error> {
        let first = self.next(port, PATIENCE)?.ok_or(Error::Asleep)?;
        if first.power != Power::Missing || is_game_likely {
            return Ok(first);
        }
        let sensors = if self.kind.is_dualsense() { 0x05 } else { 0x02 };
        port.feature(sensors, REPLY)?;
        let (full, _) = self.kind.radio_report();
        let report = port.stream(&[full], SWITCHING)?;
        let full = report.and_then(|report| self.parse(&report));
        // Niektóre zamienniki nigdy nie przechodzą na pełne raporty.
        Ok(full.unwrap_or(first))
    }

    fn settings(&self, reading: &Reading) -> Settings {
        let last = LAST.lock().unwrap_or_else(PoisonError::into_inner);
        let last = last.as_ref().and_then(|all| all.get(&self.usb.id));
        let mut settings = last.cloned().unwrap_or_else(|| initial(self.kind));
        if let Power::Known(battery) = reading.power {
            settings.battery_percent = Some(battery.percent);
            settings.charging = battery.charging;
        }
        settings
    }

    fn remember(&self, settings: &Settings) {
        let mut kept = settings.clone();
        kept.origin = Origin::Remembered;
        kept.battery_percent = None;
        kept.charging = None;
        let mut last = LAST.lock().unwrap_or_else(PoisonError::into_inner);
        last.get_or_insert_default()
            .insert(self.usb.id.clone(), kept);
    }

    fn send(&self, port: &mut dyn Port, output: &Output) -> Result<(), Error> {
        let report = match (self.kind.is_dualsense(), self.is_bluetooth) {
            (true, false) => output.dualsense_usb(),
            (true, true) => output.dualsense_radio(),
            (false, false) => output.dualshock_usb(),
            (false, true) => output.dualshock_radio(),
        };
        port.send_output(&report)
    }

    fn apply(
        &self,
        port: &mut dyn Port,
        before: &Settings,
        after: &Settings,
    ) -> Result<Settings, Error> {
        let reading = self.next(port, PATIENCE)?.ok_or(Error::Asleep)?;
        if reading.power == Power::Absent {
            return Err(Error::Asleep);
        }
        let changed = after.changed_from(before);
        if changed.contains(&Setting::LightBar) && self.kind.is_dualsense() {
            // Bez tego pad po połączeniu dalej gra własną animację paska.
            self.send(port, &Output::take_lights())?;
        }
        let output = Output::new(self.kind, after, &changed).ok_or(Error::NotConfirmed)?;
        self.send(port, &output)?;
        // Pad nie potwierdza raportu, ale odłączony przestaje wysyłać stan.
        let reading = self.next(port, PATIENCE)?.ok_or(Error::NotConfirmed)?;
        self.remember(after);
        Ok(self.settings(&reading))
    }

    /// Edge ma nowe wibracje od początku, a DualSense od wersji 2.24.
    fn has_new_vibration(&self, port: &mut dyn Port) -> bool {
        let mut since_update = || {
            let info = port.feature(0x20, REPLY).ok()?;
            let version = info.get(44..46)?;
            Some(u16::from_le_bytes([version[0], version[1]]) >= 0x0224)
        };
        match self.kind {
            Kind::Edge => true,
            Kind::DualSense => since_update().unwrap_or(false),
            Kind::DualShock4 | Kind::Adapter => false,
        }
    }

    fn vibrate(&self, port: &mut dyn Port, motor: Motor) -> Result<(), Error> {
        let is_new = self.has_new_vibration(port);
        let level = |wanted| if motor == wanted { 0xc0 } else { 0 };
        let output = Output::motors(level(Motor::Strong), level(Motor::Weak), is_new);
        let started = self.send(port, &output);
        port.pause(PULSE);
        // Zatrzymanie wysyłamy zawsze, bo pierwszy raport mógł jednak dojść.
        self.send(port, &Output::motors(0, 0, is_new))?;
        started
    }
}

impl Connection for Sony {
    fn gamepad(&self) -> Option<&dyn Gamepad> {
        Some(self)
    }

    fn read(&self) -> Result<Settings, Error> {
        let _turn = turn();
        let reading = self.reading(&mut self.open()?, gamepad::is_game_likely())?;
        match reading.power {
            Power::Absent => Err(Error::Asleep),
            _ => Ok(self.settings(&reading)),
        }
    }

    fn battery(&self) -> Result<Option<Battery>, Error> {
        let _turn = turn();
        let reading = self.reading(&mut self.open()?, gamepad::is_game_likely())?;
        match reading.power {
            Power::Known(battery) => Ok(Some(battery)),
            Power::Missing | Power::Fault => Ok(None),
            Power::Absent => Err(Error::Asleep),
        }
    }

    fn write(&self, before: &Settings, after: &Settings) -> Result<Settings, Error> {
        let _exclusive = exclusive(&self.usb.id)?;
        let _turn = turn();
        self.apply(&mut self.open()?, before, after)
    }

    fn reshape(&self, changed: Setting, draft: Settings) -> Settings {
        reshape(changed, draft)
    }
}

impl Gamepad for Sony {
    fn marks(&self) -> Marks {
        Marks::Shapes
    }

    fn buttons(&self) -> Buttons {
        let has = |button: &Button| match button {
            Button::Mute => self.kind.is_dualsense(),
            Button::PaddleLeft | Button::PaddleRight | Button::LowerLeft | Button::LowerRight => {
                self.kind == Kind::Edge
            }
            Button::Capture => false,
            _ => true,
        };
        Button::ALL.into_iter().filter(has).collect()
    }

    fn watch(&self) -> Result<Box<dyn Live>, Error> {
        Ok(Box::new(Watch {
            port: self.open()?,
            pad: self.clone(),
        }))
    }

    fn motors(&self) -> &'static [Motor] {
        &[Motor::Strong, Motor::Weak]
    }

    fn pulse(&self, motor: Motor) -> Result<(), Error> {
        let _exclusive = exclusive(&self.usb.id)?;
        let _turn = turn();
        self.vibrate(&mut self.open()?, motor)
    }

    fn tunings(&self) -> &'static [Tuning] {
        match self.kind {
            Kind::Adapter => &[],
            _ if self.is_bluetooth => &[],
            _ => &[Tuning::Centre, Tuning::Range],
        }
    }

    fn tuning_blocked(&self) -> Option<&'static str> {
        self.is_bluetooth.then(|| t!("pad.tune.cable"))
    }

    fn tune(&self, tuning: Tuning) -> Result<Box<dyn Session>, Error> {
        tuning::start(self, tuning)
    }

    fn undo(&self) -> Option<Undo> {
        let can_store = self.kind == Kind::DualSense && !self.is_bluetooth;
        let saved = can_store.then(|| gamepad::saved::load(&self.usb.id))?;
        saved.map(|_| Undo::Previous)
    }

    fn undo_tuning(&self) -> Result<(), Error> {
        tuning::undo(self)
    }
}

struct Watch {
    port: HidPort,
    pad: Sony,
}

impl Live for Watch {
    fn state(&mut self) -> Result<Option<State>, Error> {
        let reading = self.pad.next(&mut self.port, PATIENCE)?;
        Ok(reading
            .filter(|reading| reading.power != Power::Absent)
            .map(|reading| reading.state))
    }
}

/// Krótki raport Bluetooth ma ten sam układ w obu rodzinach.
fn short(report: &[u8]) -> Option<Reading> {
    let state = State {
        sticks: sticks(report.get(1..5)?),
        triggers: triggers(report.get(8..10)?),
        buttons: buttons(report.get(5..8)?),
    };
    Some(Reading {
        state,
        power: Power::Missing,
    })
}

fn dualshock(common: &[u8], is_adapter: bool) -> Option<Reading> {
    let state = State {
        sticks: sticks(common.get(..4)?),
        triggers: triggers(common.get(7..9)?),
        buttons: buttons(common.get(4..7)?),
    };
    let status = *common.get(29)?;
    let is_absent = is_adapter && common.get(30)? & 0x04 != 0;
    let (level, has_cable) = (status & 0x0f, status & 0x10 != 0);
    let known = |percent, charging| {
        Power::Known(Battery {
            percent,
            charging: Some(charging),
        })
    };
    let power = match (has_cable, level) {
        _ if is_absent => Power::Absent,
        (true, 11) => known(100, false),
        (_, 0..=9) => known(level * 10 + 5, has_cable),
        (_, 10) => known(100, has_cable),
        _ => Power::Fault,
    };
    Some(Reading { state, power })
}

fn dualsense(common: &[u8], is_edge: bool) -> Option<Reading> {
    let mut pressed = buttons(common.get(7..10)?);
    let extra = common[9];
    let more = [
        (Button::Mute, 2, true),
        (Button::LowerLeft, 4, is_edge),
        (Button::LowerRight, 5, is_edge),
        (Button::PaddleLeft, 6, is_edge),
        (Button::PaddleRight, 7, is_edge),
    ];
    for (button, bit, exists) in more {
        pressed = pressed.with(button, exists && extra >> bit & 1 == 1);
    }
    let state = State {
        sticks: sticks(&common[..4]),
        triggers: triggers(&common[4..6]),
        buttons: pressed,
    };
    let status = *common.get(52)?;
    let percent = ((status & 0x0f) * 10 + 5).min(100);
    let known = |percent, charging| {
        Power::Known(Battery {
            percent,
            charging: Some(charging),
        })
    };
    let power = match status >> 4 {
        0 => known(percent, false),
        1 => known(percent, true),
        2 => known(100, false),
        _ => Power::Fault,
    };
    Some(Reading { state, power })
}

fn sticks(axes: &[u8]) -> [Option<Tilt>; 2] {
    [
        Some(Tilt::bytes(axes[0], axes[1])),
        Some(Tilt::bytes(axes[2], axes[3])),
    ]
}

fn triggers(levels: &[u8]) -> [Option<f32>; 2] {
    [0, 1].map(|side| Some(f32::from(levels[side]) / 255.))
}

/// Trzy bajty przycisków wspólne dla wszystkich padów Sony.
fn buttons(bytes: &[u8]) -> Buttons {
    const BITS: [(Button, usize, u8); 14] = [
        (Button::West, 0, 4),
        (Button::South, 0, 5),
        (Button::East, 0, 6),
        (Button::North, 0, 7),
        (Button::LeftShoulder, 1, 0),
        (Button::RightShoulder, 1, 1),
        (Button::LeftTrigger, 1, 2),
        (Button::RightTrigger, 1, 3),
        (Button::Select, 1, 4),
        (Button::Start, 1, 5),
        (Button::LeftStick, 1, 6),
        (Button::RightStick, 1, 7),
        (Button::Home, 2, 0),
        (Button::Touchpad, 2, 1),
    ];
    let pressed: Buttons = BITS
        .into_iter()
        .filter(|(_, byte, bit)| bytes[*byte] >> bit & 1 == 1)
        .map(|(button, ..)| button)
        .collect();
    pressed.union(crate::protocols::hat(bytes[0] & 0x0f))
}

const DEFAULT_LIGHT: Rgb = Rgb(0, 0, 64);
const FULL: u32 = 8;

/// Wartości początkowe. Pad nie podaje swoich.
fn initial(kind: Kind) -> Settings {
    let mut settings = Settings::new(Storage::UntilReconnected, Origin::Assumed)
        .with(Setting::LightBar, Input::Colour(DEFAULT_LIGHT));
    settings.notice = Some(t!("pad.notice.game"));
    if !kind.is_dualsense() {
        return settings;
    }
    let players = [
        (0, t!("device.off")),
        (1, "1"),
        (2, "2"),
        (3, "3"),
        (4, "4"),
        (5, "5"),
    ];
    let mute = [
        (0, t!("device.off")),
        (1, t!("device.on")),
        (2, t!("pad.mute_light.pulse")),
    ];
    let level = |value| Input::range(value, 1..=FULL, 1, Unit::Level);
    settings = settings
        .with(
            Setting::PlayerLights,
            Input::choice(0, &Choice::list(&players)),
        )
        .with(Setting::MuteLight, Input::choice(0, &Choice::list(&mute)))
        .with(Setting::VibrationStrength, level(FULL))
        .with(Setting::TriggerForce, level(FULL));
    for hand in [Hand::Left, Hand::Right] {
        let effects = Effect::ALL.map(|effect| (effect as u32, effect.label()));
        let effect = Input::choice(Effect::Off as u32, &Choice::list(&effects));
        settings = settings.with(Setting::Trigger(hand, TriggerPart::Effect), effect);
    }
    settings
}

/// Każdy efekt spustu ma własne suwaki.
fn reshape(changed: Setting, mut draft: Settings) -> Settings {
    use TriggerPart::{Effect as Kind, End, Frequency, Start, Strength};
    let hand = match changed {
        Setting::Trigger(hand, Kind | Start) => hand,
        _ => return draft,
    };
    let part = |part| Setting::Trigger(hand, part);
    let number = |draft: &Settings, name| draft.number(part(name));
    let effect = number(&draft, Kind).and_then(Effect::from_number);
    let old = [Start, End, Strength, Frequency].map(|name| number(&draft, name));
    draft.retain(
        |setting| !matches!(setting, Setting::Trigger(side, name) if side == hand && name != Kind),
    );
    let level = |value, limits| Input::range(value, limits, 1, Unit::Level);
    let [start, end, strength, frequency] = old;
    let strength = level(strength.unwrap_or(4), 1..=8);
    match effect {
        None | Some(Effect::Off) => draft,
        Some(Effect::Feedback) => draft
            .with(part(Start), level(start.unwrap_or(2), 0..=9))
            .with(part(Strength), strength),
        Some(Effect::Weapon) => {
            let start = start.unwrap_or(2).clamp(2, 7);
            draft
                .with(part(Start), level(start, 2..=7))
                .with(part(End), level(end.unwrap_or(start + 2), start + 1..=8))
                .with(part(Strength), strength)
        }
        Some(Effect::Vibration) => draft
            .with(part(Start), level(start.unwrap_or(2), 0..=9))
            .with(part(Strength), strength)
            .with(part(Frequency), level(frequency.unwrap_or(30), 1..=60)),
    }
}

#[cfg(test)]
mod tests;
