//! Bateria myszy, których ustawień jeszcze nie znamy.

use std::time::Duration;

use ngine_core::{
    device::{Error, Origin, Settings, Storage},
    protocols::reports::{Place, Port},
};

use super::Family;

fn only_battery(percent: u8) -> Settings {
    let mut settings = Settings::new(Storage::Device, Origin::Device);
    settings.battery_percent = Some(percent);
    settings
}

/// Zircon 660, 660 Pro i 500 G2 podają napięcie ogniwa.
pub struct Voltage;

impl Voltage {
    const REPORT: u8 = 0x05;
    const SIZE: usize = 33;
    const REPLY_TIME: Duration = Duration::from_millis(500);
    /// Tyle obcych raportów pomijamy, czekając na odpowiedź.
    const STRAY_REPORTS: usize = 8;

    /// Mysz podaje napięcie w jednostkach po 990/240 mV.
    fn percent(raw: u16) -> u8 {
        const LEVELS: [(u32, u8); 9] = [
            (4200, 100),
            (4100, 90),
            (4000, 80),
            (3900, 70),
            (3800, 60),
            (3700, 50),
            (3500, 40),
            (3400, 30),
            (3200, 20),
        ];
        let millivolts = u32::from(raw) * 990 / 240;
        let level = LEVELS.iter().find(|(lowest, _)| millivolts >= *lowest);
        level.map_or(10, |(_, percent)| *percent)
    }
}

impl Family for Voltage {
    const PLACE: Place = Place {
        interface: None,
        usages: &[(0x0001, Some(0x0000))],
    };

    fn read(&self, port: &mut dyn Port) -> Result<Settings, Error> {
        let mut request = [0; Self::SIZE];
        request[..4].copy_from_slice(&[Self::REPORT, 0x24, 0xfa, 0x48]);
        port.send_output(&request)?;
        for _ in 0..Self::STRAY_REPORTS {
            let Some(reply) = port.input(Self::REPORT, Self::REPLY_TIME)? else {
                return Err(Error::Asleep);
            };
            let &[_, _, 0xfa, 0x48, low, high, charging, ..] = reply.as_slice() else {
                continue;
            };
            // Same zera wysyła odbiornik, gdy mysz śpi.
            if [low, high, charging] == [0; 3] {
                return Err(Error::Asleep);
            }
            let raw = u16::from_le_bytes([low, high]);
            return Ok(only_battery(Self::percent(raw)));
        }
        Err(Error::UnexpectedReply)
    }
}

/// Zircon 880 Pro 8K podaje procenty.
pub struct Percent;

impl Percent {
    const REPORT: u8 = 0x03;
    const SIZE: usize = 64;
    const REPLY_DELAY: Duration = Duration::from_millis(50);
    const ATTEMPTS: usize = 5;
}

impl Family for Percent {
    const PLACE: Place = Place {
        interface: Some(2),
        usages: &[(0xff00, Some(0x01))],
    };

    fn read(&self, port: &mut dyn Port) -> Result<Settings, Error> {
        // Drugi bajt to suma następnych.
        const QUESTION: [u8; 7] = [Percent::REPORT, 0x22, 0x50, 0x00, 0x02, 0x4f, 0x81];
        let mut request = [0; Self::SIZE];
        request[..QUESTION.len()].copy_from_slice(&QUESTION);
        port.send_feature(&request)?;
        for _ in 0..Self::ATTEMPTS {
            port.pause(Self::REPLY_DELAY);
            let reply = port.feature(Self::REPORT, Self::SIZE)?;
            // Najwyższy bit poziomu oznacza ładowanie.
            if let &[_, _, 0, _, 2, _, level, ..] = reply.as_slice()
                && (1..=100).contains(&(level & 0x7f))
            {
                return Ok(only_battery(level & 0x7f));
            }
        }
        Err(Error::Asleep)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    struct FakeMouse {
        sent: Vec<Vec<u8>>,
        replies: Vec<Vec<u8>>,
    }

    impl FakeMouse {
        fn answering(replies: &[&[u8]]) -> Self {
            Self {
                sent: Vec::new(),
                replies: replies.iter().rev().map(|reply| reply.to_vec()).collect(),
            }
        }
    }

    impl Port for FakeMouse {
        fn send_feature(&mut self, report: &[u8]) -> Result<(), Error> {
            assert_eq!((report[0], report.len()), (0x03, 64));
            self.sent.push(report.to_vec());
            Ok(())
        }

        fn send_output(&mut self, report: &[u8]) -> Result<(), Error> {
            assert_eq!((report[0], report.len()), (0x05, 33));
            self.sent.push(report.to_vec());
            Ok(())
        }

        fn feature(&mut self, _: u8, _: usize) -> Result<Vec<u8>, Error> {
            self.replies.pop().ok_or(Error::Unavailable)
        }

        fn input(&mut self, _: u8, _: Duration) -> Result<Option<Vec<u8>>, Error> {
            Ok(self.replies.pop())
        }

        fn pause(&mut self, _: Duration) {}
    }

    #[test]
    fn voltage_from_a_captured_reply_becomes_a_level() {
        // Obcy raport, a po nim odpowiedź z przechwyconej rozmowy.
        let mut mouse = FakeMouse::answering(&[
            &[0x05, 1, 2, 3, 4, 5, 6, 7],
            &[0x05, 0x24, 0xfa, 0x48, 0xea, 0x03, 0, 0],
        ]);
        let settings = Voltage.read(&mut mouse).unwrap();
        assert_eq!(settings.battery_percent, Some(90));
        assert!(settings.is_empty());
        assert_eq!(mouse.sent.len(), 1);
        assert_eq!(Voltage::percent(0x0408), 100);
        assert_eq!(Voltage::percent(700), 10);
    }

    #[test]
    fn a_sleeping_mouse_is_not_shown_as_empty() {
        let mut mouse = FakeMouse::answering(&[&[0x05, 0x24, 0xfa, 0x48, 0, 0, 0, 0]]);
        assert_eq!(Voltage.read(&mut mouse).unwrap_err(), Error::Asleep);
        let mut silent = FakeMouse::answering(&[]);
        assert_eq!(Voltage.read(&mut silent).unwrap_err(), Error::Asleep);
        let mut mouse = FakeMouse::answering(&[[0x03, 0, 1, 0, 0, 0, 0].as_slice(); 5]);
        assert_eq!(Percent.read(&mut mouse).unwrap_err(), Error::Asleep);
    }

    #[test]
    fn percent_ignores_the_charging_bit() {
        let mut mouse = FakeMouse::answering(&[
            &[0x03, 0, 1, 0, 0, 0, 0],
            &[0x03, 0x50, 0, 0x0b, 0x02, 0x01, 0xc8],
        ]);
        let settings = Percent.read(&mut mouse).unwrap();
        assert_eq!(settings.battery_percent, Some(72));
        let question = &mouse.sent[0];
        let sum = question[2..]
            .iter()
            .fold(0u8, |sum, byte| sum.wrapping_add(*byte));
        assert_eq!(question[1], sum);
    }
}
