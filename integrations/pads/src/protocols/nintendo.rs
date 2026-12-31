//! Joy-Con i Pro Controller do Switcha. Opis i źródła: docs/review-pads.md.
//!
//! Zapisujemy tylko dwa miejsca pamięci: własną kalibrację każdej z gałek.
//! Resztę adresów odrzuca `write_flash`, zanim cokolwiek trafi do pada.

mod sticks;

use std::{
    sync::{Mutex, MutexGuard, PoisonError},
    time::Duration,
};

use ngine_core::{
    adapters::UsbInstance,
    device::{
        Battery, Choice, Connection, Error, Input, Origin, Setting, Settings, Storage, exclusive,
    },
    gamepad::{Button, Buttons, Gamepad, Live, Marks, Motor, Session, State, Tuning, Undo},
    protocols::reports::{HidPort, Place, Port},
    t,
};

use sticks::Stick;

/// Pad przedstawia się jako kontroler do gier albo joystick.
const PLACE: Place = Place {
    interface: None,
    usages: &[(1, Some(5)), (1, Some(4))],
};
const QUIET: Duration = Duration::from_millis(150);
const REPLY: Duration = Duration::from_millis(500);
/// Brak wibracji. Każde polecenie musi je podać.
const STILL: [u8; 8] = [0x00, 0x01, 0x40, 0x40, 0x00, 0x01, 0x40, 0x40];

/// Raporty z baterią i stanem gałek.
const ANSWER: u8 = 0x21;
const FULL: [u8; 3] = [ANSWER, 0x30, 0x31];
const SIMPLE: u8 = 0x3f;

mod command {
    pub const INFO: u8 = 0x02;
    pub const MODE: u8 = 0x03;
    pub const READ_FLASH: u8 = 0x10;
    pub const WRITE_FLASH: u8 = 0x11;
    pub const SET_PLAYER: u8 = 0x30;
    pub const PLAYER: u8 = 0x31;
    pub const VIBRATION: u8 = 0x48;
}

/// Numer, którym pad podaje swój rodzaj w odpowiedzi na `INFO`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[repr(u8)]
pub enum Kind {
    Left = 1,
    Right = 2,
    Pro = 3,
}

impl Kind {
    fn sticks(self) -> &'static [Stick] {
        match self {
            Self::Left => &[Stick::Left],
            Self::Right => &[Stick::Right],
            Self::Pro => &[Stick::Left, Stick::Right],
        }
    }
}

/// Lampki od lewej dla graczy od 1 do 8, tak jak robi to konsola.
const PLAYERS: [u8; 9] = [0x0, 0x1, 0x3, 0x7, 0xf, 0x9, 0x5, 0xd, 0x6];

static TURN: Mutex<()> = Mutex::new(());

fn turn() -> MutexGuard<'static, ()> {
    TURN.lock().unwrap_or_else(PoisonError::into_inner)
}

#[derive(Clone)]
pub struct Nintendo {
    pub kind: Kind,
    pub usb: UsbInstance,
    pub is_bluetooth: bool,
}

/// Rozmowa z jednym padem. Numer rośnie z każdym raportem.
struct Talk<P: Port> {
    port: P,
    number: u8,
    is_bluetooth: bool,
}

impl<P: Port> Talk<P> {
    fn new(port: P, is_bluetooth: bool) -> Self {
        Self {
            port,
            number: 0,
            is_bluetooth,
        }
    }

    fn send(&mut self, id: u8, vibration: [u8; 8], data: &[u8]) -> Result<(), Error> {
        let mut report = vec![id, self.number];
        report.extend(vibration);
        report.extend(data);
        report.resize(if self.is_bluetooth { 49 } else { 64 }, 0);
        self.number = (self.number + 1) & 0x0f;
        self.port.send_output(&report)
    }

    /// Wysyła polecenie i czeka na jego potwierdzenie. Zbyt szybkie polecenia
    /// potrafią wyłączyć pad, stąd przerwa po każdym.
    fn command(&mut self, name: u8, data: &[u8]) -> Result<Vec<u8>, Error> {
        self.send(0x01, STILL, &[&[name], data].concat())?;
        let is_answer = |report: &[u8]| report.len() >= 15 && report[14] == name;
        let answer = self.port.matching(ANSWER, REPLY, &is_answer)?;
        let gap = if self.is_bluetooth { 60 } else { 20 };
        self.port.pause(Duration::from_millis(gap));
        let answer = answer.ok_or(Error::Asleep)?;
        match answer[13] & 0x80 {
            0 => Err(Error::UnexpectedReply),
            _ => Ok(answer),
        }
    }

    /// Przez kabel pad milczy, dopóki komputer się nie przywita.
    fn greet(&mut self) -> Result<(), Error> {
        if self.is_bluetooth || self.port.stream(&FULL, QUIET)?.is_some() {
            return Ok(());
        }
        for (step, is_needed) in [(2, true), (3, false), (2, false)] {
            let mut report = [0; 64];
            (report[0], report[1]) = (0x80, step);
            self.port.send_output(&report)?;
            let is_answer = |report: &[u8]| report.get(1) == Some(&step);
            let answer = self.port.matching(0x81, REPLY, &is_answer)?;
            if is_needed && answer.is_none() {
                return Err(Error::Unavailable);
            }
        }
        let mut report = [0; 64];
        (report[0], report[1]) = (0x80, 4);
        self.port.send_output(&report)
    }

    /// Najpierw słucha. Dopiero gdy pad nie wysyła pełnych raportów, pyta
    /// o rodzaj urządzenia: odpowiedź ma baterię, a trybu nie zmienia.
    fn battery(&mut self) -> Result<Option<Power>, Error> {
        if let Some(report) = self.port.stream(&FULL, QUIET)? {
            return Ok(power(&report));
        }
        match self.is_bluetooth {
            true => Ok(power(&self.command(command::INFO, &[])?)),
            // Przywitania przez kabel nie wysyłamy w tle.
            false => Ok(None),
        }
    }

    fn is_known(&mut self, kind: Kind) -> Result<(), Error> {
        let info = self.command(command::INFO, &[])?;
        // Licencjonowane pady mają inny układ pamięci i inny numer rodzaju.
        match info.get(17) == Some(&(kind as u8)) {
            true => Ok(()),
            false => Err(Error::OtherModel),
        }
    }

    fn read_flash(&mut self, address: u32, length: u8) -> Result<Vec<u8>, Error> {
        let place = [&address.to_le_bytes()[..], &[length]].concat();
        let answer = self.command(command::READ_FLASH, &place)?;
        if answer.get(15..20) != Some(&place) {
            return Err(Error::UnexpectedReply);
        }
        let data = answer.get(20..20 + usize::from(length));
        data.map(<[u8]>::to_vec).ok_or(Error::UnexpectedReply)
    }

    /// Jedyna droga do pamięci trwałej. Fabrycznych danych pad sam nie chroni.
    fn write_flash(&mut self, stick: Stick, data: &[u8; sticks::BLOCK]) -> Result<(), Error> {
        let mut request = stick.address().to_le_bytes().to_vec();
        request.push(sticks::BLOCK as u8);
        request.extend(data);
        let answer = self.command(command::WRITE_FLASH, &request);
        // Cisza nie znaczy, że zapisu nie było, więc rozstrzyga odczyt.
        if let Ok(answer) = &answer
            && answer.get(15) != Some(&0)
        {
            return Err(Error::NotConfirmed);
        }
        self.port.pause(Duration::from_millis(100));
        match self.read_flash(stick.address(), sticks::BLOCK as u8)? == data {
            true => Ok(()),
            false => Err(Error::NotConfirmed),
        }
    }

    /// Przełącza na pełne raporty. Zwraca `true`, gdy pad miał zwykły tryb
    /// i trzeba go potem przywrócić dla innych programów.
    fn enter_full(&mut self) -> Result<bool, Error> {
        if self.port.stream(&FULL, QUIET)?.is_some() {
            return Ok(false);
        }
        self.command(command::MODE, &[0x30])?;
        // Kablem pad w zwykłym trybie przestaje działać.
        Ok(self.is_bluetooth)
    }

    fn vibrate(&mut self, motor: Motor) -> Result<(), Error> {
        /// Pojedyncza próbka gaśnie sama, więc powtarzamy ją co 50 ms.
        const TIMES: usize = 10;
        // Najwyższe wartości z tabeli SDL. Większe mogą uszkodzić silnik.
        let one = match motor {
            Motor::Strong => [0x74, 0x00, 0x3d, 0x72],
            _ => [0x74, 0xc8, 0x3d, 0x40],
        };
        let mut both = [0; 8];
        both[..4].copy_from_slice(&one);
        both[4..].copy_from_slice(&one);
        self.command(command::VIBRATION, &[1])?;
        let mut result = Ok(());
        for _ in 0..TIMES {
            result = self.send(0x10, both, &[]);
            self.port.pause(Duration::from_millis(50));
        }
        for _ in 0..3 {
            result = result.and(self.send(0x10, STILL, &[]));
            self.port.pause(Duration::from_millis(50));
        }
        result
    }
}

/// Pięć stopni baterii i zasilanie z kabla albo konsoli.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct Power {
    step: u8,
    is_charging: bool,
    has_cable: bool,
}

impl Power {
    fn battery(self) -> Battery {
        Battery {
            percent: self.step * 25,
            charging: Some(self.is_charging),
        }
    }

    /// Zapis kasuje cały sektor, więc pad nie może w tym czasie zgasnąć.
    fn is_enough(self) -> bool {
        self.has_cable || self.step >= 2
    }
}

fn power(report: &[u8]) -> Option<Power> {
    let status = *report.get(2)?;
    let step = status >> 5;
    (step <= 4).then_some(Power {
        step,
        is_charging: status & 0x10 != 0,
        has_cable: status & 0x01 != 0,
    })
}

impl Nintendo {
    fn talk(&self) -> Result<Talk<HidPort>, Error> {
        Ok(Talk::new(PLACE.open(&self.usb)?, self.is_bluetooth))
    }

    fn settings<P: Port>(&self, talk: &mut Talk<P>) -> Result<Settings, Error> {
        talk.greet()?;
        let battery = power(&talk.command(command::INFO, &[])?).map(Power::battery);
        let lights = talk.command(command::PLAYER, &[])?;
        let lights = *lights.get(15).ok_or(Error::UnexpectedReply)?;
        let names = ["1", "2", "3", "4", "5", "6", "7", "8"];
        let mut players = vec![(0, t!("device.off"))];
        players.extend((1..).zip(names));
        // Migające lampki to nie numer gracza, tylko szukanie konsoli.
        let current = PLAYERS.iter().position(|pattern| *pattern == lights);
        let current = current.map_or(u32::MAX, |player| player as u32);
        let mut settings = Settings::new(Storage::UntilReconnected, Origin::Device).with(
            Setting::PlayerLights,
            Input::choice(current, &Choice::list(&players)),
        );
        settings.battery_percent = battery.map(|battery| battery.percent);
        settings.charging = battery.and_then(|battery| battery.charging);
        Ok(settings)
    }

    fn save<P: Port>(
        &self,
        talk: &mut Talk<P>,
        before: &Settings,
        after: &Settings,
    ) -> Result<Settings, Error> {
        talk.greet()?;
        let player = after.number(Setting::PlayerLights);
        let pattern = player.and_then(|player| PLAYERS.get(player as usize));
        talk.command(command::SET_PLAYER, &[*pattern.ok_or(Error::NotConfirmed)?])?;
        self.settings(talk)?.confirm(before, after)
    }

    fn state(&self, limits: &sticks::All, report: &[u8]) -> Option<State> {
        if !FULL.contains(report.first()?) || report.len() < 12 {
            return None;
        }
        let mut state = State {
            buttons: self.pressed(&report[3..6]),
            ..State::default()
        };
        for &stick in self.kind.sticks() {
            let raw = sticks::unpack(&report[stick.offset()..][..3]);
            state.sticks[stick as usize] = limits[stick as usize].map(|limits| limits.tilt(raw));
        }
        Some(state)
    }

    fn pressed(&self, bytes: &[u8]) -> Buttons {
        let all = self.buttons();
        BITS.into_iter()
            .filter(|(button, byte, bit)| all.has(*button) && bytes[*byte] & bit != 0)
            .map(|(button, ..)| button)
            .collect()
    }
}

const BITS: [(Button, usize, u8); 18] = [
    (Button::West, 0, 0x01),
    (Button::North, 0, 0x02),
    (Button::South, 0, 0x04),
    (Button::East, 0, 0x08),
    (Button::RightShoulder, 0, 0x40),
    (Button::RightTrigger, 0, 0x80),
    (Button::Select, 1, 0x01),
    (Button::Start, 1, 0x02),
    (Button::RightStick, 1, 0x04),
    (Button::LeftStick, 1, 0x08),
    (Button::Home, 1, 0x10),
    (Button::Capture, 1, 0x20),
    (Button::Down, 2, 0x01),
    (Button::Up, 2, 0x02),
    (Button::Right, 2, 0x04),
    (Button::Left, 2, 0x08),
    (Button::LeftShoulder, 2, 0x40),
    (Button::LeftTrigger, 2, 0x80),
];

impl Connection for Nintendo {
    fn gamepad(&self) -> Option<&dyn Gamepad> {
        Some(self)
    }

    fn read(&self) -> Result<Settings, Error> {
        let _turn = turn();
        self.settings(&mut self.talk()?)
    }

    fn battery(&self) -> Result<Option<Battery>, Error> {
        let _turn = turn();
        Ok(self.talk()?.battery()?.map(Power::battery))
    }

    fn write(&self, before: &Settings, after: &Settings) -> Result<Settings, Error> {
        let _exclusive = exclusive(&self.usb.id)?;
        let _turn = turn();
        self.save(&mut self.talk()?, before, after)
    }
}

impl Gamepad for Nintendo {
    fn marks(&self) -> Marks {
        Marks::Swapped
    }

    fn buttons(&self) -> Buttons {
        use Button::*;
        let left = [
            Up,
            Down,
            Left,
            Right,
            LeftShoulder,
            LeftTrigger,
            LeftStick,
            Select,
            Capture,
        ];
        let right = [
            South,
            East,
            West,
            North,
            RightShoulder,
            RightTrigger,
            RightStick,
            Start,
            Home,
        ];
        match self.kind {
            Kind::Left => left.into_iter().collect(),
            Kind::Right => right.into_iter().collect(),
            Kind::Pro => left.into_iter().chain(right).collect(),
        }
    }

    fn watch(&self) -> Result<Box<dyn Live>, Error> {
        let _turn = turn();
        Ok(Box::new(Watch::start(self.clone(), self.talk()?)?))
    }

    fn motors(&self) -> &'static [Motor] {
        &[Motor::Strong, Motor::Weak]
    }

    fn pulse(&self, motor: Motor) -> Result<(), Error> {
        let _exclusive = exclusive(&self.usb.id)?;
        let _turn = turn();
        let mut talk = self.talk()?;
        talk.greet()?;
        talk.vibrate(motor)
    }

    fn tunings(&self) -> &'static [Tuning] {
        &[Tuning::Centre, Tuning::Range]
    }

    fn tune(&self, tuning: Tuning) -> Result<Box<dyn Session>, Error> {
        let guard = exclusive(&self.usb.id)?;
        let _turn = turn();
        let running = sticks::Running::start(self.clone(), self.talk()?, tuning, Some(guard))?;
        Ok(Box::new(running))
    }

    fn undo(&self) -> Option<Undo> {
        Some(Undo::Factory)
    }

    fn undo_tuning(&self) -> Result<(), Error> {
        let _exclusive = exclusive(&self.usb.id)?;
        let _turn = turn();
        sticks::forget(self.kind, &mut self.talk()?)
    }
}

struct Watch<P: Port> {
    pad: Nintendo,
    talk: Talk<P>,
    limits: sticks::All,
    was_simple: bool,
}

impl<P: Port> Watch<P> {
    fn start(pad: Nintendo, mut talk: Talk<P>) -> Result<Self, Error> {
        talk.greet()?;
        let limits = sticks::read(pad.kind, &mut talk)?;
        let was_simple = talk.enter_full()?;
        Ok(Self {
            pad,
            talk,
            limits,
            was_simple,
        })
    }

    fn raw(&mut self) -> Result<Option<Vec<u8>>, Error> {
        self.talk.port.stream(&FULL, Duration::from_millis(50))
    }
}

impl<P: Port + Send> Live for Watch<P> {
    fn state(&mut self) -> Result<Option<State>, Error> {
        let report = self.raw()?;
        Ok(report.and_then(|report| self.pad.state(&self.limits, &report)))
    }
}

impl<P: Port> Drop for Watch<P> {
    fn drop(&mut self) {
        if self.was_simple {
            // Inne programy mogą znać tylko zwykły tryb.
            let _ = self.talk.command(command::MODE, &[SIMPLE]);
        }
    }
}

#[cfg(test)]
mod tests;
