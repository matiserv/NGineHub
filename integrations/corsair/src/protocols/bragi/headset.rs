//! Słuchawki Virtuoso, HS80, HS55 Wireless i Void V2. Ustawienia zapisują
//! w pamięci tylko w trybie programu, a zmiana trybu słychać jako trzask,
//! dlatego odczyt nigdy go nie włącza.

use ngine_core::{
    device::{Error, Input, Origin, Setting, Settings, Storage, Unit, Value},
    t,
};

use super::{Link, PLACE, Property, SELF, Wire, brightness, sleep_changes, sleep_time};
use crate::protocols::{
    After, Family,
    port::{Port, Usage},
};

/// Słuchawki, gdy interfejs USB należy do odbiornika. Tak samo odpowiada
/// podłączony kablem Virtuoso SE.
const HEADSET: u8 = SELF | 1;

pub struct Headset {
    /// Włącznik odsłuchu ma w różnych modelach odwrotne znaczenie, więc
    /// pokazujemy go tylko tam, gdzie źródła są zgodne.
    pub sidetone: bool,
    pub noise_cancelling: bool,
}

/// Numery USB kabla i odbiornika różnią się między źródłami, więc pytamy
/// oba cele o baterię.
fn find(port: &mut dyn Port) -> Result<(u8, u8), Error> {
    for target in [HEADSET, SELF] {
        let mut link = to(port, target);
        match link.battery() {
            Ok(Some(percent)) => return Ok((target, percent)),
            Ok(None) | Err(Error::Asleep) => {}
            Err(error) => return Err(error),
        }
    }
    Err(Error::Asleep)
}

fn to(port: &mut dyn Port, target: u8) -> Link<'_> {
    Link {
        port,
        wire: Wire::Headset,
        target,
    }
}

/// Additional wireless IDs are listed in device tables, but not confirmed
/// for a software-mode switch. Limit these to a battery query.
pub struct Probe(pub u16);

impl Family for Probe {
    const PLACE: Usage = PLACE;
    fn read(&self, port: &mut dyn Port) -> Result<Settings, Error> {
        let (target, percent) = find(port)?;
        if let Some(pid) = to(port, target).ask(super::Fact::ProductId)? {
            match (self.0, pid) {
                (0x0a45, 0x0a3d..=0x0a3f | 0x0a45)
                | (0x0a6a, 0x0a69..=0x0a6b | 0x0a71 | 0x0a73) => {}
                _ => return Err(Error::OtherModel),
            }
        }
        let mut sheet = Settings::new(Storage::Device, Origin::Device);
        sheet.battery_percent = Some(percent);
        Ok(sheet)
    }
    fn write(&self, _: &mut dyn Port, _: &Settings, _: &Settings) -> Result<After, Error> {
        Err(Error::Unavailable)
    }
}

impl Family for Headset {
    const PLACE: Usage = PLACE;

    fn read(&self, port: &mut dyn Port) -> Result<Settings, Error> {
        let (target, percent) = find(port)?;
        let mut link = to(port, target);
        let mut sheet = Settings::new(Storage::Device, Origin::Device);
        sheet.battery_percent = Some(percent);
        // Próba po odłączeniu dotyczyła jednego Virtuoso XT.
        sheet.maybe_forgotten = vec![
            Setting::Sidetone,
            Setting::NoiseCancelling,
            Setting::SleepTime,
        ];
        sheet.notice = Some(t!("corsair.notice.headset"));
        if let Some(level) = brightness(&mut link)? {
            sheet = sheet.with(Setting::Brightness, level);
        }
        if let Some(time) = sleep_time(&mut link)? {
            sheet = sheet.with(Setting::SleepTime, time);
        }
        if self.sidetone
            && let Some(off) = link.get(Property::SidetoneOff)?
            && let Some(level) = link.get(Property::SidetoneLevel)?
        {
            let percent = if off == 0 { level / 10 } else { 0 };
            let input = Input::range(percent, 0..=100, 1, Unit::Percent);
            sheet = sheet.with(Setting::Sidetone, input);
        }
        if self.noise_cancelling
            && let Some(mode @ 0..=1) = link.get(Property::NoiseCancelling)?
        {
            sheet = sheet.with(Setting::NoiseCancelling, Input::Toggle(mode == 1));
        }
        Ok(sheet)
    }

    fn write(
        &self,
        port: &mut dyn Port,
        before: &Settings,
        after: &Settings,
    ) -> Result<After, Error> {
        let (target, _) = find(port)?;
        let mut link = to(port, target);
        let number = |setting| after.number(setting).ok_or(Error::NotConfirmed);
        let mut changes = Vec::new();
        for setting in after.changed_from(before) {
            match setting {
                Setting::Brightness => {
                    changes.push((Property::Brightness, number(setting)? * 10));
                }
                Setting::SleepTime => changes.extend(sleep_changes(number(setting)?)),
                Setting::Sidetone => match number(setting)? {
                    0 => changes.push((Property::SidetoneOff, 1)),
                    percent => {
                        // Z włączonym wyciszaniem odsłuch milczy.
                        if link
                            .get(Property::NoiseCancelling)?
                            .is_some_and(|on| on != 0)
                        {
                            changes.push((Property::NoiseCancelling, 0));
                        }
                        changes.push((Property::SidetoneOff, 0));
                        changes.push((Property::SidetoneLevel, percent * 10));
                    }
                },
                Setting::NoiseCancelling => {
                    let on = after.is_on(setting).ok_or(Error::NotConfirmed)?;
                    changes.push((Property::NoiseCancelling, on.into()));
                }
                _ => return Err(Error::NotConfirmed),
            }
        }
        link.apply(&changes)?;
        Ok(After::Ready)
    }

    /// Odsłuch i wyciszanie nie działają razem.
    fn reshape(&self, changed: Setting, mut draft: Settings) -> Settings {
        match changed {
            Setting::Sidetone if draft.number(changed) > Some(0) => {
                draft.set(Setting::NoiseCancelling, Value::Toggle(false));
            }
            Setting::NoiseCancelling if draft.is_on(changed) == Some(true) => {
                draft.set(Setting::Sidetone, Value::Number(0));
            }
            _ => {}
        }
        draft
    }
}

#[cfg(test)]
mod tests {
    use super::super::tests::FakeDevice;
    use super::*;
    use crate::protocols::save;

    const MAX: Headset = Headset {
        sidetone: true,
        noise_cancelling: true,
    };
    const VIRTUOSO: Headset = Headset {
        sidetone: false,
        noise_cancelling: false,
    };

    fn device(target: u8) -> FakeDevice {
        FakeDevice {
            wire: Wire::Headset,
            guarded: vec![0x02, 0x0d, 0x0e, 0x46, 0x47, 0xd1],
            ..FakeDevice::behind(
                target,
                &[
                    (0x02, 1000),
                    (0x0d, 1),
                    (0x0e, 600_000),
                    (0x0f, 555),
                    (0x46, 1),
                    (0x47, 500),
                    (0xd1, 1),
                ],
            )
        }
    }

    #[test]
    fn unverified_headset_variants_only_report_their_battery() {
        let mut fake = device(HEADSET);
        fake.add(HEADSET, &[(0x12, 0x0a69)]);
        let settings = Probe(0x0a6a).read(&mut fake).unwrap();
        assert_eq!(settings.battery_percent, Some(55));
        assert!(
            Probe(0x0a6a)
                .write(&mut fake, &settings, &settings)
                .is_err()
        );
        assert!(matches!(
            Probe(0x0a45).read(&mut fake),
            Err(Error::OtherModel)
        ));
        assert!(fake.writes().is_empty());
    }

    #[test]
    fn reading_never_switches_the_mode() {
        for target in [SELF, HEADSET] {
            let mut headset = device(target);
            let settings = VIRTUOSO.read(&mut headset).unwrap();
            assert!(headset.writes().is_empty());
            assert_eq!(settings.battery_percent, Some(55));
            assert_eq!(settings.number(Setting::SleepTime), Some(10));
            assert_eq!(settings.number(Setting::Sidetone), None);
        }
    }

    #[test]
    fn a_setting_is_written_in_software_mode_which_ends_right_after() {
        let mut headset = device(HEADSET);
        let changes = [(Setting::SleepTime, Value::Number(30))];
        save(&VIRTUOSO, &mut headset, &changes).unwrap();
        // Dwie pierwsze próby słuchawki odrzucają, bo są w trybie sprzętowym.
        let writes = headset.writes();
        assert_eq!(
            writes[2..],
            [
                (8, 0x03, 2),
                (9, 0x03, 2),
                (9, 0x0e, 1_800_000),
                (9, 0x0d, 1),
                (9, 0x03, 1),
                (8, 0x03, 1)
            ]
        );
    }

    #[test]
    fn sidetone_and_noise_cancelling_exclude_each_other() {
        let mut headset = device(HEADSET);
        let louder = [(Setting::Sidetone, Value::Number(40))];
        let settings = save(&MAX, &mut headset, &louder).unwrap();
        assert_eq!(settings.is_on(Setting::NoiseCancelling), Some(false));
        assert_eq!(headset.value(HEADSET, 0x46), Some(0));
        assert_eq!(headset.value(HEADSET, 0x47), Some(400));

        let quiet = [(Setting::NoiseCancelling, Value::Toggle(true))];
        let settings = save(&MAX, &mut headset, &quiet).unwrap();
        assert_eq!(settings.number(Setting::Sidetone), Some(0));
        assert_eq!(headset.value(HEADSET, 0x46), Some(1));
    }

    #[test]
    fn a_switched_off_headset_is_asleep() {
        let mut headset = device(HEADSET);
        headset.silent = vec![HEADSET];
        assert_eq!(VIRTUOSO.read(&mut headset).err(), Some(Error::Asleep));
    }
}
