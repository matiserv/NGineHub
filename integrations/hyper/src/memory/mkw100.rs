//! Alloy MKW100: jeden zestaw efektów w pamięci klawiatury.
//!
//! Każdy zapis kasuje i nagrywa pamięć od nowa, a przerwany potrafi zatrzymać
//! klawiaturę do ponownego podłączenia. Dlatego odczytujemy całość, zmieniamy
//! swoje bajty i po rozpoczęciu zapisu wysyłamy komplet, nawet po błędzie.
//!
//! Źródło: opis protokołu MKW100 (adres w `docs/review-hyper.md`).

use std::time::Duration;

use ngine_core::config::Rgb;
use ngine_core::device::{Choice, Error, Input, Setting, Settings, Unit};
use ngine_core::t;

use super::{Memory, Notes};
use crate::protocol::Packet;
use crate::wire::Wire;

/// Raport ma numer 0 i 64 bajty danych.
const REPORT: usize = 65;
/// Pięć opisów efektów, dziewięć stron kolorów klawiszy i wybór efektu.
const BLOCKS: usize = 15;
const CHOICE: usize = 14;
const PACE: Duration = Duration::from_millis(16);

const READ: u8 = 0x09;
const WRITE: u8 = 0x0A;
const FINISH: u8 = 0x02;

const BREATHING: u8 = 0x01;
const CYCLE: u8 = 0x03;
const SOLID: u8 = 0x04;
const WAVE: u8 = 0x05;
/// Kolejność opisów w pamięci. Ostatni efekt ma pięć własnych kolorów
/// i panel go nie zmienia.
const SETUPS: [u8; 5] = [BREATHING, CYCLE, SOLID, WAVE, 0x08];

const COLOUR_AT: usize = 1;
const DIRECTION_AT: usize = 61;
const BRIGHTNESS_AT: usize = 62;
const SPEED_AT: usize = 63;

pub static MKW100: &dyn Memory = &Mkw100;

#[derive(Debug)]
struct Mkw100;

type Block = [u8; 64];
type Stored = [Block; BLOCKS];

fn send(wire: &mut dyn Wire, block: &Block, pause: Duration) -> Result<(), Error> {
    let sent = wire.send(&Packet::Feature([&[0], &block[..]].concat()));
    wire.pause(pause);
    sent
}

fn receive(wire: &mut dyn Wire) -> Result<Block, Error> {
    let report = wire.feature(0, REPORT)?;
    let data = report.get(1..).ok_or(Error::UnexpectedReply)?;
    data.try_into().map_err(|_| Error::UnexpectedReply)
}

/// Dobra odpowiedź to `04 <polecenie> 00 01`.
fn command(wire: &mut dyn Wire, code: u8, count: u8, pause: u64) -> Result<(), Error> {
    let mut block = [0; 64];
    (block[0], block[1], block[8]) = (0x04, code, count);
    send(wire, &block, Duration::from_millis(pause))?;
    match receive(wire)? {
        [0x04, echo, 0, 1, ..] if echo == code => Ok(()),
        _ => Err(Error::UnexpectedReply),
    }
}

fn read(wire: &mut dyn Wire) -> Result<Stored, Error> {
    command(wire, READ, BLOCKS as u8, 20)?;
    let mut stored = [[0; 64]; BLOCKS];
    for block in &mut stored {
        *block = receive(wire)?;
        wire.pause(Duration::from_millis(8));
    }
    command(wire, FINISH, 0, 20)?;
    let recognised = SETUPS
        .iter()
        .zip(&stored)
        .all(|(effect, block)| block[0] == *effect);
    // Nigdy nie zapisana pamięć zawiera same jedynki. Nie wiemy wtedy,
    // co wpisać w pozostałe efekty.
    if !recognised || stored[CHOICE][62..] != [0xAA, 0x55] {
        return Err(Error::EmptyProfile);
    }
    Ok(stored)
}

/// Raz rozpoczęty zapis zawsze doprowadzamy do końca. Pierwszy błąd
/// zgłaszamy dopiero po ostatnim raporcie.
fn write(wire: &mut dyn Wire, stored: &Stored) -> Result<(), Error> {
    let mut result = command(wire, WRITE, BLOCKS as u8, 25);
    // Po odmowie klawiatura nie czeka na dane. Opis stałego światła zaczyna
    // się od 04, więc wzięłaby go za polecenie z kolorem w roli kodu.
    if result == Err(Error::UnexpectedReply) {
        return result;
    }
    wire.pause(Duration::from_millis(24));
    for block in stored {
        result = result.and(send(wire, block, PACE));
    }
    result.and(command(wire, FINISH, 0, 16))
}

/// Miejsca opisów w pamięci, w kolejności `SETUPS`.
const BREATHING_SETUP: usize = 0;
const SOLID_SETUP: usize = 2;
const WAVE_SETUP: usize = 3;

fn setup(effect: u8) -> Option<usize> {
    SETUPS[..4].iter().position(|known| *known == effect)
}

/// Kolor mają tylko oddech i stałe światło. Przy innych efektach karta
/// pokazuje kolor stałego.
fn colour_setup(effect: u8) -> usize {
    match effect {
        BREATHING => BREATHING_SETUP,
        _ => SOLID_SETUP,
    }
}

/// Stałe światło nie ma szybkości, więc karta pokazuje wtedy szybkość fali.
fn speed_setup(effect: u8) -> usize {
    match effect {
        SOLID => WAVE_SETUP,
        _ => setup(effect).unwrap_or(WAVE_SETUP),
    }
}

impl Memory for Mkw100 {
    fn read(&self, wire: &mut dyn Wire, _: &Notes, shown: Settings) -> Result<Settings, Error> {
        let stored = read(wire)?;
        let effect = stored[CHOICE][0];
        let effects = Choice::list(&[
            (SOLID.into(), t!("device.light.static")),
            (BREATHING.into(), t!("device.light.breathing")),
            (CYCLE.into(), t!("device.light.spectrum")),
            (WAVE.into(), t!("device.light.waves")),
        ]);
        let directions = Choice::list(&[
            (0, t!("device.direction.right")),
            (1, t!("device.direction.left")),
            (2, t!("device.direction.up")),
            (3, t!("device.direction.down")),
        ]);
        let level = |value: u8| Input::range(value.into(), 1..=5, 1, Unit::Level);
        let colours = &stored[colour_setup(effect)];
        let [r, g, b] = [0, 1, 2].map(|part| colours[COLOUR_AT + part]);
        let direction = stored[WAVE_SETUP][DIRECTION_AT].into();
        Ok(shown
            .with(Setting::Effect, Input::choice(effect.into(), &effects))
            .with(Setting::Brightness, level(stored[CHOICE][1]))
            .with(Setting::Speed, level(stored[speed_setup(effect)][SPEED_AT]))
            .with(Setting::Direction, Input::choice(direction, &directions))
            .with(Setting::Colour(1), Input::Colour(Rgb(r, g, b))))
    }

    fn write(
        &self,
        wire: &mut dyn Wire,
        before: &Settings,
        after: &Settings,
    ) -> Result<Notes, Error> {
        let mut stored = read(wire)?;
        let unchanged = stored;
        apply(&mut stored, before, after).ok_or(Error::UnexpectedReply)?;
        if stored != unchanged {
            write(wire, &stored)?;
        }
        Ok(Notes::default())
    }
}

/// Wpisuje zmiany tam, skąd karta je potem odczyta. Pozostałe bajty zostają
/// takie, jakie podała klawiatura.
fn apply(stored: &mut Stored, before: &Settings, after: &Settings) -> Option<()> {
    let byte = |setting| u8::try_from(after.number(setting)?).ok();
    let changed = after.changed_from(before);
    let effect = byte(Setting::Effect)?;
    for setting in changed {
        match setting {
            Setting::Colour(1) => {
                let Rgb(r, g, b) = after.colour(setting)?;
                let block = &mut stored[colour_setup(effect)];
                block[COLOUR_AT..COLOUR_AT + 3].copy_from_slice(&[r, g, b]);
            }
            Setting::Speed => stored[speed_setup(effect)][SPEED_AT] = byte(setting)?,
            Setting::Direction => stored[WAVE_SETUP][DIRECTION_AT] = byte(setting)?,
            _ => {}
        }
    }
    let brightness = byte(Setting::Brightness)?;
    if let Some(place) = setup(effect) {
        stored[place][BRIGHTNESS_AT] = brightness;
    }
    (stored[CHOICE][0], stored[CHOICE][1]) = (effect, brightness);
    Some(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::wire::fake::FakeWire;
    use ngine_core::device::{Origin, Storage, Value};

    fn factory() -> Stored {
        let mut stored = [[0; 64]; BLOCKS];
        for (block, effect) in stored.iter_mut().zip(SETUPS) {
            block[0] = effect;
            (block[BRIGHTNESS_AT], block[SPEED_AT]) = (5, 3);
        }
        for block in &mut stored[5..CHOICE] {
            block.fill(0x80);
        }
        (stored[CHOICE][0], stored[CHOICE][1]) = (WAVE, 5);
        stored[CHOICE][62..].copy_from_slice(&[0xAA, 0x55]);
        stored
    }

    /// Klawiatura, która pamięta ostatni pełny zapis.
    fn keyboard(mut stored: Stored, refuses: bool) -> FakeWire {
        let mut incoming: Option<Vec<Block>> = None;
        FakeWire::new(move |packet| {
            let block: Block = packet.bytes()[1..].try_into().unwrap();
            let reply = |code: u8| {
                let mut echo = vec![0; REPORT];
                echo[1..5].copy_from_slice(&[4, code, 0, (!refuses).into()]);
                echo
            };
            let data = |block: &Block| [&[0], &block[..]].concat();
            if let Some(received) = &mut incoming
                && received.len() < BLOCKS
            {
                received.push(block);
                return vec![];
            }
            match block[1] {
                READ => {
                    let mut answer = vec![[&[0, 4, READ, 0, 1][..], &[0; 60]].concat()];
                    answer.extend(stored.iter().map(data));
                    answer
                }
                WRITE => {
                    incoming = Some(vec![]);
                    vec![reply(WRITE)]
                }
                FINISH => match incoming.take() {
                    Some(received) => {
                        stored = received.try_into().unwrap();
                        vec![reply(FINISH)]
                    }
                    None => vec![[&[0, 4, FINISH, 0, 1][..], &[0; 60]].concat()],
                },
                _ => vec![],
            }
        })
    }

    fn shown(wire: &mut FakeWire) -> Result<Settings, Error> {
        let empty = Settings::new(Storage::Device, Origin::Device);
        MKW100.read(wire, &Notes::default(), empty)
    }

    #[test]
    fn a_save_changes_only_the_chosen_effect_and_sends_everything() {
        let mut wire = keyboard(factory(), false);
        let before = shown(&mut wire).unwrap();
        let mut after = before.clone();
        after.set(Setting::Effect, Value::Number(SOLID.into()));
        after.set(Setting::Colour(1), Value::Colour(Rgb(1, 2, 3)));
        after.set(Setting::Brightness, Value::Number(2));
        wire.sent.clear();
        MKW100.write(&mut wire, &before, &after).unwrap();
        let sent = wire.bytes();
        // Odczyt przed zapisem to dwa polecenia.
        assert_eq!(sent.len(), 2 + 17);
        assert_eq!(sent[2][1..10], [4, WRITE, 0, 0, 0, 0, 0, 0, 15]);
        assert_eq!(sent[5][1..5], [SOLID, 1, 2, 3]);
        assert_eq!(sent[5][1 + BRIGHTNESS_AT], 2);
        assert_eq!(sent[17][1..3], [SOLID, 2]);
        assert_eq!(sent[18][1..3], [4, FINISH]);
        assert_eq!(sent[3][1..], factory()[0]);
        let stored = shown(&mut wire).unwrap();
        assert!(stored.confirm(&before, &after).is_ok());
    }

    #[test]
    fn every_control_is_confirmed_whatever_the_effect() {
        for effect in [SOLID, BREATHING, CYCLE, WAVE] {
            let mut wire = keyboard(factory(), false);
            let before = shown(&mut wire).unwrap();
            let mut after = before.clone();
            after.set(Setting::Effect, Value::Number(effect.into()));
            after.set(Setting::Colour(1), Value::Colour(Rgb(9, 8, 7)));
            after.set(Setting::Speed, Value::Number(1));
            after.set(Setting::Direction, Value::Number(2));
            after.set(Setting::Brightness, Value::Number(4));
            MKW100.write(&mut wire, &before, &after).unwrap();
            let stored = shown(&mut wire).unwrap();
            assert!(stored.confirm(&before, &after).is_ok(), "{effect}");
        }
    }

    #[test]
    fn no_data_follows_a_refused_command() {
        let mut wire = keyboard(factory(), true);
        let before = shown(&mut wire).unwrap();
        let mut after = before.clone();
        after.set(Setting::Speed, Value::Number(1));
        wire.sent.clear();
        let result = MKW100.write(&mut wire, &before, &after);
        assert_eq!(result, Err(Error::UnexpectedReply));
        // Odczyt to dwa polecenia, a trzecie to odmówiony zapis.
        assert_eq!(wire.sent.len(), 3);
    }

    #[test]
    fn a_transfer_without_an_answer_is_still_completed() {
        let mut wire = FakeWire::new(|_| vec![]);
        assert_eq!(write(&mut wire, &factory()), Err(Error::Unavailable));
        assert_eq!(wire.sent.len(), 17);
    }

    #[test]
    fn nothing_is_written_without_a_change_or_a_readable_memory() {
        let mut wire = keyboard(factory(), false);
        let before = shown(&mut wire).unwrap();
        wire.sent.clear();
        MKW100.write(&mut wire, &before, &before).unwrap();
        assert_eq!(wire.sent.len(), 2);
        let mut blank = keyboard([[0xFF; 64]; BLOCKS], false);
        assert_eq!(shown(&mut blank), Err(Error::EmptyProfile));
    }
}
