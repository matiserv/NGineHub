//! Pierwsza generacja: Delta II i Pelta.

use ngine_core::{
    device::{Choice, Error, Input, Origin, Setting, Settings, Storage, Unit},
    protocols::effects::{self as light_effects, Effects},
    t,
};

use super::{effects, is_power, light, look, power, sleep_time, voice_prompts};
use crate::protocols::{
    Family, battery_warning,
    command::{Change, HeadsetChange, HeadsetQuestion, Question},
    link::{Link, Reply},
    percent,
};

pub struct First {
    pub effects: &'static Effects,
    /// Pierwsze pasmo, które słuchawki naprawdę mają. Wcześniejszych nie
    /// pokazuje też program ASUS.
    pub first_band: usize,
    pub highest_gain: u32,
}

const BANDS: [u16; 10] = [32, 64, 125, 250, 500, 1000, 2000, 4000, 8000, 16_000];
/// Pierwszy bajt wzmocnień w odpowiedzi, zaraz za przełącznikiem.
const GAINS: usize = 5;
const HIGHEST_SIDETONE: u32 = 20;
const SLEEP_TIMES: [u8; 6] = [2, 3, 5, 10, 15, 0];
const EQUALISER_OFF: u32 = 0;
const EQUALISER_ON: u32 = 1;

fn ask(link: &mut Link, question: HeadsetQuestion) -> Result<Option<Reply>, Error> {
    link.ask_if_known(Question::Headset(question))
}

fn change(link: &mut Link, change: HeadsetChange) -> Result<(), Error> {
    link.change(Change::Headset(change))
}

impl First {
    fn describe_sound(&self, settings: Settings, link: &mut Link) -> Result<Settings, Error> {
        let mut settings = settings;
        let switch = ask(link, HeadsetQuestion::SidetoneSwitch)?;
        let level = ask(link, HeadsetQuestion::SidetoneLevel)?;
        if let (Some(switch), Some(level)) = (switch, level)
            && u32::from(level[4]) <= HIGHEST_SIDETONE
        {
            let level = if switch[4] == 1 { level[4] } else { 0 };
            let input = Input::range(level.into(), 0..=HIGHEST_SIDETONE, 1, Unit::Level);
            settings = settings.with(Setting::Sidetone, input);
        }
        if let Some(reply) = ask(link, HeadsetQuestion::NoiseReduction)? {
            let input = Input::Toggle(reply[4] == 1);
            settings = settings.with(Setting::MicrophoneNoiseReduction, input);
        }
        if let Some(reply) = ask(link, HeadsetQuestion::VoicePrompts)? {
            settings = settings.with(Setting::VoicePrompts, voice_prompts(reply[4]));
        }
        Ok(settings)
    }

    fn bands(&self) -> impl Iterator<Item = (usize, u16)> {
        BANDS.into_iter().enumerate().skip(self.first_band)
    }

    fn describe_equaliser(&self, settings: Settings, link: &mut Link) -> Result<Settings, Error> {
        let Some(reply) = ask(link, HeadsetQuestion::Equaliser)? else {
            return Ok(settings);
        };
        let fits = |(band, _)| u32::from(reply[GAINS + band]) <= self.highest_gain;
        if !self.bands().all(fits) {
            return Ok(settings);
        }
        let options = [
            (EQUALISER_OFF, t!("device.off")),
            (EQUALISER_ON, t!("asus.equaliser.own")),
        ];
        let switch = Input::choice(reply[4].into(), &Choice::list(&options));
        let settings = settings.with(Setting::EqualiserPreset, switch);
        Ok(self.bands().fold(settings, |settings, (band, hertz)| {
            let gain = reply[GAINS + band].into();
            let input = Input::range(gain, 0..=self.highest_gain, 1, Unit::Level);
            settings.with(Setting::EqualiserBand(hertz), input)
        }))
    }

    fn describe_light(&self, settings: Settings, link: &mut Link) -> Result<Settings, Error> {
        let switch = ask(link, HeadsetQuestion::LightSwitch)?;
        let reply = ask(link, HeadsetQuestion::Light)?;
        Ok(match (switch, reply) {
            (Some(switch), Some(reply)) => {
                let look = look(self.effects, switch[4] == 1, &reply);
                self.effects.describe(settings, &look)
            }
            _ => settings,
        })
    }

    fn apply_light(&self, link: &mut Link, after: &Settings) -> Result<(), Error> {
        let look = self.effects.look(after);
        self.effects
            .find(look.effect)
            .ok_or(Error::UnexpectedReply)?;
        if look.effect == effects::OFF {
            return change(link, HeadsetChange::LightSwitch(false));
        }
        change(link, HeadsetChange::Light(light(&look)))?;
        change(link, HeadsetChange::LightSwitch(true))
    }

    /// Słuchawki przyjmują wszystkie pasma naraz. Ukryte zostają takie, jakie są.
    fn apply_bands(&self, link: &mut Link, after: &Settings) -> Result<(), Error> {
        let reply = link.ask(Question::Headset(HeadsetQuestion::Equaliser))?;
        let mut gains: [u8; BANDS.len()] = std::array::from_fn(|band| reply[GAINS + band]);
        for (band, hertz) in self.bands() {
            if let Some(gain) = after.number(Setting::EqualiserBand(hertz)) {
                gains[band] = gain as u8;
            }
        }
        change(link, HeadsetChange::Equaliser(gains))
    }

    fn apply_sound(link: &mut Link, setting: Setting, after: &Settings) -> Result<(), Error> {
        let number = after.number(setting).unwrap_or_default();
        match setting {
            Setting::Sidetone if number == 0 => change(link, HeadsetChange::SidetoneSwitch(false)),
            Setting::Sidetone => {
                change(link, HeadsetChange::SidetoneLevel(number as u8))?;
                change(link, HeadsetChange::SidetoneSwitch(true))
            }
            Setting::MicrophoneNoiseReduction => {
                let on = after.is_on(setting) == Some(true);
                change(link, HeadsetChange::NoiseReduction(on))
            }
            Setting::VoicePrompts => change(link, HeadsetChange::VoicePrompts(number as u8)),
            Setting::EqualiserPreset => {
                change(link, HeadsetChange::EqualiserSwitch(number == EQUALISER_ON))
            }
            _ => Ok(()),
        }
    }
}

fn describe_power(settings: Settings, reply: &Reply) -> Settings {
    let mut settings = settings
        .with(Setting::SleepTime, sleep_time(reply[4], &SLEEP_TIMES))
        .with(Setting::LowBatteryWarning, battery_warning(reply[6].into()));
    settings.battery_percent = percent(reply[5]);
    settings
}

impl Family for First {
    fn read(&self, link: &mut Link, _: Option<&Settings>) -> Result<Settings, Error> {
        let connected = link.ask(Question::Headset(HeadsetQuestion::IsConnected))?;
        if connected[4] == 0 {
            return Err(Error::Asleep);
        }
        let power = link.ask(Question::Headset(HeadsetQuestion::Power))?;
        let settings = Settings::new(Storage::UntilReconnected, Origin::Device);
        let settings = describe_power(settings, &power);
        let settings = self.describe_sound(settings, link)?;
        let settings = self.describe_equaliser(settings, link)?;
        self.describe_light(settings, link)
    }

    fn apply(&self, link: &mut Link, after: &Settings, changes: &[Setting]) -> Result<(), Error> {
        if changes
            .iter()
            .any(|change| matches!(change, Setting::EqualiserBand(_)))
        {
            self.apply_bands(link, after)?;
        }
        for &setting in changes {
            Self::apply_sound(link, setting, after)?;
        }
        if changes.iter().any(is_power) {
            let old = link.ask(Question::Headset(HeadsetQuestion::Power))?;
            let data = power([old[4], old[6], old[7]], after);
            change(link, HeadsetChange::Power(data))?;
        }
        if light_effects::is_changed(changes) {
            self.apply_light(link, after)?;
        }
        Ok(())
    }

    fn reshape(&self, changed: Setting, draft: Settings) -> Settings {
        self.effects.reshape(changed, draft)
    }
}
