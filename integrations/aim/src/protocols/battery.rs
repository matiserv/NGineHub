//! Bateria myszy, których ustawień jeszcze nie zapisujemy.

use std::time::Duration;

use ngine_core::{
    device::{Battery, Error, Settings},
    protocols::reports::{Place, Port},
};

use super::{Family, sheet};

/// Pulsar Pro i ZywOo The Chosen X.
pub struct Pro;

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

    #[test]
    fn a_silent_mouse_is_asleep() {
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
}
