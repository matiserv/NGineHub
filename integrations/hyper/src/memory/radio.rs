//! Pulsefire Haste Wireless i Dart. Każde ustawienie ma własne polecenie,
//! a `DE FF` utrwala je wszystkie naraz.
//!
//! Źródła: opis protokołu PF002 i dokumentacja Pulsefire Dart (adresy
//! w `docs/review-hyper.md`). Kod `DF AA 00` przywraca ustawienia fabryczne,
//! więc nie ma go tutaj.

use std::time::Duration;

use ngine_core::config::Rgb;
use ngine_core::device::{Choice, Error, Input, Origin, Setting, Settings, Unit};

use super::levels::{self, Level, Levels};
use super::light::{self, Effect, Light, Loop};
use super::{Memory, Notes};
use crate::controls;
use crate::protocol::Packet;
use crate::wire::Wire;

const MAX_DPI: u16 = 16000;
const PATIENCE: Duration = Duration::from_millis(600);
const RATES: [u32; 4] = [125, 250, 500, 1000];
const SAVE: [u8; 2] = [0xDE, 0xFF];

pub static HASTE_WIRELESS: &dyn Memory = &HasteWireless;
pub static DART: &dyn Memory = &Dart;

#[derive(Debug)]
struct HasteWireless;

#[derive(Debug)]
struct Dart;

/// Polecenie ustawiające jedną wartość. `step` to jednostka rozdzielczości.
fn command(setting: Setting, wanted: &Settings, step: u32) -> Option<Vec<u8>> {
    let number = |setting| wanted.number(setting);
    let byte = |setting| u8::try_from(number(setting)?).ok();
    Some(match setting {
        Setting::PollingRate => {
            let hertz = number(setting)?;
            let code = RATES.iter().position(|rate| *rate == hertz)?;
            vec![0xD0, 0, 0, 1, code as u8]
        }
        Setting::LowBatteryWarning => vec![0xD1, 0, 0, 1, byte(setting)?],
        Setting::ActiveDpiStage => vec![0xD3, 0, 0, 1, Levels::chosen(wanted)?.active],
        Setting::DpiStageCount => vec![0xD3, 1, 0, 1, byte(setting)?],
        Setting::DpiStage(level) => {
            let [low, high, ..] = (number(setting)? / step).to_le_bytes();
            vec![0xD3, 2, level - 1, 2, low, high]
        }
        Setting::DpiStageColour(level) => {
            let Rgb(r, g, b) = wanted.colour(setting)?;
            vec![0xD3, 3, level - 1, 3, r, g, b]
        }
        Setting::LiftOff => {
            let distance = byte(setting)?;
            vec![0xD3, 5, 0, 1, distance, distance]
        }
        _ => return None,
    })
}

/// Polecenia dla zmienionych ustawień. Wyłączenie wybranego poziomu wymaga
/// też wskazania innego.
fn commands(before: &Settings, after: &Settings, step: u32) -> Vec<Vec<u8>> {
    let mut changed = after.changed_from(before);
    if changed.contains(&Setting::DpiStageCount) && !changed.contains(&Setting::ActiveDpiStage) {
        changed.push(Setting::ActiveDpiStage);
    }
    changed
        .into_iter()
        .filter_map(|setting| command(setting, after, step))
        .collect()
}

/// Raporty nie mają numeru, a biblioteka HID oczekuje w tym miejscu zera.
fn numbered(bytes: &[u8]) -> Packet {
    Packet::Output([&[0], bytes].concat())
}

fn ask<T>(
    wire: &mut dyn Wire,
    bytes: &[u8],
    answer: impl FnMut(&[u8]) -> Option<T>,
) -> Result<T, Error> {
    wire.send(&numbered(bytes))?;
    wire.expect(PATIENCE, answer)
}

/// Haste Wireless na każdy zapis odpowiada początkiem tego samego polecenia.
fn confirmed(wire: &mut dyn Wire, bytes: &[u8]) -> Result<(), Error> {
    let echo = bytes.len().min(3);
    ask(wire, bytes, |report| {
        report.starts_with(&bytes[..echo]).then_some(())
    })
}

impl HasteWireless {
    const STEP: u16 = 100;
    /// Prędkość zależy tylko od liczby klatek, a mieści się ich 120.
    const LOOP: Loop = Loop {
        breathing: 65,
        spectrum: 100,
    };

    fn levels(report: &[u8]) -> Option<(Levels, u8)> {
        let steps = report.get(12..22)?.as_chunks::<2>().0;
        let colours = report.get(22..37)?.as_chunks::<3>().0;
        let levels = std::array::from_fn(|index| {
            let [r, g, b] = colours[index];
            Level {
                dpi: u16::from_le_bytes(steps[index]).saturating_mul(Self::STEP),
                colour: Rgb(r, g, b),
            }
        });
        let shown = Levels {
            active: report[4],
            mask: report[5],
            levels,
        };
        Some((shown, *report.get(37)?))
    }

    /// Mysz odtwarza w pętli tabelę klatek, zawsze przysyłaną w całości.
    fn light(light: Light) -> Vec<Vec<u8>> {
        const PAGES: u8 = 6;
        const PAGE: usize = 20;
        let frames = light.dimmed_frames(Self::LOOP);
        let count = frames.len() as u8;
        let mut packets = vec![vec![0xD2, 0, 0x40, 8, 0xFF, 0xFF, 0xFF, 0, 0, 0, 0x64, 0]];
        for page in 0..PAGES {
            let mut packet = vec![0xDA, count, page, 60];
            let shown = frames.iter().skip(usize::from(page) * PAGE).take(PAGE);
            packet.extend(shown.flat_map(|&Rgb(r, g, b)| [r, g, b]));
            packet.resize(64, 0);
            packets.push(packet);
        }
        packets.push(vec![0xD9, 0, 0, 3, 0x55, count, 0x23]);
        packets.push(vec![0xDB, 0x55]);
        packets
    }
}

impl Memory for HasteWireless {
    fn read(&self, wire: &mut dyn Wire, notes: &Notes, shown: Settings) -> Result<Settings, Error> {
        let (levels, lift) = ask(wire, &[0x53], |report| {
            report.starts_with(&[0x53]).then(|| Self::levels(report))
        })?
        .ok_or(Error::UnexpectedReply)?;
        let rate = ask(wire, &[0x50, 0x03], |report| {
            report
                .starts_with(&[0x50, 0x03])
                .then(|| report.get(53).copied())
        })?
        .ok_or(Error::UnexpectedReply)?;
        let warning = ask(wire, &[0x51], |report| match report {
            [0x51, _, _, _, _, _, warning, ..] => Some(*warning),
            _ => None,
        })?;
        let hertz = RATES.get(usize::from(rate)).copied().unwrap_or(0);
        let distances = Choice::list(&[(1, "1 mm"), (2, "2 mm")]);
        let shown = levels
            .describe(shown, MAX_DPI, Self::STEP)
            .with(Setting::LiftOff, Input::choice(lift.into(), &distances))
            .with(
                Setting::PollingRate,
                Input::choice(hertz, &controls::rate_choices()),
            )
            .with(Setting::LowBatteryWarning, low_battery(warning.into()));
        Ok(light::describe(shown, notes, light::ANIMATED))
    }

    fn write(
        &self,
        wire: &mut dyn Wire,
        before: &Settings,
        after: &Settings,
    ) -> Result<Notes, Error> {
        let mut notes = Notes::default();
        let mut packets = commands(before, after, Self::STEP.into());
        if let Some(light) = Light::changed(before, after) {
            packets.extend(Self::light(light));
            light.remember(&mut notes);
        }
        for packet in &packets {
            confirmed(wire, packet)?;
        }
        confirmed(wire, &SAVE)?;
        Ok(notes)
    }
}

fn low_battery(percent: u32) -> Input {
    Input::range(percent, 5..=25, 1, Unit::Percent)
}

impl Dart {
    const STEP: u16 = 50;
    /// Źródło nie opisuje odpowiedzi na zapis, więc tylko zachowujemy odstęp.
    const PACE: Duration = Duration::from_millis(40);

    /// Logo i kółko razem.
    fn light(light: Light) -> Vec<u8> {
        const BOTH: u8 = 0x20;
        const HALF_SPEED: u8 = 50;
        let (effect, brightness) = match light.effect {
            Effect::Off => (0x00, 0),
            Effect::Static => (0x00, light.brightness),
            Effect::Spectrum => (0x12, light.brightness),
            Effect::Breathing => (0x20, light.brightness),
        };
        let Rgb(r, g, b) = light.colour;
        vec![
            0xD2, BOTH, effect, 8, r, g, b, r, g, b, brightness, HALF_SPEED,
        ]
    }

    /// Wartości początkowe, dopóki program niczego nie zapisał.
    fn remembered(notes: &Notes) -> Levels {
        const DEFAULTS: [(u16, Rgb); levels::COUNT] = [
            (400, Rgb(255, 0, 0)),
            (800, Rgb(0, 0, 255)),
            (1600, Rgb(255, 255, 0)),
            (3200, Rgb(0, 255, 0)),
            (6400, Rgb(255, 255, 255)),
        ];
        let small = |setting, default| {
            let kept = notes.number(setting).and_then(|n| n.try_into().ok());
            kept.unwrap_or(default)
        };
        let mut numbered = (1..).zip(DEFAULTS).map(|(number, (dpi, colour))| Level {
            dpi: notes
                .number(Setting::DpiStage(number))
                .and_then(|dpi| dpi.try_into().ok())
                .unwrap_or(dpi),
            colour: notes
                .colour(Setting::DpiStageColour(number))
                .unwrap_or(colour),
        });
        Levels {
            active: small(Setting::ActiveDpiStage, 1u8).saturating_sub(1),
            mask: small(Setting::DpiStageCount, 0b11111),
            levels: std::array::from_fn(|_| numbered.next().unwrap_or_default()),
        }
    }
}

impl Memory for Dart {
    fn read(&self, _: &mut dyn Wire, notes: &Notes, shown: Settings) -> Result<Settings, Error> {
        let rate = notes.number(Setting::PollingRate).unwrap_or(1000);
        let warning = notes.number(Setting::LowBatteryWarning).unwrap_or(15);
        let shown = Self::remembered(notes)
            .describe(shown, MAX_DPI, Self::STEP)
            .with(
                Setting::PollingRate,
                Input::choice(rate, &controls::rate_choices()),
            )
            .with(Setting::LowBatteryWarning, low_battery(warning));
        let mut shown = light::describe(shown, notes, light::ANIMATED);
        // Ta mysz nie podaje niczego, więc nie wyliczamy ustawień po nazwie.
        shown.origin = Origin::Assumed;
        shown.not_reported.clear();
        Ok(shown)
    }

    fn write(
        &self,
        wire: &mut dyn Wire,
        before: &Settings,
        after: &Settings,
    ) -> Result<Notes, Error> {
        let mut notes = Notes::default();
        let mut packets = commands(before, after, Self::STEP.into());
        for setting in after.changed_from(before) {
            if let Some(value) = after.value(setting) {
                notes.keep(setting, value);
            }
        }
        // `DE FF` utrwala też kolor wysłany na żywo, więc przed zapisem
        // przywracamy ten, który użytkownik wybrał na stałe.
        let light = Light::changed(before, after).or_else(|| Light::chosen(after));
        if let Some(light) = light {
            packets.push(Self::light(light));
            light.remember(&mut notes);
        }
        packets.push(SAVE.to_vec());
        for packet in &packets {
            wire.send(&numbered(packet))?;
            wire.pause(Self::PACE);
        }
        Ok(notes)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::wire::fake::FakeWire;
    use ngine_core::device::{Storage, Value};

    fn empty() -> Settings {
        Settings::new(Storage::Device, Origin::Device)
    }

    /// Haste Wireless z odpowiedziami z opisu protokołu.
    fn haste() -> FakeWire {
        FakeWire::new(|packet| {
            let sent = &packet.bytes()[1..];
            let mut reply = vec![0; 64];
            match sent {
                [0x53, ..] => {
                    let table = [
                        0x53, 0, 0, 0x21, 1, 0b111, 1, 0, 0xA0, 0, 0x10, 0, 4, 0, 8, 0, 16, 0, 32,
                        0, 160, 0, 255, 0, 0, 0, 0, 255, 255, 255, 0, 0, 255, 0, 255, 255, 255, 1,
                    ];
                    reply[..table.len()].copy_from_slice(&table);
                }
                [0x50, 0x03, ..] => {
                    reply[..4].copy_from_slice(&[0x50, 0x03, 0, 0x31]);
                    reply[53] = 3;
                }
                [0x51, ..] => reply[..7].copy_from_slice(&[0x51, 0, 0, 9, 0x4E, 0, 10]),
                _ => {
                    let echo = sent.len().min(3);
                    reply[..echo].copy_from_slice(&sent[..echo]);
                    reply[3..6].copy_from_slice(&[2, 0xEC, 0xAC]);
                }
            }
            vec![reply]
        })
    }

    #[test]
    fn haste_wireless_reads_everything_it_stores_except_the_light() {
        let shown = HASTE_WIRELESS
            .read(&mut haste(), &Notes::default(), empty())
            .unwrap();
        assert_eq!(shown.number(Setting::ActiveDpiStage), Some(2));
        assert_eq!(shown.number(Setting::DpiStageCount), Some(0b111));
        assert_eq!(shown.number(Setting::DpiStage(5)), Some(16000));
        assert_eq!(shown.number(Setting::PollingRate), Some(1000));
        assert_eq!(shown.number(Setting::LowBatteryWarning), Some(10));
        assert_eq!(shown.number(Setting::LiftOff), Some(1));
        let silent = [Setting::Effect, Setting::Colour(1), Setting::Brightness];
        assert_eq!(shown.not_reported, silent);
    }

    #[test]
    fn one_click_sends_only_the_changes_and_saves_once() {
        let mut wire = haste();
        let before = HASTE_WIRELESS
            .read(&mut wire, &Notes::default(), empty())
            .unwrap();
        let mut after = before.clone();
        after.set(Setting::DpiStage(1), Value::Number(1600));
        after.set(Setting::PollingRate, Value::Number(500));
        after.set(Setting::LiftOff, Value::Number(2));
        wire.sent.clear();
        HASTE_WIRELESS.write(&mut wire, &before, &after).unwrap();
        assert_eq!(
            wire.bytes(),
            [
                &[0, 0xD3, 2, 0, 2, 16, 0][..],
                &[0, 0xD3, 5, 0, 1, 2, 2],
                &[0, 0xD0, 0, 0, 1, 2],
                &[0, 0xDE, 0xFF],
            ]
        );
    }

    #[test]
    fn haste_wireless_uploads_the_whole_frame_table() {
        let light = Light {
            effect: Effect::Static,
            colour: Rgb(200, 100, 50),
            brightness: 50,
        };
        let packets = HasteWireless::light(light);
        assert_eq!(packets.len(), 9);
        assert_eq!(packets[1][..7], [0xDA, 1, 0, 60, 100, 50, 25]);
        assert!(packets[1][7..].iter().all(|byte| *byte == 0));
        assert_eq!(packets[7], [0xD9, 0, 0, 3, 0x55, 1, 0x23]);
        let moving = HasteWireless::light(Light {
            effect: Effect::Spectrum,
            ..light
        });
        assert!(moving[1..7].iter().all(|packet| packet.len() == 64));
    }

    #[test]
    fn silence_after_a_write_stops_before_saving() {
        let mut wire = haste();
        let before = HASTE_WIRELESS
            .read(&mut wire, &Notes::default(), empty())
            .unwrap();
        let mut after = before.clone();
        after.set(Setting::PollingRate, Value::Number(125));
        let mut asleep = FakeWire::new(|_| vec![]);
        let result = HASTE_WIRELESS.write(&mut asleep, &before, &after);
        assert_eq!(result, Err(Error::Unavailable));
        assert_eq!(asleep.sent.len(), 1);
    }

    #[test]
    fn dart_remembers_what_it_cannot_report_and_restores_the_chosen_light() {
        let mut wire = FakeWire::new(|_| vec![]);
        let before = DART.read(&mut wire, &Notes::default(), empty()).unwrap();
        let mut after = before.clone();
        after.set(Setting::DpiStage(5), Value::Number(16000));
        let mut notes = DART.write(&mut wire, &before, &after).unwrap();
        assert_eq!(
            wire.bytes(),
            [&[0, 0xD3, 2, 4, 2, 0x40, 0x01][..], &[0, 0xDE, 0xFF]]
        );
        let kept = DART.read(&mut wire, &notes, empty()).unwrap();
        assert_eq!(kept.number(Setting::DpiStage(5)), Some(16000));
        assert_eq!(kept.origin, Origin::Assumed);

        let mut lit = kept.clone();
        lit.set(Setting::Colour(1), Value::Colour(Rgb(1, 2, 3)));
        notes.merge(DART.write(&mut wire, &kept, &lit).unwrap());
        let before = DART.read(&mut wire, &notes, empty()).unwrap();
        let mut after = before.clone();
        after.set(Setting::PollingRate, Value::Number(250));
        wire.sent.clear();
        DART.write(&mut wire, &before, &after).unwrap();
        assert_eq!(
            wire.bytes(),
            [
                &[0, 0xD0, 0, 0, 1, 1][..],
                &[0, 0xD2, 0x20, 0, 8, 1, 2, 3, 1, 2, 3, 100, 50],
                &[0, 0xDE, 0xFF],
            ]
        );
    }
}
