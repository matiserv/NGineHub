//! Ryos MK and TKL share the three-byte current profile selector. Only
//! Pro models additionally expose the volatile monochrome light bitmap.
use super::{Family, keyboards::RYOS_PRO};
use ngine_core::{
    adapters::UsbInstance,
    device::{Error, Origin, Profiles, Settings, Storage},
    protocols::reports::Port,
};
use std::time::Duration;

pub struct Profile;

pub(super) fn current(port: &mut dyn Port) -> Result<u8, Error> {
    match port.feature(5, 3)?.as_slice() {
        [5, 3, index @ 0..=4] => Ok(*index + 1),
        _ => Err(Error::UnexpectedReply),
    }
}
pub(super) fn checked(port: &mut dyn Port, report: &[u8]) -> Result<(), Error> {
    port.send_feature(report)?;
    for _ in 0..10 {
        port.pause(Duration::from_millis(10));
        match port.feature(4, 3)?.as_slice() {
            [4, 1, _] => return Ok(()),
            [4, 3, _] => {}
            _ => return Err(Error::UnexpectedReply),
        }
    }
    Err(Error::NotConfirmed)
}
impl Family for Profile {
    fn open(&self, usb: &UsbInstance) -> Result<Box<dyn Port>, Error> {
        Ok(Box::new(RYOS_PRO.control.open(usb)?))
    }
    fn read(&self, port: &mut dyn Port) -> Result<Settings, Error> {
        let mut settings = Settings::new(Storage::Device, Origin::Device);
        settings.profiles = Some(Profiles {
            active: current(port)?,
            count: 5,
        });
        Ok(settings)
    }
    fn select_profile(&self, port: &mut dyn Port, number: u8) -> Result<(), Error> {
        if !(1..=5).contains(&number) {
            return Err(Error::EmptyProfile);
        }
        if current(port)? != number {
            checked(port, &[5, 3, number - 1])?;
            if current(port)? != number {
                return Err(Error::NotConfirmed);
            }
        }
        Ok(())
    }
    fn write(&self, _: &mut dyn Port, _: &Settings, _: &Settings) -> Result<(), Error> {
        Err(Error::Unavailable)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::protocols::{fake::Fake, keyboards::ryos_mono, settings::checksum};
    use ngine_core::{config::Rgb, live::Frame};
    #[test]
    fn only_a_valid_profile_selection_is_sent_and_read_back() {
        let mut fake = Fake::new(|state, data| {
            state.features.insert(5, data.to_vec());
        });
        fake.0.borrow_mut().features.insert(4, vec![4, 1, 0]);
        fake.0.borrow_mut().features.insert(5, vec![5, 3, 0]);
        assert_eq!(Profile.read(&mut fake).unwrap().profiles.unwrap().active, 1);
        assert!(Profile.select_profile(&mut fake, 6).is_err());
        Profile.select_profile(&mut fake, 5).unwrap();
        Profile.select_profile(&mut fake, 5).unwrap();
        assert_eq!(fake.sent(), [vec![5, 3, 4]]);
        fake.0.borrow_mut().features.insert(4, vec![4, 3, 0]);
        assert!(matches!(
            Profile.select_profile(&mut fake, 3),
            Err(Error::NotConfirmed)
        ));
    }
    #[test]
    fn pro_frame_lights_a_and_omits_numpad_for_tkl() {
        let frame = Frame {
            keys: vec![(4, Rgb(0, 0, 255)), (89, Rgb(80, 0, 0))],
            ..Default::default()
        };
        let full = ryos_mono(&frame, true);
        let short = ryos_mono(&frame, false);
        assert_eq!(&full[..3], &[24, 20, 0]);
        assert_eq!(full[3 + 61 / 8], 1 << 5);
        assert_eq!(full[3 + 82 / 8], 1 << 2);
        assert_eq!(short[3 + 82 / 8], 0);
        assert_eq!(short[3 + 61 / 8], 1 << 5);
        assert_eq!(&full[18..], &checksum(&full[..18]));
    }
}
