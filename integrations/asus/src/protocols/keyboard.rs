//! Klawiatury ASUS. Zmiany działają od razu, a po ich potwierdzeniu jedno
//! polecenie zapisuje aktywny profil w pamięci klawiatury.

mod keys;
mod light;
#[cfg(test)]
mod tests;

pub use keys::Keys;
pub use light::Lighting;

use ngine_core::{
    device::{Choice, Error, Input, Origin, Profiles, Setting, Settings, Storage, Unit},
    protocols::effects,
};

use super::{
    Family, battery_warning,
    command::{Change, Question},
    link::{Link, Reply, number},
    percent, sleep_time,
};

#[derive(Clone, Copy)]
pub enum Battery {
    Percent,
    /// Pierwszy Falchion trzyma procenty w innym miejscu.
    FirstFalchion,
}

/// Numer, którym klawiatura przyjmuje ostatni profil.
#[derive(Clone, Copy)]
pub enum ProfileNumbers {
    AsReported,
    /// G-Helper wybiera ostatni profil zerem.
    LastIsZero,
}

/// Przełączniki magnetyczne. Wartości to setne części milimetra.
#[derive(Clone, Copy)]
pub struct Magnets {
    pub highest_actuation: u32,
    pub highest_dead_zone: u32,
}

pub struct Keyboard {
    pub lighting: Lighting,
    pub battery: Option<Battery>,
    /// Ostrzeżenie o baterii. G-Helper wysyła je innym poleceniem niż ASUS,
    /// więc zostaje przy modelach ze strony producenta.
    pub warning: bool,
    pub polling: bool,
    pub profiles: ProfileNumbers,
    /// `None`, gdy klawiatura opisuje klawisze inaczej albo ich nie podaje.
    pub keys: Option<Keys>,
    pub screen: bool,
    pub magnets: Option<Magnets>,
}

const PROFILE: usize = 10;
const LOWEST_ACTUATION: u32 = 10;

impl Keyboard {
    fn profiles(identity: &Reply) -> Option<Profiles> {
        let (count, active) = (identity[8], identity[PROFILE]);
        (count > 1 && (1..=count).contains(&active)).then_some(Profiles { active, count })
    }

    fn describe_power(
        &self,
        settings: Settings,
        link: &mut Link,
        battery: Battery,
    ) -> Result<Settings, Error> {
        let Some(reply) = link.ask_if_known(Question::KeyboardPower)? else {
            return Ok(settings);
        };
        let mut settings = settings.with(Setting::SleepTime, sleep_time(reply[6]));
        settings.battery_percent = percent(match battery {
            Battery::Percent => reply[5],
            Battery::FirstFalchion => reply[10],
        });
        if self.warning {
            let warning = battery_warning(reply[9].into());
            settings = settings.with(Setting::LowBatteryWarning, warning);
        }
        Ok(settings)
    }

    fn describe_polling(settings: Settings, link: &mut Link) -> Result<Settings, Error> {
        const RATES: [(u32, &str); 4] = [
            (0, "1000 Hz"),
            (1, "2000 Hz"),
            (2, "4000 Hz"),
            (3, "8000 Hz"),
        ];
        let reply = link.ask_if_known(Question::KeyboardPolling)?;
        Ok(match reply {
            Some(reply) => {
                let input = Input::choice(reply[4].into(), &Choice::list(&RATES));
                settings.with(Setting::PollingRate, input)
            }
            None => settings,
        })
    }

    fn describe_screen(settings: Settings, link: &mut Link) -> Result<Settings, Error> {
        let reply = link.ask_if_known(Question::KeyboardScreenBrightness)?;
        Ok(match reply {
            Some(reply) if reply[4] <= 100 => {
                let input = Input::range(reply[4].into(), 0..=100, 1, Unit::Percent);
                settings.with(Setting::ScreenBrightness, input)
            }
            _ => settings,
        })
    }

    fn describe_magnets(
        settings: Settings,
        link: &mut Link,
        magnets: Magnets,
    ) -> Result<Settings, Error> {
        let travel = |value: u32, lowest, highest| {
            // Suwak pokazałby inną wartość niż ta w klawiaturze.
            (lowest..=highest)
                .contains(&value)
                .then(|| Input::range(value, lowest..=highest, 1, Unit::Travel))
        };
        let mut settings = settings;
        if let Some(reply) = link.ask_if_known(Question::RapidTrigger)? {
            settings = settings.with(Setting::RapidTrigger, Input::Toggle(reply[4] == 1));
        }
        if let Some(reply) = link.ask_if_known(Question::ActuationPoint)?
            && let Some(input) = travel(
                number(&reply, 4).into(),
                LOWEST_ACTUATION,
                magnets.highest_actuation,
            )
        {
            settings = settings.with(Setting::ActuationPoint, input);
        }
        if let Some(reply) = link.ask_if_known(Question::DeadZones)? {
            let zone = |value: u8| travel(value.into(), 0, magnets.highest_dead_zone);
            // Obie strefy wysyła jedno polecenie, więc potrzebujemy obu.
            if let (Some(bottom), Some(top)) = (zone(reply[4]), zone(reply[5])) {
                settings = settings
                    .with(Setting::BottomDeadZone, bottom)
                    .with(Setting::TopDeadZone, top);
            }
        }
        Ok(settings)
    }

    fn single_change(setting: Setting, after: &Settings) -> Option<Change> {
        let number = after.number(setting);
        Some(match setting {
            Setting::SleepTime => Change::KeyboardSleep(number? as u8),
            Setting::LowBatteryWarning => Change::KeyboardBatteryWarning(number? as u8),
            Setting::PollingRate => Change::KeyboardPolling(number? as u8),
            Setting::ScreenBrightness => Change::KeyboardScreenBrightness(number? as u8),
            Setting::RapidTrigger => Change::RapidTrigger(after.is_on(setting)?),
            Setting::ActuationPoint => Change::ActuationPoint(number? as u16),
            Setting::Key(hid) => Change::KeyBinding {
                key: keys::position(hid)?,
                action: number? as u16,
            },
            _ => return None,
        })
    }
}

impl Family for Keyboard {
    fn read(&self, link: &mut Link, shown: Option<&Settings>) -> Result<Settings, Error> {
        let identity = link.ask(Question::Identity)?;
        let mut settings = Settings::new(Storage::Device, Origin::Device);
        settings.profiles = Self::profiles(&identity);
        settings = self.lighting.describe(settings, link, &identity, shown)?;
        if let Some(battery) = self.battery {
            settings = self.describe_power(settings, link, battery)?;
        }
        if self.polling {
            settings = Self::describe_polling(settings, link)?;
        }
        if self.screen {
            settings = Self::describe_screen(settings, link)?;
        }
        if let Some(magnets) = self.magnets {
            settings = Self::describe_magnets(settings, link, magnets)?;
        }
        match self.keys {
            Some(keys) => keys.describe(settings, link),
            None => Ok(settings),
        }
    }

    fn apply(&self, link: &mut Link, after: &Settings, changes: &[Setting]) -> Result<(), Error> {
        for &setting in changes {
            if let Some(change) = Self::single_change(setting, after) {
                link.change(change)?;
            }
        }
        let zone_changed = changes
            .iter()
            .any(|change| matches!(change, Setting::TopDeadZone | Setting::BottomDeadZone));
        if zone_changed
            && let Some(top) = after.number(Setting::TopDeadZone)
            && let Some(bottom) = after.number(Setting::BottomDeadZone)
        {
            link.change(Change::DeadZones {
                bottom: bottom as u8,
                top: top as u8,
            })?;
        }
        if effects::is_changed(changes) {
            self.lighting.apply(link, after)?;
        }
        Ok(())
    }

    fn save(&self, link: &mut Link) -> Result<(), Error> {
        link.save(Change::SaveKeyboard)
    }

    fn select_profile(&self, link: &mut Link, number: u8) -> Result<(), Error> {
        let identity = link.ask(Question::Identity)?;
        let count = Self::profiles(&identity).map_or(0, |profiles| profiles.count);
        if !(1..=count).contains(&number) {
            return Err(Error::Unavailable);
        }
        link.change(Change::SelectKeyboardProfile(match self.profiles {
            ProfileNumbers::LastIsZero if number == count => 0,
            ProfileNumbers::LastIsZero | ProfileNumbers::AsReported => number,
        }))
    }

    fn reshape(&self, changed: Setting, draft: Settings) -> Settings {
        self.lighting.reshape(changed, draft)
    }
}
