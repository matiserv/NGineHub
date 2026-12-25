//! KD68B, KD83A, KD87A i KD104A na elektronice Witmod (0416:C345).
//! Ten sam numer USB mają klawiatury Red Square, więc najpierw pytamy o model.

use std::{sync::Arc, time::Duration};

use ngine_core::{
    config::Rgb,
    device::{Choice, Error, Input, Origin, Setting, Settings, Storage, Unit},
    t,
};

use super::{Family, port::Port};

const REPORT: u8 = 0x01;
const REPORT_SIZE: usize = 64;
/// Dane zaczynają się po numerze raportu i pięciu bajtach nagłówka.
const DATA: usize = 6;
const WRITE_DELAY: Duration = Duration::from_millis(10);
const REPLY_TIME: Duration = Duration::from_millis(500);
/// Tyle obcych raportów pomijamy, czekając na odpowiedź.
const REPLY_ATTEMPTS: usize = 8;

const MODEL_TEXT: u8 = 0x0d;
const EFFECT: u8 = 0x07;
const EFFECT_SIZE: usize = 14;
const WRITE: u8 = 0;
const READ: u8 = 1;

/// Nazwy, pod którymi przedstawiają się klawiatury Dark Project.
const MODELS: [&str; 8] = [
    "GK8110DPRGBEU",
    "GK8110UKDPRGB",
    "GK8170MDPRGBEU",
    "K8170DPUKRGB",
    "GK8151UKDPRGB",
    "GK8150SKRGB",
    "GK8150SKRGBEU",
    "GK8120SKRGB",
];

/// Położenie pól w ustawieniach efektu.
mod field {
    pub const EFFECT: usize = 0;
    pub const BRIGHTNESS: usize = 1;
    pub const SPEED: usize = 2;
    pub const FIRST_COLOUR: usize = 3;
    pub const SECOND_COLOUR: usize = 6;
    pub const MULTICOLOUR: usize = 10;
}

pub struct Witmod;

type Lighting = [u8; EFFECT_SIZE];

fn send(port: &mut dyn Port, command: u8, index: u8, data: &[u8]) -> Result<(), Error> {
    let mut report = vec![0; REPORT_SIZE];
    report[..3].copy_from_slice(&[REPORT, command, index]);
    report[5] = data.len() as u8;
    report[DATA..DATA + data.len()].copy_from_slice(data);
    port.send_output(&report)?;
    port.pause(WRITE_DELAY);
    Ok(())
}

fn ask(port: &mut dyn Port, command: u8, index: u8) -> Result<Vec<u8>, Error> {
    send(port, command, index, &[])?;
    for _ in 0..REPLY_ATTEMPTS {
        let Some(reply) = port.input(REPLY_TIME)? else {
            return Err(Error::Unavailable);
        };
        if reply.len() == REPORT_SIZE && reply[..3] == [REPORT, command, index] {
            return Ok(reply[DATA..].to_vec());
        }
    }
    Err(Error::UnexpectedReply)
}

/// Odpowiedź wygląda tak: `2M252,01,KB,JC,GK8120SKRGB,V1.04.04`.
fn check_model(port: &mut dyn Port) -> Result<(), Error> {
    let reply = ask(port, MODEL_TEXT, 0)?;
    let text = String::from_utf8_lossy(&reply);
    let known = text
        .split(',')
        .any(|part| MODELS.contains(&part.trim_matches('\0')));
    if known {
        Ok(())
    } else {
        Err(Error::UnexpectedReply)
    }
}

fn read_lighting(port: &mut dyn Port) -> Result<Lighting, Error> {
    let reply = ask(port, EFFECT, READ)?;
    Ok(reply[..EFFECT_SIZE].try_into().unwrap())
}

impl Family for Witmod {
    fn read(&self, port: &mut dyn Port) -> Result<Settings, Error> {
        check_model(port)?;
        let lighting = read_lighting(port)?;
        let level = |offset: usize| Input::range(lighting[offset].into(), 0..=4, 1, Unit::Level);
        let colour = |offset: usize| {
            Input::Colour(Rgb(
                lighting[offset],
                lighting[offset + 1],
                lighting[offset + 2],
            ))
        };
        Ok(Settings::new(Storage::Device, Origin::Device)
            .with(
                Setting::Effect,
                Input::choice(lighting[field::EFFECT].into(), &effects()),
            )
            .with(Setting::Brightness, level(field::BRIGHTNESS))
            .with(Setting::Speed, level(field::SPEED))
            .with(
                Setting::RandomColour,
                Input::Toggle(lighting[field::MULTICOLOUR] != 0),
            )
            .with(Setting::Colour(1), colour(field::FIRST_COLOUR))
            .with(Setting::Colour(2), colour(field::SECOND_COLOUR)))
    }

    fn write(&self, port: &mut dyn Port, before: &Settings, after: &Settings) -> Result<(), Error> {
        check_model(port)?;
        let old = read_lighting(port)?;
        let mut lighting = old;
        for setting in after.changed_from(before) {
            let number = after.number(setting).unwrap_or_default() as u8;
            match setting {
                Setting::Effect => lighting[field::EFFECT] = number,
                Setting::Brightness => lighting[field::BRIGHTNESS] = number,
                Setting::Speed => lighting[field::SPEED] = number,
                Setting::RandomColour => {
                    lighting[field::MULTICOLOUR] = u8::from(after.is_on(setting) == Some(true));
                }
                Setting::Colour(index @ (1 | 2)) => {
                    let offset = match index {
                        1 => field::FIRST_COLOUR,
                        _ => field::SECOND_COLOUR,
                    };
                    let Rgb(red, green, blue) = after.colour(setting).unwrap_or_default();
                    lighting[offset..offset + 3].copy_from_slice(&[red, green, blue]);
                }
                _ => {}
            }
        }
        if lighting == old {
            return Ok(());
        }
        send(port, EFFECT, WRITE, &lighting)
    }
}

/// Kierunku nie pokazujemy, bo źródła podają sprzeczne wartości.
fn effects() -> Arc<[Choice]> {
    Choice::list(&[
        (0, t!("device.light.static")),
        (1, t!("device.light.breathing")),
        (2, t!("device.light.waves")),
        (3, t!("device.light.spectrum")),
        (4, t!("device.light.radar")),
        (5, t!("device.light.rain")),
        (6, t!("device.light.press_on")),
        (7, t!("device.light.press_line")),
        (8, t!("device.light.ripples")),
        (9, t!("device.light.stars")),
        (10, t!("device.light.per_key")),
        (11, t!("device.light.press_cross")),
        (12, t!("device.light.trigger")),
        (13, t!("device.light.river")),
        (14, t!("device.light.random_ripples")),
        (15, t!("device.light.lines")),
        (16, t!("device.light.fireworks")),
    ])
}

#[cfg(test)]
mod tests {
    use super::*;
    use ngine_core::device::Value;
    use std::collections::VecDeque;

    struct FakeKeyboard {
        model: &'static str,
        lighting: Lighting,
        replies: VecDeque<Vec<u8>>,
        writes: usize,
    }

    impl FakeKeyboard {
        fn new(model: &'static str) -> Self {
            Self {
                model,
                lighting: [2, 4, 1, 9, 8, 7, 0, 0, 0, 3, 0, 5, 0, 0],
                replies: VecDeque::new(),
                writes: 0,
            }
        }
    }

    impl Port for FakeKeyboard {
        fn send_output(&mut self, report: &[u8]) -> Result<(), Error> {
            assert_eq!(report.len(), REPORT_SIZE);
            let mut reply = report.to_vec();
            match (report[1], report[2]) {
                (MODEL_TEXT, 0) => {
                    let text = format!("2M252,01,KB,JC,{},V1.04.04", self.model);
                    reply[DATA..DATA + text.len()].copy_from_slice(text.as_bytes());
                }
                (EFFECT, READ) => {
                    reply[DATA..DATA + EFFECT_SIZE].copy_from_slice(&self.lighting);
                }
                (EFFECT, WRITE) => {
                    self.writes += 1;
                    self.lighting = report[DATA..DATA + EFFECT_SIZE].try_into().unwrap();
                    return Ok(());
                }
                _ => panic!("nieznane polecenie"),
            }
            self.replies.extend([vec![REPORT; 8], reply]);
            Ok(())
        }

        fn input(&mut self, _: Duration) -> Result<Option<Vec<u8>>, Error> {
            Ok(self.replies.pop_front())
        }

        fn send_feature(&mut self, _: &[u8]) -> Result<(), Error> {
            unreachable!()
        }

        fn feature(&mut self, _: u8, _: usize) -> Result<Vec<u8>, Error> {
            unreachable!()
        }

        fn pause(&mut self, _: Duration) {}
    }

    #[test]
    fn dark_project_boards_keep_the_bytes_we_do_not_know() {
        let mut port = FakeKeyboard::new("GK8110DPRGBEU");
        let before = Witmod.read(&mut port).unwrap();
        let mut after = before.clone();
        assert!(after.set(Setting::Colour(2), Value::Colour(Rgb(1, 2, 3))));
        Witmod.write(&mut port, &before, &after).unwrap();
        assert_eq!(port.lighting, [2, 4, 1, 9, 8, 7, 1, 2, 3, 3, 0, 5, 0, 0]);
        let saved = Witmod.read(&mut port).unwrap();
        saved.confirm(&before, &after).unwrap();
    }

    #[test]
    fn another_brand_on_the_same_usb_number_receives_nothing() {
        let known = FakeKeyboard::new("GK8110DPRGBEU");
        let mut before = known;
        let settings = Witmod.read(&mut before).unwrap();
        let mut stranger = FakeKeyboard::new("GK8110RSQ");
        assert!(Witmod.read(&mut stranger).is_err());
        assert!(Witmod.write(&mut stranger, &settings, &settings).is_err());
        assert_eq!(stranger.writes, 0);
    }
}
