//! Stacja Cloud Alpha 2: ustawienia dźwięku i kolory sześciu klawiszy.
//! Głośność i mikrofon reguluje Windows, więc nie ma ich tutaj.
//!
//! Źródło: omarchy-hyperx-alpha2-dock (adres w `docs/review-hyper.md`).
//! Kod `10 02` uruchamia stację w trybie aktualizacji i nigdy go nie wysyłamy.

use std::time::Duration;

use ngine_core::config::Rgb;
use ngine_core::device::{Choice, Error, Input, LightZone, Setting, Settings, Unit, Value};

use super::universal::confirmed;
use super::{Memory, Notes};
use crate::protocol::Packet;
use crate::wire::Wire;

/// Kolory, z którymi klawisze ustawia program producenta.
const KEYS: [Rgb; 6] = [
    Rgb(0x3C, 0x0A, 0x5A),
    Rgb(0x00, 0x1E, 0xC8),
    Rgb(0x18, 0xFF, 0xF0),
    Rgb(0xC8, 0x14, 0x00),
    Rgb(0xF7, 0xAD, 0x00),
    Rgb(0x3C, 0xDC, 0x14),
];
/// Najniższy kod to sam dźwięk gry, najwyższy to sama rozmowa.
const ALL_GAME: u8 = 0x7B;
const ALL_CHAT: u8 = 0x85;
const LOUDEST_SIDETONE: u8 = 20;

pub static CLOUD_ALPHA_2: &dyn Memory = &CloudAlpha2;

#[derive(Debug)]
struct CloudAlpha2;

/// Blok, który stacja przyjmuje tylko w całości. Znaczenia części bajtów
/// nie znamy, więc odsyłamy je bez zmian.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct Sound([u8; 12]);

impl Sound {
    const SIDETONE_ON: usize = 4;
    const SIDETONE_LEVEL: usize = 5;
    const BALANCE: usize = 8;
    const PRESET: usize = 11;

    fn read(wire: &mut dyn Wire) -> Result<Self, Error> {
        wire.send(&Packet::Output(vec![0x60, 0x02]))?;
        wire.expect(Duration::from_millis(600), |report| {
            let block = report.strip_prefix(&[0x61, 0x02, 0x5A, 0x00])?;
            Some(Self(*block.first_chunk()?))
        })
    }

    /// Zero na suwaku wyłącza odsłuch.
    fn sidetone(self) -> u8 {
        match self.0[Self::SIDETONE_ON] {
            0 => 0,
            _ => self.0[Self::SIDETONE_LEVEL],
        }
    }

    fn adjusted(mut self, changed: &[Setting], after: &Settings) -> Option<Self> {
        for &setting in changed {
            if !SOUND.contains(&setting) {
                continue;
            }
            let value = u8::try_from(after.number(setting)?).ok()?;
            match setting {
                Setting::Sidetone => {
                    self.0[Self::SIDETONE_ON] = u8::from(value > 0);
                    if value > 0 {
                        self.0[Self::SIDETONE_LEVEL] = value.min(LOUDEST_SIDETONE);
                    }
                }
                Setting::GameChatBalance => {
                    self.0[Self::BALANCE] = (ALL_GAME + value).min(ALL_CHAT);
                }
                _ => self.0[Self::PRESET] = value.clamp(1, 3),
            }
        }
        Some(self)
    }
}

const SOUND: [Setting; 3] = [
    Setting::Sidetone,
    Setting::GameChatBalance,
    Setting::EqualiserPreset,
];

fn key(index: usize) -> Setting {
    Setting::ZoneColour(LightZone::Extra(index as u8 + 1))
}

fn store_keys(wire: &mut dyn Wire, colours: [Rgb; 6]) -> Result<(), Error> {
    let mut packet = vec![0x44, 0x04, 0, 0];
    for Rgb(r, g, b) in colours {
        // Czystą czerń stacja pomija. Jedynki wyglądają jak zgaszone.
        let dark = (r, g, b) == (0, 0, 0);
        packet.extend(if dark { [1, 1, 1] } else { [r, g, b] });
    }
    confirmed(wire, &[0x44, 0x03, 1, 1, 0, 2])?;
    confirmed(wire, &packet)?;
    confirmed(wire, &[0x42, 0x02, 2, 0, 6])
}

impl Memory for CloudAlpha2 {
    fn read(&self, wire: &mut dyn Wire, notes: &Notes, shown: Settings) -> Result<Settings, Error> {
        let sound = Sound::read(wire)?;
        let balance = sound.0[Sound::BALANCE];
        let presets = Choice::list(&[(1, "1"), (2, "2"), (3, "3")]);
        let level =
            |value: u8, most: u8| Input::range(value.into(), 0..=most.into(), 1, Unit::Level);
        let mut shown = shown
            .with(Setting::Sidetone, level(sound.sidetone(), LOUDEST_SIDETONE))
            .with(
                Setting::EqualiserPreset,
                Input::choice(sound.0[Sound::PRESET].into(), &presets),
            );
        if (ALL_GAME..=ALL_CHAT).contains(&balance) {
            shown = shown.with(
                Setting::GameChatBalance,
                level(balance - ALL_GAME, ALL_CHAT - ALL_GAME),
            );
        }
        for (index, factory) in KEYS.into_iter().enumerate() {
            let colour = notes.colour(key(index)).unwrap_or(factory);
            shown = shown.with(key(index), Input::Colour(colour));
            shown.not_reported.push(key(index));
        }
        Ok(shown)
    }

    fn write(
        &self,
        wire: &mut dyn Wire,
        before: &Settings,
        after: &Settings,
    ) -> Result<Notes, Error> {
        let mut notes = Notes::default();
        let changed = after.changed_from(before);
        let sound = Sound::read(wire)?;
        let wanted = sound
            .adjusted(&changed, after)
            .ok_or(Error::UnexpectedReply)?;
        if wanted != sound {
            confirmed(wire, &[&[0x60, 0x01], &wanted.0[..]].concat())?;
        }
        if (0..KEYS.len()).any(|index| changed.contains(&key(index))) {
            let mut colours = KEYS;
            for (index, colour) in colours.iter_mut().enumerate() {
                *colour = after.colour(key(index)).ok_or(Error::UnexpectedReply)?;
                notes.keep(key(index), Value::Colour(*colour));
            }
            store_keys(wire, colours)?;
        }
        Ok(notes)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::wire::fake::FakeWire;
    use ngine_core::device::{Origin, Storage};

    fn dock() -> FakeWire {
        dock_with(None)
    }
    fn dock_with(raw: Option<u8>) -> FakeWire {
        let mut block = [0, 12, 7, 8, 0, 9, 5, 6, 0x80, 1, 15, 1];
        if let Some(v) = raw {
            block[Sound::BALANCE] = v;
        }
        FakeWire::new(move |packet| {
            let sent = packet.bytes();
            if sent == [0x60, 0x02] {
                return vec![[&[0x61, 0x02, 0x5A, 0x00], &block[..], &[0; 8]].concat()];
            }
            if let [0x60, 0x01, new @ ..] = sent {
                block = new.try_into().unwrap();
            }
            let mut ack = vec![0; 64];
            (ack[0], ack[1]) = (0xFF, 1);
            ack[14..16].copy_from_slice(&sent[..2]);
            vec![ack]
        })
    }

    fn read(wire: &mut FakeWire, notes: &Notes) -> Settings {
        let empty = Settings::new(Storage::Device, Origin::Device);
        CLOUD_ALPHA_2.read(wire, notes, empty).unwrap()
    }

    #[test]
    fn invalid_balance_never_becomes_a_dial_endpoint() {
        for value in [0, 255] {
            assert_eq!(
                read(&mut dock_with(Some(value)), &Notes::default())
                    .number(Setting::GameChatBalance),
                None
            );
        }
    }
    #[test]
    fn unknown_bytes_of_the_sound_block_are_returned_unchanged() {
        let mut wire = dock();
        let before = read(&mut wire, &Notes::default());
        assert_eq!(before.number(Setting::Sidetone), Some(0));
        assert_eq!(before.number(Setting::GameChatBalance), Some(5));
        let mut after = before.clone();
        after.set(Setting::Sidetone, Value::Number(3));
        after.set(Setting::GameChatBalance, Value::Number(10));
        wire.sent.clear();
        CLOUD_ALPHA_2.write(&mut wire, &before, &after).unwrap();
        assert_eq!(wire.sent.len(), 2);
        assert_eq!(
            wire.bytes()[1],
            [0x60, 1, 0, 12, 7, 8, 1, 3, 5, 6, 0x85, 1, 15, 1]
        );
        let shown = read(&mut wire, &Notes::default());
        assert!(shown.confirm(&before, &after).is_ok());
    }

    #[test]
    fn key_colours_are_applied_together_and_black_is_replaced() {
        let mut wire = dock();
        let before = read(&mut wire, &Notes::default());
        let mut after = before.clone();
        after.set(key(1), Value::Colour(Rgb(0, 0, 0)));
        wire.sent.clear();
        let notes = CLOUD_ALPHA_2.write(&mut wire, &before, &after).unwrap();
        let sent = wire.bytes();
        assert_eq!(sent[1], [0x44, 3, 1, 1, 0, 2]);
        assert_eq!(sent[2][..10], [0x44, 4, 0, 0, 0x3C, 0x0A, 0x5A, 1, 1, 1]);
        assert_eq!(sent[2].len(), 4 + 18);
        assert_eq!(sent[3], [0x42, 2, 2, 0, 6]);
        let shown = read(&mut wire, &notes);
        assert!(shown.confirm(&before, &after).is_ok());
    }
}
