//! Bateria myszy, których ustawień jeszcze nie zapisujemy.

use std::time::Duration;

use ngine_core::{
    device::{Battery, Error, Settings},
    protocols::reports::{Place, Port},
};

use super::{Family, endgame, sheet};

/// Myszy Pulsar na Sonix XS-1 i ich odbiorniki.
pub struct Sonix {
    pub cable: bool,
}

impl Sonix {
    const SIZE: usize = 65;
    const QUESTION: [u8; 3] = [0x08, 0x81, 0x01];
    const DELAY: Duration = Duration::from_millis(50);
    const ATTEMPTS: usize = 6;

    /// Bajty od drugiego do 62. sumuje dwubajtowe pole na końcu.
    fn request() -> [u8; Self::SIZE] {
        let mut report = [0; Self::SIZE];
        report[2..5].copy_from_slice(&Self::QUESTION);
        let sum: u16 = report[1..63].iter().map(|byte| u16::from(*byte)).sum();
        report[63..].copy_from_slice(&sum.to_le_bytes());
        report
    }
}

/// Pulsar Pro i ZywOo The Chosen X.
pub struct Pro;

/// Odbiornik 4K, wspólny dla myszy OP1w i XM2w.
pub struct Endgame4k;

impl Endgame4k {
    const REPORT: u8 = 0xa1;
    const SIZE: usize = 64;
    const BATTERY: u8 = 0xb4;
    /// Mysz podaje własny numer USB, bo odbiornik ma go zawsze taki sam.
    const IDENTITY: u8 = 0x0e;
    const DELAY: Duration = Duration::from_millis(150);
    const ATTEMPTS: usize = 4;
    const DATA: usize = 16;

    fn ask(port: &mut dyn Port, command: u8) -> Result<[u8; 4], Error> {
        let mut request = [0; Self::SIZE];
        request[..2].copy_from_slice(&[Self::REPORT, command]);
        port.send_feature(&request)?;
        for _ in 0..Self::ATTEMPTS {
            port.pause(Self::DELAY);
            let reply = port.feature(Self::REPORT, Self::SIZE)?;
            match reply.get(1) {
                Some(0x01) => {
                    let data = reply.get(Self::DATA..Self::DATA + 4);
                    let data = data.and_then(|data| data.try_into().ok());
                    return data.ok_or(Error::UnexpectedReply);
                }
                Some(0x03) => {}
                Some(0x08 | 0x11) => return Err(Error::Asleep),
                _ => return Err(Error::UnexpectedReply),
            }
        }
        Err(Error::Asleep)
    }

    fn name(identity: [u8; 4]) -> Option<&'static str> {
        let [0x67, 0x33, low, high] = identity else {
            return None;
        };
        Some(match u16::from_le_bytes([low, high]) {
            0x1968 => "Endgame Gear XM2w 4K",
            0x1972 => "Endgame Gear OP1w 4K",
            0x1982 => "Endgame Gear XM2w 4K v2",
            0x1984 => "Endgame Gear OP1w 4K v2",
            _ => return None,
        })
    }
}

impl Family for Sonix {
    fn place(&self) -> Place {
        Place {
            // Drugi interfejs odbiornika odrzuca to pytanie.
            interface: Some(3),
            usages: &[(0xffff, None)],
        }
    }

    fn read(&self, port: &mut dyn Port) -> Result<Settings, Error> {
        port.send_feature(&Self::request())?;
        for _ in 0..Self::ATTEMPTS {
            port.pause(Self::DELAY);
            let reply = port.feature(0, Self::SIZE)?;
            let &[_, 0x01, a, b, c, _, _, percent, ..] = reply.as_slice() else {
                continue;
            };
            if [a, b, c] != Self::QUESTION {
                continue;
            }
            // Zero od odbiornika to wyłączona mysz, a FF to brak pomiaru.
            if percent > 100 || (percent == 0 && !self.cable) {
                break;
            }
            // Mysz nie mówi, czy się ładuje. Na kablu ładuje się zawsze.
            let charging = self.cable.then_some(true);
            return Ok(sheet(Some(Battery { percent, charging })));
        }
        Err(Error::Asleep)
    }
}

impl Family for Pro {
    fn place(&self) -> Place {
        Place {
            interface: None,
            usages: &[(0x0001, Some(0x0000))],
        }
    }

    fn read(&self, port: &mut dyn Port) -> Result<Settings, Error> {
        const BATTERY: u8 = 0xb4;
        const REPLY_TIME: Duration = Duration::from_millis(250);
        const STRAY_REPORTS: usize = 8;
        let mut request = [0; 65];
        request[1] = BATTERY;
        port.send_output(&request)?;
        for _ in 0..STRAY_REPORTS {
            let Some(reply) = port.input(0, REPLY_TIME)? else {
                break;
            };
            if let &[BATTERY, percent @ 0..=100, _, _, _, 0x40, power @ 0..=1, ..] =
                reply.as_slice()
            {
                let charging = Some(power == 1);
                return Ok(sheet(Some(Battery { percent, charging })));
            }
        }
        Err(Error::Asleep)
    }
}

impl Family for Endgame4k {
    fn place(&self) -> Place {
        Place {
            interface: None,
            usages: endgame::USAGES,
        }
    }

    fn read(&self, port: &mut dyn Port) -> Result<Settings, Error> {
        let [percent, ..] = Self::ask(port, Self::BATTERY)?;
        if percent > 100 {
            return Err(Error::UnexpectedReply);
        }
        let charging = None;
        let mut settings = sheet(Some(Battery { percent, charging }));
        settings.own_name = Self::ask(port, Self::IDENTITY).ok().and_then(Self::name);
        Ok(settings)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[derive(Default)]
    struct FakeMouse {
        sent: Vec<Vec<u8>>,
        replies: Vec<Vec<u8>>,
    }

    impl FakeMouse {
        fn answering(replies: impl IntoIterator<Item = Vec<u8>>) -> Self {
            let mut replies: Vec<_> = replies.into_iter().collect();
            replies.reverse();
            Self {
                sent: Vec::new(),
                replies,
            }
        }
    }

    impl Port for FakeMouse {
        fn send_feature(&mut self, report: &[u8]) -> Result<(), Error> {
            self.sent.push(report.to_vec());
            Ok(())
        }

        fn send_output(&mut self, report: &[u8]) -> Result<(), Error> {
            self.sent.push(report.to_vec());
            Ok(())
        }

        fn feature(&mut self, _: u8, _: usize) -> Result<Vec<u8>, Error> {
            Ok(self.replies.pop().unwrap_or_default())
        }

        fn input(&mut self, _: u8, _: Duration) -> Result<Option<Vec<u8>>, Error> {
            Ok(self.replies.pop())
        }

        fn pause(&mut self, _: Duration) {}
    }

    fn sonix(state: u8, percent: u8) -> Vec<u8> {
        vec![0, state, 0x08, 0x81, 0x01, 0, 0, percent, 0]
    }

    #[test]
    fn sonix_waits_for_its_answer() {
        let mut mouse = FakeMouse::answering([sonix(2, 0), sonix(1, 84)]);
        let settings = Sonix { cable: false }.read(&mut mouse).unwrap();
        assert_eq!(settings.battery_percent, Some(84));
        assert_eq!(settings.charging, None);
        assert_eq!(mouse.sent[0][63..], [0x8a, 0]);
        let mut mouse = FakeMouse::answering([sonix(1, 100)]);
        let settings = Sonix { cable: true }.read(&mut mouse).unwrap();
        assert_eq!(settings.charging, Some(true));
    }

    #[test]
    fn a_missing_measurement_is_not_a_level() {
        for reply in [sonix(1, 0), sonix(1, 0xff), sonix(5, 0)] {
            let mut mouse = FakeMouse::answering([reply]);
            let read = Sonix { cable: false }.read(&mut mouse);
            assert_eq!(read.unwrap_err(), Error::Asleep);
        }
        let silent = Pro.read(&mut FakeMouse::default());
        assert_eq!(silent.unwrap_err(), Error::Asleep);
    }

    #[test]
    fn pro_skips_other_reports() {
        let other = vec![0xb2, 1, 2, 3, 4, 5, 6, 7];
        let answer = vec![0xb4, 71, 0, 0, 0x86, 0x40, 1, 0];
        let mut mouse = FakeMouse::answering([other, answer]);
        let settings = Pro.read(&mut mouse).unwrap();
        assert_eq!(settings.battery_percent, Some(71));
        assert_eq!(settings.charging, Some(true));
        assert_eq!(mouse.sent[0][..3], [0, 0xb4, 0]);
    }

    #[test]
    fn the_shared_receiver_names_its_mouse() {
        let reply = |state, data: [u8; 4]| {
            let mut report = vec![0; 64];
            report[..2].copy_from_slice(&[0xa1, state]);
            report[16..20].copy_from_slice(&data);
            report
        };
        let mut mouse = FakeMouse::answering([
            reply(3, [0; 4]),
            reply(1, [55, 0, 0, 0]),
            reply(1, [0x67, 0x33, 0x84, 0x19]),
        ]);
        let settings = Endgame4k.read(&mut mouse).unwrap();
        assert_eq!(settings.battery_percent, Some(55));
        assert_eq!(settings.own_name, Some("Endgame Gear OP1w 4K v2"));
        let commands: Vec<_> = mouse.sent.iter().map(|report| report[1]).collect();
        assert_eq!(commands, [0xb4, 0x0e]);

        let mut asleep = FakeMouse::answering([reply(8, [0; 4])]);
        assert_eq!(Endgame4k.read(&mut asleep).unwrap_err(), Error::Asleep);
    }
}
