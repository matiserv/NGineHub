//! Dodatkowe warunki dla sprzecznych opisów USB i dedykowanego odbiornika.
use super::{Fact, Link, PLACE, Property, SELF, Wire, peripheral::Peripheral};
use crate::protocols::{
    After, Family, open,
    port::{HidPort, Port, Usage},
};
use ngine_core::{
    adapters::UsbInstance,
    device::{Error, Identity, Origin, Setting, Settings, Storage},
    protocols::mouse,
    t,
};

fn direct(port: &mut dyn Port) -> Link<'_> {
    Link {
        port,
        wire: Wire::Plain,
        target: SELF,
    }
}

fn verify(port: &mut dyn Port, expected: u16) -> Result<(), Error> {
    if direct(port).ask(Fact::ProductId)? != Some(expected.into()) {
        return Err(Error::OtherModel);
    }
    Ok(())
}

pub struct Optical(pub Peripheral);

pub fn optical_port(usb: &UsbInstance) -> Result<HidPort, Error> {
    let mut port = open(usb, PLACE, None)?;
    if !matches!(port.room(), 128 | 1024) || !port.product()?.to_ascii_uppercase().contains("K70") {
        return Err(Error::OtherModel);
    }
    verify(&mut port, 0x1bc6)?;
    Ok(port)
}

impl Family for Optical {
    const PLACE: Usage = PLACE;
    fn open(&self, usb: &UsbInstance) -> Result<HidPort, Error> {
        optical_port(usb)
    }
    fn read(&self, port: &mut dyn Port) -> Result<Settings, Error> {
        self.0.read(port)
    }
    fn write(
        &self,
        port: &mut dyn Port,
        before: &Settings,
        after: &Settings,
    ) -> Result<After, Error> {
        self.0.write(port, before, after)
    }
}

pub struct Katar(pub u16);

const DPI: Setting = Setting::DpiStage(1);

fn katar_name(name: &str) -> bool {
    let name = name.to_ascii_uppercase();
    name.contains("KATAR PRO V2") || name.contains("KATAR ELITE")
}

impl Katar {
    fn target<'p>(&self, port: &'p mut dyn Port) -> Result<Link<'p>, Error> {
        match self.0 {
            0x1b94 => {
                let mut link = direct(port);
                match link.ask(Fact::Children)? {
                    Some(2) => link.target = SELF | 1,
                    Some(0) => return Err(Error::Asleep),
                    _ => return Err(Error::NotPaired),
                }
                Ok(link)
            }
            0x1bba => {
                verify(port, self.0)?;
                Ok(direct(port))
            }
            _ => Err(Error::OtherModel),
        }
    }

    fn max(&self) -> u32 {
        // Część wspólna zakresów. Dla 1BBA brak jednoznacznego modelu.
        10_000
    }

    fn current(&self, link: &mut Link) -> Result<u32, Error> {
        link.get(Property::Dpi)?
            .filter(|v| (200..=self.max()).contains(v))
            .ok_or(Error::OtherModel)
    }
}

impl Family for Katar {
    const PLACE: Usage = PLACE;
    fn open(&self, usb: &UsbInstance) -> Result<HidPort, Error> {
        let port = open(usb, PLACE, None)?;
        if self.0 == 0x1bba && !katar_name(&port.product()?) {
            return Err(Error::OtherModel);
        }
        Ok(port)
    }

    fn read(&self, port: &mut dyn Port) -> Result<Settings, Error> {
        let mut link = self.target(port)?;
        let dpi = self.current(&mut link)?;
        let mut settings = Settings::new(Storage::UntilReconnected, Origin::Device)
            .with(DPI, mouse::dpi(dpi, 200..=self.max(), 50));
        settings.identity = Identity::Own(format!("{:04x}-{}", self.0, link.target));
        settings.battery_percent = link.battery()?;
        settings.notice = Some(t!("corsair.notice.mouse"));
        Ok(settings)
    }

    fn write(
        &self,
        port: &mut dyn Port,
        before: &Settings,
        after: &Settings,
    ) -> Result<After, Error> {
        let mut link = self.target(port)?;
        if Some(self.current(&mut link)?) != before.number(DPI) {
            return Err(Error::ChangedMeanwhile);
        }
        let dpi = after
            .number(DPI)
            .filter(|v| (200..=self.max()).contains(v) && v.is_multiple_of(50))
            .ok_or(Error::NotConfirmed)?;
        if !link.try_set(Property::Dpi, dpi)? {
            return Err(Error::NotConfirmed);
        }
        Ok(After::Ready)
    }
}

#[cfg(test)]
mod tests {
    use super::super::tests::FakeDevice;
    use super::*;
    use ngine_core::device::Value;

    #[test]
    fn katar_wireless_never_sets_the_receiver_itself() {
        let mut port = FakeDevice::behind(9, &[(0x20, 800), (0x0f, 600)]);
        port.add(8, &[(0x36, 2)]);
        let settings =
            crate::protocols::save(&Katar(0x1b94), &mut port, &[(DPI, Value::Number(1200))])
                .unwrap();
        assert_eq!(settings.battery_percent, Some(60));
        assert_eq!(port.writes(), [(9, 0x20, 1200)]);
        port.add(8, &[(0x36, 6)]);
        assert_eq!(Katar(0x1b94).read(&mut port), Err(Error::NotPaired));
    }

    #[test]
    fn a_matching_collection_needs_the_expected_bragi_product() {
        let mut port = FakeDevice::with(&[(0x12, 0x1bc4), (0x20, 800)]);
        assert_eq!(verify(&mut port, 0x1bc6), Err(Error::OtherModel));
        assert_eq!(Katar(0x1bba).read(&mut port), Err(Error::OtherModel));
        assert!(port.writes().is_empty());
        port.add(8, &[(0x12, 0x1bc6)]);
        verify(&mut port, 0x1bc6).unwrap();
    }

    #[test]
    fn unrelated_katar_is_rejected_even_with_a_matching_pid() {
        assert!(katar_name("Corsair KATAR ELITE Wireless"));
        assert!(katar_name("Katar Pro V2"));
        assert!(!katar_name("KATAR PRO XT"));
        assert!(!katar_name("Receiver"));
    }
}
