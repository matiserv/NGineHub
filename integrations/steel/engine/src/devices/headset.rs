//! Słuchawki spoza rodziny Nova Pro: stan, ustawienia i pokrętło ChatMix.

use std::sync::mpsc::{Receiver, Sender, TryRecvError, channel};
use std::thread::{self, JoinHandle};
use std::time::{Duration, Instant};

use ngine_core::hid::HidResult;
use steelngine_core::family::HeadsetState;
use steelngine_core::headsets::{self, Model};

use super::handover::Handover;
use super::{Line, Opened, Question, RETRY, open, open_sibling, plugged};

const GAP: Duration = Duration::from_millis(30);
const REFRESH: Duration = Duration::from_secs(30);
/// Pytamy tak często, gdy pokrętło nie przysyła zdarzeń.
const FOLLOW: Duration = Duration::from_millis(500);

pub enum Command {
    Ask(Question),
    Dial(bool),
    /// Użytkownik prosi, żeby sprawdzić wszystko od nowa.
    Refresh,
    Quit,
}

pub type Event = Option<Box<HeadsetState>>;

pub fn spawn(emit: impl Fn(Event) + Send + 'static) -> (Sender<Command>, JoinHandle<()>) {
    let (tx, rx) = channel();
    let thread = thread::spawn(move || {
        let mut dial = false;
        loop {
            let model = plugged(headsets::MODELS.iter().map(|m| m.pid)).and_then(headsets::find);
            let device = model.and_then(|m| {
                let port = m.family.port;
                open(m.pid, port.interface, port.page)
            });
            if let (Some(model), Some(device)) = (model, device) {
                if serve(&device, model, &rx, &mut dial, &emit).is_ok() {
                    return;
                }
                emit(None);
            }
            match rx.recv_timeout(RETRY) {
                Ok(Command::Quit) => return,
                Ok(Command::Ask(question)) => question.answer_alone(),
                Ok(Command::Dial(on)) => dial = on,
                Ok(Command::Refresh) => {}
                Err(_) => {}
            }
        }
    });
    (tx, thread)
}

fn serve(
    opened: &Opened,
    model: &Model,
    commands: &Receiver<Command>,
    dial: &mut bool,
    emit: &impl Fn(Event),
) -> HidResult<()> {
    let control = &opened.device;
    let family = model.family;
    // Zdarzenia przychodzą osobną kolekcją, jeśli słuchawki ją mają.
    let events = (family.has_dial && family.port.page != 0xff00)
        .then(|| open_sibling(opened, model.pid, 0xff00))
        .flatten();
    let mut line = Line::new(control, GAP);
    let mut state = family.initial_state(model.pid);
    state.instance = opened.instance.clone();
    let mut shown: Option<HeadsetState> = None;
    let mut handover = Handover::new(Instant::now());
    let mut ask_at = Instant::now();
    let mut misses = 0;
    loop {
        loop {
            match commands.try_recv() {
                Ok(Command::Ask(question)) if question.is_for(opened.instance.as_deref()) => {
                    question.answer(&mut line);
                    ask_at = Instant::now();
                }
                Ok(Command::Ask(question)) => question.answer_alone(),
                Ok(Command::Dial(on)) => *dial = on,
                Ok(Command::Refresh) => {
                    handover.again(Instant::now());
                    ask_at = Instant::now();
                }
                Ok(Command::Quit) | Err(TryRecvError::Disconnected) => {
                    if let Some(packet) = family.dial(false).filter(|_| handover.is_given()) {
                        line.send(&packet)?;
                    }
                    return Ok(());
                }
                Err(TryRecvError::Empty) => break,
            }
        }
        let use_dial = *dial && family.has_dial;
        if let Some(on) = handover.turn(use_dial, Instant::now()) {
            if let Some(packet) = family.dial(on) {
                line.send(&packet)?;
            }
            ask_at = Instant::now();
        }
        if Instant::now() >= ask_at {
            ask(&mut line, model, &mut state, &mut misses)?;
            let follow = handover.is_given() && events.is_none();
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
        handover.seen(state.connected, Instant::now());
        if !handover.is_given() {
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
fn ask(line: &mut Line, model: &Model, state: &mut HeadsetState, misses: &mut u8) -> HidResult<()> {
    let mut answered = false;
    let family = model.family;
    family.begin_query(state);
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
                use steelngine_core::family::Field;
                answered |= family.queries[n]
                    .fields
                    .iter()
                    .any(|(_, field)| matches!(field, Field::Online(_) | Field::Offline(_)));
                family.apply(n, &buffer[..read], state);
                break;
            }
            family.event(&buffer[..read], state);
        }
    }
    family.finish_query(state, misses, answered);
    Ok(())
}
