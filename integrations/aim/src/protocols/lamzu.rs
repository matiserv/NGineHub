//! Nowsze myszy Lamzu. Polecenie to strona i numer w 64-bajtowym raporcie
//! Feature bez numeru, a odpowiedź czeka pod tym samym raportem.

use std::time::Duration;

use ngine_core::{
    device::{Battery, Choice, Error, Input, Setting, Settings, Unit},
    protocols::{
        mouse,
        reports::{Place, Port},
    },
    t,
};

use super::{Family, sheet};

/// Częstotliwości i kody. Odbiornik 8K czyta 1000 Hz także jako `0x10`.
const RATES: [(u32, u8); 8] = [
    (125, 0x08),
    (250, 0x04),
    (500, 0x02),
    (1000, 0x01),
    (2000, 0x20),
    (4000, 0x40),
    (8000, 0x80),
    (1000, 0x10),
];
const DPI_STEP: u32 = 50;
const STAGES: usize = 6;
const LONGEST_DEBOUNCE: u32 = 15;
const SLEEP_TIMES: [(u32, &str); 6] = [
    (10, "10 s"),
    (30, "30 s"),
    (60, "1 min"),
    (300, "5 min"),
    (600, "10 min"),
    (1800, "30 min"),
];
/// Od tej wartości mysz nie zasypia.
const NEVER_SLEEPS: u32 = 0xff00;
const LIFT_OFF: [(u32, &str); 3] = [(0x87, "0.7 mm"), (1, "1 mm"), (2, "2 mm")];

/// Pytania bez odpowiednika, który by coś zapisywał.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Question {
    Battery,
    Profile,
}

/// Pola aktywnego profilu. Program nie zna innych poleceń zapisu, a rodzina ma
/// też parowanie, przywracanie ustawień i aktualizację.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Field {
    Sleep,
    Debounce,
    Rate,
    Stages,
    LiftOff,
    Snapping,
}

type Address = (u8, u8);

impl Question {
    const fn address(self) -> Address {
        match self {
            Self::Battery => (0, 0x83),
            Self::Profile => (0, 0x85),
        }
    }
}

impl Field {
    const fn write(self) -> Address {
        match self {
            Self::Sleep => (0, 0x07),
            Self::Debounce => (0, 0x08),
            Self::Rate => (1, 0x00),
            Self::Stages => (1, 0x01),
            Self::Snapping => (1, 0x04),
            Self::LiftOff => (1, 0x08),
        }
    }

    const fn read(self) -> Address {
        let (page, command) = self.write();
        (page, command | 0x80)
    }

    /// Tyle bajtów odpowiedzi zapowiada pytanie.
    const fn length(self) -> u8 {
        match self {
            Self::Sleep => 3,
            Self::Stages => 10,
            _ => 2,
        }
    }
}

/// Raport Feature bez numeru, więc pierwszy bajt to zero.
const REPORT: usize = 65;
const HEADER: usize = 6;
const MOUSE: u8 = 0x02;
const ATTEMPTS: usize = 12;
/// Po kilku szybkich próbach dajemy myszy czas na przebudzenie.
const QUICK_ATTEMPTS: usize = 3;
const REPLY_DELAY: Duration = Duration::from_millis(30);
const WAKE_DELAY: Duration = Duration::from_millis(300);

mod status {
    pub const DONE: u8 = 0xa1;
    pub const UNSUPPORTED: u8 = 0xa2;
}

/// `None`, gdy mysz nie zna polecenia.
fn exchange(
    port: &mut dyn Port,
    (page, command): Address,
    length: u8,
    arguments: &[u8],
) -> Result<Option<Vec<u8>>, Error> {
    let mut request = [0; REPORT];
    request[1..=HEADER].copy_from_slice(&[0, 0, MOUSE, length, page, command]);
    let body = &mut request[1 + HEADER..];
    body[..arguments.len()].copy_from_slice(arguments);
    port.send_feature(&request)?;
    for attempt in 0..ATTEMPTS {
        port.pause(if attempt < QUICK_ATTEMPTS {
            REPLY_DELAY
        } else {
            WAKE_DELAY
        });
        let reply = port.feature(0, REPORT)?;
        let Some((&[state, _, _, length, page_, command_], payload)) =
            reply.get(1..).and_then(<[u8]>::split_first_chunk)
        else {
            return Err(Error::UnexpectedReply);
        };
        // Do czasu odpowiedzi raport zawiera poprzednią albo samo pytanie.
        if (page_, command_) != (page, command) {
            continue;
        }
        match state {
            status::DONE => {
                let length = usize::from(length).min(payload.len());
                return Ok(Some(payload[..length].to_vec()));
            }
            status::UNSUPPORTED => return Ok(None),
            _ => {}
        }
    }
    Err(Error::Asleep)
}

fn ask(port: &mut dyn Port, question: Question) -> Result<Vec<u8>, Error> {
    let length = match question {
        Question::Battery => 2,
        Question::Profile => 1,
    };
    exchange(port, question.address(), length, &[])?.ok_or(Error::UnexpectedReply)
}

fn read(port: &mut dyn Port, field: Field, profile: u8) -> Result<Option<Vec<u8>>, Error> {
    let arguments = [profile, STAGES as u8];
    let arguments = match field {
        Field::Stages => &arguments[..],
        _ => &arguments[..1],
    };
    let reply = exchange(port, field.read(), field.length(), arguments)?;
    // Pierwszy bajt powtarza numer profilu.
    Ok(reply
        .filter(|reply| reply.first() == Some(&profile))
        .map(|reply| reply[1..].to_vec()))
}

fn write(port: &mut dyn Port, field: Field, profile: u8, values: &[u8]) -> Result<(), Error> {
    let arguments = [&[profile], values].concat();
    let length = arguments.len() as u8;
    exchange(port, field.write(), length, &arguments)?.ok_or(Error::NotConfirmed)?;
    Ok(())
}

fn active_profile(port: &mut dyn Port) -> Result<u8, Error> {
    let reply = ask(port, Question::Profile)?;
    let profile = reply.first().copied().filter(|number| *number > 0);
    profile.ok_or(Error::UnexpectedReply)
}

/// Czułość pozioma i pionowa kolejnych poziomów.
type Stages = Vec<[u16; 2]>;

fn stages(table: &[u8]) -> Option<Stages> {
    let (&count, axes) = table.split_first()?;
    let count = usize::from(count);
    let whole = (1..=STAGES).contains(&count) && axes.len() >= count * 4;
    whole.then(|| {
        let (values, _) = axes.as_chunks();
        let (pairs, _) = values.as_chunks();
        let pairs = pairs.iter().take(count);
        pairs
            .map(|pair: &[[u8; 2]; 2]| pair.map(u16::from_be_bytes))
            .collect()
    })
}

fn stage_table(stages: &Stages) -> Vec<u8> {
    let axes = stages.iter().flatten().flat_map(|dpi| dpi.to_be_bytes());
    [stages.len() as u8].into_iter().chain(axes).collect()
}

/// Mysz na kablu albo odbiornik.
pub struct Lamzu {
    pub rates: (u32, u32),
    pub highest_dpi: u32,
}

impl Lamzu {
    fn describe(&self, field: Field, value: &[u8], settings: Settings) -> Settings {
        let Some(&first) = value.first() else {
            return settings;
        };
        match field {
            Field::Rate => {
                let Some(hertz) = mouse::rate_from_code(&RATES, first) else {
                    return settings;
                };
                let (lowest, highest) = self.rates;
                let offered: Vec<_> = mouse::RATES
                    .into_iter()
                    .filter(|(rate, _)| (lowest..=highest).contains(rate))
                    .collect();
                settings.with(
                    Setting::PollingRate,
                    Input::choice(hertz, &Choice::list(&offered)),
                )
            }
            Field::Stages => {
                let limits = DPI_STEP..=self.highest_dpi;
                (1..).zip(stages(value).unwrap_or_default()).fold(
                    settings,
                    |settings, (number, [dpi, _])| {
                        let input = mouse::dpi(dpi.into(), limits.clone(), DPI_STEP);
                        settings.with(Setting::DpiStage(number), input)
                    },
                )
            }
            Field::LiftOff => settings.with(
                Setting::LiftOff,
                Input::choice(first.into(), &Choice::list(&LIFT_OFF)),
            ),
            Field::Snapping => settings.with(Setting::AngleSnapping, Input::Toggle(first != 0)),
            Field::Debounce => settings.with(
                Setting::Debounce,
                Input::range(first.into(), 0..=LONGEST_DEBOUNCE, 1, Unit::Milliseconds),
            ),
            Field::Sleep => match value {
                &[high, low, ..] => settings.with(
                    Setting::SleepTime,
                    sleep_time(u16::from_be_bytes([high, low]).into()),
                ),
                _ => settings,
            },
        }
    }
}

/// Wyłączonego usypiania program producenta nie proponuje, więc pokazujemy je
/// tylko wtedy, gdy mysz już je ma.
fn sleep_time(seconds: u32) -> Input {
    if (1..NEVER_SLEEPS).contains(&seconds) {
        return Input::choice(seconds, &Choice::list(&SLEEP_TIMES));
    }
    let off = [(0, t!("device.off"))];
    let offered: Vec<_> = off.into_iter().chain(SLEEP_TIMES).collect();
    Input::choice(0, &Choice::list(&offered))
}

impl Family for Lamzu {
    fn place(&self) -> Place {
        Place {
            interface: None,
            // Drugą kolekcję tej strony odsiewa brak raportu Feature.
            usages: &[(0xffff, None)],
        }
    }

    fn read(&self, port: &mut dyn Port) -> Result<Settings, Error> {
        const FIELDS: [Field; 6] = [
            Field::Stages,
            Field::LiftOff,
            Field::Snapping,
            Field::Rate,
            Field::Debounce,
            Field::Sleep,
        ];
        let mut settings = sheet(self.battery(port)?);
        let profile = active_profile(port)?;
        for field in FIELDS {
            if let Some(value) = read(port, field, profile)? {
                settings = self.describe(field, &value, settings);
            }
        }
        Ok(settings)
    }

    fn battery(&self, port: &mut dyn Port) -> Result<Option<Battery>, Error> {
        let &[charging, percent, ..] = ask(port, Question::Battery)?.as_slice() else {
            return Err(Error::UnexpectedReply);
        };
        let charging = Some(charging == 1);
        Ok((percent <= 100).then_some(Battery { percent, charging }))
    }

    fn write(&self, port: &mut dyn Port, before: &Settings, after: &Settings) -> Result<(), Error> {
        let profile = active_profile(port)?;
        let mut table = None;
        for setting in after.changed_from(before) {
            let number = after.number(setting).unwrap_or_default();
            let (field, values) = match setting {
                Setting::DpiStage(stage) => {
                    if table.is_none() {
                        table =
                            read(port, Field::Stages, profile)?.and_then(|reply| stages(&reply));
                    }
                    let known = table.as_mut().ok_or(Error::UnexpectedReply)?;
                    let place = known.get_mut(usize::from(stage) - 1);
                    *place.ok_or(Error::ChangedMeanwhile)? = [number as u16; 2];
                    continue;
                }
                Setting::PollingRate => {
                    let code = mouse::rate_code(&RATES, number).ok_or(Error::UnexpectedReply)?;
                    (Field::Rate, vec![code])
                }
                Setting::LiftOff => (Field::LiftOff, vec![number as u8]),
                Setting::Debounce => (Field::Debounce, vec![number as u8]),
                Setting::AngleSnapping => {
                    let on = after.is_on(setting) == Some(true);
                    (Field::Snapping, vec![on.into()])
                }
                Setting::SleepTime => (Field::Sleep, (number as u16).to_be_bytes().to_vec()),
                _ => continue,
            };
            write(port, field, profile, &values)?;
        }
        // Poziomy mysz przyjmuje tylko razem, w jednej tabeli.
        match table {
            Some(table) => write(port, Field::Stages, profile, &stage_table(&table)),
            None => Ok(()),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::super::change;
    use super::*;
    use ngine_core::device::Value;
    use std::collections::BTreeMap;

    const RECEIVER: Lamzu = Lamzu {
        rates: (500, 8000),
        highest_dpi: 30_000,
    };

    /// Odpowiedzi odczytane z prawdziwej myszy Inca 8K za odbiornikiem.
    struct Inca {
        fields: BTreeMap<Address, Vec<u8>>,
        reply: Vec<u8>,
        busy: usize,
        written: Vec<Address>,
    }

    impl Inca {
        fn new() -> Self {
            #[rustfmt::skip]
            let fields = [
                ((0, 0x83), vec![0x00, 0x64]),
                ((0, 0x85), vec![0x01]),
                ((0, 0x87), vec![0x01, 0x00, 0x3c]),
                ((0, 0x88), vec![0x01, 0x00]),
                ((1, 0x80), vec![0x01, 0x40]),
                ((1, 0x81), vec![
                    0x01, 0x05, 0x01, 0x90, 0x01, 0x90, 0x07, 0xd0, 0x07, 0xd0, 0x06, 0x40,
                    0x06, 0x40, 0x0c, 0x80, 0x0c, 0x80, 0x19, 0x00, 0x19, 0x00,
                ]),
                ((1, 0x84), vec![0x01, 0x00]),
                ((1, 0x88), vec![0x01, 0x01]),
            ];
            Self {
                fields: fields.into(),
                reply: vec![0; REPORT],
                busy: 0,
                written: Vec::new(),
            }
        }
    }

    impl Port for Inca {
        fn send_feature(&mut self, report: &[u8]) -> Result<(), Error> {
            assert_eq!((report.len(), report[0], report[3]), (REPORT, 0, MOUSE));
            let address = (report[5], report[6]);
            let length = usize::from(report[4]);
            let mut reply = report.to_vec();
            reply[1] = status::DONE;
            if address.1 & 0x80 == 0 {
                self.written.push(address);
                let value = report[7..7 + length].to_vec();
                self.fields.insert((address.0, address.1 | 0x80), value);
            } else if let Some(value) = self.fields.get(&address) {
                reply[4] = value.len() as u8;
                reply[7..7 + value.len()].copy_from_slice(value);
            } else {
                reply[1] = status::UNSUPPORTED;
            }
            self.reply = reply;
            self.busy = 2;
            Ok(())
        }

        fn feature(&mut self, id: u8, length: usize) -> Result<Vec<u8>, Error> {
            assert_eq!((id, length), (0, REPORT));
            let mut reply = self.reply.clone();
            if self.busy > 0 {
                self.busy -= 1;
                reply[1] = 0xa0;
            }
            Ok(reply)
        }

        fn send_output(&mut self, _: &[u8]) -> Result<(), Error> {
            unreachable!()
        }

        fn input(&mut self, _: u8, _: Duration) -> Result<Option<Vec<u8>>, Error> {
            unreachable!()
        }

        fn pause(&mut self, _: Duration) {}
    }

    #[test]
    fn captured_replies_become_settings() {
        let settings = RECEIVER.read(&mut Inca::new()).unwrap();
        assert_eq!(settings.battery_percent, Some(100));
        assert_eq!(settings.charging, Some(false));
        let number = |setting| settings.number(setting);
        assert_eq!(number(Setting::DpiStage(1)), Some(400));
        assert_eq!(number(Setting::DpiStage(5)), Some(6400));
        assert_eq!(number(Setting::DpiStage(6)), None);
        assert_eq!(number(Setting::PollingRate), Some(4000));
        assert_eq!(number(Setting::LiftOff), Some(1));
        assert_eq!(number(Setting::SleepTime), Some(60));
        assert_eq!(settings.is_on(Setting::AngleSnapping), Some(false));
    }

    #[test]
    fn stages_are_written_together_and_the_rest_one_by_one() {
        let mut mouse = Inca::new();
        let changes = [
            (Setting::DpiStage(2), Value::Number(30_000)),
            (Setting::DpiStage(5), Value::Number(50)),
            (Setting::PollingRate, Value::Number(1000)),
            (Setting::SleepTime, Value::Number(300)),
        ];
        change(&RECEIVER, &mut mouse, &changes).unwrap();
        assert_eq!(mouse.written, [(1, 0x00), (0, 0x07), (1, 0x01)]);
        assert_eq!(mouse.fields[&(1, 0x80)], [1, 0x01]);
        assert_eq!(mouse.fields[&(0, 0x87)], [1, 0x01, 0x2c]);
        let table = &mouse.fields[&(1, 0x81)];
        assert_eq!(
            table[..10],
            [1, 5, 0x01, 0x90, 0x01, 0x90, 0x75, 0x30, 0x75, 0x30]
        );
        assert_eq!(table[18..], [0, 50, 0, 50]);
    }

    #[test]
    fn a_field_the_mouse_does_not_know_is_left_out() {
        let mut mouse = Inca::new();
        mouse.fields.remove(&(1, 0x84));
        // Uszkodzona tabela zapowiada więcej poziomów, niż ma.
        mouse.fields.insert((1, 0x81), vec![1, 6, 1, 0x90]);
        let settings = RECEIVER.read(&mut mouse).unwrap();
        assert_eq!(settings.is_on(Setting::AngleSnapping), None);
        assert_eq!(settings.number(Setting::DpiStage(1)), None);
        assert_eq!(settings.number(Setting::PollingRate), Some(4000));
    }

    #[test]
    fn a_silent_mouse_is_asleep() {
        struct Silent;
        impl Port for Silent {
            fn send_feature(&mut self, _: &[u8]) -> Result<(), Error> {
                Ok(())
            }
            fn feature(&mut self, _: u8, _: usize) -> Result<Vec<u8>, Error> {
                Ok(vec![0; REPORT])
            }
            fn send_output(&mut self, _: &[u8]) -> Result<(), Error> {
                unreachable!()
            }
            fn input(&mut self, _: u8, _: Duration) -> Result<Option<Vec<u8>>, Error> {
                unreachable!()
            }
            fn pause(&mut self, _: Duration) {}
        }
        assert_eq!(RECEIVER.read(&mut Silent).unwrap_err(), Error::Asleep);
    }

    /// Lista dozwolonych poleceń. Nowe pole wymusi jej uzupełnienie.
    #[test]
    fn only_known_fields_can_be_written() {
        use Field::*;
        let writes: Vec<_> = [Sleep, Debounce, Rate, Stages, LiftOff, Snapping]
            .into_iter()
            .map(|field| match field {
                Sleep | Debounce | Rate | Stages | LiftOff | Snapping => field.write(),
            })
            .collect();
        assert_eq!(writes, [(0, 7), (0, 8), (1, 0), (1, 1), (1, 8), (1, 4)]);
        for question in [Question::Battery, Question::Profile] {
            assert!(question.address().1 & 0x80 != 0);
        }
    }
}
