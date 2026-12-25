//! Podkładki i światła słuchawek.

use std::sync::mpsc::{Receiver, RecvTimeoutError, Sender, channel};
use std::thread::{self, JoinHandle};
use std::time::{Duration, Instant};

use ngine_core::hid::HidResult;
use steelngine_core::config::{Lamp, Rgb};
use steelngine_core::lamps::{self, Model};

use super::{GAP, Line, Opened, Question, RETRY, open, plugged};

/// Słuchawki dostają kolor dopiero, gdy przestanie się zmieniać, bo część
/// z nich zapisuje go od razu w pamięci trwałej.
const CALM: Duration = Duration::from_millis(800);

pub enum Command {
    Colors(u16, Vec<Rgb>),
    /// Anuluje również odroczony zapis po wybraniu efektu urządzenia.
    Release,
    Ask(Question),
    Quit,
}

#[derive(Clone, Copy)]
pub enum Channel {
    Pad,
    Headset,
}

impl Channel {
    fn matches(self, model: &Model) -> bool {
        model.is_headset() == matches!(self, Self::Headset)
    }
}

/// Słuchawki nie otrzymują klatek wspólnego RGB, zmian uśpienia ani zdarzeń
/// z gier. Do urządzenia może trafić tylko stałe ustawienie jego modelu.
pub fn headset_colors(pid: u16, settings: &Lamp) -> Option<Vec<Rgb>> {
    let model = lamps::find(pid)?;
    if settings.model != pid || !model.is_headset() {
        return None;
    }
    model.sample(&settings.lighting, &Default::default())
}

pub fn spawn(
    kind: Channel,
    present: impl Fn(Option<u16>) + Send + 'static,
) -> (Sender<Command>, JoinHandle<()>) {
    let (tx, rx) = channel();
    let thread = thread::spawn(move || {
        loop {
            let devices = lamps::MODELS.iter().filter(|model| kind.matches(model));
            let model = plugged(devices.map(|m| m.pid)).and_then(lamps::find);
            let device = model.and_then(|m| open(m.pid, m.interface, m.page));
            if let (Some(model), Some(device)) = (model, device) {
                present(Some(model.pid));
                if serve(&device, model, &rx).is_ok() {
                    return;
                }
                present(None);
            }
            match rx.recv_timeout(RETRY) {
                Ok(Command::Quit) | Err(RecvTimeoutError::Disconnected) => return,
                Ok(Command::Ask(question)) => question.answer_alone(),
                _ => {}
            }
        }
    });
    (tx, thread)
}

fn serve(opened: &Opened, model: &Model, commands: &Receiver<Command>) -> HidResult<()> {
    let device = &opened.device;
    let still = model.is_headset();
    let mut line = Line::new(device, if still { GAP } else { Duration::ZERO });
    let mut waiting: Option<(Vec<Rgb>, Instant)> = None;
    let mut shown = None;
    // W pamięci ulotnej mogła zostać ostatnia klatka animacji.
    let mut repainted = false;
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
            Ok(Command::Ask(question)) if question.is_for(opened.instance.as_deref()) => {
                let repaint = repainted && question.writes();
                if repaint {
                    let color = question.still.unwrap_or_default();
                    // Zerwane połączenie wykryje samo pytanie i odpowie panelowi.
                    let _ = line.send_all(&model.colors(&vec![color; model.zones]));
                }
                question.answer(&mut line);
                if repaint {
                    let frame = shown.take().map(|colors| (colors, Instant::now()));
                    waiting = waiting.or(frame);
                }
            }
            Ok(Command::Ask(question)) => question.answer_alone(),
            Ok(Command::Quit) | Err(RecvTimeoutError::Disconnected) => return Ok(()),
            Err(RecvTimeoutError::Timeout) => drop(device.get_product_string()?),
        }
        if let Some((colors, _)) = waiting.take_if(|(_, at)| Instant::now() >= *at)
            && shown.as_ref() != Some(&colors)
        {
            line.send_all(&model.colors(&colors))?;
            shown = Some(colors);
            repainted = true;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use steelngine_core::config::Effect;

    #[test]
    fn each_model_has_one_channel_and_headsets_reject_animation() {
        for model in &lamps::MODELS {
            assert_ne!(Channel::Pad.matches(model), Channel::Headset.matches(model));
            let mut profile = Lamp {
                model: model.pid,
                ..Default::default()
            };
            profile.lighting.color = Rgb(100, 50, 25);
            profile.lighting.brightness = 1.0;
            profile.lighting.effect = Effect::Solid;
            let expected = model
                .is_headset()
                .then(|| vec![profile.lighting.color; model.zones]);
            assert_eq!(headset_colors(model.pid, &profile), expected);
            assert!(headset_colors(0, &profile).is_none());
            for effect in [Effect::Device, Effect::Wave, Effect::Desk] {
                profile.lighting.effect = effect;
                assert!(headset_colors(model.pid, &profile).is_none());
            }
        }
    }
}
