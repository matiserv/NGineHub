//! Podświetlenie, które mikrofon odtwarza sam po włączeniu komputera.
//!
//! Źródła: duocast-colors dla DuoCast i OpenRGB dla QuadCast S oraz
//! QuadCast 2 S (adresy w `docs/review-hyper.md`).

use std::time::Duration;

use ngine_core::config::Rgb;
use ngine_core::device::{Error, Settings};

use super::light::{self, Light, Loop};
use super::universal::confirmed;
use super::{Memory, Notes};
use crate::protocol::Packet;
use crate::wire::{Port, Wire};

const REPORT: usize = 65;
/// Mikrofon pokazuje kolejną klatkę co 40 ms.
const FRAME_MS: u8 = 40;
const LOOP: Loop = Loop {
    breathing: 75,
    spectrum: 150,
};
/// Dwie diody po cztery bajty, więc w raporcie mieści się osiem klatek.
const FRAMES_IN_REPORT: usize = 8;

const UPLOAD: u8 = 0x53;
const FINISH: u8 = 0x02;
const COMMIT: u8 = 0x23;

pub static DUOCAST: &dyn Memory = &TwoLeds {
    argument_at: 9,
    pace: Duration::from_millis(20),
    verified: true,
    shows_after_saving: false,
};
pub static QUADCAST_S: &dyn Memory = &TwoLeds {
    argument_at: 8,
    pace: Duration::from_millis(15),
    verified: false,
    shows_after_saving: true,
};
pub static QUADCAST_2_S: &dyn Memory = &QuadCast2S;

/// Mikrofony z diodą górną i dolną. Różnią się miejscem argumentu i tym,
/// czy źródło opisuje potwierdzenia.
#[derive(Debug)]
struct TwoLeds {
    argument_at: usize,
    pace: Duration,
    verified: bool,
    /// Źródło QuadCast S po zapisie wysyła jeszcze jedną klatkę na żywo.
    shows_after_saving: bool,
}

/// Obie diody w tym samym kolorze.
fn frame(Rgb(r, g, b): Rgb) -> [u8; 8] {
    [0x81, r, g, b, 0x81, r, g, b]
}

impl TwoLeds {
    fn show(&self, wire: &mut dyn Wire, colour: Rgb) -> Result<(), Error> {
        let mut report = vec![0; REPORT];
        report[1..9].copy_from_slice(&frame(colour));
        self.send(wire, report)?;
        let mut show = vec![0; REPORT];
        (show[1], show[2], show[9]) = (0x04, 0xF2, 1);
        self.send(wire, show)
    }

    fn command(&self, wire: &mut dyn Wire, code: u8, argument: u8) -> Result<(), Error> {
        let mut report = vec![0; REPORT];
        (report[1], report[2]) = (0x04, code);
        report[self.argument_at] = argument;
        self.send(wire, report)?;
        if !self.verified {
            return Ok(());
        }
        match wire.feature(0, REPORT)?[..] {
            [_, _, echo, _, 1, ..] if echo == code => Ok(()),
            _ => Err(Error::UnexpectedReply),
        }
    }

    fn send(&self, wire: &mut dyn Wire, report: Vec<u8>) -> Result<(), Error> {
        wire.send(&Packet::Feature(report))?;
        wire.pause(self.pace);
        Ok(())
    }

    fn store(&self, wire: &mut dyn Wire, frames: &[Rgb]) -> Result<(), Error> {
        let reports = frames.chunks(FRAMES_IN_REPORT);
        self.command(wire, UPLOAD, reports.len() as u8)?;
        for frames in reports {
            let mut report = vec![0; REPORT];
            let slots = report[1..].as_chunks_mut::<8>().0;
            for (slot, colour) in slots.iter_mut().zip(frames) {
                *slot = frame(*colour);
            }
            self.send(wire, report)?;
        }
        self.command(wire, FINISH, 0)?;
        self.command(wire, COMMIT, 1)?;
        let mut trailer = vec![0; REPORT];
        trailer[1] = 0x08;
        trailer[60] = FRAME_MS;
        trailer[61] = frames.len() as u8;
        trailer[63..].copy_from_slice(&[0xAA, 0x55]);
        self.send(wire, trailer)?;
        self.command(wire, FINISH, 0)?;
        if self.shows_after_saving {
            self.show(wire, frames[0])?;
        }
        // Tyle trwa zapis w samym mikrofonie.
        wire.pause(Duration::from_secs(1));
        Ok(())
    }
}

impl Memory for TwoLeds {
    fn port(&self) -> Port {
        Port::Lights
    }

    fn read(&self, _: &mut dyn Wire, notes: &Notes, shown: Settings) -> Result<Settings, Error> {
        Ok(light::describe(shown, notes, light::ANIMATED))
    }

    fn write(
        &self,
        wire: &mut dyn Wire,
        before: &Settings,
        after: &Settings,
    ) -> Result<Notes, Error> {
        let mut notes = Notes::default();
        if let Some(light) = Light::changed(before, after) {
            self.store(wire, &light.dimmed_frames(LOOP))?;
            light.remember(&mut notes);
        }
        Ok(notes)
    }
}

/// QuadCast 2 S. Źródło potwierdza tylko nieruchomy obraz.
#[derive(Debug)]
struct QuadCast2S;

impl QuadCast2S {
    const LEDS: usize = 108;
    const PAGE: usize = 20;
}

impl Memory for QuadCast2S {
    fn port(&self) -> Port {
        Port::Lights
    }

    fn read(&self, _: &mut dyn Wire, notes: &Notes, shown: Settings) -> Result<Settings, Error> {
        Ok(light::describe(shown, notes, light::STILL))
    }

    fn write(
        &self,
        wire: &mut dyn Wire,
        before: &Settings,
        after: &Settings,
    ) -> Result<Notes, Error> {
        let mut notes = Notes::default();
        let Some(light) = Light::changed(before, after) else {
            return Ok(notes);
        };
        let colour = light.dimmed_frames(LOOP)[0];
        let leds = [colour; Self::LEDS];
        let pages = leds.chunks(Self::PAGE);
        confirmed(wire, &[0x44, 0x03, 1, pages.len() as u8])?;
        for (page, leds) in (0u8..).zip(pages) {
            let mut packet = vec![0x44, 0x04, page, 0];
            packet.extend(leds.iter().flat_map(|&Rgb(r, g, b)| [r, g, b]));
            confirmed(wire, &packet)?;
        }
        confirmed(wire, &[0x42, 0x02, 0, 0, 0, 0xE8, 0x03])?;
        confirmed(wire, &[0x40, 0x01, 0, 0, 0xFF])?;
        light.remember(&mut notes);
        Ok(notes)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::memory::light::Effect;
    use crate::wire::fake::FakeWire;
    use ngine_core::device::{Origin, Setting, Storage, Value};

    fn red(memory: &dyn Memory, wire: &mut FakeWire) -> Result<Notes, Error> {
        let empty = Settings::new(Storage::Device, Origin::Device);
        let before = memory.read(wire, &Notes::default(), empty)?;
        let mut after = before.clone();
        after.set(Setting::Effect, Value::Number(Effect::Static as u32));
        memory.write(wire, &before, &after)
    }

    /// Kontroler, który potwierdza każde polecenie `04`.
    fn duocast(accepts: bool) -> FakeWire {
        FakeWire::new(move |packet| match packet.bytes() {
            [0, 0x04, code, ..] => {
                let mut reply = vec![0; REPORT];
                (reply[1], reply[2], reply[4]) = (4, *code, accepts.into());
                vec![reply]
            }
            _ => vec![],
        })
    }

    #[test]
    fn duocast_receives_the_complete_documented_transaction() {
        let mut wire = duocast(true);
        red(DUOCAST, &mut wire).unwrap();
        let sent = wire.bytes();
        assert!(sent.iter().all(|report| report.len() == REPORT));
        assert_eq!(sent[0][..11], [0, 4, 0x53, 0, 0, 0, 0, 0, 0, 1, 0]);
        assert_eq!(sent[1][..10], [0, 0x81, 255, 0, 0, 0x81, 255, 0, 0, 0]);
        assert_eq!(sent[2][..3], [0, 4, 0x02]);
        assert_eq!(sent[3][..10], [0, 4, 0x23, 0, 0, 0, 0, 0, 0, 1]);
        assert_eq!(sent[4][1], 0x08);
        assert_eq!(sent[4][60..], [40, 1, 0, 0xAA, 0x55]);
        assert_eq!(sent[5][..3], [0, 4, 0x02]);
        assert_eq!(sent.len(), 6);
    }

    #[test]
    fn duocast_stops_at_the_first_refusal() {
        let mut wire = duocast(false);
        assert_eq!(red(DUOCAST, &mut wire), Err(Error::UnexpectedReply));
        assert_eq!(wire.sent.len(), 1);
    }

    #[test]
    fn quadcast_s_puts_the_argument_where_its_own_source_says() {
        let mut wire = FakeWire::new(|_| vec![]);
        red(QUADCAST_S, &mut wire).unwrap();
        assert_eq!(wire.bytes()[0][..10], [0, 4, 0x53, 0, 0, 0, 0, 0, 1, 0]);
        let last = wire.bytes()[wire.sent.len() - 1];
        assert_eq!(last[..10], [0, 4, 0xF2, 0, 0, 0, 0, 0, 0, 1]);
    }

    #[test]
    fn quadcast_2_s_fills_all_108_leds() {
        let mut wire = FakeWire::new(|packet| {
            let mut ack = vec![0; 64];
            (ack[0], ack[1]) = (0xFF, 1);
            ack[14..16].copy_from_slice(&packet.bytes()[..2]);
            vec![ack]
        });
        red(QUADCAST_2_S, &mut wire).unwrap();
        let sent = wire.bytes();
        assert_eq!(sent[0], [0x44, 0x03, 1, 6]);
        assert_eq!(sent[6].len(), 4 + 8 * 3);
        assert_eq!(sent[7], [0x42, 0x02, 0, 0, 0, 0xE8, 0x03]);
        assert_eq!(sent[8], [0x40, 0x01, 0, 0, 0xFF]);
    }
}
