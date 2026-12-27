//! Myszy ASUS. Zmiany działają od razu, a po ich potwierdzeniu jedno polecenie
//! zapisuje aktywny profil w pamięci myszy.

mod buttons;
mod light;
#[cfg(test)]
mod tests;

pub use buttons::Buttons;
pub use light::{Light, ZoneReading, effects as light_effects};

use ngine_core::{
    config::Rgb,
    device::{Choice, Error, Input, Origin, Profiles, Setting, Settings, Storage, Unit},
    protocols::{effects, mouse},
    t,
};

use super::{
    Family, battery_warning,
    command::{Change, MouseField, MousePower, Question, StageLayout},
    link::{Link, Reply, number},
    percent, sleep_time,
};

/// Czułość przelicza się na krok: `(wartość + 1) * unit`.
#[derive(Clone, Copy)]
pub struct Dpi {
    pub unit: u32,
    pub highest: u32,
    /// Osobna wartość dla osi pionowej.
    pub split: bool,
    pub colours: bool,
}

/// Mysz podaje czas jako kod, inny w każdej generacji.
#[derive(Clone, Copy)]
pub enum Debounce {
    /// Kody 1-7 to 8-32 ms. O zerze źródła mówią różnie.
    Codes,
    /// To samo, ale najniższy kod to 2, czyli 12 ms.
    CodesFromTwo,
    /// Kody 0-5 to 12-32 ms.
    ProArt,
    /// Wartość wprost w milisekundach.
    Milliseconds,
}

#[derive(Clone, Copy)]
pub enum LiftOff {
    /// Sam wybór niskiej albo wysokiej.
    Simple,
    /// Mysz pamięta też podkładkę. Wtedy wysokości nie ruszamy, bo zapis
    /// skasowałby dopasowanie do niej.
    WithSurface,
}

#[derive(Clone, Copy)]
pub enum Battery {
    /// Odczyt poziomu i zasilania bez zmiany progów uśpienia.
    Level,
    /// Procenty oraz uśpienie i ostrzeżenie.
    Percent,
    /// To samo, ale w ćwiartkach.
    Quarters,
    /// Znamy tylko miejsce, w którym mysz podaje liczbę ćwiartek.
    OnlyQuarters { at: usize },
}

pub struct Mouse {
    pub stages: u8,
    /// MD200 ma dwa poziomy, ale odpytywanie i debounce za czterema polami.
    pub four_slots: bool,
    /// `None`, gdy źródła podają różne przeliczniki.
    pub dpi: Option<Dpi>,
    /// Poziom, od którego mysz liczy: 0 albo 1. `None`, gdy nie da się go zmienić.
    pub active_stage_from: Option<u8>,
    pub adjustable_count: bool,
    /// Najniższa i najwyższa częstotliwość.
    pub rates: Option<(u32, u32)>,
    pub debounce: Option<Debounce>,
    pub angle_snapping: bool,
    pub lift_off: Option<LiftOff>,
    pub light: Option<Light>,
    pub battery: Option<Battery>,
    pub buttons: Buttons,
    pub profiles: u8,
    /// Numer profilu stoi w tych myszach o jedno miejsce wcześniej.
    pub early_profile: bool,
}

const LOWEST_DPI: u32 = 100;
const DPI_STEP: u32 = 50;
/// Pierwszy bajt danych w odpowiedzi.
const DATA: usize = 4;
const RATES: [(u32, &str); 7] = [
    (125, "125 Hz"),
    (250, "250 Hz"),
    (500, "500 Hz"),
    (1000, "1000 Hz"),
    (2000, "2000 Hz"),
    (4000, "4000 Hz"),
    (8000, "8000 Hz"),
];

impl Mouse {
    fn layout(&self) -> StageLayout {
        if self.stages == 2 && !self.four_slots {
            StageLayout::Two
        } else {
            StageLayout::Four
        }
    }

    /// Miejsce pola w odpowiedzi. Pola stoją zaraz za poziomami DPI.
    fn field(&self, field: MouseField) -> usize {
        let first = match self.layout() {
            StageLayout::Two => 8,
            StageLayout::Four => 12,
        };
        first
            + match field {
                MouseField::PollingRate => 0,
                MouseField::Debounce => 2,
                MouseField::AngleSnapping => 4,
            }
    }

    fn stage_numbers(&self) -> std::ops::RangeInclusive<u8> {
        1..=self.stages
    }

    fn describe_identity(&self, settings: Settings, identity: &Reply) -> Settings {
        let mut settings = settings;
        if self.profiles > 1 {
            let active = identity[if self.early_profile { 9 } else { 10 }];
            settings.profiles = (active < self.profiles).then_some(Profiles {
                active: active + 1,
                count: self.profiles,
            });
        }
        if let Some(first) = self.active_stage_from {
            const NAMES: [(u32, &str); 4] = [(1, "1"), (2, "2"), (3, "3"), (4, "4")];
            let active = u32::from(identity[11]) + 1 - u32::from(first);
            let names = Choice::list(&NAMES[..self.stages.into()]);
            settings = settings.with(Setting::ActiveDpiStage, Input::choice(active, &names));
        }
        if self.adjustable_count && (2..=4).contains(&identity[18]) {
            let count = Input::range(identity[18].into(), 2..=4, 1, Unit::Level);
            settings = settings.with(Setting::DpiStageCount, count);
        }
        settings
    }

    fn describe_performance(&self, settings: Settings, reply: &Reply) -> Settings {
        let mut settings = settings;
        if let Some((lowest, highest)) = self.rates
            && let Some(rate) = rate(reply[self.field(MouseField::PollingRate)])
        {
            // Dopalacz odbiornika daje więcej, niż mysz przyjmie po kablu.
            let offered: Vec<_> = RATES
                .into_iter()
                .filter(|(hertz, _)| (lowest..=highest).contains(hertz) || *hertz == rate)
                .collect();
            let input = Input::choice(rate, &Choice::list(&offered));
            settings = settings.with(Setting::PollingRate, input);
        }
        if let Some(debounce) = self.debounce {
            let code = reply[self.field(MouseField::Debounce)];
            settings = settings.with(Setting::Debounce, debounce.input(code));
        }
        if self.angle_snapping {
            let on = reply[self.field(MouseField::AngleSnapping)] == 1;
            settings = settings.with(Setting::AngleSnapping, Input::Toggle(on));
        }
        settings
    }

    /// Wartości poziomów w obu osiach, bez przeliczania.
    fn raw_stages(&self, link: &mut Link, dpi: Dpi) -> Result<Option<Stages>, Error> {
        let question = if dpi.split {
            Question::MouseSplitDpi
        } else {
            Question::MousePerformance
        };
        let Some(reply) = link.ask_if_known(question)? else {
            return Ok(None);
        };
        let colours = match dpi.colours {
            true => link.ask_if_known(Question::MouseStageColours)?,
            false => None,
        };
        if dpi.colours && colours.is_none() {
            // Zmiana poziomu wysyła też kolor, więc bez niego by go skasowała.
            return Ok(None);
        }
        Ok(Some(Stages {
            values: reply,
            colours,
        }))
    }

    fn describe_dpi(&self, settings: Settings, dpi: Dpi, stages: &Stages) -> Settings {
        let limits = LOWEST_DPI..=dpi.highest;
        let input = |raw: u16| {
            let value = (u32::from(raw) + 1) * dpi.unit;
            mouse::dpi(value, limits.clone(), DPI_STEP.max(dpi.unit))
        };
        self.stage_numbers().fold(settings, |settings, stage| {
            let [horizontal, vertical] = stages.raw(dpi, stage);
            let mut settings = settings.with(Setting::DpiStage(stage), input(horizontal));
            if dpi.split {
                settings = settings.with(Setting::DpiStageVertical(stage), input(vertical));
            }
            if dpi.colours {
                let [red, green, blue] = stages.colour(stage);
                let colour = Input::Colour(Rgb(red, green, blue));
                settings = settings.with(Setting::DpiStageColour(stage), colour);
            }
            settings
        })
    }

    fn describe_battery(
        &self,
        settings: Settings,
        link: &mut Link,
        battery: Battery,
    ) -> Result<Settings, Error> {
        let Some(reply) = link.ask_if_known(Question::MousePower)? else {
            return Ok(settings);
        };
        let quarters = |value: u8| value.saturating_mul(25);
        let mut settings = settings;
        settings.battery_percent = match battery {
            Battery::Level => {
                if reply[4] == 0 {
                    return Err(Error::Asleep);
                }
                settings.battery_percent = Some(percent(reply[4]).ok_or(Error::UnexpectedReply)?);
                settings.charging = Some(reply[9] != 0);
                return Ok(settings);
            }
            Battery::Percent => percent(reply[4]),
            Battery::Quarters => percent(quarters(reply[4])),
            Battery::OnlyQuarters { at } => return Ok(with_battery(settings, quarters(reply[at]))),
        };
        let warning = match battery {
            Battery::Quarters => quarter_warning(reply[6]),
            _ => battery_warning(reply[6].into()),
        };
        Ok(settings
            .with(Setting::SleepTime, sleep_time(reply[5]))
            .with(Setting::LowBatteryWarning, warning))
    }

    fn describe_lift_off(
        &self,
        settings: Settings,
        link: &mut Link,
        lift_off: LiftOff,
    ) -> Result<Settings, Error> {
        const NO_SURFACE: u8 = 0xff;
        let Some(reply) = link.ask_if_known(Question::MouseLiftOff)? else {
            return Ok(settings);
        };
        let code = match lift_off {
            LiftOff::Simple => reply[4],
            LiftOff::WithSurface if reply[5] == NO_SURFACE => reply[7],
            LiftOff::WithSurface => return Ok(settings),
        };
        let options = [(0, t!("asus.lift_off.low")), (1, t!("asus.lift_off.high"))];
        let input = Input::choice(code.into(), &Choice::list(&options));
        Ok(settings.with(Setting::LiftOff, input))
    }

    fn apply_dpi(
        &self,
        link: &mut Link,
        after: &Settings,
        changes: &[Setting],
        dpi: Dpi,
    ) -> Result<(), Error> {
        let count_changed = changes.contains(&Setting::DpiStageCount);
        let changed = |stage: u8| {
            changes.iter().any(|change| {
                *change == Setting::DpiStage(stage)
                    || *change == Setting::DpiStageVertical(stage)
                    || *change == Setting::DpiStageColour(stage)
            })
        };
        // Bez odczytu poziomów panel ich nie pokazał, więc nie ma czego wysłać.
        if after.number(Setting::DpiStage(1)).is_none() {
            return Ok(());
        }
        let raw = |setting| {
            let value = after.number(setting)?;
            u16::try_from((value / dpi.unit).checked_sub(1)?).ok()
        };
        for stage in self.stage_numbers() {
            // Po zmianie liczby poziomów mysz potrzebuje ich wartości od nowa.
            if !count_changed && !changed(stage) {
                continue;
            }
            let horizontal = raw(Setting::DpiStage(stage)).ok_or(Error::UnexpectedReply)?;
            let colour = after
                .colour(Setting::DpiStageColour(stage))
                .map_or([0; 3], |Rgb(red, green, blue)| [red, green, blue]);
            let index = stage - 1;
            link.change(match raw(Setting::DpiStageVertical(stage)) {
                Some(vertical) => Change::SplitDpiStage {
                    stage: index,
                    horizontal,
                    vertical,
                    colour,
                },
                None => Change::DpiStage {
                    stage: index,
                    value: horizontal,
                    colour,
                },
            })?;
        }
        Ok(())
    }

    fn apply_power(&self, link: &mut Link, after: &Settings) -> Result<(), Error> {
        let old = link.ask(Question::MousePower)?;
        let value = |setting, old: u8| after.number(setting).map_or(old, |value| value as u8);
        let warning = value(Setting::LowBatteryWarning, old[6]);
        link.change(Change::MousePower(MousePower {
            sleep: value(Setting::SleepTime, old[5]),
            warning,
            untouched: [old[10], old[11], old[12], old[13]],
        }))
    }

    /// Ustawienia, które mieszczą się w jednym poleceniu.
    fn single_change(&self, setting: Setting, after: &Settings) -> Option<Change> {
        let number = after.number(setting);
        let field = |field, value| Change::MouseField {
            stages: self.layout(),
            field,
            value,
        };
        Some(match setting {
            Setting::PollingRate => {
                let code = RATES.iter().position(|(hertz, _)| Some(*hertz) == number)?;
                field(MouseField::PollingRate, code as u8)
            }
            Setting::Debounce => field(MouseField::Debounce, number? as u8),
            Setting::AngleSnapping => {
                field(MouseField::AngleSnapping, after.is_on(setting)?.into())
            }
            Setting::LiftOff => {
                let high = number? == 1;
                match self.lift_off? {
                    LiftOff::Simple => Change::SimpleLiftOff(high),
                    LiftOff::WithSurface => Change::LiftOffWithoutSurface(high),
                }
            }
            _ => return None,
        })
    }
}

/// Odczytane poziomy DPI, jeszcze w zapisie myszy.
struct Stages {
    values: Reply,
    colours: Option<Reply>,
}

impl Stages {
    fn raw(&self, dpi: Dpi, stage: u8) -> [u16; 2] {
        let index = usize::from(stage - 1);
        if dpi.split {
            let at = DATA + 4 * index;
            [number(&self.values, at), number(&self.values, at + 2)]
        } else {
            [number(&self.values, DATA + 2 * index); 2]
        }
    }

    fn colour(&self, stage: u8) -> [u8; 3] {
        let at = DATA + 3 * usize::from(stage - 1);
        self.colours.map_or([0; 3], |colours| {
            [colours[at], colours[at + 1], colours[at + 2]]
        })
    }
}

/// Częstotliwość dla kabla i radia. Wyższe bity opisują dopalacz i Bluetooth.
fn rate(code: u8) -> Option<u32> {
    RATES.get(usize::from(code & 0x0f)).map(|(hertz, _)| *hertz)
}

fn with_battery(mut settings: Settings, value: u8) -> Settings {
    settings.battery_percent = percent(value);
    settings
}

fn quarter_warning(quarters: u8) -> Input {
    let options = [
        (0, t!("device.off")),
        (1, "25%"),
        (2, "50%"),
        (3, "75%"),
        (4, "100%"),
    ];
    Input::choice(quarters.into(), &Choice::list(&options))
}

impl Debounce {
    fn input(self, code: u8) -> Input {
        const CODES: [(u32, &str); 7] = [
            (1, "8 ms"),
            (2, "12 ms"),
            (3, "16 ms"),
            (4, "20 ms"),
            (5, "24 ms"),
            (6, "28 ms"),
            (7, "32 ms"),
        ];
        const PRO_ART: [(u32, &str); 6] = [
            (0, "12 ms"),
            (1, "16 ms"),
            (2, "20 ms"),
            (3, "24 ms"),
            (4, "28 ms"),
            (5, "32 ms"),
        ];
        let milliseconds = [
            (0, t!("device.off")),
            (4, "4 ms"),
            (8, "8 ms"),
            (12, "12 ms"),
            (16, "16 ms"),
            (20, "20 ms"),
            (24, "24 ms"),
            (28, "28 ms"),
            (32, "32 ms"),
        ];
        let options = match self {
            Self::Codes => &CODES[..],
            Self::CodesFromTwo => &CODES[1..],
            Self::ProArt => &PRO_ART,
            Self::Milliseconds => &milliseconds,
        };
        Input::choice(code.into(), &Choice::list(options))
    }
}

impl Family for Mouse {
    fn read(&self, link: &mut Link, _: Option<&Settings>) -> Result<Settings, Error> {
        let identity = link.ask(Question::Identity)?;
        let performance = link.ask(Question::MousePerformance)?;
        let settings = Settings::new(Storage::Device, Origin::Device);
        let settings = self.describe_identity(settings, &identity);
        let mut settings = self.describe_performance(settings, &performance);
        if let Some(dpi) = self.dpi
            && let Some(stages) = self.raw_stages(link, dpi)?
        {
            settings = self.describe_dpi(settings, dpi, &stages);
        }
        if let Some(lift_off) = self.lift_off {
            settings = self.describe_lift_off(settings, link, lift_off)?;
        }
        if let Some(battery) = self.battery {
            settings = self.describe_battery(settings, link, battery)?;
        }
        if let Some(light) = &self.light {
            settings = light.describe(settings, link)?;
        }
        self.buttons.describe(settings, link)
    }

    fn apply(&self, link: &mut Link, after: &Settings, changes: &[Setting]) -> Result<(), Error> {
        if let Some(count) = after.number(Setting::DpiStageCount)
            && changes.contains(&Setting::DpiStageCount)
        {
            link.change(Change::DpiStageCount(count as u8))?;
        }
        if let Some(dpi) = self.dpi {
            self.apply_dpi(link, after, changes, dpi)?;
        }
        if let Some(first) = self.active_stage_from
            && changes.contains(&Setting::ActiveDpiStage)
            && let Some(stage) = after.number(Setting::ActiveDpiStage)
        {
            link.change(Change::ActiveDpiStage(stage as u8 - 1 + first))?;
        }
        for &setting in changes {
            if let Some(change) = self.single_change(setting, after) {
                link.change(change)?;
            }
            if let Setting::Button(button) = setting
                && let Some(change) = self.buttons.change(button, after)
            {
                link.change(change)?;
            }
        }
        if changes
            .iter()
            .any(|change| matches!(change, Setting::SleepTime | Setting::LowBatteryWarning))
        {
            self.apply_power(link, after)?;
        }
        if let Some(light) = &self.light
            && effects::is_changed(changes)
        {
            light.apply(link, after)?;
        }
        Ok(())
    }

    fn save(&self, link: &mut Link) -> Result<(), Error> {
        link.save(Change::SaveMouse)
    }

    fn select_profile(&self, link: &mut Link, number: u8) -> Result<(), Error> {
        if !(1..=self.profiles).contains(&number) {
            return Err(Error::Unavailable);
        }
        link.change(Change::SelectMouseProfile(number - 1))
    }

    fn reshape(&self, changed: Setting, draft: Settings) -> Settings {
        let draft = mouse::keep_active_stage(changed, draft);
        match &self.light {
            Some(light) => light.effects.reshape(changed, draft),
            None => draft,
        }
    }
}
