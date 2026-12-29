//! ME4 One Wired (2EA8:2203). Mysz nie ma polecenia dla jednego ustawienia: każda
//! zmiana zapisuje cały blok razem z przyciskami. Dlatego odczyt musi się zgadzać
//! co do znaczników i zakresów, a przyciski wracają bez zmian.

use std::{sync::Arc, time::Duration};

use ngine_core::{
    config::Rgb,
    device::{Choice, Error, Input, Origin, Setting, Settings, Storage, Topic, Unit},
    protocols::{
        effects::{Effect, Effects, Paint},
        mouse,
    },
    t,
};

use super::{Family, port::Port};

const REPORT: u8 = 0x04;
const REPORT_SIZE: usize = 64;
const DELAY: Duration = Duration::from_millis(20);
const REPLY_TIME: Duration = Duration::from_secs(1);
const REPLY_ATTEMPTS: usize = 8;

/// Jedyne polecenia, jakie tu wysyłamy. A5 01 uruchamia program rozruchowy.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Command {
    Sensor = 0,
    Read = 1,
    Write = 2,
}
const FAMILY: [u8; 2] = [0xa0, 0x01];
/// Numer czujnika PMW3327. Pod tym numerem USB mogą być też inne myszy.
const SENSOR: [u8; 2] = [0x09, 0x15];

/// Dane zaczynają się po numerze raportu, poleceniu i numerze części.
const DATA: usize = 6;
const BLOCK_SIZE: usize = REPORT_SIZE - DATA;
const MARKER: u8 = 0xa5;
const STAGES: u8 = 7;

/// Położenie pól w bloku ustawień.
mod field {
    pub const FIRST_MARKER: usize = 0x00;
    pub const ACTIVE_STAGE: usize = 0x01;
    pub const ENABLED_STAGES: usize = 0x02;
    /// Trzy bajty na poziom: starsze połówki obu osi, X i Y.
    pub const DPI: usize = 0x03;
    pub const POLLING_RATE: usize = 0x1b;
    pub const SENSOR_OPTIONS: usize = 0x1d;
    pub const SECOND_MARKER: usize = 0x1e;
    pub const EFFECT: usize = 0x1f;
    pub const SPEED: usize = 0x20;
    pub const BRIGHTNESS: usize = 0x21;
    pub const COLOUR_FLAG: usize = 0x23;
    pub const COLOURS: usize = 0x24;
}

const STAGE_BITS: u8 = 0x7f;
const SNAPPING: u8 = 1 << 0;
const RIPPLE: u8 = 1 << 1;
/// Od 2 do 20 ms co 2 ms.
const HIGHEST_DEBOUNCE: u8 = 9;
const SLOWEST: u8 = 2;

const RATES: [(u32, u8); 4] = [(125, 0), (250, 1), (500, 2), (1000, 3)];

/// Czujnik nie dzieli czułości równo, więc wolno wybrać tylko te wartości.
#[rustfmt::skip]
const DPI: [(u32, u8); 90] = [
    (200, 0x04), (300, 0x06), (400, 0x09), (500, 0x0b), (600, 0x0e), (700, 0x10), (800, 0x12),
    (900, 0x15), (1000, 0x17), (1100, 0x19), (1200, 0x1b), (1300, 0x1d), (1400, 0x20),
    (1500, 0x22), (1600, 0x24), (1700, 0x27), (1800, 0x29), (1900, 0x2b), (2000, 0x2e),
    (2100, 0x30), (2200, 0x32), (2300, 0x34), (2400, 0x37), (2500, 0x39), (2600, 0x3b),
    (2700, 0x3e), (2800, 0x40), (2900, 0x42), (3000, 0x45), (3100, 0x48), (3200, 0x4a),
    (3300, 0x4d), (3400, 0x4e), (3500, 0x51), (3600, 0x54), (3700, 0x55), (3800, 0x58),
    (3900, 0x5b), (4000, 0x5d), (4100, 0x5f), (4200, 0x62), (4300, 0x64), (4400, 0x66),
    (4500, 0x69), (4600, 0x6b), (4700, 0x6d), (4800, 0x70), (4900, 0x72), (5000, 0x74),
    (5100, 0x77), (5200, 0x79), (5300, 0x7b), (5400, 0x7e), (5500, 0x80), (5600, 0x82),
    (5700, 0x85), (5800, 0x87), (5900, 0x89), (6000, 0x8c), (6100, 0x8e), (6200, 0x91),
    (6400, 0x94), (6600, 0x97), (6800, 0x98), (7000, 0x9b), (7200, 0x9e), (7400, 0x9f),
    (7600, 0xa2), (7800, 0xa5), (8000, 0xa7), (8200, 0xa9), (8400, 0xac), (8600, 0xae),
    (8800, 0xb0), (9000, 0xb3), (9200, 0xb5), (9400, 0xb7), (9600, 0xba), (9800, 0xbc),
    (10_000, 0xbe), (10_200, 0xc1), (10_400, 0xc3), (10_600, 0xc5), (10_800, 0xc8),
    (11_000, 0xca), (11_200, 0xcc), (11_400, 0xcf), (11_600, 0xd1), (11_800, 0xd3),
    (12_400, 0xd6),
];

const STATIC: u8 = 2;
const TAIL_OF_COLOURS: u8 = 5;
const HEART: u8 = 8;

static EFFECTS: Effects = Effects {
    list: &[
        Effect::off(9, || t!("device.light.off")),
        Effect::still(STATIC, || t!("device.light.static")).painted(Paint::Chosen(1)),
        Effect::moving(1, || t!("device.light.breathing")).painted(Paint::Chosen(1)),
        Effect::moving(0, || t!("device.light.prism")),
        Effect::moving(3, || t!("device.light.neon")),
        Effect::moving(4, || t!("device.light.tail")).painted(Paint::Chosen(1)),
        Effect::moving(TAIL_OF_COLOURS, || t!("device.light.rainbow")).painted(Paint::Chosen(7)),
        Effect::moving(6, || t!("device.light.flow")),
        Effect::moving(7, || t!("device.light.trigger")).painted(Paint::Chosen(1)),
        Effect::moving(HEART, || t!("dark.light.heart")).painted(Paint::Chosen(1)),
    ],
    brightness: 0..=10,
    speed: 1..=3,
};

pub struct Me4;

type Report = [u8; REPORT_SIZE];

fn request(command: Command, part: u8, parts: u8) -> Report {
    let mut report = [0; REPORT_SIZE];
    report[..DATA].copy_from_slice(&[REPORT, FAMILY[0], FAMILY[1], command as u8, part, parts]);
    report
}

fn send(port: &mut dyn Port, report: &Report) -> Result<(), Error> {
    // Przesunięty o kilka bajtów blok zaczynałby się od znacznika A5.
    if report[..3] != [REPORT, FAMILY[0], FAMILY[1]] || report[3] > Command::Write as u8 {
        return Err(Error::UnexpectedReply);
    }
    port.send_output(report)?;
    port.pause(DELAY);
    Ok(())
}

fn receive(port: &mut dyn Port, command: Command, part: u8) -> Result<Report, Error> {
    for _ in 0..REPLY_ATTEMPTS {
        let Some(reply) = port.input(REPLY_TIME)? else {
            return Err(Error::Unavailable);
        };
        // Zmiana DPI przyciskiem przychodzi własnym raportem.
        let ours = reply.len() == REPORT_SIZE
            && reply[1..3] == FAMILY
            && reply[3] == command as u8
            && reply[4] == part;
        if ours {
            return Ok(reply.try_into().unwrap());
        }
    }
    Err(Error::UnexpectedReply)
}

#[derive(Clone, Debug, PartialEq, Eq)]
struct Memory {
    block: [u8; BLOCK_SIZE],
    /// Razem ze znacznikiem. Nie zaglądamy do środka.
    buttons: [u8; BLOCK_SIZE],
}

impl Memory {
    fn read(port: &mut dyn Port) -> Result<Self, Error> {
        send(port, &request(Command::Sensor, 0, 0))?;
        if receive(port, Command::Sensor, 0)?[5..7] != SENSOR {
            return Err(Error::OtherModel);
        }
        send(port, &request(Command::Read, 0, 0))?;
        let part = |report: Report| report[DATA..].try_into().unwrap();
        let memory = Self {
            block: part(receive(port, Command::Read, 1)?),
            buttons: part(receive(port, Command::Read, 2)?),
        };
        if memory.is_plausible() {
            Ok(memory)
        } else {
            Err(Error::UnexpectedReply)
        }
    }

    fn is_plausible(&self) -> bool {
        let block = &self.block;
        let markers = [
            block[field::FIRST_MARKER],
            block[field::SECOND_MARKER],
            self.buttons[0],
        ];
        markers == [MARKER; 3]
            && block[field::ACTIVE_STAGE] < STAGES
            && self.count().is_some()
            && (0..STAGES).all(|stage| self.dpi(stage).is_some())
            && mouse::rate_from_code(&RATES, block[field::POLLING_RATE]).is_some()
            && block[field::SENSOR_OPTIONS] >> 2 <= HIGHEST_DEBOUNCE
            && EFFECTS.find(block[field::EFFECT]).is_some()
            && block[field::SPEED] <= SLOWEST
            && u32::from(block[field::BRIGHTNESS]) <= *EFFECTS.brightness.end()
    }

    /// Poziomy w obiegu. Panel zna tylko kolejne, od pierwszego.
    fn count(&self) -> Option<u8> {
        let enabled = self.block[field::ENABLED_STAGES] & STAGE_BITS;
        let count = enabled.trailing_ones() as u8;
        (count > 0 && enabled == STAGE_BITS >> (STAGES - count)).then_some(count)
    }

    fn dpi(&self, stage: u8) -> Option<u32> {
        let at = field::DPI + usize::from(stage) * 3;
        let [high, x, y] = self.block[at..at + 3].try_into().unwrap();
        let known = DPI.iter().find(|(_, code)| *code == x);
        known
            .filter(|_| high == 0 && x == y)
            .map(|(value, _)| *value)
    }

    fn describe(&self) -> Settings {
        let block = &self.block;
        let level = |value: u8| Input::range(value.into(), 1..=STAGES.into(), 1, Unit::Level);
        let rate = mouse::rate_from_code(&RATES, block[field::POLLING_RATE]).unwrap_or(1000);
        let options = block[field::SENSOR_OPTIONS];
        let debounce = u32::from(options >> 2) * 2 + 2;
        let mut settings = Settings::new(Storage::Device, Origin::Device)
            .with(
                Setting::ActiveDpiStage,
                level(block[field::ACTIVE_STAGE] + 1),
            )
            .with(Setting::DpiStageCount, level(self.count().unwrap_or(1)))
            .with(Setting::PollingRate, mouse::polling_rate(rate, 1000))
            .with(
                Setting::AngleSnapping,
                Input::Toggle(options & SNAPPING != 0),
            )
            .with(Setting::RippleControl, Input::Toggle(options & RIPPLE != 0))
            .with(
                Setting::Debounce,
                Input::range(debounce, 2..=20, 2, Unit::Milliseconds),
            );
        let choices = dpi_choices();
        for stage in 0..STAGES {
            let input = Input::choice(self.dpi(stage).unwrap_or_default(), &choices);
            settings = settings.with(Setting::DpiStage(stage + 1), input);
        }
        let mut look = EFFECTS.usual(block[field::EFFECT]);
        look.brightness = block[field::BRIGHTNESS].into();
        look.speed = u32::from(SLOWEST - block[field::SPEED]) + 1;
        let stored = block[field::COLOURS..].as_chunks::<3>().0;
        for (colour, &[red, green, blue]) in look.colours.iter_mut().zip(stored) {
            *colour = Rgb(red, green, blue);
        }
        EFFECTS.describe(settings, &look)
    }

    fn apply(&mut self, changed: &[Setting], after: &Settings) -> Result<(), Error> {
        for &setting in changed {
            let number = after.number(setting).unwrap_or_default();
            let options = self.block[field::SENSOR_OPTIONS];
            let flag = |bit: u8| match after.is_on(setting) {
                Some(true) => options | bit,
                _ => options & !bit,
            };
            match setting {
                Setting::ActiveDpiStage => self.block[field::ACTIVE_STAGE] = number as u8 - 1,
                Setting::DpiStageCount => {
                    let stages = &mut self.block[field::ENABLED_STAGES];
                    // Najwyższy bit należy do podświetlenia logo.
                    *stages = *stages & !STAGE_BITS | STAGE_BITS >> (STAGES - number as u8);
                }
                Setting::DpiStage(stage) => {
                    let known = DPI.iter().find(|(value, _)| *value == number);
                    let (_, code) = known.ok_or(Error::UnexpectedReply)?;
                    let at = field::DPI + usize::from(stage - 1) * 3;
                    self.block[at..at + 3].copy_from_slice(&[0, *code, *code]);
                }
                Setting::PollingRate => {
                    let code = mouse::rate_code(&RATES, number);
                    self.block[field::POLLING_RATE] = code.ok_or(Error::UnexpectedReply)?;
                }
                Setting::AngleSnapping => self.block[field::SENSOR_OPTIONS] = flag(SNAPPING),
                Setting::RippleControl => self.block[field::SENSOR_OPTIONS] = flag(RIPPLE),
                Setting::Debounce => {
                    let steps = (number as u8 - 2) / 2;
                    self.block[field::SENSOR_OPTIONS] = options & (SNAPPING | RIPPLE) | steps << 2;
                }
                _ => {}
            }
        }
        if changed.iter().any(|own| own.topic() == Topic::Lighting) {
            self.apply_look(after)?;
        }
        Ok(())
    }

    fn apply_look(&mut self, after: &Settings) -> Result<(), Error> {
        let look = EFFECTS.look(after);
        let effect = EFFECTS.find(look.effect).ok_or(Error::UnexpectedReply)?;
        self.block[field::EFFECT] = effect.code;
        if effect.brightness {
            self.block[field::BRIGHTNESS] = look.brightness as u8;
        }
        if effect.speed {
            self.block[field::SPEED] = SLOWEST + 1 - look.speed as u8;
        }
        let Paint::Chosen(count) = effect.paint else {
            return Ok(());
        };
        let stored = self.block[field::COLOURS..].as_chunks_mut::<3>().0;
        let chosen = stored.iter_mut().zip(look.colours).take(count.into());
        for (place, Rgb(red, green, blue)) in chosen {
            *place = [red, green, blue];
        }
        self.block[field::COLOUR_FLAG] = match effect.code {
            STATIC | HEART => 0,
            TAIL_OF_COLOURS => STAGE_BITS,
            _ => 1,
        };
        Ok(())
    }

    fn write(&self, port: &mut dyn Port) -> Result<(), Error> {
        for (part, data) in [(1, &self.block), (2, &self.buttons)] {
            let mut report = request(Command::Write, part, 2);
            report[DATA..].copy_from_slice(data);
            send(port, &report)?;
            // Program producenta nie wymaga odpowiedzi. O zapisie mówi odczyt.
            let _ = port.input(DELAY)?;
        }
        Ok(())
    }
}

impl Family for Me4 {
    fn read(&self, port: &mut dyn Port) -> Result<Settings, Error> {
        Ok(Memory::read(port)?.describe())
    }

    fn write(&self, port: &mut dyn Port, before: &Settings, after: &Settings) -> Result<(), Error> {
        let old = Memory::read(port)?;
        // Blok zapisuje się w całości, więc nie może być starszy niż strona.
        if !before.changed_from(&old.describe()).is_empty() {
            return Err(Error::ChangedMeanwhile);
        }
        let mut new = old.clone();
        new.apply(&after.changed_from(before), after)?;
        if new == old {
            return Ok(());
        }
        if !new.is_plausible() {
            return Err(Error::UnexpectedReply);
        }
        new.write(port)?;
        if Memory::read(port)? == new {
            Ok(())
        } else {
            Err(Error::NotConfirmed)
        }
    }

    fn reshape(&self, changed: Setting, draft: Settings) -> Settings {
        EFFECTS.reshape(changed, mouse::keep_active_stage(changed, draft))
    }
}

fn dpi_choices() -> Arc<[Choice]> {
    use std::sync::OnceLock;
    static LIST: OnceLock<Arc<[Choice]>> = OnceLock::new();
    // Liczby nie zależą od języka, więc wystarczy jedna lista na cały program.
    LIST.get_or_init(|| {
        DPI.iter()
            .map(|&(value, _)| Choice {
                value,
                label: format!("{value} DPI").leak(),
            })
            .collect()
    })
    .clone()
}

#[cfg(test)]
mod tests {
    use super::*;
    use ngine_core::device::Value;
    use std::collections::VecDeque;

    struct FakeMouse {
        sensor: [u8; 2],
        memory: Memory,
        replies: VecDeque<Vec<u8>>,
        writes: Vec<Vec<u8>>,
        /// Zapis bloku kasuje przyciski, a druga część niczego nie zmienia.
        loses_buttons: bool,
    }

    impl FakeMouse {
        /// Ustawienia fabryczne z programu producenta.
        fn new() -> Self {
            let mut block = [0; BLOCK_SIZE];
            block[..3].copy_from_slice(&[MARKER, 1, 0xff]);
            for (stage, dpi) in [400, 800, 1200, 2400, 3200, 6400, 12_400]
                .into_iter()
                .enumerate()
            {
                let (_, code) = DPI.iter().find(|(value, _)| *value == dpi).unwrap();
                block[3 + stage * 3..][..3].copy_from_slice(&[0, *code, *code]);
            }
            block[0x18..0x24]
                .copy_from_slice(&[9, 9, 9, 2, 0x1a, 0x07, MARKER, STATIC, 1, 10, 1, 0]);
            let mut buttons = [0; BLOCK_SIZE];
            buttons[..7].copy_from_slice(&[MARKER, 0, 0, 0, 0, 0, 0xb1]);
            Self {
                sensor: SENSOR,
                memory: Memory { block, buttons },
                replies: VecDeque::new(),
                writes: Vec::new(),
                loses_buttons: false,
            }
        }
    }

    impl Port for FakeMouse {
        fn send_output(&mut self, report: &[u8]) -> Result<(), Error> {
            assert_eq!((report.len(), report[0]), (REPORT_SIZE, REPORT));
            assert_eq!(report[1..3], FAMILY);
            let answer = |part: u8, data: &[u8]| {
                let mut reply = report.to_vec();
                reply[4] = part;
                reply[DATA..DATA + data.len()].copy_from_slice(data);
                reply
            };
            match report[3] {
                0 => {
                    let mut reply = answer(0, &[]);
                    reply[5..7].copy_from_slice(&self.sensor);
                    let mut stage_changed = vec![0; REPORT_SIZE];
                    stage_changed[..4].copy_from_slice(&[REPORT, 0xa2, 2, 3]);
                    self.replies.extend([stage_changed, reply]);
                }
                1 => self.replies.extend([
                    answer(1, &self.memory.block),
                    answer(2, &self.memory.buttons),
                ]),
                2 => {
                    self.writes.push(report.to_vec());
                    let data = report[DATA..].try_into().unwrap();
                    match report[4] {
                        1 => self.memory.block = data,
                        _ if self.loses_buttons => self.memory.buttons[1..].fill(0),
                        _ => self.memory.buttons = data,
                    }
                }
                _ => panic!("niedozwolone polecenie"),
            }
            Ok(())
        }

        fn input(&mut self, _: Duration) -> Result<Option<Vec<u8>>, Error> {
            Ok(self.replies.pop_front())
        }

        fn send_feature(&mut self, _: &[u8]) -> Result<(), Error> {
            unreachable!()
        }

        fn feature(&mut self, _: u8, _: usize) -> Result<Vec<u8>, Error> {
            unreachable!()
        }

        fn pause(&mut self, _: Duration) {}
    }

    fn save(port: &mut FakeMouse, changes: &[(Setting, Value)]) -> Result<Settings, Error> {
        let before = Me4.read(port)?;
        let mut after = before.clone();
        for &(setting, value) in changes {
            assert!(after.set(setting, value), "{setting:?}");
            after = Me4.reshape(setting, after);
        }
        Me4.write(port, &before, &after)?;
        Me4.read(port)?.confirm(&before, &after)
    }

    #[test]
    fn factory_settings_are_read_as_the_vendor_shows_them() {
        let settings = Me4.read(&mut FakeMouse::new()).unwrap();
        let number = |setting| settings.number(setting).unwrap();
        assert_eq!(number(Setting::ActiveDpiStage), 2);
        assert_eq!(number(Setting::DpiStageCount), 7);
        assert_eq!(number(Setting::DpiStage(7)), 12_400);
        assert_eq!(number(Setting::PollingRate), 500);
        assert_eq!(number(Setting::Debounce), 4);
        assert_eq!(settings.is_on(Setting::RippleControl), Some(true));
        assert_eq!(settings.number(Setting::Speed), None);
    }

    #[test]
    fn one_change_rewrites_the_block_and_returns_the_buttons() {
        let mut port = FakeMouse::new();
        let mut expected = port.memory.clone();
        expected.block[1] = 0;
        expected.block[2] = 0x83;
        expected.block[3..6].copy_from_slice(&[0, 0x24, 0x24]);
        expected.block[0x1d] = 0x0f;
        save(
            &mut port,
            &[
                (Setting::ActiveDpiStage, Value::Number(1)),
                (Setting::DpiStageCount, Value::Number(2)),
                (Setting::DpiStage(1), Value::Number(1600)),
                (Setting::Debounce, Value::Number(8)),
            ],
        )
        .unwrap();
        assert_eq!(port.memory, expected);
        let headers: Vec<_> = port.writes.iter().map(|report| &report[..7]).collect();
        assert_eq!(
            headers,
            [[4, 0xa0, 1, 2, 1, 2, 0xa5], [4, 0xa0, 1, 2, 2, 2, 0xa5]]
        );
    }

    #[test]
    fn effects_bring_their_own_colours_and_flag() {
        let mut port = FakeMouse::new();
        let colour = Value::Colour(Rgb(1, 2, 3));
        save(
            &mut port,
            &[
                (Setting::Effect, Value::Number(TAIL_OF_COLOURS.into())),
                (Setting::Colour(7), colour),
                (Setting::Speed, Value::Number(3)),
            ],
        )
        .unwrap();
        let block = &port.memory.block;
        assert_eq!(block[0x1f..0x24], [5, 0, 10, 1, 0x7f]);
        assert_eq!(block[0x24 + 18..0x24 + 21], [1, 2, 3]);
    }

    #[test]
    fn an_unexpected_block_or_sensor_is_never_written() {
        let spoil: [fn(&mut FakeMouse); 6] = [
            |port| port.sensor = [0x33, 0x60],
            |port| port.memory.block[0x1e] = 0,
            |port| port.memory.buttons[0] = 0,
            |port| port.memory.block[4] = 0x05,
            |port| port.memory.block[2] = 0x05,
            |port| port.memory.block[0x1b] = 9,
        ];
        for spoil in spoil {
            let mut port = FakeMouse::new();
            let before = Me4.read(&mut port).unwrap();
            let mut after = before.clone();
            assert!(after.set(Setting::PollingRate, Value::Number(1000)));
            spoil(&mut port);
            assert!(Me4.read(&mut port).is_err());
            assert!(Me4.write(&mut port, &before, &after).is_err());
            assert!(port.writes.is_empty());
        }
    }

    #[test]
    fn a_change_made_on_the_mouse_stops_the_save() {
        let mut port = FakeMouse::new();
        let before = Me4.read(&mut port).unwrap();
        let mut after = before.clone();
        assert!(after.set(Setting::Debounce, Value::Number(8)));
        port.memory.block[1] = 4;
        let refused = Me4.write(&mut port, &before, &after);
        assert_eq!(refused, Err(Error::ChangedMeanwhile));
        assert!(port.writes.is_empty());
    }

    #[test]
    fn lost_buttons_are_reported() {
        let mut port = FakeMouse::new();
        let before = Me4.read(&mut port).unwrap();
        let mut after = before.clone();
        assert!(after.set(Setting::Debounce, Value::Number(8)));
        port.loses_buttons = true;
        let lost = Me4.write(&mut port, &before, &after);
        assert_eq!(lost, Err(Error::NotConfirmed));
    }
}
