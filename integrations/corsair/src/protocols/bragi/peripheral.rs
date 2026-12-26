//! Ustawienia myszy, klawiatur i podkładek. Każda właściwość, której
//! urządzenie nie zna, znika z panelu, więc nie potrzeba tabeli modeli.

use ngine_core::{
    device::{Error, Input, Origin, Setting, Settings, Storage, Unit},
    protocols::mouse,
};

use super::{
    Fact, Link, PLACE, Property, RATES, SELF, Wire, brightness, sleep_changes, sleep_time,
};
use crate::protocols::{
    After, Family,
    port::{Port, Usage},
};

/// Poziomów z profilu mysz nie pozwala odczytać, więc jest tylko bieżący.
const CURRENT: Setting = Setting::DpiStage(1);
const CURRENT_VERTICAL: Setting = Setting::DpiStageVertical(1);
const DPI_STEP: u32 = 50;

/// Najmniejsza i największa czułość.
pub type Limits = (u32, u32);

#[derive(Clone, Copy, Debug)]
pub enum Role {
    Mouse(Limits),
    Keyboard,
    Mousepad,
}

#[derive(Clone, Copy)]
pub struct Peripheral {
    pub role: Role,
    pub notice: Option<fn() -> &'static str>,
}

fn plain(port: &mut dyn Port, target: u8) -> Link<'_> {
    Link {
        port,
        wire: Wire::Plain,
        target,
    }
}

impl Peripheral {
    fn describe(&self, link: &mut Link) -> Result<Settings, Error> {
        let mut sheet = Settings::new(Storage::Device, Origin::Device);
        sheet.battery_percent = link.battery()?;
        // Źródła potwierdzają pamięć tylko dla jasności i wygładzania.
        sheet.maybe_forgotten = vec![
            CURRENT,
            CURRENT_VERTICAL,
            Setting::PollingRate,
            Setting::LockWindowsKey,
            Setting::SleepTime,
        ];
        sheet.notice = self.notice.map(|text| text());
        let mut controls = Vec::new();
        let mut add = |setting, input: Option<Input>| {
            controls.extend(input.map(|input| (setting, input)));
        };
        match self.role {
            Role::Mouse((lowest, highest)) => {
                if let Some(now) = link.sensitivity()? {
                    let input = |value| Some(mouse::dpi(value, lowest..=highest, DPI_STEP));
                    add(CURRENT, input(now.x));
                    // Drugi suwak ma sens dopiero, gdy ktoś rozdzielił osie.
                    if let Some(y) = now.y.filter(|y| *y != now.x) {
                        add(CURRENT_VERTICAL, input(y));
                    }
                }
                let snapping = link.get(Property::AngleSnapping)?;
                add(
                    Setting::AngleSnapping,
                    snapping.map(|on| Input::Toggle(on != 0)),
                );
            }
            Role::Keyboard => {
                let level = match brightness(link)? {
                    None => (link.get(Property::BrightnessLevel)?)
                        .map(|level| Input::range(level, 0..=3, 1, Unit::Level)),
                    exact => exact,
                };
                add(Setting::Brightness, level);
                let lock = link.get(Property::WindowsLock)?;
                add(
                    Setting::LockWindowsKey,
                    lock.map(|on| Input::Toggle(on != 0)),
                );
            }
            Role::Mousepad => add(Setting::Brightness, brightness(link)?),
        }
        if link.target == SELF && !matches!(self.role, Role::Mousepad) {
            // Odbiorniki przyjmują tę zmianę tylko w dwóch modelach.
            let code = link.get(Property::PollingRate)?;
            let rate = code.and_then(|code| mouse::rate_from_code(&RATES, code as u8));
            add(
                Setting::PollingRate,
                rate.map(|hertz| mouse::polling_rate(hertz, 1000)),
            );
        }
        add(Setting::SleepTime, sleep_time(link)?);
        Ok(controls
            .into_iter()
            .fold(sheet, |sheet, (setting, input)| sheet.with(setting, input)))
    }

    fn store(&self, link: &mut Link, before: &Settings, after: &Settings) -> Result<After, Error> {
        let changed = after.changed_from(before);
        let number = |setting| after.number(setting).ok_or(Error::NotConfirmed);
        let is_on = |setting| {
            after
                .is_on(setting)
                .map(u32::from)
                .ok_or(Error::NotConfirmed)
        };
        let mut changes = Vec::new();
        let mut rate = None;
        for setting in changed {
            match setting {
                CURRENT | CURRENT_VERTICAL => {}
                Setting::AngleSnapping => {
                    changes.push((Property::AngleSnapping, is_on(setting)?));
                }
                Setting::LockWindowsKey => {
                    changes.push((Property::WindowsLock, is_on(setting)?));
                }
                Setting::Brightness => changes.push(match link.get(Property::Brightness)? {
                    Some(_) => (Property::Brightness, number(setting)? * 10),
                    None => (Property::BrightnessLevel, number(setting)?),
                }),
                Setting::SleepTime => changes.extend(sleep_changes(number(setting)?)),
                Setting::PollingRate => {
                    rate = Some(
                        mouse::rate_code(&RATES, number(setting)?).ok_or(Error::NotConfirmed)?,
                    );
                }
                _ => return Err(Error::NotConfirmed),
            }
        }
        let moved = |setting| after.value(setting) != before.value(setting);
        if moved(CURRENT) || moved(CURRENT_VERTICAL) {
            let now = link.sensitivity()?.ok_or(Error::ChangedMeanwhile)?;
            let x = number(CURRENT)?;
            let y = after.number(CURRENT_VERTICAL).unwrap_or(x);
            let wanted = super::Sensitivity {
                x,
                y: now.y.map(|_| y),
            };
            changes.extend(wanted.changes());
        }
        link.apply(&changes)?;
        let Some(code) = rate else {
            return Ok(After::Ready);
        };
        // Na końcu, bo urządzenie odłącza się, zanim odpowie. Wynik i tak
        // sprawdza odczyt po ponownym podłączeniu.
        let _ = link.apply(&[(Property::PollingRate, code.into())]);
        Ok(After::Reconnects)
    }
}

impl Family for Peripheral {
    const PLACE: Usage = PLACE;

    fn read(&self, port: &mut dyn Port) -> Result<Settings, Error> {
        self.describe(&mut plain(port, SELF))
    }

    fn write(
        &self,
        port: &mut dyn Port,
        before: &Settings,
        after: &Settings,
    ) -> Result<After, Error> {
        self.store(&mut plain(port, SELF), before, after)
    }
}

/// Mysz za odbiornikiem Slipstream. Model poznajemy po numerze USB, który
/// miałaby po podłączeniu kablem.
pub struct Receiver {
    pub known: fn(u16) -> Option<(&'static str, Peripheral)>,
}

impl Receiver {
    fn find(&self, port: &mut dyn Port) -> Result<(u8, &'static str, Peripheral), Error> {
        let mut receiver = plain(port, SELF);
        let connected = receiver
            .ask(Fact::Children)?
            .ok_or(Error::UnexpectedReply)?;
        let mut result = Err(Error::Asleep);
        for number in (1..=7).filter(|number| connected & 1 << number != 0) {
            let target = SELF | number;
            match self.identify(&mut receiver.aimed(target)) {
                Ok((name, mouse)) => return Ok((target, name, mouse)),
                Err(error) => result = Err(error),
            }
        }
        result
    }

    fn identify(&self, link: &mut Link) -> Result<(&'static str, Peripheral), Error> {
        /// Obudzona mysz nie zawsze odpowiada za pierwszym razem.
        const ATTEMPTS: usize = 3;
        for _ in 0..ATTEMPTS {
            match link.ask(Fact::ProductId) {
                Ok(Some(pid)) => return (self.known)(pid as u16).ok_or(Error::NotPaired),
                Ok(None) | Err(Error::Asleep) => {}
                Err(error) => return Err(error),
            }
        }
        Err(Error::Asleep)
    }
}

impl Family for Receiver {
    const PLACE: Usage = PLACE;

    fn read(&self, port: &mut dyn Port) -> Result<Settings, Error> {
        let (target, name, mouse) = self.find(port)?;
        let mut settings = mouse.describe(&mut plain(port, target))?;
        settings.own_name = Some(name);
        Ok(settings)
    }

    fn write(
        &self,
        port: &mut dyn Port,
        before: &Settings,
        after: &Settings,
    ) -> Result<After, Error> {
        let (target, name, mouse) = self.find(port)?;
        if before.own_name != Some(name) {
            return Err(Error::OtherModel);
        }
        mouse.store(&mut plain(port, target), before, after)
    }
}

#[cfg(test)]
mod tests {
    use super::super::tests::FakeDevice;
    use super::*;
    use crate::protocols::save;
    use ngine_core::device::Value;

    const MOUSE: Peripheral = Peripheral {
        role: Role::Mouse((200, 10_000)),
        notice: None,
    };
    const KEYBOARD: Peripheral = Peripheral {
        role: Role::Keyboard,
        notice: None,
    };

    fn mouse_values() -> Vec<(u8, u32)> {
        vec![
            (0x01, 4),
            (0x07, 0),
            (0x0d, 1),
            (0x0e, 900_000),
            (0x0f, 734),
            (0x12, 0x1b5e),
            (0x21, 800),
            (0x22, 800),
        ]
    }

    #[test]
    fn reading_a_mouse_changes_nothing() {
        let mut device = FakeDevice::with(&mouse_values());
        let settings = MOUSE.read(&mut device).unwrap();
        assert!(device.writes().is_empty());
        assert_eq!(settings.battery_percent, Some(73));
        assert_eq!(settings.number(CURRENT), Some(800));
        assert_eq!(settings.value(CURRENT_VERTICAL), None);
        assert_eq!(settings.number(Setting::PollingRate), Some(1000));
        assert_eq!(settings.number(Setting::SleepTime), Some(15));
        // Nikt nie potwierdził, że czułość przetrwa odłączenie.
        assert!(settings.maybe_forgotten.contains(&CURRENT));
        assert!(!settings.maybe_forgotten.contains(&Setting::AngleSnapping));
    }

    #[test]
    fn only_changed_settings_are_written() {
        let mut device = FakeDevice::with(&mouse_values());
        let changes = [
            (CURRENT, Value::Number(1600)),
            (Setting::AngleSnapping, Value::Toggle(true)),
            (Setting::SleepTime, Value::Number(0)),
        ];
        save(&MOUSE, &mut device, &changes).unwrap();
        assert_eq!(
            device.writes(),
            [(8, 0x07, 1), (8, 0x0d, 0), (8, 0x21, 1600), (8, 0x22, 1600)]
        );
    }

    #[test]
    fn split_axes_stay_split_and_older_mice_have_one_value() {
        let mut device = FakeDevice::with(&[(0x21, 800), (0x22, 400)]);
        let settings = save(&MOUSE, &mut device, &[(CURRENT, Value::Number(1200))]).unwrap();
        assert_eq!(settings.number(CURRENT_VERTICAL), Some(400));
        assert_eq!(device.writes(), [(8, 0x21, 1200), (8, 0x22, 400)]);

        let mut device = FakeDevice::with(&[(0x20, 800)]);
        save(&MOUSE, &mut device, &[(CURRENT, Value::Number(1200))]).unwrap();
        assert_eq!(device.writes(), [(8, 0x20, 1200)]);
    }

    #[test]
    fn the_polling_rate_goes_last_because_the_device_reconnects() {
        let mut device = FakeDevice::with(&mouse_values());
        let before = MOUSE.read(&mut device).unwrap();
        let mut after = before.clone();
        assert!(after.set(Setting::PollingRate, Value::Number(500)));
        assert!(after.set(CURRENT, Value::Number(400)));
        let state = MOUSE.write(&mut device, &before, &after);
        assert_eq!(state, Ok(After::Reconnects));
        assert_eq!(device.writes().last(), Some(&(8, 0x01, 3)));
        // Wyższych częstotliwości nie wybierze nikt, ale bieżącą widać.
        device.add(SELF, &[(0x01, 7)]);
        let fast = MOUSE.read(&mut device).unwrap();
        assert_eq!(fast.number(Setting::PollingRate), Some(8000));
    }

    #[test]
    fn a_keyboard_has_exact_or_coarse_brightness() {
        let mut device = FakeDevice::with(&[(0x02, 700), (0x44, 2), (0x45, 0)]);
        let changes = [
            (Setting::Brightness, Value::Number(40)),
            (Setting::LockWindowsKey, Value::Toggle(true)),
        ];
        save(&KEYBOARD, &mut device, &changes).unwrap();
        assert_eq!(device.writes(), [(8, 0x02, 400), (8, 0x45, 1)]);

        let mut device = FakeDevice::with(&[(0x44, 2)]);
        save(
            &KEYBOARD,
            &mut device,
            &[(Setting::Brightness, Value::Number(3))],
        )
        .unwrap();
        assert_eq!(device.writes(), [(8, 0x44, 3)]);
    }

    fn receiver() -> Receiver {
        Receiver {
            known: |pid| (pid == 0x1b5e).then_some(("Harpoon", MOUSE)),
        }
    }

    #[test]
    fn a_receiver_shows_the_mouse_paired_with_it() {
        let mut device = FakeDevice::with(&[(0x36, 0b100), (0x01, 4)]);
        device.values.insert((10, 0x03), 1);
        device.add(10, &mouse_values());
        let settings = receiver().read(&mut device).unwrap();
        assert_eq!(settings.own_name, Some("Harpoon"));
        assert_eq!(settings.number(Setting::PollingRate), None);
        save(&receiver(), &mut device, &[(CURRENT, Value::Number(400))]).unwrap();
        assert_eq!(device.writes(), [(10, 0x21, 400), (10, 0x22, 400)]);
    }

    #[test]
    fn a_receiver_without_a_known_mouse_says_why() {
        let read = |children, pid| {
            let mut device = FakeDevice::with(&[(0x36, children)]);
            device.add(9, &[(0x12, pid)]);
            receiver().read(&mut device).err()
        };
        assert_eq!(read(0, 0x1b5e), Some(Error::Asleep));
        assert_eq!(read(0b10, 0x1b62), Some(Error::NotPaired));

        let mut sleeping = FakeDevice::with(&[(0x36, 0b10)]);
        sleeping.silent = vec![9];
        assert_eq!(receiver().read(&mut sleeping).err(), Some(Error::Asleep));
    }
}
