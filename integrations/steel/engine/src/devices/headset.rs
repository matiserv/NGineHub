//! Słuchawki spoza rodziny Nova Pro: stan, ustawienia i pokrętło ChatMix.

use std::collections::BTreeMap;
use std::sync::mpsc::{Receiver, Sender, TryRecvError, channel};
use std::thread::{self, JoinHandle};
use std::time::{Duration, Instant};

use ngine_core::hid::{HidDevice, HidResult};
use steelngine_core::config::Headset;
use steelngine_core::headsets::{self, HeadsetState, Model};

use super::{Line, RETRY, open, open_exact, plugged};

const GAP: Duration = Duration::from_millis(30);
const REFRESH: Duration = Duration::from_secs(30);
/// Pytamy tak często, gdy pokrętło nie przysyła zdarzeń.
const FOLLOW: Duration = Duration::from_millis(500);
const SAVE_AFTER: Duration = Duration::from_secs(2);

pub enum Command {
    Apply(Box<Headset>),
    Dial(bool),
    Quit,
}

pub type Event = Option<Box<HeadsetState>>;

pub fn spawn(emit: impl Fn(Event) + Send + 'static) -> (Sender<Command>, JoinHandle<()>) {
    let (tx, rx) = channel();
    let thread = thread::spawn(move || {
        let mut wanted = Headset::default();
        let mut dial = false;
        loop {
            let model = plugged(headsets::MODELS.iter().map(|m| m.pid)).and_then(headsets::find);
            let device = model.and_then(|m| open(m.pid, m.family.interface, m.family.page));
            if let (Some(model), Some(device)) = (model, device) {
                if serve(&device, model, &rx, &mut wanted, &mut dial, &emit).is_ok() {
                    return;
                }
                emit(None);
            }
            match rx.recv_timeout(RETRY) {
                Ok(Command::Quit) => return,
                Ok(Command::Apply(headset)) => wanted = *headset,
                Ok(Command::Dial(on)) => dial = on,
                Err(_) => {}
            }
        }
    });
    (tx, thread)
}

fn serve(
    control: &HidDevice,
    model: &Model,
    commands: &Receiver<Command>,
    wanted: &mut Headset,
    dial: &mut bool,
    emit: &impl Fn(Event),
) -> HidResult<()> {
    let family = model.family;
    // Zdarzenia przychodzą osobną kolekcją, jeśli słuchawki ją mają.
    let events = (family.has_dial && family.page != 0xff00)
        .then(|| open_exact(model.pid, None, 0xff00))
        .flatten();
    let mut line = Line::new(control, GAP);
    let mut state = HeadsetState {
        model: model.pid,
        // Kto nie umie powiedzieć, czy jest włączony, uchodzi za włączonego.
        connected: family.queries().is_empty(),
        ..Default::default()
    };
    let mut shown: Option<HeadsetState> = None;
    let mut sent: BTreeMap<String, u8> = BTreeMap::new();
    let mut fresh = true;
    let mut dialed = false;
    let mut save_at: Option<Instant> = None;
    let mut ask_at = Instant::now();
    loop {
        loop {
            match commands.try_recv() {
                Ok(Command::Apply(headset)) => *wanted = *headset,
                Ok(Command::Dial(on)) => *dial = on,
                Ok(Command::Quit) | Err(TryRecvError::Disconnected) => {
                    if save_at.is_some() {
                        line.send(&family.save())?;
                    }
                    if let Some(packet) = family.dial(false).filter(|_| dialed) {
                        line.send(&packet)?;
                    }
                    return Ok(());
                }
                Err(TryRecvError::Empty) => break,
            }
        }
        // Bez zgody użytkownika tylko odczytujemy stan.
        let ours = wanted.model == model.pid && wanted.managed;
        let use_dial = ours && *dial && family.has_dial;
        if use_dial != dialed {
            if let Some(packet) = family.dial(use_dial) {
                line.send(&packet)?;
            }
            dialed = use_dial;
            ask_at = Instant::now();
        }
        if ours {
            for (id, value) in &wanted.values {
                if sent.get(id) == Some(value) {
                    continue;
                }
                if let Some(packet) = family.set(id, *value) {
                    line.send(&packet)?;
                    state.values.insert(id.clone(), *value);
                    // Po podłączeniu tylko przypominamy to, co już zapisane.
                    if !fresh {
                        save_at = Some(Instant::now() + SAVE_AFTER);
                    }
                }
                sent.insert(id.clone(), *value);
            }
            fresh = false;
        }
        if save_at.is_some_and(|at| Instant::now() >= at) {
            line.send(&family.save())?;
            save_at = None;
        }
        if Instant::now() >= ask_at {
            ask(&mut line, model, &mut state)?;
            let follow = dialed && events.is_none();
            ask_at = Instant::now() + if follow { FOLLOW } else { REFRESH };
        }

        let mut buffer = [0; 64];
        for (device, timeout) in [(events.as_ref(), 50), (Some(control), 10)] {
            let Some(device) = device else { continue };
            let mut wait = timeout;
            for _ in 0..super::MAX_DRAIN {
                let read = device.read_timeout(&mut buffer, wait)?;
                if read == 0 {
                    break;
                }
                if family.event(&buffer[..read], &mut state) {
                    ask_at = ask_at.min(Instant::now() + Duration::from_millis(200));
                }
                wait = 0;
            }
        }
        if events.is_none() {
            thread::sleep(Duration::from_millis(40));
        }
        if !dialed {
            state.dial = None;
        }
        if shown.as_ref() != Some(&state) {
            emit(Some(Box::new(state.clone())));
            shown = Some(state.clone());
        }
    }
}

/// Zadaje wszystkie pytania o stan. Brak odpowiedzi nie jest błędem, bo
/// wyłączone słuchawki milczą.
fn ask(line: &mut Line, model: &Model, state: &mut HeadsetState) -> HidResult<()> {
    let family = model.family;
    let mut buffer = [0; 64];
    for (n, packet) in family.queries().iter().enumerate() {
        let device = line.device;
        for _ in 0..super::MAX_DRAIN {
            let count = device.read_timeout(&mut buffer, 0)?;
            if count == 0 {
                break;
            }
            family.event(&buffer[..count], state);
        }
        line.send(packet)?;
        let until = Instant::now() + Duration::from_millis(150);
        while let Some(left) = until.checked_duration_since(Instant::now()) {
            let read = device.read_timeout(&mut buffer, left.as_millis().max(1) as i32)?;
            if read == 0 {
                break;
            }
            if family.answers(n, &buffer[..read]) {
                family.apply(n, &buffer[..read], state);
                break;
            }
            family.event(&buffer[..read], state);
        }
    }
    Ok(())
}
