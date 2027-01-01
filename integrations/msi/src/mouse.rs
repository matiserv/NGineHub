//! Ustawienia myszy VERSA PRO WIRELESS. Wartości pochodzą z nagrania USB,
//! w którym każde ustawienie zmieniano osobno w MSI Center.

use ngine_core::{
    adapters::UsbInstance,
    device::{
        Battery, Choice, Connection, Error, Input, Origin, Profiles, Setting, Settings, Storage,
        Unit,
    },
    protocols::{mouse, reports::Port},
    t,
};

use crate::{
    light::{self, Model},
    link::{self, Command},
};

mod buttons;
pub(super) mod shift;
#[cfg(test)]
mod tests;

pub const PID: u16 = 0x1fc6;

const STAGES: u8 = 5;
/// Mysz liczy czułość w setkach.
const DPI_STEP: u32 = 100;
const HIGHEST_DPI: u32 = 26_000;
const RATES: [(u32, u8); 4] = [(125, 0), (250, 1), (500, 2), (1000, 3)];
/// Pierwszy bieg ma najwyższy numer.
const GEARS: [(u32, &str); 3] = [(3, "Gear I"), (2, "Gear II"), (1, "Gear III")];
const PROFILES: u8 = 3;

fn ask(port: &mut dyn Port, command: Command) -> Result<u8, Error> {
    let reply = link::ask(port, command, &[])?;
    reply.first().copied().ok_or(Error::UnexpectedReply)
}

fn dpi(port: &mut dyn Port, stage: u8) -> Result<u32, Error> {
    let reply = link::ask(port, Command::Dpi, &[stage])?;
    let &[_, high, low, ..] = reply.as_slice() else {
        return Err(Error::UnexpectedReply);
    };
    Ok(u32::from(u16::from_be_bytes([high, low])) * DPI_STEP)
}

/// Jedynka włącza funkcję, a dwójka ją wyłącza.
fn switch(code: u8) -> Result<Input, Error> {
    match code {
        1 => Ok(Input::Toggle(true)),
        2 => Ok(Input::Toggle(false)),
        _ => Err(Error::UnexpectedReply),
    }
}

fn read(port: &mut dyn Port, id: &str) -> Result<Settings, Error> {
    let battery = link::battery(port)?;
    let profile = ask(port, Command::Profile)?;
    let mut settings = Settings::new(Storage::Device, Origin::Device);
    settings.battery_percent = battery.map(|battery| battery.percent);
    settings.charging = battery.and_then(|battery| battery.charging);
    settings.profiles = Some(Profiles {
        active: profile,
        count: PROFILES.max(profile),
    });
    for stage in 1..=STAGES {
        let value = dpi(port, stage)?;
        settings = settings.with(
            Setting::DpiStage(stage),
            mouse::dpi(value, DPI_STEP..=HIGHEST_DPI, DPI_STEP),
        );
    }
    let active = ask(port, Command::Stage)?;
    let rate = ask(port, Command::Rate)?;
    let hertz = mouse::rate_from_code(&RATES, rate).ok_or(Error::UnexpectedReply)?;
    let lift = [(1, t!("asus.lift_off.low")), (2, t!("asus.lift_off.high"))];
    let mut choice = |command, options: &[(u32, &'static str)]| {
        let code = ask(port, command)?;
        Ok::<_, Error>(Input::choice(code.into(), &Choice::list(options)))
    };
    let lift_off = choice(Command::LiftOff, &lift)?;
    let gear = choice(Command::Gear, &GEARS)?;
    settings = settings
        .with(
            Setting::ActiveDpiStage,
            Input::range(active.into(), 1..=STAGES.into(), 1, Unit::Level),
        )
        .with(Setting::PollingRate, mouse::polling_rate(hertz, 1000))
        .with(Setting::LiftOff, lift_off)
        .with(Setting::PerformanceMode, gear)
        .with(
            Setting::AngleSnapping,
            switch(ask(port, Command::Snapping)?)?,
        )
        .with(
            Setting::MotionSync,
            switch(ask(port, Command::MotionSync)?)?,
        )
        .with(
            Setting::LightingTimeout,
            Input::Toggle(ask(port, Command::LightSleep)? != 0),
        );
    let settings = buttons::describe(port, settings)?;
    Model::Mouse.describe(port, id, settings)
}

/// Polecenia dla jednej zmiany, w kolejności wysyłania.
fn encode(setting: Setting, after: &Settings) -> Result<Vec<(Command, Vec<u8>)>, Error> {
    let number = || after.number(setting).ok_or(Error::UnexpectedReply);
    let byte = || u8::try_from(number()?).map_err(|_| Error::UnexpectedReply);
    let is_on = || after.is_on(setting).ok_or(Error::UnexpectedReply);
    let one_or_two = || Ok::<_, Error>(vec![if is_on()? { 1 } else { 2 }]);
    let single = match setting {
        Setting::DpiStage(stage) => {
            let hundreds =
                u16::try_from(number()? / DPI_STEP).map_err(|_| Error::UnexpectedReply)?;
            let [high, low] = hundreds.to_be_bytes();
            // MSI Center wpisuje tę samą czułość dwa razy, po razie na oś.
            (Command::Dpi, vec![stage, high, low, high, low])
        }
        Setting::ActiveDpiStage => (Command::Stage, vec![byte()?]),
        Setting::PollingRate => {
            let code = mouse::rate_code(&RATES, number()?).ok_or(Error::UnexpectedReply)?;
            (Command::Rate, vec![code])
        }
        Setting::LiftOff => (Command::LiftOff, vec![byte()?]),
        Setting::PerformanceMode => (Command::Gear, vec![byte()?]),
        Setting::AngleSnapping => (Command::Snapping, one_or_two()?),
        Setting::MotionSync => (Command::MotionSync, one_or_two()?),
        Setting::LightingTimeout => (Command::LightSleep, vec![is_on()?.into()]),
        Setting::Button(button) => return buttons::encode(button, byte()?),
        _ => return Err(Error::Unavailable),
    };
    Ok(vec![single])
}

fn write(
    port: &mut dyn Port,
    id: &str,
    before: &Settings,
    after: &Settings,
) -> Result<Settings, Error> {
    shift::before_save(port, id)?;
    let now = read(port, id)?;
    let edits = after.changed_from(before);
    let is_stale = |&setting: &Setting| now.value(setting) != before.value(setting);
    // Poziom DPI można zmienić przyciskiem na samej myszy.
    if !now.same_profile(before) || edits.iter().any(is_stale) {
        return Err(Error::ChangedMeanwhile);
    }
    if !buttons::can_click(after) {
        return Err(Error::LastLeftClick);
    }
    let (lights, others): (Vec<_>, Vec<_>) = edits.into_iter().partition(light::is_control);
    let commands = others
        .into_iter()
        .map(|setting| encode(setting, after))
        .collect::<Result<Vec<_>, _>>()?;
    if lights.is_empty() && commands.is_empty() {
        return Ok(now);
    }
    if !commands.is_empty() {
        for (command, data) in commands.into_iter().flatten() {
            link::send(port, command, &data)?;
        }
        link::send(port, Command::Store, &[])?;
    }
    if !lights.is_empty() {
        Model::Mouse.store(port, id, after)?;
    }
    read(port, id)
        .map_err(|_| Error::NotConfirmed)?
        .confirm(before, after)
}

fn select_profile(port: &mut dyn Port, id: &str, number: u8) -> Result<Settings, Error> {
    shift::before_save(port, id)?;
    let count = PROFILES.max(ask(port, Command::Profile)?);
    if !(1..=count).contains(&number) {
        return Err(Error::Unavailable);
    }
    link::send(port, Command::Profile, &[number])?;
    link::send(port, Command::Store, &[])?;
    let now = read(port, id).map_err(|_| Error::NotConfirmed)?;
    match now.profiles {
        Some(profiles) if profiles.active == number => Ok(now),
        _ => Err(Error::NotConfirmed),
    }
}

pub struct Mouse(pub UsbInstance);

impl Connection for Mouse {
    fn read(&self) -> Result<Settings, Error> {
        link::talk(&self.0, |port| read(port, &self.0.id))
    }

    fn battery(&self) -> Result<Option<Battery>, Error> {
        link::talk(&self.0, link::battery)
    }

    fn write(&self, before: &Settings, after: &Settings) -> Result<Settings, Error> {
        link::talk(&self.0, |port| write(port, &self.0.id, before, after))
    }

    fn reshape(&self, changed: Setting, draft: Settings) -> Settings {
        Model::Mouse.reshape(changed, draft)
    }

    fn select_profile(&self, number: u8) -> Result<Settings, Error> {
        link::talk(&self.0, |port| select_profile(port, &self.0.id, number))
    }
}
