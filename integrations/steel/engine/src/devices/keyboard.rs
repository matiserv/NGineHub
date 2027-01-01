//! Klawiatury Apex: kolory klawiszy i ekran 128×40.

mod travel;
pub use travel::listen;

use super::queue::{self, Receiver, Sender, channel};
use std::sync::mpsc::RecvTimeoutError;
use std::thread::{self, JoinHandle};
use std::time::Duration;

use ngine_core::hid::{HidDevice, HidResult};
use ngine_core::layout::Element;
use ngine_core::live::Frame;
use ngine_oled::Bitmap;
use steelngine_core::config::Rgb;
use steelngine_core::keyboards::{self, APEX_7_TKL, Codes, Model};
use steelngine_core::oled::KEYBOARD;
use steelngine_core::packet::Packet;

use super::{Line, Opened, Present, Question, RETRY, Shown, open, plugged};

const IDLE: Duration = Duration::from_secs(2);

pub enum Command {
    Colors(u16, Frame),
    /// Klawiatura wraca do efektu ze swojej pamięci.
    Release,
    Screen(Option<Bitmap>),
    Ask(Question),
    Travel(Box<travel::Query>),
    Quit,
}

impl queue::Command for Command {
    fn supersedes(&self, old: &Self) -> bool {
        matches!(
            (self, old),
            (
                Self::Colors(..) | Self::Release | Self::Quit,
                Self::Colors(..)
            ) | (Self::Screen(_) | Self::Quit, Self::Screen(_))
        )
    }
}

pub fn spawn(present: impl Fn(Present) + Send + 'static) -> (Sender<Command>, JoinHandle<()>) {
    let (tx, rx) = channel();
    let thread = thread::spawn(move || {
        loop {
            let model = plugged(keyboards::MODELS.iter().map(|m| m.pid)).and_then(keyboards::find);
            let device = model.and_then(|m| open(m.pid, m.interface, 0xffc0));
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

/// Wersja oprogramowania decyduje o kodach poleceń nowszych klawiatur.
fn firmware(device: &HidDevice) -> HidResult<Vec<u8>> {
    device.write(&Packet::write(0, [0x90]).padded(64).raw())?;
    let mut reply = [0; 64];
    let read = device.read_timeout(&mut reply, 100)?;
    Ok(reply[..read].to_vec())
}

fn serve(opened: &Opened, model: &Model, commands: &Receiver<Command>) -> HidResult<()> {
    let device = &opened.device;
    let connected = std::time::Instant::now();
    // Odstęp ma tylko to, czego nie sprawdziliśmy na sprzęcie.
    let gap = if model.pid == APEX_7_TKL { 0 } else { 5 };
    let mut line = Line::new(device, Duration::from_millis(gap));
    let codes: Codes = if model.asks_firmware() {
        model.codes(Some(&firmware(device)?))
    } else {
        model.codes(None)
    };
    let mut shown = Shown::new(Element::Keyboard, opened.instance.as_deref());
    let _oled = crate::display::mount(model.pid, opened.instance.as_deref());
    let _extra = super::extra_oled::follow(KEYBOARD, opened.instance.as_deref());
    // W pamięci ulotnej mogła zostać ostatnia klatka animacji.
    let mut repainted = false;
    let mut tkl_frame = None;
    let mut drawing = false;
    loop {
        let first = match commands.recv_timeout(IDLE) {
            Ok(command) => command,
            Err(RecvTimeoutError::Timeout) => {
                // Puste zapytanie o wersję wykrywa odłączenie.
                if model.pid == APEX_7_TKL {
                    firmware(device)?;
                    for _ in 0..super::MAX_DRAIN {
                        if device.read_timeout(&mut [0; 64], 0)? == 0 {
                            break;
                        }
                    }
                }
                opened.check(model.pid)?;
                continue;
            }
            Err(_) => Command::Quit,
        };
        // Kolejka odrzuciła już poprzednią klatkę. Polecenia panelu i oddanie
        // świateł wykonujemy w kolejności nadejścia.
        let quit = matches!(first, Command::Quit);
        let next = match first {
            Command::Colors(pid, colors) if pid == model.pid => {
                if ngine_core::openrgb::external_active() {
                    shown.clear();
                    tkl_frame = None;
                    continue;
                }
                let colors = if model.tkl_direct() {
                    shown.resumed(ngine_core::lights::watch::resume_revision());
                    if shown.frame.is_none() {
                        tkl_frame = None;
                    }
                    let Some(full) = model.complete_tkl(&colors, tkl_frame.as_ref()) else {
                        continue;
                    };
                    tkl_frame = Some(full.clone());
                    full
                } else {
                    colors
                };
                shown.send(colors, |frame, before| {
                    if before.is_none() {
                        line.send_all(&model.begin(codes))?;
                    }
                    line.send_colors(&model.colors(frame, codes))
                })?;
                repainted = true;
                None
            }
            Command::Colors(..) => None,
            Command::Screen(screen) => Some(screen),
            Command::Release | Command::Quit => {
                tkl_frame = None;
                if shown.clear()
                    && !ngine_core::openrgb::external_active()
                    && let Some(packet) = model.release(codes)
                {
                    line.send(&packet)?;
                    repainted = false;
                }
                quit.then_some(None)
            }
            Command::Travel(query) => {
                query.answer(opened, model.pid, connected, line.ready)?;
                None
            }
            Command::Ask(question) if question.is_for(opened.instance.as_deref()) => {
                // Live overlays cannot burn an animation frame into flash.
                let repaint = repainted && question.writes() && !model.tkl_direct();
                let packets = repaint.then(|| {
                    if ngine_core::openrgb::external_active() {
                        return Vec::new();
                    }
                    let still = question.still.map(|rgb| shown.order().base.color(rgb));
                    resting(model, codes, still)
                });
                question.answer_resting(&mut line, packets);
                if repaint && !ngine_core::openrgb::external_active() {
                    shown.replay(|colors| {
                        line.send_all(&model.begin(codes))?;
                        line.send_colors(&model.colors(colors, codes))
                    })?;
                }
                None
            }
            Command::Ask(question) => {
                question.answer_alone();
                None
            }
        };
        if let Some(bitmap) = next.and_then(|image| screen_update(&mut drawing, image)) {
            let returned = model.release_screen().filter(|_| !drawing);
            match returned {
                Some(packet) => line.send(&packet)?,
                None => {
                    let _frame = ngine_core::trace::streaming();
                    line.send_all(&model.screen(|x, y| bitmap.get(x, y)))?;
                }
            }
        }
        if quit {
            return Ok(());
        }
    }
}

/// Światła, które mogą trafić do pamięci: własne klawiatury albo stały kolor.
fn resting(model: &Model, codes: Codes, still: Option<Rgb>) -> Vec<Packet> {
    if let Some(packet) = model.release(codes) {
        return vec![packet];
    }
    still.map_or_else(Vec::new, |color| model.colors(&model.solid(color), codes))
}

/// Większość Apex nie ma polecenia oddania wyświetlacza jak stacja Nova.
/// Usuń ostatnią klatkę tylko wtedy, gdy sami przejęliśmy ten ekran.
fn screen_update(drawing: &mut bool, image: Option<Bitmap>) -> Option<Bitmap> {
    let was_drawing = *drawing;
    *drawing = image.is_some();
    image.or_else(|| was_drawing.then(|| Bitmap::new(KEYBOARD.0, KEYBOARD.1)))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn an_animation_frame_is_never_left_for_the_save() {
        let apex_7 = keyboards::find(APEX_7_TKL).unwrap();
        let packets = resting(apex_7, Codes::First, Some(Rgb(9, 9, 9)));
        assert_eq!(packets.len(), 1);
        assert_eq!(packets[0].bytes[0], 0x3b);
        let apex_3 = keyboards::find(0x161a).unwrap();
        let packets = resting(apex_3, Codes::First, Some(Rgb(1, 2, 3)));
        assert_eq!(packets[0].bytes[..8], [0x0b, 0, 1, 2, 3, 1, 2, 3]);
        assert_eq!(resting(apex_7, Codes::First, None).len(), 1);
        assert!(resting(apex_3, Codes::First, None).is_empty());
    }

    #[test]
    fn clearing_the_apex_screen_only_follows_our_own_content() {
        let mut drawing = false;
        assert!(screen_update(&mut drawing, None).is_none());
        let mut image = Bitmap::new(KEYBOARD.0, KEYBOARD.1);
        image.set(1, 2, true);
        assert_eq!(screen_update(&mut drawing, Some(image)).unwrap().lit(), 1);
        let clear = screen_update(&mut drawing, None).unwrap();
        assert_eq!((clear.width(), clear.height()), KEYBOARD);
        assert_eq!(clear.lit(), 0);
        assert!(screen_update(&mut drawing, None).is_none());
    }
}
