//! Urządzenia, z których program odczytuje tylko baterię. Ich ustawień nikt
//! jeszcze nie nagrał. Źródła: docs/review-msi.md.

use std::time::{Duration, Instant};

use ngine_core::{
    adapters::UsbInstance,
    device::{Battery, Connection, Error, Origin, Settings, Storage},
    protocols::reports::{Place, Port},
};

use crate::link;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Dialect {
    /// Ramki wspólne z VERSA PRO WIRELESS.
    Pro,
    /// Starsze myszy. Kolekcja z tą stroną HID i funkcją odpowiada na `0F 20`.
    Status(&'static [(u16, Option<u16>)]),
}

pub const VERSA_300: Dialect = Dialect::Status(&[(0xff0d, Some(0xb0))]);
pub const CLUTCH: Dialect = Dialect::Status(&[(0xff00, Some(0x01))]);

const STATUS: [u8; 2] = [0x0f, 0x20];
/// Najstarszy bit mówi o ładowaniu, a pozostałe podają procent.
const LEVEL: usize = 14;
const FRAME: usize = 64;
const PATIENCE: Duration = Duration::from_secs(1);
const REPLY_TIME: Duration = Duration::from_millis(250);

/// MSI Center wysyła przedtem `41 80`. To przejęcie sterowania myszą, a odczyt
/// go nie wymaga, więc tu go nie ma.
fn status(port: &mut dyn Port) -> Result<Option<Battery>, Error> {
    let mut request = [0; FRAME + 1];
    request[1..3].copy_from_slice(&STATUS);
    port.send_output(&request)?;
    let end = Instant::now() + PATIENCE;
    while Instant::now() < end {
        let Some(reply) = port.input(0, REPLY_TIME)? else {
            return Err(Error::Asleep);
        };
        if !reply.starts_with(&STATUS) {
            continue;
        }
        let level = *reply.get(LEVEL).ok_or(Error::UnexpectedReply)?;
        let percent = level & 0x7f;
        // Śpiąca mysz odpowiada samymi zerami.
        return match (percent, level & 0x80 != 0) {
            (0, false) => Err(Error::Asleep),
            (101.., _) => Err(Error::UnexpectedReply),
            (percent, is_charging) => Ok(Some(Battery {
                percent,
                charging: Some(is_charging),
            })),
        };
    }
    Err(Error::Asleep)
}

pub struct Monitor {
    pub usb: UsbInstance,
    pub dialect: Dialect,
}

impl Connection for Monitor {
    fn read(&self) -> Result<Settings, Error> {
        let battery = self.battery()?;
        let mut settings = Settings::new(Storage::Device, Origin::Device);
        settings.battery_percent = battery.map(|battery| battery.percent);
        settings.charging = battery.and_then(|battery| battery.charging);
        Ok(settings)
    }

    fn battery(&self) -> Result<Option<Battery>, Error> {
        match self.dialect {
            Dialect::Pro => link::talk(&self.usb, link::battery),
            Dialect::Status(usages) => {
                let place = Place {
                    interface: Some(1),
                    usages,
                };
                status(&mut place.open(&self.usb)?)
            }
        }
    }

    fn write(&self, _: &Settings, _: &Settings) -> Result<Settings, Error> {
        Err(Error::Unavailable)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::VecDeque;

    struct Older(VecDeque<Vec<u8>>);

    impl Port for Older {
        fn send_output(&mut self, report: &[u8]) -> Result<(), Error> {
            assert_eq!(report.len(), 65);
            assert_eq!(report[..3], [0, 0x0f, 0x20]);
            assert!(report[3..].iter().all(|byte| *byte == 0));
            Ok(())
        }

        fn input(&mut self, _: u8, _: Duration) -> Result<Option<Vec<u8>>, Error> {
            Ok(self.0.pop_front())
        }

        fn send_feature(&mut self, _: &[u8]) -> Result<(), Error> {
            unreachable!()
        }

        fn feature(&mut self, _: u8, _: usize) -> Result<Vec<u8>, Error> {
            unreachable!()
        }

        fn pause(&mut self, _: Duration) {}
    }

    fn ask(level: u8) -> Result<Option<Battery>, Error> {
        // Odpowiedź Clutch GM31 z opisu protokołu, przy 86% w MSI Center.
        let mut reply = vec![
            0x0f, 0x20, 0, 0, 0x23, 0x05, 0x7a, 0x91, 0, 0, 0, 0, 0x05, 0x80, level,
        ];
        reply.resize(64, 0);
        let unknown = vec![0xff, 0xaa, 0, 0, 0x0f, 0x20];
        status(&mut Older([unknown, reply].into()))
    }

    #[test]
    fn the_older_mice_report_level_and_charging_in_one_byte() {
        let battery = |percent, charging| {
            Ok(Some(Battery {
                percent,
                charging: Some(charging),
            }))
        };
        assert_eq!(ask(0x56), battery(86, false));
        assert_eq!(ask(0xe4), battery(100, true));
        assert_eq!(ask(0), Err(Error::Asleep));
        assert_eq!(ask(0x7f), Err(Error::UnexpectedReply));
        assert_eq!(status(&mut Older(VecDeque::new())), Err(Error::Asleep));
    }
}
