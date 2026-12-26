//! Kain 200 kablem i przez odbiornik. Źródła zgadzają się tylko co do pytania
//! o baterię. Kolory znamy, ale nie wiadomo, jak oddać potem diody.

use std::time::Duration;

use ngine_core::{
    adapters::UsbInstance,
    device::{Battery, Error, Origin, Settings, Storage},
    protocols::reports::{Place, Port},
};

use super::Family;

const PLACE: Place = Place {
    interface: Some(2),
    usages: &[(0xff01, Some(1)), (0xff00, Some(0))],
};

const REPLY: u8 = 0x07;
const ASK_BATTERY: [u8; 22] = {
    let mut report = [0; 22];
    report[0] = 0x08;
    report[1] = 0x03;
    report[2] = 0x40;
    report[4] = 0x4b;
    report
};

pub struct Kain200;

impl Family for Kain200 {
    fn open(&self, usb: &UsbInstance) -> Result<Box<dyn Port>, Error> {
        Ok(Box::new(PLACE.open(usb)?))
    }

    fn read(&self, port: &mut dyn Port) -> Result<Settings, Error> {
        let mut sheet = Settings::new(Storage::Device, Origin::Device);
        sheet.battery_percent = self.battery(port)?.map(|battery| battery.percent);
        Ok(sheet)
    }

    fn write(&self, _: &mut dyn Port, _: &Settings, _: &Settings) -> Result<(), Error> {
        Err(Error::Unavailable)
    }

    fn battery(&self, port: &mut dyn Port) -> Result<Option<Battery>, Error> {
        const ATTEMPTS: usize = 15;
        port.send_feature(&ASK_BATTERY)?;
        for _ in 0..ATTEMPTS {
            let reply = port.input(REPLY, Duration::from_millis(100))?;
            if let Some([REPLY, 0x04, 0x40, _, _, code, ..]) = reply.as_deref() {
                return Ok(percent(*code).map(|percent| Battery {
                    percent,
                    charging: None,
                }));
            }
        }
        Err(Error::Asleep)
    }
}

fn percent(code: u8) -> Option<u8> {
    Some(match code {
        71 => 100,
        64 => 80,
        65 => 60,
        66 => 40,
        67 => 20,
        68 => 0,
        _ => return None,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::protocols::fake::Fake;

    #[test]
    fn the_battery_has_six_levels_and_skips_other_reports() {
        for (code, percent) in [(71, Some(100)), (65, Some(60)), (68, Some(0)), (12, None)] {
            let mut fake = Fake::default();
            fake.0.borrow_mut().inputs.extend([
                vec![7, 4, 0x17, 1, 2, 0],
                vec![7],
                vec![7, 4, 0x40, 0, 0, code, 0],
            ]);
            let settings = Kain200.read(&mut fake).unwrap();
            assert_eq!(settings.battery_percent, percent);
            assert!(settings.is_empty());
            assert_eq!(fake.sent(), [ASK_BATTERY]);
        }
        assert_eq!(Kain200.battery(&mut Fake::default()), Err(Error::Asleep));
    }

    #[test]
    fn the_request_ends_with_its_own_check_byte() {
        let sum = ASK_BATTERY[..4].iter().fold(0, |sum, byte| sum ^ byte);
        assert_eq!(ASK_BATTERY[4], sum);
    }
}
