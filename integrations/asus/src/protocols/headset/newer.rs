//! Druga generacja: Delta II X, Pelta Core, Cetra i Gjallar. Korektora tu nie
//! ma, bo pasma należą do gotowych profili, a nikt nie opisał, który wolno
//! zmienić.

use ngine_core::{
    device::{Error, Input, Origin, Setting, Settings, Storage, Unit},
    protocols::effects::{self as light_effects, Effects},
};

use super::{effects, is_power, light, look, power, sleep_time, voice_prompts};
use crate::protocols::{
    Family, battery_warning,
    command::{Change, NewerHeadsetChange, NewerHeadsetQuestion, Question},
    link::{Link, Reply},
    percent,
};

#[derive(Clone, Copy)]
pub enum Battery {
    One,
    /// Lewa i prawa słuchawka. Etui na trzecim miejscu pomijamy.
    Pair,
}

pub struct NewerLight {
    pub effects: &'static Effects,
    /// Miejsce bieżącego efektu w opisie słuchawek. Zależy od liczby wersji
    /// oprogramowania, które model podaje przed nim.
    pub active_at: usize,
}

/// Co ma dany model. Reszty nie pytamy.
pub struct Newer {
    /// Osobne pytanie o to, czy słuchawki są włączone.
    pub connection: bool,
    pub battery: Option<Battery>,
    pub sleep: Option<&'static [u8]>,
    pub noise_reduction: bool,
    pub highest_sidetone: Option<u32>,
    pub light: Option<NewerLight>,
    pub game_chat: bool,
}

const GAME_CHAT: std::ops::RangeInclusive<u32> = 10..=20;

fn ask(link: &mut Link, question: NewerHeadsetQuestion) -> Result<Option<Reply>, Error> {
    link.ask_if_known(Question::NewerHeadset(question))
}

fn change(link: &mut Link, change: NewerHeadsetChange) -> Result<(), Error> {
    link.change(Change::NewerHeadset(change))
}

impl Newer {
    /// Soundbar zna tylko czas uśpienia. Słuchawki mają też ostrzeżenie o baterii.
    fn describe_power(
        &self,
        settings: Settings,
        link: &mut Link,
        offered: &[u8],
    ) -> Result<Settings, Error> {
        let Some(reply) = ask(link, NewerHeadsetQuestion::Power)? else {
            return Ok(settings);
        };
        let settings = settings.with(Setting::SleepTime, sleep_time(reply[4], offered));
        Ok(match self.battery {
            Some(_) => settings.with(Setting::LowBatteryWarning, battery_warning(reply[5].into())),
            None => settings,
        })
    }

    fn battery_percent(link: &mut Link, battery: Battery) -> Result<Option<u8>, Error> {
        let Some(reply) = ask(link, NewerHeadsetQuestion::Battery)? else {
            return Ok(None);
        };
        Ok(match battery {
            Battery::One => percent(reply[4]),
            // Liczy się ta, która padnie pierwsza.
            Battery::Pair => [reply[4], reply[5]].into_iter().filter_map(percent).min(),
        })
    }

    fn describe_sound(&self, settings: Settings, link: &mut Link) -> Result<Settings, Error> {
        let mut settings = settings;
        if let Some(highest) = self.highest_sidetone {
            let switch = ask(link, NewerHeadsetQuestion::SidetoneSwitch)?;
            let level = ask(link, NewerHeadsetQuestion::SidetoneLevel)?;
            if let (Some(switch), Some(level)) = (switch, level)
                && u32::from(level[4]) <= highest
            {
                let level = if switch[4] == 1 { level[4] } else { 0 };
                let input = Input::range(level.into(), 0..=highest, 1, Unit::Level);
                settings = settings.with(Setting::Sidetone, input);
            }
        }
        if self.noise_reduction
            && let Some(reply) = ask(link, NewerHeadsetQuestion::NoiseReduction)?
        {
            let input = Input::Toggle(reply[4] == 1);
            settings = settings.with(Setting::MicrophoneNoiseReduction, input);
        }
        if self.battery.is_some()
            && let Some(reply) = ask(link, NewerHeadsetQuestion::VoicePrompts)?
        {
            settings = settings.with(Setting::VoicePrompts, voice_prompts(reply[4]));
        }
        if self.game_chat
            && let Some(reply) = ask(link, NewerHeadsetQuestion::GameChatBalance)?
            && GAME_CHAT.contains(&reply[4].into())
        {
            let input = Input::range(reply[4].into(), GAME_CHAT, 1, Unit::Level);
            settings = settings.with(Setting::GameChatBalance, input);
        }
        Ok(settings)
    }

    fn describe_light(
        &self,
        settings: Settings,
        link: &mut Link,
        lights: &NewerLight,
        identity: &Reply,
    ) -> Result<Settings, Error> {
        let effect = identity[lights.active_at];
        let switch = ask(link, NewerHeadsetQuestion::LightSwitch)?;
        let reply = ask(link, NewerHeadsetQuestion::Light { effect })?;
        Ok(match (switch, reply) {
            (Some(switch), Some(reply)) => {
                let look = look(lights.effects, switch[4] == 1, &reply);
                lights.effects.describe(settings, &look)
            }
            _ => settings,
        })
    }

    fn apply_sound(link: &mut Link, setting: Setting, after: &Settings) -> Result<(), Error> {
        let number = after.number(setting).unwrap_or_default() as u8;
        match setting {
            Setting::Sidetone if number == 0 => {
                change(link, NewerHeadsetChange::SidetoneSwitch(false))
            }
            Setting::Sidetone => {
                change(link, NewerHeadsetChange::SidetoneLevel(number))?;
                change(link, NewerHeadsetChange::SidetoneSwitch(true))
            }
            Setting::MicrophoneNoiseReduction => {
                let on = after.is_on(setting) == Some(true);
                change(link, NewerHeadsetChange::NoiseReduction(on))
            }
            Setting::VoicePrompts => change(link, NewerHeadsetChange::VoicePrompts(number)),
            Setting::GameChatBalance => change(link, NewerHeadsetChange::GameChatBalance(number)),
            _ => Ok(()),
        }
    }

    fn apply_power(&self, link: &mut Link, after: &Settings) -> Result<(), Error> {
        let old = link.ask(Question::NewerHeadset(NewerHeadsetQuestion::Power))?;
        let data = power([old[4], old[5], old[6]], after);
        change(
            link,
            match self.battery {
                Some(_) => NewerHeadsetChange::Power(data),
                None => NewerHeadsetChange::Sleep(data[0]),
            },
        )
    }
}

fn apply_light(lights: &NewerLight, link: &mut Link, after: &Settings) -> Result<(), Error> {
    let look = lights.effects.look(after);
    lights
        .effects
        .find(look.effect)
        .ok_or(Error::UnexpectedReply)?;
    if look.effect == effects::OFF {
        return change(link, NewerHeadsetChange::LightSwitch(false));
    }
    change(link, NewerHeadsetChange::Light(light(&look)))?;
    change(link, NewerHeadsetChange::LightSwitch(true))
}

impl Family for Newer {
    fn read(&self, link: &mut Link, _: Option<&Settings>) -> Result<Settings, Error> {
        if self.connection {
            let connected = link.ask(Question::NewerHeadset(NewerHeadsetQuestion::IsConnected))?;
            if connected[4] == 0 {
                return Err(Error::Asleep);
            }
        }
        let identity = link.ask(Question::Identity)?;
        let mut settings = Settings::new(Storage::UntilReconnected, Origin::Device);
        if let Some(battery) = self.battery {
            settings.battery_percent = Self::battery_percent(link, battery)?;
        }
        if let Some(offered) = self.sleep {
            settings = self.describe_power(settings, link, offered)?;
        }
        settings = self.describe_sound(settings, link)?;
        match &self.light {
            Some(lights) => self.describe_light(settings, link, lights, &identity),
            None => Ok(settings),
        }
    }

    fn apply(&self, link: &mut Link, after: &Settings, changes: &[Setting]) -> Result<(), Error> {
        for &setting in changes {
            Self::apply_sound(link, setting, after)?;
        }
        if changes.iter().any(is_power) {
            self.apply_power(link, after)?;
        }
        if let Some(lights) = &self.light
            && light_effects::is_changed(changes)
        {
            apply_light(lights, link, after)?;
        }
        Ok(())
    }

    fn reshape(&self, changed: Setting, draft: Settings) -> Settings {
        match &self.light {
            Some(lights) => lights.effects.reshape(changed, draft),
            None => draft,
        }
    }
}

pub(crate) fn balance(link: &mut Link) -> Result<Option<i16>, Error> {
    Ok(ask(link, NewerHeadsetQuestion::GameChatBalance)?
        .filter(|reply| GAME_CHAT.contains(&reply[4].into()))
        .map(|reply| (i16::from(reply[4]) - 15) * 20))
}
