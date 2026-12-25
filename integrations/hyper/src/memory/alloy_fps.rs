//! Alloy FPS RGB: trzy profile z jednym kolorem. Klawiatura przełącza je
//! skrótami Fn+F1, Fn+F2 i Fn+F3.
//!
//! Źródło: keyglow (adres w `docs/review-hyper.md`). Potwierdza tylko stałe
//! światło. Polecenie `03` zmienia mapę klawiszy i nie ma go tutaj.

use std::time::Duration;

use ngine_core::config::Rgb;
use ngine_core::device::{Error, Profiles, Settings};

use super::light::{self, Effect, Light};
use super::{Memory, Notes};
use crate::protocol::Packet;
use crate::wire::Wire;

const REPORT: usize = 264;
const ID: u8 = 0x07;
const PROFILES: u8 = 3;
const PACE: Duration = Duration::from_millis(100);

pub static ALLOY_FPS: &dyn Memory = &AlloyFps;

#[derive(Debug)]
struct AlloyFps;

fn send(wire: &mut dyn Wire, start: &[u8]) -> Result<(), Error> {
    let mut report = start.to_vec();
    report.resize(REPORT, 0);
    wire.send(&Packet::Feature(report))?;
    wire.pause(PACE);
    Ok(())
}

fn active_profile(wire: &mut dyn Wire) -> Result<u8, Error> {
    send(wire, &[ID, 0x81, 1])?;
    match wire.feature(ID, REPORT)?[..] {
        [ID, 0x81, number @ 1..=PROFILES, ..] => Ok(number),
        _ => Err(Error::UnexpectedReply),
    }
}

/// Opis stałego światła. Jasność zero wygasza profil.
fn effect(profile: u8, light: Light) -> Vec<u8> {
    const STATIC: u8 = 2;
    const TAIL: [u8; 9] = [5, 4, 9, 4, 4, 5, 5, 5, 9];
    let mut report = vec![0; REPORT];
    report[..3].copy_from_slice(&[ID, 0x02, profile]);
    report[0x09] = 1;
    report[0x0A] = STATIC;
    report[0x0B] = match light.effect {
        Effect::Off => 0,
        _ => light.brightness,
    };
    report[0x1C..0x25].fill(0xFF);
    let Rgb(r, g, b) = light.colour;
    for (start, value) in [(0x25, r), (0x40, g), (0x5B, b)] {
        report[start..start + 27].fill(value);
    }
    report[0x76..0x7F].copy_from_slice(&TAIL);
    report
}

impl Memory for AlloyFps {
    fn read(&self, wire: &mut dyn Wire, notes: &Notes, shown: Settings) -> Result<Settings, Error> {
        let active = active_profile(wire)?;
        let mut shown = light::describe(shown, &notes.of_profile(active), light::STILL);
        shown.profiles = Some(Profiles {
            active,
            count: PROFILES,
        });
        Ok(shown)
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
        // Profil mógł się zmienić skrótem Fn już po odczycie.
        let profile = active_profile(wire)?;
        if before.profiles.is_some_and(|shown| shown.active != profile) {
            return Err(Error::ChangedMeanwhile);
        }
        // Wybór profilu kończy też tryb kolorów na żywo.
        self.select_profile(wire, profile)?;
        // Program producenta wysyła ten raport dwa razy.
        for _ in 0..2 {
            send(wire, &effect(profile, light))?;
        }
        light.remember(&mut notes);
        Ok(notes.into_profile(profile))
    }

    fn select_profile(&self, wire: &mut dyn Wire, number: u8) -> Result<(), Error> {
        if !(1..=PROFILES).contains(&number) {
            return Err(Error::UnexpectedReply);
        }
        send(wire, &[ID, 0x01, number, 0, 0, 0, 4, 1])
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::wire::fake::FakeWire;
    use ngine_core::device::{Origin, Setting, Storage, Value};

    fn keyboard() -> FakeWire {
        let mut active = 2;
        FakeWire::new(move |packet| match packet.bytes() {
            [ID, 0x81, ..] => vec![vec![ID, 0x81, active, 0, 0, 0, 4]],
            [ID, 0x01, number, ..] => {
                active = *number;
                vec![]
            }
            _ => vec![],
        })
    }

    #[test]
    fn a_profile_stores_its_own_colour() {
        let mut wire = keyboard();
        let empty = Settings::new(Storage::Device, Origin::Device);
        let read = |wire: &mut FakeWire, notes: &Notes| {
            ALLOY_FPS.read(wire, notes, empty.clone()).unwrap()
        };
        let before = read(&mut wire, &Notes::default());
        assert_eq!(before.profiles.unwrap().active, 2);
        let mut after = before.clone();
        after.set(Setting::Colour(1), Value::Colour(Rgb(10, 20, 30)));
        after.set(Setting::Brightness, Value::Number(40));
        wire.sent.clear();
        let notes = ALLOY_FPS.write(&mut wire, &before, &after).unwrap();
        let sent = wire.bytes();
        assert_eq!(sent[1][..8], [ID, 1, 2, 0, 0, 0, 4, 1]);
        assert_eq!(sent[2], sent[3]);
        assert_eq!(sent[2].len(), REPORT);
        assert_eq!(sent[2][..12], [ID, 2, 2, 0, 0, 0, 0, 0, 0, 1, 2, 40]);
        assert_eq!((sent[2][0x25], sent[2][0x3F], sent[2][0x40]), (10, 10, 20));
        assert_eq!((sent[2][0x5B], sent[2][0x75], sent[2][0x76]), (30, 30, 5));
        let shown = read(&mut wire, &notes);
        assert_eq!(shown.colour(Setting::Colour(1)), Some(Rgb(10, 20, 30)));

        ALLOY_FPS.select_profile(&mut wire, 1).unwrap();
        let other = read(&mut wire, &notes);
        assert_ne!(other.colour(Setting::Colour(1)), Some(Rgb(10, 20, 30)));
        let late = ALLOY_FPS.write(&mut wire, &before, &after);
        assert_eq!(late, Err(Error::ChangedMeanwhile));
        assert!(ALLOY_FPS.select_profile(&mut wire, 4).is_err());
    }
}
