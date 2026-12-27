//! Stacja Arctis Nova Pro: ustawienia, pokrętło i ekran.

use std::sync::mpsc::{Receiver, Sender, TryRecvError, channel};
use std::thread::{self, JoinHandle};
use std::time::{Duration, Instant};

use ngine_core::hid::{HidDevice, HidResult};
use ngine_oled::Bitmap;
use steelngine_core::nova::{self, NovaState};

use super::handover::Handover;
use super::{Line, Opened, Question, RETRY, open_exact, open_sibling, plugged};

const REFRESH: Duration = Duration::from_secs(60);

pub enum Command {
    Ask(Question),
    Dial(bool),
    /// Użytkownik prosi, żeby sprawdzić wszystko od nowa.
    Refresh,
    /// `None` oddaje ekran stacji.
    Screen(Option<Bitmap>),
    Quit,
}

#[derive(Clone, Debug)]
pub enum Event {
    State(Option<Box<NovaState>>),
    /// Gra i Czat, 0–100.
    Dial(u8, u8),
}

pub fn spawn(emit: impl Fn(Event) + Send + 'static) -> (Sender<Command>, JoinHandle<()>) {
    let (tx, rx) = channel();
    let thread = thread::spawn(move || {
        let mut dial = false;
        loop {
            let model = plugged(nova::MODELS.iter().map(|station| station.pid));
            let control = model.and_then(|pid| open_exact(pid, Some(4), 0xffc0));
            let events = (model.zip(control.as_ref()))
                .and_then(|(pid, control)| open_sibling(control, pid, 0xff00));
            if let (Some(pid), Some(control), Some(events)) = (model, control, events) {
                match serve(pid, &control, &events, &rx, &mut dial, &emit) {
                    Ok(()) => return,
                    Err(_) => emit(Event::State(None)),
                }
            }
            let until = Instant::now() + RETRY;
            while Instant::now() < until {
                match rx.recv_timeout(Duration::from_millis(200)) {
                    Ok(Command::Dial(on)) => dial = on,
                    Ok(Command::Refresh) => break,
                    Ok(Command::Ask(question)) => question.answer_alone(),
                    Ok(Command::Quit) => return,
                    Err(std::sync::mpsc::RecvTimeoutError::Disconnected) => return,
                    _ => {}
                }
            }
        }
    });
    (tx, thread)
}

fn serve(
    model: u16,
    Opened {
        device: control,
        instance,
        ..
    }: &Opened,
    events: &HidDevice,
    commands: &Receiver<Command>,
    dial: &mut bool,
    emit: &impl Fn(Event),
) -> HidResult<()> {
    let send = |reports: &[nova::Report]| -> HidResult<()> {
        reports.iter().try_for_each(|r| control.write(r).map(drop))
    };
    let mut state = NovaState {
        model,
        instance: instance.clone(),
        connected: nova::is_wired(model),
        ..Default::default()
    };
    let mut refresh_at = Instant::now();
    let mut drawing = false;
    let _oled = crate::display::mount(model, instance.as_deref());
    let _extra = super::extra_oled::follow(steelngine_core::oled::STATION, instance.as_deref());
    let mut handover = Handover::new(Instant::now());
    emit(Event::State(Some(Box::new(state.clone()))));

    loop {
        if Instant::now() >= refresh_at {
            send(&nova::queries())?;
            refresh_at = Instant::now() + REFRESH;
        }
        let mut screen = None;
        loop {
            match commands.try_recv() {
                Ok(Command::Dial(on)) => {
                    *dial = on;
                    if !on && std::mem::take(&mut state.dial_report) {
                        emit(Event::State(Some(Box::new(state.clone()))));
                    }
                }
                Ok(Command::Refresh) => {
                    handover.again(Instant::now());
                    refresh_at = Instant::now();
                }
                Ok(Command::Ask(question)) if question.is_for(instance.as_deref()) => {
                    question.answer(&mut Line::new(control, Duration::ZERO));
                    refresh_at = Instant::now();
                }
                Ok(Command::Ask(question)) => question.answer_alone(),
                // Liczy się tylko najnowsza klatka.
                Ok(Command::Screen(bitmap)) => screen = Some(bitmap),
                Ok(Command::Quit) | Err(TryRecvError::Disconnected) => {
                    if drawing {
                        send(&[nova::release_screen()])?;
                    }
                    if handover.is_given() {
                        send(&nova::chatmix(false))?;
                    }
                    return Ok(());
                }
                Err(TryRecvError::Empty) => break,
            }
        }
        if let Some(on) = handover.turn(*dial, Instant::now()) {
            send(&nova::chatmix(on))?;
            refresh_at = Instant::now();
        }
        match screen {
            Some(Some(bitmap)) => {
                let _frame = ngine_core::trace::streaming();
                for report in frame(&bitmap) {
                    control.send_feature_report(&report)?;
                }
                drawing = true;
            }
            Some(None) if drawing => {
                send(&[nova::release_screen()])?;
                drawing = false;
            }
            _ => {}
        }

        let mut buffer = [0u8; 64];
        for (device, timeout) in [(events, 10), (control, 0)] {
            for _ in 0..super::MAX_DRAIN {
                let count = device.read_timeout(&mut buffer, timeout)?;
                if count == 0 {
                    break;
                }
                let parsed = state.apply(&buffer[..count]);
                let previous = state.dial_report;
                if let Some((game, chat)) = parsed.chatmix.filter(|_| *dial && handover.is_given())
                {
                    emit(Event::Dial(game, chat));
                    state.dial_report = true;
                }
                handover.seen(state.connected, Instant::now());
                if parsed.requery {
                    refresh_at = Instant::now() + Duration::from_millis(300);
                }
                if parsed.changed || previous != state.dial_report {
                    emit(Event::State(Some(Box::new(state.clone()))));
                }
                if timeout > 0 {
                    break;
                }
            }
        }
    }
}

const PART: usize = 64;

/// Obraz idzie w dwóch połowach, kolumnami, najmłodszy bit u góry.
pub(super) fn frame(bitmap: &Bitmap) -> Vec<Vec<u8>> {
    let (width, height) = (bitmap.width(), bitmap.height());
    (0..width)
        .step_by(PART)
        .map(|left| {
            let part = PART.min(width - left);
            let mut report = vec![0u8; 1024];
            report[..6].copy_from_slice(&[
                nova::COMMAND,
                0x93,
                left as u8,
                0,
                part as u8,
                height as u8,
            ]);
            for x in 0..part {
                for y in 0..height {
                    if bitmap.get(left + x, y) {
                        let bit = x * height + y;
                        report[6 + bit / 8] |= 1 << (bit % 8);
                    }
                }
            }
            report
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn screen_is_sent_as_two_column_major_halves() {
        let mut bitmap = Bitmap::new(128, 64);
        bitmap.set(0, 0, true);
        bitmap.set(1, 9, true);
        bitmap.set(127, 63, true);
        let reports = frame(&bitmap);
        assert_eq!(reports.len(), 2);
        assert_eq!(reports[0][..6], [6, 0x93, 0, 0, 64, 64]);
        assert_eq!(reports[1][..6], [6, 0x93, 64, 0, 64, 64]);
        assert_eq!(reports[0][6], 1);
        assert_eq!(reports[0][6 + 8 + 1], 2);
        assert_eq!(reports[1][6 + 511], 0x80);
    }
}
