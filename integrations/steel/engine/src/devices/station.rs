//! Stacja Arctis Nova Pro: ustawienia, pokrętło i ekran.

use std::sync::mpsc::{Receiver, Sender, TryRecvError, channel};
use std::thread::{self, JoinHandle};
use std::time::{Duration, Instant};

use ngine_core::hid::{HidDevice, HidResult};
use ngine_oled::Bitmap;
use steelngine_core::nova::{self, NovaSetting, NovaState};

use super::{RETRY, open_exact, plugged};

const SAVE_AFTER: Duration = Duration::from_secs(2);
const REFRESH: Duration = Duration::from_secs(60);

pub enum Command {
    Set(NovaSetting),
    Dial(bool),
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
            let model = plugged(nova::MODELS.map(|(pid, _)| pid));
            let part = |page| model.and_then(|pid| open_exact(pid, Some(4), page));
            if let (Some(pid), Some(control), Some(events)) = (model, part(0xffc0), part(0xff00)) {
                match serve(pid, &control, &events, &rx, &mut dial, &emit) {
                    Ok(()) => return,
                    Err(_) => emit(Event::State(None)),
                }
            }
            // Polecenia dla odłączonej stacji nie mają adresata.
            let until = Instant::now() + RETRY;
            while Instant::now() < until {
                match rx.recv_timeout(Duration::from_millis(200)) {
                    Ok(Command::Dial(on)) => dial = on,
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
    control: &HidDevice,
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
        connected: nova::is_wired(model),
        ..Default::default()
    };
    let mut save_at: Option<Instant> = None;
    let mut refresh_at = Instant::now();
    let mut drawing = false;
    let mut dialed = false;
    emit(Event::State(Some(Box::new(state.clone()))));

    loop {
        if Instant::now() >= refresh_at {
            send(&nova::queries())?;
            refresh_at = Instant::now() + REFRESH;
        }
        if save_at.is_some_and(|at| Instant::now() >= at) {
            send(&[nova::save()])?;
            save_at = None;
        }
        let mut screen = None;
        loop {
            match commands.try_recv() {
                Ok(Command::Dial(on)) => *dial = on,
                Ok(Command::Set(setting)) => {
                    send(&setting.reports())?;
                    state.assume(setting);
                    emit(Event::State(Some(Box::new(state.clone()))));
                    save_at = Some(Instant::now() + SAVE_AFTER);
                }
                // Liczy się tylko najnowsza klatka.
                Ok(Command::Screen(bitmap)) => screen = Some(bitmap),
                Ok(Command::Quit) | Err(TryRecvError::Disconnected) => {
                    if save_at.is_some() {
                        send(&[nova::save()])?;
                    }
                    if drawing {
                        send(&[nova::release_screen()])?;
                    }
                    if dialed {
                        send(&nova::chatmix(false))?;
                    }
                    return Ok(());
                }
                Err(TryRecvError::Empty) => break,
            }
        }
        if dialed != *dial {
            send(&nova::chatmix(*dial))?;
            dialed = *dial;
            refresh_at = Instant::now();
        }
        match screen {
            Some(Some(bitmap)) => {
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
                if let Some((game, chat)) = parsed.chatmix.filter(|_| dialed) {
                    emit(Event::Dial(game, chat));
                }
                if parsed.requery {
                    refresh_at = Instant::now() + Duration::from_millis(300);
                }
                if parsed.changed {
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
fn frame(bitmap: &Bitmap) -> Vec<Vec<u8>> {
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
