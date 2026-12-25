//! Alloy Origins: trzy profile z trybem gry, jasnością i animacją.
//!
//! Źródło: ngenuity-for-linux (adres w `docs/review-hyper.md`), sprawdzone tam
//! na wersji 03f0:0591. Potwierdzenia przychodzą innym interfejsem, więc
//! pytamy o przyjęcie polecenia raportem funkcji.

use std::time::Duration;

use ngine_core::config::Rgb;
use ngine_core::device::{Error, Input, Profiles, Setting, Settings};

use super::light::{self, Light, Loop};
use super::{Memory, Notes};
use crate::protocol::Packet;
use crate::wire::Wire;

/// Raport ma numer 0 i 64 bajty danych.
const REPORT: usize = 65;
const PROFILES: u8 = 3;
const LEDS_IN_PACKET: usize = 16;
const PACKETS_IN_FRAME: usize = 9;
const PACE: Duration = Duration::from_millis(15);
/// Po zapowiedzi zapisu klawiatura najpierw kasuje pamięć.
const PATIENCE_STEPS: usize = 200;
/// Klawiatura mieści 110 klatek. 40 wystarcza na płynny obieg, a zapis trwa
/// kilka sekund zamiast kilkunastu.
const LOOP: Loop = Loop {
    breathing: 40,
    spectrum: 40,
};
const FRAME_MS: u8 = 84;

const COMMIT: u8 = 0x02;
const RELOAD: u8 = 0xF0;
const READ_CURRENT: u8 = 0x56;
const WRITE_CURRENT: u8 = 0x57;
const READ_PROFILE: u8 = 0x26;
const WRITE_PROFILE: u8 = 0x27;
const WRITE_FRAMES: u8 = 0x53;
const WRITE_TIMING: u8 = 0x23;

pub static ALLOY_ORIGINS: &dyn Memory = &AlloyOrigins;

#[derive(Debug)]
struct AlloyOrigins;

type Block = [u8; 64];

/// Ten sam rodzaj polecenia dla kolejnych profili jest co 16 numerów.
fn of_profile(command: u8, number: u8) -> u8 {
    command + 16 * (number - 1)
}

fn send(wire: &mut dyn Wire, block: &Block) -> Result<(), Error> {
    wire.send(&Packet::Feature([&[0], &block[..]].concat()))?;
    wire.pause(PACE);
    Ok(())
}

fn receive(wire: &mut dyn Wire) -> Result<Block, Error> {
    let report = wire.feature(0, REPORT)?;
    let data = report.get(1..).ok_or(Error::UnexpectedReply)?;
    data.try_into().map_err(|_| Error::UnexpectedReply)
}

fn announce(wire: &mut dyn Wire, code: u8, count: u16) -> Result<(), Error> {
    let mut block = [0; 64];
    (block[0], block[1]) = (0x04, code);
    block[8..10].copy_from_slice(&count.to_le_bytes());
    send(wire, &block)
}

/// Kończy etap zapisu światła. Program producenta odbiera tu odpowiedź, ale
/// nie wymaga w niej zgody.
fn finish(wire: &mut dyn Wire, code: u8) -> Result<(), Error> {
    announce(wire, code, 0)?;
    receive(wire).map(drop)
}

/// Wysyła polecenie i czeka, aż klawiatura potwierdzi, że je przyjęła.
fn command(wire: &mut dyn Wire, code: u8, count: u16) -> Result<(), Error> {
    announce(wire, code, count)?;
    for _ in 0..PATIENCE_STEPS {
        if let [_, echo, _, 1, ..] = receive(wire)?
            && echo == code
        {
            return Ok(());
        }
        wire.pause(PACE);
    }
    Err(Error::UnexpectedReply)
}

/// Blok danych zapisywany do pamięci kończy się stałym znacznikiem.
fn closed(mut block: Block) -> Block {
    block[62..].copy_from_slice(&[0xAA, 0x55]);
    block
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct Profile {
    /// Liczony od 1. Cztery oznacza tryb sterowania z komputera.
    number: u8,
    game_mode: bool,
    /// Zablokowane skróty. Zachowujemy też te, których panel nie pokazuje.
    locks: u8,
    brightness: u8,
}

impl Profile {
    const ALT_TAB: u8 = 1;
    const ALT_F4: u8 = 2;

    fn read(wire: &mut dyn Wire, code: u8) -> Result<Self, Error> {
        command(wire, code, 1)?;
        let block = receive(wire)?;
        Ok(Self {
            number: block[0].saturating_add(1),
            game_mode: block[4] == 1,
            locks: block[8],
            brightness: block[12],
        })
    }

    fn write(self, wire: &mut dyn Wire, code: u8) -> Result<(), Error> {
        let mut block = [0; 64];
        block[0] = self.number - 1;
        block[4] = self.game_mode.into();
        block[8] = self.locks;
        block[12] = self.brightness;
        command(wire, code, 1)?;
        send(wire, &closed(block))?;
        command(wire, COMMIT, 0)
    }

    fn describe(&self, shown: Settings) -> Settings {
        let locked = |lock| Input::Toggle(self.locks & lock != 0);
        shown
            .with(Setting::GameMode, Input::Toggle(self.game_mode))
            .with(Setting::LockAltTab, locked(Self::ALT_TAB))
            .with(Setting::LockAltF4, locked(Self::ALT_F4))
    }

    fn percent(&self) -> u32 {
        (u32::from(self.brightness) * 100 + 127) / 255
    }

    fn adjusted(mut self, wanted: &Settings) -> Option<Self> {
        self.game_mode = wanted.is_on(Setting::GameMode)?;
        for (setting, lock) in [
            (Setting::LockAltTab, Self::ALT_TAB),
            (Setting::LockAltF4, Self::ALT_F4),
        ] {
            if wanted.is_on(setting)? {
                self.locks |= lock;
            } else {
                self.locks &= !lock;
            }
        }
        let percent = wanted.number(Setting::Brightness)?;
        if percent != self.percent() {
            self.brightness = (percent * 255 / 100) as u8;
        }
        Some(self)
    }
}

/// Profil wybrany w klawiaturze. W trybie sterowania z komputera żaden
/// zapisany profil nie jest wybrany, więc pokazujemy pierwszy.
fn active_profile(wire: &mut dyn Wire) -> Result<Profile, Error> {
    let current = Profile::read(wire, READ_CURRENT)?;
    let number = match current.number {
        number @ 1..=PROFILES => number,
        _ => 1,
    };
    let stored = Profile::read(wire, of_profile(READ_PROFILE, number))?;
    Ok(Profile { number, ..stored })
}

fn store_light(wire: &mut dyn Wire, profile: u8, light: Light) -> Result<(), Error> {
    let frames = light.frames(LOOP);
    let packets = (frames.len() * PACKETS_IN_FRAME) as u16;
    command(wire, of_profile(WRITE_FRAMES, profile), packets)?;
    for Rgb(r, g, b) in &frames {
        let mut block = [0; 64];
        for led in block.as_chunks_mut::<4>().0.iter_mut().take(LEDS_IN_PACKET) {
            *led = [0x80, *r, *g, *b];
        }
        for _ in 0..PACKETS_IN_FRAME {
            send(wire, &block)?;
        }
    }
    finish(wire, COMMIT)?;
    // Tyle klawiatura kończy zapis klatek.
    wire.pause(Duration::from_secs(2));
    command(wire, of_profile(WRITE_TIMING, profile), 2)?;
    let mut timing = [0; 64];
    timing[0] = 8;
    timing[59] = FRAME_MS;
    timing[61] = frames.len() as u8;
    send(wire, &closed(timing))?;
    // Drugi blok opisuje reakcję na klawisze. Zera oznaczają jej brak.
    send(wire, &closed([0; 64]))?;
    finish(wire, COMMIT)?;
    finish(wire, RELOAD)
}

impl Memory for AlloyOrigins {
    fn read(&self, wire: &mut dyn Wire, notes: &Notes, shown: Settings) -> Result<Settings, Error> {
        let profile = active_profile(wire)?;
        let own = notes.of_profile(profile.number);
        let shown = profile.describe(shown);
        let mut shown = light::with_brightness(shown, &own, light::ANIMATED, profile.percent());
        shown.profiles = Some(Profiles {
            active: profile.number,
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
        let profile = active_profile(wire)?;
        if before
            .profiles
            .is_some_and(|shown| shown.active != profile.number)
        {
            return Err(Error::ChangedMeanwhile);
        }
        let changed = after.changed_from(before);
        let repainted = [Setting::Effect, Setting::Colour(1)]
            .iter()
            .any(|setting| changed.contains(setting));
        if repainted && let Some(light) = Light::changed(before, after) {
            store_light(wire, profile.number, light)?;
            light.remember(&mut notes);
        }
        let wanted = profile.adjusted(after).ok_or(Error::UnexpectedReply)?;
        if repainted || wanted != profile {
            wanted.write(wire, WRITE_CURRENT)?;
            wanted.write(wire, of_profile(WRITE_PROFILE, profile.number))?;
        }
        Ok(notes.into_profile(profile.number))
    }

    /// Zapis bieżącego profilu z innym numerem przełącza klawiaturę.
    fn select_profile(&self, wire: &mut dyn Wire, number: u8) -> Result<(), Error> {
        if !(1..=PROFILES).contains(&number) {
            return Err(Error::UnexpectedReply);
        }
        let stored = Profile::read(wire, of_profile(READ_PROFILE, number))?;
        Profile { number, ..stored }.write(wire, WRITE_CURRENT)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::wire::fake::FakeWire;
    use ngine_core::device::{Origin, Storage, Value};

    /// Klawiatura z czterema blokami profili. Ostatni to bieżący.
    fn keyboard() -> FakeWire {
        const CURRENT: usize = 3;
        let mut profiles = [[0u8; 64]; 4];
        for (number, block) in (0..).zip(&mut profiles[..3]) {
            (block[0], block[8], block[12]) = (number, 0b1100, 255);
        }
        let mut writing = None;
        FakeWire::new(move |packet| {
            let block: Block = packet.bytes()[1..].try_into().unwrap();
            if block[0] != 0x04 {
                if let Some(place) = writing.take() {
                    profiles[place] = block;
                }
                return vec![];
            }
            let mut echo = vec![0; REPORT];
            echo[1..5].copy_from_slice(&[4, block[1], 0, 1]);
            let mut answer = vec![echo];
            match block[1] {
                READ_CURRENT => answer.push([&[0], &profiles[CURRENT][..]].concat()),
                code @ (0x26 | 0x36 | 0x46) => {
                    let place = usize::from(code - READ_PROFILE) / 16;
                    answer.push([&[0], &profiles[place][..]].concat());
                }
                WRITE_CURRENT => writing = Some(CURRENT),
                code @ (0x27 | 0x37 | 0x47) => {
                    writing = Some(usize::from(code - WRITE_PROFILE) / 16);
                }
                _ => {}
            }
            answer
        })
    }

    fn read(wire: &mut FakeWire, notes: &Notes) -> Settings {
        let empty = Settings::new(Storage::Device, Origin::Device);
        ALLOY_ORIGINS.read(wire, notes, empty).unwrap()
    }

    #[test]
    fn options_go_to_the_shown_profile_and_hidden_locks_survive() {
        let mut wire = keyboard();
        let before = read(&mut wire, &Notes::default());
        assert_eq!(before.number(Setting::Brightness), Some(100));
        let mut after = before.clone();
        after.set(Setting::LockAltF4, Value::Toggle(true));
        after.set(Setting::Brightness, Value::Number(40));
        wire.sent.clear();
        ALLOY_ORIGINS.write(&mut wire, &before, &after).unwrap();
        let blocks: Vec<_> = wire
            .bytes()
            .into_iter()
            .filter(|report| report[63..] == [0xAA, 0x55])
            .map(|report| (report[1], report[5], report[9], report[13]))
            .collect();
        assert_eq!(blocks, [(0, 0, 0b1110, 102); 2]);
        assert!(
            !wire
                .bytes()
                .iter()
                .any(|report| report[1..3] == [4, WRITE_FRAMES])
        );
        let stored = read(&mut wire, &Notes::default());
        assert!(stored.confirm(&before, &after).is_ok());
    }

    #[test]
    fn lighting_is_written_as_one_complete_transaction_per_profile() {
        let mut wire = keyboard();
        ALLOY_ORIGINS.select_profile(&mut wire, 3).unwrap();
        let before = read(&mut wire, &Notes::default());
        assert_eq!(before.profiles.unwrap().active, 3);
        let mut after = before.clone();
        after.set(Setting::Colour(1), Value::Colour(Rgb(1, 2, 3)));
        wire.sent.clear();
        let notes = ALLOY_ORIGINS.write(&mut wire, &before, &after).unwrap();
        let sent = wire.bytes();
        let start = sent
            .iter()
            .position(|report| report[1..3] == [4, 0x53 + 32])
            .unwrap();
        assert_eq!(sent[start][9..11], [9, 0]);
        for report in &sent[start + 1..start + 10] {
            assert_eq!(report[1..9], [0x80, 1, 2, 3, 0x80, 1, 2, 3]);
        }
        assert_eq!(sent[start + 10][1..3], [4, COMMIT]);
        assert_eq!(sent[start + 11][1..3], [4, 0x23 + 32]);
        assert_eq!(
            (
                sent[start + 12][1],
                sent[start + 12][60],
                sent[start + 12][62]
            ),
            (8, FRAME_MS, 1)
        );
        assert_eq!(sent[start + 15][1..3], [4, RELOAD]);
        let shown = read(&mut wire, &notes);
        assert_eq!(shown.colour(Setting::Colour(1)), Some(Rgb(1, 2, 3)));
    }
}
