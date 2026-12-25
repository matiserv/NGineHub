//! Klawiatury Apex: kolory klawiszy i ekran 128×40.

use std::sync::mpsc::{Receiver, RecvTimeoutError, Sender, channel};
use std::thread::{self, JoinHandle};
use std::time::Duration;

use ngine_core::hid::{HidDevice, HidResult};
use ngine_oled::Bitmap;
use steelngine_core::config::Rgb;
use steelngine_core::keyboards::{self, APEX_7_TKL, Codes, Model};
use steelngine_core::oled::KEYBOARD;
use steelngine_core::packet::Packet;

use super::{Line, RETRY, open, plugged};

const IDLE: Duration = Duration::from_secs(2);

pub enum Command {
    /// Pary: kod HID i kolor.
    Colors(u16, Vec<(u8, Rgb)>),
    /// Klawiatura wraca do efektu ze swojej pamięci.
    Release,
    Screen(Option<Bitmap>),
    Quit,
}

pub fn spawn(present: impl Fn(Option<u16>) + Send + 'static) -> (Sender<Command>, JoinHandle<()>) {
    let (tx, rx) = channel();
    let thread = thread::spawn(move || {
        loop {
            let model = plugged(keyboards::MODELS.iter().map(|m| m.pid)).and_then(keyboards::find);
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

/// Wersja oprogramowania decyduje o kodach poleceń nowszych klawiatur.
fn firmware(device: &HidDevice) -> HidResult<Vec<u8>> {
    device.write(&Packet::write(0, [0x90]).padded(64).raw())?;
    let mut reply = [0; 64];
    let read = device.read_timeout(&mut reply, 100)?;
    Ok(reply[..read].to_vec())
}

fn serve(device: &HidDevice, model: &Model, commands: &Receiver<Command>) -> HidResult<()> {
    // Odstęp ma tylko to, czego nie sprawdziliśmy na sprzęcie.
    let gap = if model.pid == APEX_7_TKL { 0 } else { 5 };
    let mut line = Line::new(device, Duration::from_millis(gap));
    let codes: Codes = if model.asks_firmware() {
        model.codes(Some(&firmware(device)?))
    } else {
        model.codes(None)
    };
    let mut lit = false;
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
                } else {
                    device.get_product_string()?;
                }
                continue;
            }
            Err(_) => Command::Quit,
        };
        // Zaległe klatki pomijamy, liczy się ostatnia każdego rodzaju.
        let (mut colors, mut screen, mut release, mut quit) = (None, None, false, false);
        for command in std::iter::once(first).chain(commands.try_iter()) {
            match command {
                Command::Colors(pid, c) if pid == model.pid => (colors, release) = (Some(c), false),
                Command::Colors(..) => {}
                Command::Release => (colors, release) = (None, true),
                Command::Screen(s) => screen = Some(s),
                Command::Quit => quit = true,
            }
        }
        if let Some(colors) = colors {
            if !lit {
                line.send_all(&model.begin(codes))?;
            }
            line.send(&model.colors(&colors, codes))?;
            lit = true;
        }
        let next = if quit { Some(None) } else { screen };
        if let Some(bitmap) = next.and_then(|image| screen_update(&mut drawing, image)) {
            line.send_all(&model.screen(|x, y| bitmap.get(x, y)))?;
        }
        if lit && (release || quit) {
            if let Some(packet) = model.release(codes) {
                line.send(&packet)?;
            }
            lit = false;
        }
        if quit {
            return Ok(());
        }
    }
}

/// Apex nie ma tu polecenia oddania wyświetlacza jak stacja Nova.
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
