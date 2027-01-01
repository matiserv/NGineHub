//! Kalibracja gałek przez kanał serwisowy pada. Kolejność i odpowiedzi według
//! dualshock-tools (MIT), patrz docs/review-pads.md.
//!
//! Dopóki pamięć trwała jest zablokowana, wynik znika po wyłączeniu pada.
//! Odblokowuje ją tylko `keep`, po wyraźnym kliknięciu, a każda zmiana blokady
//! jest sprawdzana odczytem.

use std::time::{Duration, Instant};

use ngine_core::{
    device::{Error, Exclusive, exclusive},
    gamepad::{Reach, Session, State, Step, Tuning, saved},
    protocols::reports::Port,
};

use super::{Kind, Power, REPLY, Sony, turn};

/// Mniej niż tyle nie daje zapasu, gdyby w trakcie zapisu wypadł kabel.
const LOWEST_BATTERY: u8 = 25;
const SAMPLES: u8 = 4;
/// Bez podglądu gałek trzeba uwierzyć użytkownikowi, ale nie od razu.
const BLIND_ROTATION: Duration = Duration::from_secs(15);
/// Cztery ograniczniki i środek dla obu gałek.
const LIMITS: usize = 12;

pub fn start(pad: &Sony, tuning: Tuning) -> Result<Box<dyn Session>, Error> {
    if pad.is_bluetooth || pad.kind == Kind::Adapter {
        return Err(Error::Unavailable);
    }
    let guard = exclusive(&pad.usb.id)?;
    let _turn = turn();
    let running = Running::start(pad.clone(), pad.open()?, tuning, Some(guard))?;
    Ok(Box::new(running))
}

/// Przywraca wartości sprzed pierwszego zapisu i zapisuje je na stałe.
pub fn undo(pad: &Sony) -> Result<(), Error> {
    if pad.kind != Kind::DualSense || pad.is_bluetooth {
        return Err(Error::Unavailable);
    }
    let values = saved::load(&pad.usb.id).ok_or(Error::Unavailable)?;
    let _exclusive = exclusive(&pad.usb.id)?;
    let _turn = turn();
    let port = &mut pad.open()?;
    check(pad, port)?;
    let now = limits(pad.kind, port)?;
    if let Err(error) = write_limits(pad.kind, port, &values) {
        // Blokada nadal działa, więc to tylko powrót do poprzedniego stanu.
        let _ = write_limits(pad.kind, port, &now);
        return Err(error);
    }
    make_permanent(pad.kind, port)
}

/// Odmawia zamiennikom, padom z pustą baterią i takim, których pamięci nie da
/// się zablokować. Do tej chwili kalibracja nie jest ruszona.
fn check(pad: &Sony, port: &mut dyn Port) -> Result<(), Error> {
    is_genuine(pad.kind, port)?;
    let reading = pad.next(port, super::PATIENCE)?.ok_or(Error::Asleep)?;
    match reading.power {
        Power::Known(battery) if battery.percent >= LOWEST_BATTERY => {}
        Power::Known(_) => return Err(Error::LowBattery),
        Power::Missing | Power::Absent | Power::Fault => return Err(Error::Unavailable),
    }
    if lock_state(pad.kind, port)? == Lock::Open {
        set_lock(pad.kind, port, Lock::Closed)?;
    }
    Ok(())
}

/// Zamienniki nie znają poleceń serwisowych albo się na nich zawieszają.
fn is_genuine(kind: Kind, port: &mut dyn Port) -> Result<(), Error> {
    if kind.is_dualsense() {
        let firmware = port.feature(0x20, REPLY)?;
        let year = firmware.get(8..12).and_then(|year| {
            let year = std::str::from_utf8(year).ok()?;
            year.trim().parse::<u16>().ok()
        });
        // Oprogramowanie z 2020 i 2021 roku kalibruje się inaczej.
        return match year.filter(|_| firmware.first() == Some(&0x20)) {
            None => Err(Error::OtherModel),
            Some(2020 | 2021) => Err(Error::OldFirmware),
            Some(year) if year >= 2022 => Ok(()),
            Some(_) => Err(Error::OtherModel),
        };
    }
    let firmware = port.feature(0xa3, REPLY)?;
    let address = port.feature(0x81, REPLY);
    let is_known = firmware.len() >= 49 && firmware[0] == 0xa3 && address.is_ok();
    is_known.then_some(()).ok_or(Error::OtherModel)
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Lock {
    /// Zmiany znikają po wyłączeniu.
    Closed,
    Open,
}

/// Raport o pełnej długości z opisu HID. Reszta to zera.
fn feature(port: &mut dyn Port, length: usize, start: &[u8]) -> Result<(), Error> {
    let mut report = start.to_vec();
    report.resize(length, 0);
    port.send_feature(&report)
}

/// Polecenie serwisowe DualSense i odpowiedź na nie. Obce odpowiedzi pomija.
fn command(port: &mut dyn Port, data: &[u8]) -> Result<Vec<u8>, Error> {
    const ATTEMPTS: usize = 20;
    feature(port, 64, &[&[0x80], data].concat())?;
    for _ in 0..ATTEMPTS {
        port.pause(Duration::from_millis(20));
        let reply = port.feature(0x81, REPLY)?;
        if reply.len() >= 32 && reply[0] == 0x81 && reply[1..3] == data[..2] && reply[3] == 2 {
            return Ok(reply);
        }
    }
    Err(Error::UnexpectedReply)
}

fn lock_state(kind: Kind, port: &mut dyn Port) -> Result<Lock, Error> {
    let state = if kind.is_dualsense() {
        command(port, &[0x03, 0x03])?[4]
    } else {
        feature(port, 4, &[0x08, 0xff, 0x00, 0x0c])?;
        let reply = port.feature(0x11, REPLY)?;
        *reply.get(1).ok_or(Error::UnexpectedReply)?
    };
    match state {
        0 => Ok(Lock::Open),
        1 => Ok(Lock::Closed),
        _ => Err(Error::UnexpectedReply),
    }
}

/// Zmienia blokadę i wierzy dopiero osobnemu odczytowi.
fn set_lock(kind: Kind, port: &mut dyn Port, wanted: Lock) -> Result<(), Error> {
    match (kind.is_dualsense(), wanted) {
        (true, Lock::Closed) => feature(port, 64, &[0x80, 0x03, 0x01])?,
        (true, Lock::Open) => {
            feature(port, 64, &[0x80, 0x03, 0x02, 0x65, 0x32, 0x40, 0x0c])?;
        }
        (false, Lock::Closed) => feature(port, 7, &[0xa0, 0x0a, 0x01])?,
        (false, Lock::Open) => feature(port, 7, &[0xa0, 0x0a, 0x02, 0x3e, 0x71, 0x7f, 0x89])?,
    }
    port.pause(Duration::from_millis(100));
    if kind.is_dualsense() {
        // Odpowiedź na samą blokadę trzeba odebrać, zanim padnie pytanie o stan.
        port.feature(0x81, REPLY)?;
    }
    match lock_state(kind, port)? == wanted {
        true => Ok(()),
        false => Err(Error::NotConfirmed),
    }
}

/// Odblokowanie i ponowna blokada przenoszą działające wartości do pamięci
/// trwałej. Blokujemy zawsze, także po nieudanym odblokowaniu.
fn make_permanent(kind: Kind, port: &mut dyn Port) -> Result<(), Error> {
    let opened = set_lock(kind, port, Lock::Open);
    let mut closed = set_lock(kind, port, Lock::Closed);
    if closed.is_err() {
        port.pause(Duration::from_millis(200));
        closed = set_lock(kind, port, Lock::Closed);
    }
    opened.and(closed).map_err(|_| Error::NotConfirmed)
}

fn limits(kind: Kind, port: &mut dyn Port) -> Result<Vec<u16>, Error> {
    let action = if kind == Kind::Edge { 0x04 } else { 0x02 };
    let reply = command(port, &[0x0c, action])?;
    let data = reply.get(4..4 + 2 * LIMITS);
    let (words, _) = data.ok_or(Error::UnexpectedReply)?.as_chunks();
    let values: Vec<_> = words.iter().copied().map(u16::from_le_bytes).collect();
    // Same zera albo same jedynki to brak danych, a nie kalibracja.
    let is_real = values.iter().any(|value| ![0, u16::MAX].contains(value));
    is_real.then_some(values).ok_or(Error::UnexpectedReply)
}

/// Działa tylko przy zamkniętej blokadzie, więc zły zapis zniknie po restarcie.
fn write_limits(kind: Kind, port: &mut dyn Port, values: &[u16]) -> Result<(), Error> {
    if values.len() != LIMITS || lock_state(kind, port)? != Lock::Closed {
        return Err(Error::NotConfirmed);
    }
    let mut report = vec![0x80, 0x0c, 0x01];
    report.extend(values.iter().flat_map(|value| value.to_le_bytes()));
    feature(port, 64, &report)?;
    port.pause(Duration::from_millis(100));
    match limits(kind, port)? == values {
        true => Ok(()),
        false => Err(Error::NotConfirmed),
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Action {
    Begin = 1,
    End = 2,
    Sample = 3,
}

fn act(kind: Kind, port: &mut dyn Port, action: Action, tuning: Tuning) -> Result<(), Error> {
    let what = match tuning {
        Tuning::Centre => 1,
        Tuning::Range => 2,
    };
    let data = [action as u8, 1, what];
    let is_end = action == Action::End;
    if !kind.is_dualsense() {
        feature(port, 6, &[&[0x90][..], &data].concat())?;
        port.pause(Duration::from_millis(200));
        let first = port.feature(0x91, REPLY)?;
        let second = port.feature(0x92, REPLY)?;
        let (state, result) = if is_end { (2, 1) } else { (1, 0xff) };
        let is_done = first.starts_with(&[0x91, 1, what, state])
            && second.starts_with(&[0x92, 1, what, result]);
        return is_done.then_some(()).ok_or(Error::NotConfirmed);
    }
    let mut ask = |expected: &[[u8; 3]]| {
        feature(port, 10, &[&[0x82][..], &data].concat())?;
        port.pause(Duration::from_millis(20));
        let reply = port.feature(0x83, REPLY)?;
        let mut expected = expected.iter();
        let is_known =
            expected.any(|expected| reply[..1] == [0x83] && reply[1..].starts_with(expected));
        is_known.then_some(()).ok_or(Error::NotConfirmed)
    };
    if !is_end {
        return ask(&[[1, what, 1]]);
    }
    if kind != Kind::Edge {
        return ask(&[[1, what, 2]]);
    }
    // Edge kończy osobno każdy z dwóch wymiennych modułów.
    ask(&[[1, what, 1]])?;
    match tuning {
        Tuning::Centre => ask(&[[1, 1, 3], [1, 3, 0x12]]),
        Tuning::Range => ask(&[[1, 2, 3]]),
    }
}

/// Kalibracja w toku. `limits` to jedyna kopia poprzednich wartości.
struct Running<P: Port> {
    pad: Sony,
    port: P,
    tuning: Tuning,
    step: Step,
    /// DualShock 4 nie ma odczytu wartości, więc wraca do nich restartem.
    limits: Option<Vec<u16>>,
    rotated: [Reach; 2],
    has_state: bool,
    began: Instant,
    is_settled: bool,
    _guard: Option<Exclusive>,
}

impl<P: Port> Running<P> {
    fn start(
        pad: Sony,
        mut port: P,
        tuning: Tuning,
        guard: Option<Exclusive>,
    ) -> Result<Self, Error> {
        check(&pad, &mut port)?;
        let limits = match pad.kind.is_dualsense() {
            true => Some(limits(pad.kind, &mut port)?),
            false => None,
        };
        let step = match tuning {
            Tuning::Centre => Step::Release {
                sample: 1,
                of: SAMPLES,
            },
            Tuning::Range => Step::Rotate,
        };
        // Od tej chwili każde wyjście, także z błędem, przywraca wartości.
        let mut running = Self {
            pad,
            port,
            tuning,
            step,
            limits,
            rotated: Default::default(),
            has_state: false,
            began: Instant::now(),
            is_settled: false,
            _guard: guard,
        };
        running.act(Action::Begin)?;
        Ok(running)
    }

    fn act(&mut self, action: Action) -> Result<(), Error> {
        act(self.pad.kind, &mut self.port, action, self.tuning)
    }

    /// Koniec zakresu bez pełnego obrotu zostawiłby gałki bez skoku.
    fn has_rotated(&self) -> bool {
        match self.has_state {
            true => self.rotated.iter().all(|reach| reach.covered() >= 1.),
            false => self.began.elapsed() >= BLIND_ROTATION,
        }
    }

    fn restore(&mut self) {
        let _turn = turn();
        if self.step != Step::Check {
            // Osobnego polecenia przerwania nie ma. Wynik i tak zaraz zniknie.
            let _ = self.act(Action::End);
        }
        let kind = self.pad.kind;
        let is_back = self
            .limits
            .as_ref()
            .is_some_and(|limits| write_limits(kind, &mut self.port, limits).is_ok());
        if !is_back {
            // Restart wczytuje kalibrację z pamięci trwałej. Pad znika przy tym
            // na chwilę, więc błąd wysyłania jest spodziewany.
            let _ = match kind.is_dualsense() {
                true => feature(&mut self.port, 64, &[0x80, 0x01, 0x01]),
                false => feature(&mut self.port, 7, &[0xa0, 0x04, 0x01]),
            };
        }
    }
}

impl<P: Port + Send> Session for Running<P> {
    fn step(&self) -> Step {
        self.step
    }

    fn state(&mut self) -> Result<Option<State>, Error> {
        let reading = self.pad.next(&mut self.port, Duration::from_millis(50))?;
        let Some(reading) = reading else {
            return Ok(None);
        };
        self.has_state = true;
        for (reach, tilt) in self.rotated.iter_mut().zip(reading.state.sticks) {
            if let Some(tilt) = tilt {
                reach.add(tilt);
            }
        }
        Ok(Some(reading.state))
    }

    fn advance(&mut self) -> Result<Step, Error> {
        let _turn = turn();
        match self.step {
            Step::Release { sample, of } => {
                self.port.pause(Duration::from_millis(150));
                self.act(Action::Sample)?;
                if sample < of {
                    self.step = Step::Release {
                        sample: sample + 1,
                        of,
                    };
                } else {
                    self.port.pause(Duration::from_millis(700));
                    self.act(Action::End)?;
                    self.step = Step::Check;
                }
            }
            Step::Rotate if self.has_rotated() => {
                self.act(Action::End)?;
                self.step = Step::Check;
            }
            Step::Rotate | Step::Check => {}
        }
        Ok(self.step)
    }

    /// Moduły Edge mają własną blokadę, której nie da się zdjąć bez lutowania.
    fn lasts(&self) -> bool {
        self.pad.kind != Kind::Edge
    }

    fn keep(mut self: Box<Self>) -> Result<(), Error> {
        if self.step != Step::Check {
            return Err(Error::NotConfirmed);
        }
        if self.pad.kind == Kind::Edge {
            self.is_settled = true;
            return Ok(());
        }
        let _turn = turn();
        if let Some(limits) = &self.limits {
            // Bez zapasowej kopii nie ruszamy pamięci trwałej.
            saved::store_first(&self.pad.usb.id, limits).map_err(|_| Error::HistoryUnavailable)?;
        }
        // Po próbie zapisu stara kopia nie opisuje już pamięci pada.
        self.is_settled = true;
        make_permanent(self.pad.kind, &mut self.port)
    }
}

impl<P: Port> Drop for Running<P> {
    fn drop(&mut self) {
        if !self.is_settled {
            self.restore();
        }
    }
}

#[cfg(test)]
mod tests;
