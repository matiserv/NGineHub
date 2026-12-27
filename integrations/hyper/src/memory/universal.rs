//! Myszy ze wspólnego języka HyperX, które mają opisany profil w pamięci.
//!
//! Bajt po poleceniu wybiera miejsce zapisu: 0 działa do wyłączenia myszy,
//! 1 zostaje w pamięci. Źródła: haste2-control i pulsefire-saga-pro-control
//! (adresy w `docs/review-hyper.md`).

use std::time::Duration;

use ngine_core::config::Rgb;
use ngine_core::device::{Choice, Error, Input, Setting, Settings, Value};

use super::levels::{self, Level, Levels};
use super::light::{self, Effect, Light, Loop};
use super::{Memory, Notes};
use crate::protocol::Packet;
use crate::wire::Wire;

const LIVE: u8 = 0;
const STORED: u8 = 1;
const MAX_DPI: u16 = 26000;
const DPI_STEP: u16 = 50;
/// Zapis do pamięci zajmuje mysz na chwilę dłużej.
const PATIENCE: Duration = Duration::from_secs(1);
const ATTEMPTS: usize = 3;
/// Potwierdzenie zaczyna się od `FF 01` i stałego znacznika.
const ACK_COMMAND: usize = 14;
const ACK_STATUS: usize = 16;

pub static HASTE_2_WIRELESS: &dyn Memory = &Haste2Wireless;
pub static SAGA_PRO: &dyn Memory = &SagaPro;

/// Kod częstotliwości to okres raportu w jednostkach po 125 µs.
const RATES: [(u8, u32, &str); 6] = [
    (0x40, 125, "125 Hz"),
    (0x20, 250, "250 Hz"),
    (0x10, 500, "500 Hz"),
    (0x08, 1000, "1000 Hz"),
    (0x04, 2000, "2000 Hz"),
    (0x02, 4000, "4000 Hz"),
];

#[derive(Debug)]
struct Haste2Wireless;

#[derive(Debug)]
struct SagaPro;

/// Tabela poziomów razem z częstotliwością, bo mysz zapisuje je jednym
/// poleceniem.
struct Motion {
    rate: u8,
    levels: Levels,
}

impl Motion {
    fn read(wire: &mut dyn Wire) -> Result<Self, Error> {
        ask(wire, &[0x32, 0x02], Self::parse)?
    }

    fn parse(report: &[u8]) -> Option<Result<Self, Error>> {
        let [0x33, 0x02, rate, mask, active, table @ ..] = report else {
            return None;
        };
        let mut levels = table
            .as_chunks::<5>()
            .0
            .iter()
            .map(|&[low, high, r, g, b]| {
                let steps = u32::from(u16::from_le_bytes([low, high])) + 1;
                let dpi = u16::try_from(steps * u32::from(DPI_STEP)).unwrap_or(u16::MAX);
                Level {
                    dpi,
                    colour: Rgb(r, g, b),
                }
            });
        let levels = std::array::from_fn(|_| levels.next());
        if levels.contains(&None) {
            return Some(Err(Error::UnexpectedReply));
        }
        Some(Ok(Self {
            rate: *rate,
            levels: Levels {
                active: *active,
                mask: *mask,
                levels: levels.map(Option::unwrap),
            },
        }))
    }

    fn describe(&self, shown: Settings, fastest: u32) -> Settings {
        let rates: Vec<_> = RATES
            .iter()
            .filter(|(_, hertz, _)| *hertz <= fastest)
            .map(|&(_, hertz, label)| (hertz, label))
            .collect();
        let known = RATES.iter().find(|(code, ..)| *code == self.rate);
        let hertz = known.map_or(0, |(_, hertz, _)| *hertz);
        let shown = self.levels.describe(shown, MAX_DPI, DPI_STEP);
        shown.with(
            Setting::PollingRate,
            Input::choice(hertz, &Choice::list(&rates)),
        )
    }

    /// Bieżący stan myszy ze zmianami użytkownika. Jedno polecenie niesie całą
    /// tabelę, więc reszta nie może pochodzić ze strony odczytanej dawniej.
    fn updated(wire: &mut dyn Wire, changed: &[Setting], after: &Settings) -> Result<Self, Error> {
        let mut motion = Self::read(wire)?;
        motion
            .change(changed, after)
            .ok_or(Error::UnexpectedReply)?;
        Ok(motion)
    }

    fn change(&mut self, changed: &[Setting], after: &Settings) -> Option<()> {
        if changed.contains(&Setting::PollingRate) {
            let hertz = after.number(Setting::PollingRate)?;
            self.rate = RATES.iter().find(|(_, rate, _)| *rate == hertz)?.0;
        }
        self.levels.change(changed, after)
    }

    fn packet(&self, slot: u8) -> Vec<u8> {
        let Levels {
            active,
            mask,
            levels,
        } = self.levels;
        let mut packet = vec![0x32, 0x01, slot, 0, self.rate, mask, active];
        for Level { dpi, colour } in levels {
            let Rgb(r, g, b) = colour;
            let [low, high] = (dpi / DPI_STEP - 1).to_le_bytes();
            packet.extend([low, high, r, g, b]);
        }
        packet
    }
}

fn moves(changed: &[Setting]) -> bool {
    levels::affected(changed) || changed.contains(&Setting::PollingRate)
}

impl Memory for Haste2Wireless {
    fn read(&self, wire: &mut dyn Wire, notes: &Notes, shown: Settings) -> Result<Settings, Error> {
        let shown = Motion::read(wire)?.describe(shown, 1000);
        let shown = Sensor::remembered(notes).describe(shown);
        Ok(light::describe(shown, notes, light::STILL))
    }

    fn write(
        &self,
        wire: &mut dyn Wire,
        before: &Settings,
        after: &Settings,
    ) -> Result<Notes, Error> {
        let changed = after.changed_from(before);
        let mut notes = Notes::default();
        // Odbiornik po cichu gubi zapis do śpiącej myszy.
        let awake = ask(wire, &[0x52, 0x01], |report| match report {
            [0x53, 0x01, awake, ..] => Some(*awake == 1),
            _ => None,
        })?;
        if !awake {
            return Err(Error::Asleep);
        }
        let motion = match moves(&changed) {
            true => Some(Motion::updated(wire, &changed, after)?),
            false => None,
        };
        // Bez `20 05` mysz potwierdza zapis, ale go nie wykonuje.
        // Na `22 07` nigdy nie odpowiada.
        confirmed(wire, &[0x40, 0x01, LIVE, 0, 0xFF])?;
        confirmed(wire, &[0x20, 0x05])?;
        wire.send(&Packet::Output(vec![0x22, 0x07]))?;
        if let Some(motion) = motion {
            confirmed(wire, &motion.packet(STORED))?;
        }
        if let Some(sensor) = Sensor::changed(&changed, after) {
            confirmed(wire, &sensor.packet())?;
            sensor.remember(&mut notes);
        }
        if let Some(light) = Light::changed(before, after) {
            let Rgb(r, g, b) = light.dimmed();
            let on = u8::from(light.effect != Effect::Off);
            let packet = [0x42, 0x02, STORED, 0, on, 0xE8, 0x03, 0, 0, r, g, b];
            confirmed(wire, &packet)?;
            light.remember(&mut notes);
        }
        Ok(notes)
    }
}

/// Dwie opcje sensora, które mysz przyjmuje razem i nigdy nie podaje.
struct Sensor {
    straight: bool,
    /// Kod protokołu: 0 to 1 mm, 2 to 2 mm.
    lift: u8,
}

impl Sensor {
    const SETTINGS: [Setting; 2] = [Setting::LiftOff, Setting::AngleSnapping];

    fn remembered(notes: &Notes) -> Self {
        let lift = notes.number(Setting::LiftOff);
        Self {
            straight: notes.number(Setting::AngleSnapping) == Some(1),
            lift: lift.and_then(|lift| lift.try_into().ok()).unwrap_or(0),
        }
    }

    fn describe(&self, shown: Settings) -> Settings {
        let distances = Choice::list(&[(0, "1 mm"), (2, "2 mm")]);
        let mut shown = shown
            .with(
                Setting::LiftOff,
                Input::choice(self.lift.into(), &distances),
            )
            .with(Setting::AngleSnapping, Input::Toggle(self.straight));
        shown.not_reported.extend(Self::SETTINGS);
        // Trwałość tych dwóch źródło zakłada, ale jej nie sprawdziło.
        shown.maybe_forgotten.extend(Self::SETTINGS);
        shown
    }

    fn changed(changed: &[Setting], after: &Settings) -> Option<Self> {
        if !Self::SETTINGS.iter().any(|s| changed.contains(s)) {
            return None;
        }
        Some(Self {
            straight: after.is_on(Setting::AngleSnapping)?,
            lift: after.number(Setting::LiftOff)?.try_into().ok()?,
        })
    }

    fn packet(&self) -> [u8; 9] {
        let straight = self.straight.into();
        [0x36, 0x01, STORED, 0, straight, 0, 0, self.lift, 0x01]
    }

    fn remember(&self, notes: &mut Notes) {
        notes.keep(Setting::AngleSnapping, Value::Toggle(self.straight));
        notes.keep(Setting::LiftOff, Value::Number(self.lift.into()));
    }
}

/// Mysz odtwarza najwyżej 80 klatek.
const SAGA_LOOP: Loop = Loop {
    breathing: 80,
    spectrum: 80,
};
const SAGA_FRAMES: u8 = 6;
/// Jeden obieg trwa około trzech sekund.
const SAGA_SPEED: u8 = 50;

impl Memory for SagaPro {
    fn read(&self, wire: &mut dyn Wire, notes: &Notes, shown: Settings) -> Result<Settings, Error> {
        let shown = Motion::read(wire)?.describe(shown, 4000);
        Ok(light::describe(shown, notes, light::ANIMATED))
    }

    fn write(
        &self,
        wire: &mut dyn Wire,
        before: &Settings,
        after: &Settings,
    ) -> Result<Notes, Error> {
        let mut notes = Notes::default();
        let changed = after.changed_from(before);
        if moves(&changed) {
            let motion = Motion::updated(wire, &changed, after)?;
            // Mysz podaje tylko stan bieżący, więc zapisujemy oba miejsca.
            for slot in [LIVE, STORED] {
                confirmed(wire, &motion.packet(slot))?;
                wire.pause(Duration::from_millis(40));
            }
        }
        if let Some(light) = Light::changed(before, after) {
            for slot in [LIVE, STORED] {
                store_saga_light(wire, light, slot)?;
            }
            light.remember(&mut notes);
        }
        Ok(notes)
    }
}

fn store_saga_light(wire: &mut dyn Wire, light: Light, slot: u8) -> Result<(), Error> {
    if light.effect == Effect::Off {
        return lit(wire, &[0x42, 0x02, slot, 0, 0]);
    }
    let frames = light.frames(SAGA_LOOP);
    let count = frames.len() as u8;
    lit(wire, &[0x44, 0x03, count, count, 0, slot, 0, 0])?;
    for (index, Rgb(r, g, b)) in (0u8..).zip(frames) {
        // Potwierdza sam odbiornik. Dopiero `45 04` oznacza, że klatkę ma mysz.
        ask(wire, &[0x44, 0x04, index, 0, r, g, b], |report| {
            matches!(report, [0x45, 0x04, taken, 0, ..] if *taken == index).then_some(())
        })?;
    }
    lit(wire, &[0x42, 0x02, slot, 0, SAGA_FRAMES, SAGA_SPEED, 0])?;
    lit(wire, &[0x40, 0x01, slot, 0, light.brightness_byte()])
}

/// Zapis światła do pamięci Saga Pro potwierdza numerem poprzedniego
/// polecenia, więc przyjmujemy potwierdzenie każdego z tej grupy.
fn lit(wire: &mut dyn Wire, bytes: &[u8]) -> Result<(), Error> {
    const GROUP: [[u8; 2]; 4] = [[0x40, 0x01], [0x42, 0x02], [0x44, 0x03], [0x44, 0x04]];
    ask(wire, bytes, |report| {
        GROUP
            .iter()
            .find_map(|command| acknowledged(report, *command))
    })?
}

pub fn confirmed(wire: &mut dyn Wire, bytes: &[u8]) -> Result<(), Error> {
    ask(wire, bytes, |report| {
        acknowledged(report, [bytes[0], bytes[1]])
    })?
}

/// `Err` oznacza potwierdzenie z adnotacją, że mysz odrzuciła polecenie.
fn acknowledged(report: &[u8], command: [u8; 2]) -> Option<Result<(), Error>> {
    let answers = report.starts_with(&[0xFF, 0x01])
        && report.get(ACK_COMMAND..ACK_COMMAND + 2) == Some(&command);
    answers.then(|| match report.get(ACK_STATUS) {
        None | Some(0) => Ok(()),
        Some(_) => Err(Error::UnexpectedReply),
    })
}

/// Zaraz po zapisie do pamięci mysz może nie usłyszeć polecenia. Każde z nich
/// można bezpiecznie powtórzyć.
fn ask<T>(
    wire: &mut dyn Wire,
    bytes: &[u8],
    mut answer: impl FnMut(&[u8]) -> Option<T>,
) -> Result<T, Error> {
    let mut result = Err(Error::Unavailable);
    for _ in 0..ATTEMPTS {
        wire.send(&Packet::Output(bytes.to_vec()))?;
        result = wire.expect(PATIENCE, &mut answer);
        if result.is_ok() {
            break;
        }
    }
    result
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::wire::fake::FakeWire;
    use ngine_core::device::{Origin, Storage};
    use std::sync::{Arc, Mutex};

    /// Mysz, która pamięta tabelę i potwierdza wszystko poza `22 07`.
    fn mouse(rejected: Option<[u8; 2]>) -> FakeWire {
        let motion = Motion {
            rate: 0x08,
            levels: levels::sample(),
        };
        let table = Arc::new(Mutex::new(motion.packet(STORED)[4..].to_vec()));
        FakeWire::new(move |packet| {
            let sent = packet.bytes();
            let command = [sent[0], sent[1]];
            let mut ack = [0u8; 64];
            (ack[0], ack[1]) = (0xFF, 0x01);
            ack[ACK_COMMAND..ACK_STATUS].copy_from_slice(&command);
            if rejected == Some(command) {
                ack[ACK_STATUS] = 1;
                return vec![ack.to_vec()];
            }
            match command {
                [0x22, 0x07] => vec![],
                [0x52, 0x01] => vec![vec![0x53, 0x01, 1]],
                [0x32, 0x02] => {
                    let table = table.lock().unwrap().clone();
                    vec![vec![0xFB, 0x08, 1], [vec![0x33, 0x02], table].concat()]
                }
                [0x32, 0x01] => {
                    *table.lock().unwrap() = sent[4..].to_vec();
                    vec![ack.to_vec()]
                }
                [0x44, 0x04] => vec![ack.to_vec(), vec![0x45, 0x04, sent[2], sent[3]]],
                _ => vec![ack.to_vec()],
            }
        })
    }

    fn read(memory: &dyn Memory, wire: &mut FakeWire) -> Settings {
        let empty = Settings::new(Storage::Device, Origin::Device);
        memory.read(wire, &Notes::default(), empty).unwrap()
    }

    #[test]
    fn haste_2_stores_the_documented_example_table_once() {
        let mut wire = mouse(None);
        let before = read(HASTE_2_WIRELESS, &mut wire);
        assert_eq!(before.number(Setting::PollingRate), Some(1000));
        assert_eq!(before.number(Setting::DpiStage(5)), Some(6400));
        let mut after = before.clone();
        assert!(after.set(Setting::ActiveDpiStage, Value::Number(1)));
        wire.sent.clear();
        HASTE_2_WIRELESS.write(&mut wire, &before, &after).unwrap();
        let example = [
            0x32, 0x01, 0x01, 0x00, 0x08, 0x1F, 0x00, 0x07, 0x00, 0xFF, 0, 0, 0x0F, 0, 0, 0, 0xFF,
            0x1F, 0, 0xFF, 0xFF, 0, 0x3F, 0, 0, 0xFF, 0, 0x7F, 0, 0xFF, 0xFF, 0xFF,
        ];
        assert_eq!(
            wire.bytes(),
            [
                &[0x52, 0x01][..],
                &[0x32, 0x02],
                &[0x40, 0x01, 0, 0, 0xFF],
                &[0x20, 0x05],
                &[0x22, 0x07],
                &example,
            ]
        );
        let stored = read(HASTE_2_WIRELESS, &mut wire);
        assert!(stored.confirm(&before, &after).is_ok());
    }

    #[test]
    fn a_new_rate_does_not_bring_back_levels_from_an_old_page() {
        for memory in [HASTE_2_WIRELESS, SAGA_PRO] {
            let mut wire = mouse(None);
            let before = read(memory, &mut wire);
            // W międzyczasie ktoś przełączył poziom przyciskiem i zmienił DPI.
            let mut newer = before.clone();
            assert!(newer.set(Setting::ActiveDpiStage, Value::Number(5)));
            assert!(newer.set(Setting::DpiStage(1), Value::Number(600)));
            memory.write(&mut wire, &before, &newer).unwrap();

            let mut after = before.clone();
            assert!(after.set(Setting::PollingRate, Value::Number(500)));
            memory.write(&mut wire, &before, &after).unwrap();
            let now = read(memory, &mut wire);
            assert_eq!(now.number(Setting::PollingRate), Some(500));
            assert_eq!(now.number(Setting::ActiveDpiStage), Some(5));
            assert_eq!(now.number(Setting::DpiStage(1)), Some(600));
        }
    }

    #[test]
    fn haste_2_keeps_sensor_and_light_in_notes_because_it_never_reports_them() {
        let mut wire = mouse(None);
        let before = read(HASTE_2_WIRELESS, &mut wire);
        let mut after = before.clone();
        after.set(Setting::LiftOff, Value::Number(2));
        after.set(Setting::Colour(1), Value::Colour(Rgb(9, 8, 7)));
        let notes = HASTE_2_WIRELESS.write(&mut wire, &before, &after).unwrap();
        let sent = wire.bytes();
        assert!(sent.contains(&&[0x36, 0x01, 1, 0, 0, 0, 0, 2, 1][..]));
        assert!(sent.contains(&&[0x42, 0x02, 1, 0, 1, 0xE8, 3, 0, 0, 9, 8, 7][..]));
        assert!(!sent.iter().any(|packet| packet.starts_with(&[0x32, 0x01])));
        assert_eq!(notes.number(Setting::LiftOff), Some(2));
        assert_eq!(notes.colour(Setting::Colour(1)), Some(Rgb(9, 8, 7)));
    }

    #[test]
    fn a_rejected_or_unanswered_write_is_an_error() {
        let mut wire = mouse(Some([0x32, 0x01]));
        let before = read(HASTE_2_WIRELESS, &mut wire);
        let mut after = before.clone();
        after.set(Setting::PollingRate, Value::Number(500));
        let result = HASTE_2_WIRELESS.write(&mut wire, &before, &after);
        assert_eq!(result, Err(Error::UnexpectedReply));
        let mut asleep = FakeWire::new(|packet| match packet.bytes() {
            [0x52, ..] => vec![vec![0x53, 0x01, 0]],
            _ => vec![],
        });
        let result = HASTE_2_WIRELESS.write(&mut asleep, &before, &after);
        assert_eq!(result, Err(Error::Asleep));
        assert_eq!(asleep.sent.len(), 1);
    }

    #[test]
    fn saga_pro_writes_the_live_and_the_stored_place_and_offers_4000_hz() {
        let mut wire = mouse(None);
        let before = read(SAGA_PRO, &mut wire);
        let mut after = before.clone();
        assert!(after.set(Setting::PollingRate, Value::Number(4000)));
        after.set(Setting::Effect, Value::Number(Effect::Static as u32));
        after.set(Setting::Brightness, Value::Number(50));
        wire.sent.clear();
        SAGA_PRO.write(&mut wire, &before, &after).unwrap();
        let sent = wire.bytes();
        assert_eq!(sent[0], [0x32, 0x02]);
        assert_eq!(sent[1][..5], [0x32, 0x01, 0, 0, 0x02]);
        assert_eq!(sent[2][..5], [0x32, 0x01, 1, 0, 0x02]);
        assert_eq!(
            sent[3..],
            [
                &[0x44, 0x03, 1, 1, 0, 0, 0, 0][..],
                &[0x44, 0x04, 0, 0, 255, 0, 0],
                &[0x42, 0x02, 0, 0, 6, 50, 0],
                &[0x40, 0x01, 0, 0, 127],
                &[0x44, 0x03, 1, 1, 0, 1, 0, 0],
                &[0x44, 0x04, 0, 0, 255, 0, 0],
                &[0x42, 0x02, 1, 0, 6, 50, 0],
                &[0x40, 0x01, 1, 0, 127],
            ]
        );
        let mut haste = mouse(None);
        let mut other = read(HASTE_2_WIRELESS, &mut haste);
        assert!(!other.set(Setting::PollingRate, Value::Number(4000)));
    }
}
