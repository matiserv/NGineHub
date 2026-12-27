//! Światła podkładki.

use super::queue::{self, Receiver, Sender, channel};
use std::sync::mpsc::RecvTimeoutError;
use std::thread::{self, JoinHandle};
use std::time::Duration;

use ngine_core::hid::HidResult;
use ngine_core::layout::Element;
use ngine_core::live::Frame;
use steelngine_core::config::Rgb;
use steelngine_core::lamps::{self, Model};
use steelngine_core::packet::Packet;

use super::{Line, Opened, Present, Question, RETRY, Shown, open, plugged};

pub enum Command {
    Colors(u16, Vec<Rgb>),
    Release,
    Ask(Question),
    Quit,
}

impl queue::Command for Command {
    fn supersedes(&self, old: &Self) -> bool {
        matches!(
            (self, old),
            (
                Self::Colors(..) | Self::Release | Self::Quit,
                Self::Colors(..)
            )
        )
    }
}

pub fn spawn(present: impl Fn(Present) + Send + 'static) -> (Sender<Command>, JoinHandle<()>) {
    let (tx, rx) = channel();
    let thread = thread::spawn(move || {
        loop {
            let devices = lamps::MODELS.iter().filter(|model| !model.is_headset());
            let model = plugged(devices.map(|m| m.pid)).and_then(lamps::find);
            let device = model.and_then(|m| open(m.pid, m.interface, m.page));
            if let (Some(model), Some(device)) = (model, device) {
                present(Some((model.pid, device.instance.clone())));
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
    let mut line = Line::new(device, Duration::ZERO);
    let mut shown = Shown::new(Element::Mousepad, opened.instance.as_deref());
    // W pamięci ulotnej mogła zostać ostatnia klatka animacji.
    let mut repainted = false;
    loop {
        match commands.recv_timeout(RETRY) {
            Ok(Command::Colors(pid, zones)) if pid == model.pid => {
                if ngine_core::openrgb::external_active() {
                    shown.clear();
                    continue;
                }
                shown.send(
                    Frame {
                        zones,
                        ..Default::default()
                    },
                    |frame, _| line.send_colors(&model.colors(&frame.zones)),
                )?;
                repainted = true;
            }
            Ok(Command::Colors(..)) => {}
            Ok(Command::Release) => drop(shown.clear()),
            Ok(Command::Ask(question)) if question.is_for(opened.instance.as_deref()) => {
                let repaint = repainted && question.writes();
                let packets = repaint.then(|| {
                    if ngine_core::openrgb::external_active() {
                        return Vec::new();
                    }
                    let still = question.still.map(|rgb| shown.order().base.color(rgb));
                    resting(model, still)
                });
                question.answer_resting(&mut line, packets);
                if repaint && !ngine_core::openrgb::external_active() {
                    shown.replay(|frame| line.send_colors(&model.colors(&frame.zones)))?;
                }
            }
            Ok(Command::Ask(question)) => question.answer_alone(),
            Ok(Command::Quit) | Err(RecvTimeoutError::Disconnected) => return Ok(()),
            Err(RecvTimeoutError::Timeout) => opened.check(model.pid)?,
        }
    }
}

/// Światła, które mogą trafić do pamięci razem z ustawieniami.
fn resting(model: &Model, still: Option<Rgb>) -> Vec<Packet> {
    still.map_or_else(Vec::new, |color| model.colors(&vec![color; model.zones]))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_save_without_a_known_colour_sends_no_lights() {
        for model in lamps::MODELS.iter().filter(|model| !model.is_headset()) {
            assert!(resting(model, None).is_empty());
            let color = Rgb(1, 2, 3);
            let expected = model.colors(&vec![color; model.zones]);
            assert_eq!(resting(model, Some(color)), expected);
        }
    }
}
