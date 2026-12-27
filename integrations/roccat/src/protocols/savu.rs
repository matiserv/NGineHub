//! ROCCAT Savu. Zmieniamy wyłącznie general i trzybajtowy wybór profilu.
//! Cztery poziomy sensora są stałe. Raporty makr i rejestrów pozostają nietknięte.
use super::{
    Family,
    settings::{OLDER, is_sealed, seal},
};
use ngine_core::{
    adapters::UsbInstance,
    config::Rgb,
    device::{Choice, Error, Input, Origin, Profiles, Setting, Settings, Storage},
    protocols::{mouse, reports::Port},
    t,
};
use std::time::Duration;

pub struct Savu;

const STEPS: [(u32, &str); 4] = [
    (400, "400 DPI"),
    (800, "800 DPI"),
    (1600, "1600 DPI"),
    (4000, "4000 DPI"),
];
const RATES: [(u32, u8); 4] = [(125, 0), (250, 1), (500, 2), (1000, 3)];

fn send(port: &mut dyn Port, data: &[u8]) -> Result<(), Error> {
    port.send_feature(data)?;
    for _ in 0..6 {
        port.pause(Duration::from_millis(300));
        match port.feature(4, 3)?.as_slice() {
            [4, 1, _] => return Ok(()),
            [4, 3, _] => continue,
            _ => return Err(Error::UnexpectedReply),
        }
    }
    Err(Error::NotConfirmed)
}

fn current(port: &mut dyn Port) -> Result<u8, Error> {
    match port.feature(5, 3)?.as_slice() {
        [5, 3, n @ 0..=4] => Ok(*n),
        _ => Err(Error::UnexpectedReply),
    }
}

fn general(port: &mut dyn Port) -> Result<Vec<u8>, Error> {
    let index = current(port)?;
    send(port, &[4, index, 0x80])?;
    let data = port.feature(6, 16)?;
    if !is_sealed(&data, 6, 16) || data[2] != index || data[7] > 3 || data[8] > 3 || data[10] > 16 {
        return Err(Error::UnexpectedReply);
    }
    Ok(data)
}

fn describe(p: &[u8]) -> Result<Settings, Error> {
    let mut s = Settings::new(Storage::Device, Origin::Device);
    s.profiles = Some(Profiles {
        active: p[2] + 1,
        count: 5,
    });
    let rate = mouse::rate_from_code(&RATES, p[8]).ok_or(Error::UnexpectedReply)?;
    let modes = Choice::list(&[
        (0, t!("device.light.off")),
        (1, t!("device.light.static")),
        (3, t!("device.light.breathing")),
        (5, t!("device.light.spectrum")),
    ]);
    s = s
        .with(Setting::PollingRate, mouse::polling_rate(rate, 1000))
        .with(
            Setting::DpiStage(1),
            Input::choice(STEPS[usize::from(p[7])].0, &Choice::list(&STEPS)),
        )
        .with(Setting::Effect, Input::choice(u32::from(p[9] & 7), &modes))
        .with(Setting::Colour(1), Input::Colour(Rgb(p[11], p[12], p[13])));
    Ok(s)
}

impl Family for Savu {
    fn open(&self, usb: &UsbInstance) -> Result<Box<dyn Port>, Error> {
        Ok(Box::new(OLDER.open(usb)?))
    }
    fn read(&self, port: &mut dyn Port) -> Result<Settings, Error> {
        describe(&general(port)?)
    }
    fn select_profile(&self, port: &mut dyn Port, number: u8) -> Result<(), Error> {
        if !(1..=5).contains(&number) {
            return Err(Error::EmptyProfile);
        }
        let index = current(port)?;
        if index + 1 != number {
            send(port, &[5, 3, number - 1])?;
        }
        if current(port)? + 1 != number {
            return Err(Error::NotConfirmed);
        }
        Ok(())
    }
    fn write(&self, port: &mut dyn Port, before: &Settings, after: &Settings) -> Result<(), Error> {
        let mut p = general(port)?;
        let actual = describe(&p)?;
        if actual.profiles != before.profiles {
            return Err(Error::ChangedMeanwhile);
        }
        let changes = after.changed_from(before);
        if changes.is_empty() {
            return Ok(());
        }
        for setting in changes {
            if actual.value(setting) != before.value(setting) {
                return Err(Error::ChangedMeanwhile);
            }
            let number = || after.number(setting).ok_or(Error::NotConfirmed);
            match setting {
                Setting::PollingRate => {
                    p[8] = mouse::rate_code(&RATES, number()?).ok_or(Error::NotConfirmed)?
                }
                Setting::DpiStage(1) => {
                    let wanted = number()?;
                    let n = STEPS
                        .iter()
                        .position(|v| v.0 == wanted)
                        .ok_or(Error::NotConfirmed)? as u8;
                    p[6] |= 1 << n;
                    p[7] = n;
                }
                Setting::Effect => {
                    let mode = number()?;
                    if !matches!(mode, 0 | 1 | 3 | 5) {
                        return Err(Error::NotConfirmed);
                    }
                    p[9] = (p[9] & !7) | mode as u8;
                }
                Setting::Colour(1) => {
                    let Rgb(r, g, b) = after.colour(setting).ok_or(Error::NotConfirmed)?;
                    p[10..14].copy_from_slice(&[0x10, r, g, b]);
                }
                _ => return Err(Error::NotConfirmed),
            }
        }
        seal(&mut p);
        if current(port)? != p[2] {
            return Err(Error::ChangedMeanwhile);
        }
        send(port, &p)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::protocols::{change, fake::Fake};
    use ngine_core::device::Value;
    fn mouse() -> Fake {
        let spy = Fake::new(|state, data| {
            if data[0] == 5 || data[0] == 6 {
                state.features.insert(data[0], data.to_vec());
            }
        });
        let mut p = vec![6, 16, 2, 1, 6, 6, 1, 0, 3, 0x81, 1, 0, 0, 0, 0, 0];
        seal(&mut p);
        spy.0
            .borrow_mut()
            .features
            .extend([(4, vec![4, 1, 0]), (5, vec![5, 3, 2]), (6, p)]);
        spy
    }
    #[test]
    fn changes_only_selected_fields_in_current_profile() {
        let mut spy = mouse();
        let wanted = Rgb(2, 3, 4);
        let s = change(
            &Savu,
            &mut spy,
            &[
                (Setting::DpiStage(1), Value::Number(1600)),
                (Setting::Colour(1), Value::Colour(wanted)),
            ],
        )
        .unwrap();
        assert_eq!(s.colour(Setting::Colour(1)), Some(wanted));
        let p = &spy.0.borrow().features[&6];
        assert_eq!(&p[6..14], &[5, 2, 3, 0x81, 0x10, 2, 3, 4]);
        assert!(is_sealed(p, 6, 16));
        assert!(spy.sent().iter().all(|p| matches!(p[0], 4 | 6)));
    }
    #[test]
    fn wrong_profile_and_damaged_records_are_rejected() {
        let mut spy = mouse();
        assert_eq!(Savu.select_profile(&mut spy, 6), Err(Error::EmptyProfile));
        Savu.select_profile(&mut spy, 5).unwrap();
        assert_eq!(Savu.read(&mut spy), Err(Error::UnexpectedReply));
        Savu.select_profile(&mut spy, 3).unwrap();
        spy.0.borrow_mut().features.get_mut(&6).unwrap()[15] ^= 1;
        assert_eq!(Savu.read(&mut spy), Err(Error::UnexpectedReply));
    }
}
