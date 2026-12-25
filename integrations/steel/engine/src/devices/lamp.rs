//! Podkładki i światła słuchawek.

use std::sync::mpsc::{Receiver, RecvTimeoutError, Sender, channel};
use std::thread::{self, JoinHandle};
use std::time::{Duration, Instant};

use ngine_core::hid::{HidDevice, HidResult};
use steelngine_core::config::Rgb;
use steelngine_core::lamps::{self, Model};

use super::{GAP, Line, RETRY, open, plugged};

/// Słuchawki dostają kolor dopiero, gdy przestanie się zmieniać, bo część
/// z nich zapisuje go od razu w pamięci trwałej.
const CALM: Duration = Duration::from_millis(800);

pub enum Command {
    Colors(u16, Vec<Rgb>),
    /// Anuluje również odroczony zapis po wybraniu efektu urządzenia.
    Release,
    Quit,
}

pub fn spawn(present: impl Fn(Option<u16>) + Send + 'static) -> (Sender<Command>, JoinHandle<()>) {
    let (tx, rx) = channel();
    let thread = thread::spawn(move || {
        loop {
            let model = plugged(lamps::MODELS.iter().map(|m| m.pid)).and_then(lamps::find);
            let device = model.and_then(|m| open(m.pid, m.interface, 0xffc0));
            if let (Some(model), Some(device)) = (model, device) {
                present(Some(model.pid));
                if serve(&device, model, &rx).is_ok() {
                    return;
                }
                present(None);
            }
            if let Ok(Command::Quit) = rx.recv_timeout(RETRY) {
                return;
            }
        }
    });
    (tx, thread)
}

fn serve(device: &HidDevice, model: &Model, commands: &Receiver<Command>) -> HidResult<()> {
    let still = model.is_headset();
    let mut line = Line::new(device, if still { GAP } else { Duration::ZERO });
    let mut waiting: Option<(Vec<Rgb>, Instant)> = None;
    let mut shown = None;
    loop {
        let pause = waiting.as_ref().map_or(RETRY, |(_, at)| {
            at.saturating_duration_since(Instant::now())
        });
        match commands.recv_timeout(pause) {
            Ok(Command::Colors(pid, colors)) if pid == model.pid => {
                let at = Instant::now() + if still { CALM } else { Duration::ZERO };
                waiting = Some((colors, at));
            }
            Ok(Command::Colors(..)) => continue,
            Ok(Command::Release) => {
                waiting = None;
                shown = None;
            }
            Ok(Command::Quit) | Err(RecvTimeoutError::Disconnected) => return Ok(()),
            Err(RecvTimeoutError::Timeout) => drop(device.get_product_string()?),
        }
        if let Some((colors, _)) = waiting.take_if(|(_, at)| Instant::now() >= *at)
            && shown.as_ref() != Some(&colors)
        {
            line.send_all(&model.colors(&colors))?;
            shown = Some(colors);
        }
    }
}
