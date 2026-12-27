//! Przewodowe myszy Endgame Gear 8K. Cała konfiguracja to jeden raport, więc
//! zapis odczytuje ją, zmienia wybrane bajty i odsyła w całości.

use std::{ops::RangeInclusive, sync::Arc, time::Duration};

use ngine_core::{
    device::{Choice, Error, Input, MouseButton, Setting, Settings, Unit, Value},
    protocols::{
        mouse,
        reports::{Place, Port},
    },
    t,
};

use super::{Family, sheet};

pub const USAGES: &[(u16, Option<u16>)] = &[(0xff01, None)];

/// Jedyne polecenia, jakie wysyła program. Mysz zna też przywracanie ustawień
/// i aktualizację. Celowo ich tu nie ma.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Command {
    Store = 0x11,
    Load = 0x12,
}

const COMMAND: u8 = 0xa1;
const CONFIG: u8 = 0xa0;
const COMMAND_SIZE: usize = 64;
const SIZE: usize = 1041;

const DONE: u8 = 0x01;
const BUSY: u8 = 0x03;
const ROUNDS: usize = 3;
const ATTEMPTS: usize = 6;
const LOAD_TIME: Duration = Duration::from_millis(80);
const STORE_TIME: Duration = Duration::from_millis(300);
const RETRY_DELAY: Duration = Duration::from_millis(100);

mod offset {
    pub const STATUS: usize = 1;
    pub const RATE: usize = 21;
    pub const LIFT_OFF: usize = 25;
    pub const SNAPPING: usize = 26;
    pub const SMOOTHING: usize = 27;
    pub const MOTION_SYNC: usize = 28;
    pub const STAGE_COUNT: usize = 30;
    pub const STAGES: usize = 51;
    pub const BUTTONS: usize = 71;
    pub const GLASS: usize = 127;
}

const STAGES: usize = 4;
const STAGE: usize = 5;
const BUTTON: usize = 7;
/// Bajt debounce na końcu zapisu przycisku.
const FILTER: usize = 6;
/// Przyciski z własnym czasem debounce: główne, rolka i boczne.
const FILTERED: usize = 5;
const LONGEST_DEBOUNCE: u8 = 25;
/// Mysz dzieli tę częstotliwość przez liczbę z pamięci.
const FASTEST: u32 = 8000;
const DPI_STEP: u32 = 50;

/// Zapisy przycisków w pamięci. Źródła zamieniają miejscami dwa boczne, więc
/// panel numeruje je zamiast nazywać.
const BUTTONS: [(MouseButton, usize); 7] = [
    (MouseButton::Right, 1),
    (MouseButton::Middle, 2),
    (MouseButton::Extra(4), 3),
    (MouseButton::Extra(5), 4),
    (MouseButton::Dpi, 5),
    (MouseButton::WheelUp, 6),
    (MouseButton::WheelDown, 7),
];

type Heights = &'static [(u32, &'static str)];

/// Czujnik i to, co z niego wynika.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Sensor {
    /// Pierwsza seria, 3395. Przy 8000 Hz nie działa w niej Motion Sync.
    First,
    /// Purple Frost: pamięć pierwszej serii i nowszy czujnik.
    PurpleFrost,
    /// Druga seria, 3950.
    Second,
    /// EL1 (3955) uses sensor registers for lift-off and a packed filter.
    El1,
}

impl Sensor {
    const fn dpi(self) -> RangeInclusive<u32> {
        match self {
            Self::First => DPI_STEP..=26_000,
            Self::PurpleFrost | Self::Second => DPI_STEP..=30_000,
            Self::El1 => 1..=40_000,
        }
    }

    pub(super) const fn heights(self, glass: bool) -> Heights {
        match self {
            Self::El1 => &[
                (0xc2, "0.7 mm"),
                (0xc7, "1 mm"),
                (0xce, "1.2 mm"),
                (0xd2, "1.5 mm"),
                (0xd9, "1.7 mm"),
            ],
            _ if glass => &[(0, "1 mm"), (1, "2 mm")],
            Self::First | Self::PurpleFrost => &[(0, "0.7 mm"), (1, "1 mm"), (2, "2 mm")],
            Self::Second => &[
                (0, "0.7 mm"),
                (1, "0.8 mm"),
                (2, "0.9 mm"),
                (3, "1 mm"),
                (4, "1.1 mm"),
                (5, "1.2 mm"),
                (6, "1.3 mm"),
                (7, "1.4 mm"),
                (8, "1.5 mm"),
                (9, "1.6 mm"),
                (10, "1.7 mm"),
            ],
        }
    }
}

type Report = [u8; SIZE];

/// Raport wraca do myszy w całości, więc brakujący koniec trafiłby do pamięci
/// jako zera.
fn is_whole(report: &Report) -> bool {
    report[offset::STATUS] == DONE
        && (1..=STAGES as u8).contains(&report[offset::STAGE_COUNT])
        && report[offset::RATE] > 0
        && stage(report, 0) > 0
}

fn stage(report: &[u8], index: usize) -> u16 {
    let at = offset::STAGES + STAGE * index + 1;
    u16::from_le_bytes([report[at], report[at + 1]])
}

fn load(port: &mut dyn Port) -> Result<Report, Error> {
    for _ in 0..ROUNDS {
        let mut request = [0; COMMAND_SIZE];
        request[..2].copy_from_slice(&[COMMAND, Command::Load as u8]);
        port.send_feature(&request)?;
        port.pause(LOAD_TIME);
        for _ in 0..ATTEMPTS {
            let received = Report::try_from(port.feature(CONFIG, SIZE)?);
            if let Ok(report) = received
                && is_whole(&report)
            {
                return Ok(report);
            }
            port.pause(RETRY_DELAY);
        }
    }
    Err(Error::UnexpectedReply)
}

fn store(port: &mut dyn Port, report: &Report) -> Result<(), Error> {
    let mut request = *report;
    request[..2].copy_from_slice(&[CONFIG, Command::Store as u8]);
    port.send_feature(&request)?;
    port.pause(STORE_TIME);
    for _ in 0..ATTEMPTS {
        match port.feature(COMMAND, SIZE)?.get(offset::STATUS) {
            Some(&DONE) => return Ok(()),
            Some(&BUSY) => port.pause(RETRY_DELAY),
            _ => return Err(Error::NotConfirmed),
        }
    }
    Err(Error::NotConfirmed)
}

/// Działanie przycisku: rodzaj i dwa pierwsze parametry.
pub(super) mod action {
    use super::*;

    const MOUSE: u8 = 0x00;
    const WHEEL: u8 = 0x01;
    const KEYBOARD: u8 = 0x02;
    const DPI: u8 = 0x09;
    const MEDIA: u8 = 0x20;
    const DISABLED: u8 = 0xff;

    const fn pack(kind: u8, first: u8, second: u8) -> u32 {
        u32::from_be_bytes([kind, first, second, 0])
    }

    /// Dalsze parametry mają tylko działania spoza listy. Trzeci odróżnia je
    /// od znanych.
    pub fn read(record: &[u8]) -> u32 {
        u32::from_be_bytes([record[0], record[1], record[2], record[3]])
    }

    pub fn write(action: u32, record: &mut [u8]) {
        record[..FILTER].fill(0);
        record[..4].copy_from_slice(&action.to_be_bytes());
    }

    pub fn list() -> Arc<[Choice]> {
        let special = [
            (pack(DISABLED, 0, 0), t!("device.key.disabled")),
            (pack(MOUSE, 0x01, 0), t!("device.key.left_click")),
            (pack(MOUSE, 0x02, 0), t!("device.key.right_click")),
            (pack(MOUSE, 0x04, 0), t!("device.key.middle_click")),
            (pack(MOUSE, 0x08, 0), t!("device.mouse.back")),
            (pack(MOUSE, 0x10, 0), t!("device.mouse.forward")),
            (pack(WHEEL, 0x01, 0), t!("device.mouse.wheel_up")),
            (pack(WHEEL, 0xff, 0), t!("device.mouse.wheel_down")),
            (pack(DPI, 0xf1, 0), t!("device.mouse.next_dpi")),
            (pack(MEDIA, 0xcd, 0), t!("device.key.play")),
            (pack(MEDIA, 0xb5, 0), t!("device.key.next")),
            (pack(MEDIA, 0xb6, 0), t!("device.key.previous")),
            (pack(MEDIA, 0xe2, 0), t!("device.key.mute")),
            (pack(MEDIA, 0xe9, 0), t!("device.key.volume_up")),
            (pack(MEDIA, 0xea, 0), t!("device.key.volume_down")),
        ];
        let keys = mouse::keys().map(|(code, name)| (pack(KEYBOARD, 0, code), name));
        let all: Vec<_> = special.into_iter().chain(keys).collect();
        Choice::list(&all)
    }
}

const fn button(record: usize) -> usize {
    offset::BUTTONS + BUTTON * record
}

pub struct Endgame(pub Sensor);

impl Endgame {
    fn describe(&self, report: &Report) -> Settings {
        let sensor = self.0;
        let glass =
            matches!(sensor, Sensor::Second | Sensor::PurpleFrost) && report[offset::GLASS] != 0;
        let count = report[offset::STAGE_COUNT];
        let height = report[offset::LIFT_OFF].into();
        let mut settings = sheet(None)
            .with(
                Setting::DpiStageCount,
                Input::range(count.into(), 1..=STAGES as u32, 1, Unit::Level),
            )
            .with(
                Setting::LiftOff,
                Input::choice(height, &Choice::list(sensor.heights(glass))),
            )
            .with(
                Setting::AngleSnapping,
                Input::Toggle(report[offset::SNAPPING] != 0),
            )
            .with(
                Setting::MotionSync,
                Input::Toggle(report[offset::MOTION_SYNC] != 0),
            );
        let smoothing = report[offset::SMOOTHING];
        if matches!(sensor, Sensor::Second | Sensor::El1) {
            let angle = report[128] as i8;
            if angle != i8::MIN {
                settings = settings.with(
                    Setting::SensorAngle,
                    Input::range(
                        (i16::from(angle) + 127) as u32,
                        0..=254,
                        1,
                        Unit::Degrees { zero: 127 },
                    ),
                );
            }
            if report[129] <= 1 {
                settings = settings.with(Setting::MaxSensorFps, Input::Toggle(report[129] != 0));
            }
        }
        if sensor == Sensor::El1 {
            let timing = Choice::list(&[
                (0, t!("aim.default")),
                (1, t!("aim.medium_time")),
                (2, t!("aim.force_off")),
                (3, t!("aim.short_time")),
            ]);
            settings = settings.with(
                Setting::CpiDownshift,
                Input::choice(((smoothing >> 2) & 3).into(), &timing),
            );
            let modes = Choice::list(&[
                (0, t!("aim.off")),
                (1, t!("aim.on")),
                (2, t!("aim.force_off")),
            ]);
            settings = settings.with(
                Setting::RippleControl,
                Input::choice((smoothing & 3).into(), &modes),
            );
        } else if smoothing <= 1 {
            settings = settings.with(Setting::RippleControl, Input::Toggle(smoothing == 1));
        }
        let step = match sensor {
            Sensor::El1 => 1,
            Sensor::Second => 10,
            _ => DPI_STEP,
        };
        for (index, number) in (0..STAGES).zip(1..) {
            let start = offset::STAGES + index * STAGE;
            let dpi = |at: usize| {
                mouse::dpi(
                    u16::from_le_bytes([report[at], report[at + 1]]).into(),
                    sensor.dpi(),
                    step,
                )
            };
            settings = settings
                .with(Setting::DpiStage(number), dpi(start + 1))
                .with(Setting::DpiStageVertical(number), dpi(start + 3));
            if report[start] == 0 {
                settings.linked_axes.push(number);
            }
        }
        // W trybie do szklanych podkładek częstotliwość wybiera sama mysz.
        if !glass {
            let hertz = FASTEST / u32::from(report[offset::RATE]);
            settings = settings.with(Setting::PollingRate, mouse::polling_rate(hertz, FASTEST));
        }
        // Większe liczby oznaczają szybki tryb przełącznika zamiast czasu.
        let filters: [u8; FILTERED] = std::array::from_fn(|index| report[button(index) + FILTER]);
        if filters[0] <= LONGEST_DEBOUNCE && filters.iter().all(|time| *time == filters[0]) {
            let longest = LONGEST_DEBOUNCE.into();
            let time = Input::range(filters[0].into(), 0..=longest, 1, Unit::Milliseconds);
            settings = settings.with(Setting::Debounce, time);
        }
        let actions = action::list();
        for (name, record) in BUTTONS {
            let current = action::read(&report[button(record)..]);
            settings = settings.with(Setting::Button(name), Input::choice(current, &actions));
        }
        if sensor == Sensor::First {
            settings.notice = Some(t!("aim.notice.motion_sync"));
        }
        settings
    }

    fn apply(&self, report: &mut Report, before: &Settings, after: &Settings) -> Result<(), Error> {
        for setting in super::verified_edits(&self.describe(report), before, after)? {
            let number = after.number(setting).unwrap_or_default();
            match setting {
                Setting::DpiStageCount => report[offset::STAGE_COUNT] = number as u8,
                Setting::DpiStage(stage) | Setting::DpiStageVertical(stage) => {
                    let at = offset::STAGES + STAGE * (usize::from(stage) - 1);
                    let start = at
                        + if matches!(setting, Setting::DpiStageVertical(_)) {
                            3
                        } else {
                            1
                        };
                    report[start..start + 2].copy_from_slice(&(number as u16).to_le_bytes());
                    report[at] = u8::from(report[at + 1..at + 3] != report[at + 3..at + 5]);
                }
                Setting::SensorAngle => report[128] = (number as i16 - 127) as i8 as u8,
                Setting::MaxSensorFps => report[129] = u8::from(after.is_on(setting) == Some(true)),
                Setting::CpiDownshift => {
                    report[offset::SMOOTHING] =
                        (report[offset::SMOOTHING] & !0x0c) | (number as u8) << 2
                }
                Setting::RippleControl if self.0 == Sensor::El1 => {
                    report[offset::SMOOTHING] = (report[offset::SMOOTHING] & !3) | number as u8;
                }
                Setting::RippleControl => {
                    report[offset::SMOOTHING] = u8::from(after.is_on(setting) == Some(true))
                }
                Setting::LiftOff => report[offset::LIFT_OFF] = number as u8,
                Setting::AngleSnapping => {
                    report[offset::SNAPPING] = (after.is_on(setting) == Some(true)).into();
                }
                Setting::MotionSync => {
                    report[offset::MOTION_SYNC] = (after.is_on(setting) == Some(true)).into();
                }
                Setting::PollingRate => {
                    let divider = FASTEST.checked_div(number).ok_or(Error::UnexpectedReply)?;
                    report[offset::RATE] = divider as u8;
                    if number == FASTEST && self.0 == Sensor::First {
                        report[offset::MOTION_SYNC] = 0;
                    }
                }
                Setting::Debounce => {
                    for record in 0..FILTERED {
                        report[button(record) + FILTER] = number as u8;
                    }
                }
                Setting::Button(name) => {
                    let mut places = BUTTONS.iter();
                    let place = places.find(|(other, _)| *other == name);
                    let &(_, record) = place.ok_or(Error::UnexpectedReply)?;
                    action::write(number, &mut report[button(record)..]);
                }
                _ => {}
            }
        }
        Ok(())
    }
}

impl Family for Endgame {
    fn place(&self) -> Place {
        Place {
            interface: None,
            usages: USAGES,
        }
    }

    fn read(&self, port: &mut dyn Port) -> Result<Settings, Error> {
        load(port).map(|report| self.describe(&report))
    }

    /// W pierwszej serii Motion Sync i 8000 Hz się wykluczają. Wygrywa to,
    /// co użytkownik zmienił ostatnio.
    fn reshape(&self, changed: Setting, mut draft: Settings) -> Settings {
        let both = draft.number(Setting::PollingRate) == Some(FASTEST)
            && draft.is_on(Setting::MotionSync) == Some(true);
        if self.0 == Sensor::First && both {
            match changed {
                Setting::PollingRate => draft.set(Setting::MotionSync, Value::Toggle(false)),
                Setting::MotionSync => draft.set(Setting::PollingRate, Value::Number(FASTEST / 2)),
                _ => false,
            };
        }
        draft
    }

    fn write(&self, port: &mut dyn Port, before: &Settings, after: &Settings) -> Result<(), Error> {
        let old = load(port)?;
        let mut new = old;
        self.apply(&mut new, before, after)?;
        if new == old {
            return Ok(());
        }
        store(port, &new)
    }
}

#[cfg(test)]
mod tests {
    use super::super::change;
    use super::*;

    struct FakeMouse {
        config: Report,
        busy: usize,
        stores: usize,
        rejects: bool,
        /// Tyle bajtów ma każda odpowiedź.
        length: usize,
    }

    impl FakeMouse {
        fn new() -> Self {
            let mut config = [0xaa; SIZE];
            config[..2].copy_from_slice(&[CONFIG, DONE]);
            config[offset::RATE] = 8;
            config[offset::LIFT_OFF] = 1;
            config[offset::SNAPPING] = 0;
            config[offset::MOTION_SYNC] = 1;
            config[offset::STAGE_COUNT] = 4;
            for (index, dpi) in [400u16, 800, 1600, 3200].into_iter().enumerate() {
                let [low, high] = dpi.to_le_bytes();
                let at = offset::STAGES + STAGE * index;
                config[at..at + STAGE].copy_from_slice(&[0, low, high, low, high]);
            }
            // Fabryczne przypisania w kolejności z pamięci.
            let factory = [
                (0, 0x01),
                (0, 0x02),
                (0, 0x04),
                (0, 0x08),
                (0, 0x10),
                (9, 0xf1),
                (1, 0x01),
                (1, 0xff),
            ];
            for (record, (kind, parameter)) in factory.into_iter().enumerate() {
                let at = button(record);
                config[at..at + BUTTON].copy_from_slice(&[kind, parameter, 0, 0, 0, 0, 8]);
            }
            config[offset::GLASS] = 0;
            Self {
                config,
                busy: 0,
                stores: 0,
                rejects: false,
                length: SIZE,
            }
        }
    }

    impl Port for FakeMouse {
        fn send_feature(&mut self, report: &[u8]) -> Result<(), Error> {
            self.busy = 1;
            match (report[0], report[1], report.len()) {
                (COMMAND, 0x12, COMMAND_SIZE) => {}
                (CONFIG, 0x11, SIZE) => {
                    self.stores += 1;
                    self.config[2..].copy_from_slice(&report[2..]);
                }
                other => panic!("niedozwolony raport {other:x?}"),
            }
            Ok(())
        }

        fn feature(&mut self, id: u8, length: usize) -> Result<Vec<u8>, Error> {
            assert_eq!(length, SIZE);
            let mut reply = self.config.to_vec();
            reply[0] = id;
            if self.busy > 0 {
                self.busy -= 1;
                reply[1] = BUSY;
            } else if self.rejects && id == COMMAND {
                reply[1] = 0x07;
            }
            reply.truncate(self.length);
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
    fn the_whole_report_is_described() {
        let settings = Endgame(Sensor::Second).read(&mut FakeMouse::new()).unwrap();
        let number = |setting| settings.number(setting);
        assert_eq!(number(Setting::PollingRate), Some(1000));
        assert_eq!(number(Setting::DpiStage(4)), Some(3200));
        assert_eq!(number(Setting::Debounce), Some(8));
        assert_eq!(number(Setting::Button(MouseButton::Left)), None);
        assert_eq!(
            number(Setting::Button(MouseButton::WheelDown)),
            Some(0x01ff_0000)
        );
        assert_eq!(settings.notice, None);
    }

    #[test]
    fn el1_uses_register_heights_and_preserves_filter_timers_and_split_axes() {
        let mut mouse = FakeMouse::new();
        mouse.config[offset::GLASS] = 1;
        mouse.config[offset::LIFT_OFF] = 0xc2;
        mouse.config[offset::SMOOTHING] = 0xbc;
        mouse.config[offset::STAGES] = 1;
        let edits = [
            (Setting::LiftOff, Value::Number(0xd9)),
            (Setting::DpiStage(1), Value::Number(39991)),
            (Setting::RippleControl, Value::Number(2)),
        ];
        let now = change(&Endgame(Sensor::El1), &mut mouse, &edits).unwrap();
        assert_eq!(mouse.config[offset::SMOOTHING], 0xbe);
        assert_eq!(now.number(Setting::PollingRate), Some(1000));
        assert_eq!(now.number(Setting::DpiStageVertical(1)), Some(400));
        assert_eq!(now.number(Setting::LiftOff), Some(0xd9));
    }

    #[test]
    fn one_store_changes_only_the_chosen_bytes() {
        let mut mouse = FakeMouse::new();
        let old = mouse.config;
        let changes = [
            (Setting::DpiStage(2), Value::Number(26_000)),
            (Setting::PollingRate, Value::Number(8000)),
            (
                Setting::Button(MouseButton::Dpi),
                // Caps Lock.
                Value::Number(0x0200_3900),
            ),
        ];
        change(&Endgame(Sensor::First), &mut mouse, &changes).unwrap();
        assert_eq!(mouse.stores, 1);
        assert_eq!(mouse.config[56..61], [0, 0x90, 0x65, 0x90, 0x65]);
        assert_eq!(
            mouse.config[button(5)..][..BUTTON],
            [2, 0, 0x39, 0, 0, 0, 8]
        );
        assert_eq!(mouse.config[offset::RATE], 1);
        // Pierwsza seria nie łączy 8000 Hz z Motion Sync.
        assert_eq!(mouse.config[offset::MOTION_SYNC], 0);
        let changed = (0..SIZE).filter(|at| old[*at] != mouse.config[*at]);
        for at in changed {
            let allowed = [21..22, 28..29, 56..61, 106..112];
            assert!(allowed.iter().any(|range| range.contains(&at)), "{at}");
        }
    }

    #[test]
    fn motion_sync_and_the_fastest_rate_exclude_each_other_in_the_first_series() {
        let mut mouse = FakeMouse::new();
        mouse.config[offset::RATE] = 1;
        mouse.config[offset::MOTION_SYNC] = 0;
        let changes = [(Setting::MotionSync, Value::Toggle(true))];
        let first = change(&Endgame(Sensor::First), &mut mouse, &changes).unwrap();
        assert_eq!(first.number(Setting::PollingRate), Some(4000));
        assert_eq!(mouse.config[offset::MOTION_SYNC], 1);

        mouse.config[offset::RATE] = 1;
        mouse.config[offset::MOTION_SYNC] = 0;
        let second = change(&Endgame(Sensor::Second), &mut mouse, &changes).unwrap();
        assert_eq!(second.number(Setting::PollingRate), Some(8000));
    }

    #[test]
    fn nothing_is_stored_without_a_change_and_a_refusal_is_reported() {
        let mut mouse = FakeMouse::new();
        change(&Endgame(Sensor::Second), &mut mouse, &[]).unwrap();
        assert_eq!(mouse.stores, 0);
        mouse.rejects = true;
        let snapping = [(Setting::AngleSnapping, Value::Toggle(true))];
        let refused = change(&Endgame(Sensor::Second), &mut mouse, &snapping);
        assert_eq!(refused.unwrap_err(), Error::NotConfirmed);
    }

    #[test]
    fn glass_mode_has_its_own_heights_and_no_rate() {
        let mut mouse = FakeMouse::new();
        mouse.config[offset::GLASS] = 1;
        let settings = Endgame(Sensor::Second).read(&mut mouse).unwrap();
        assert_eq!(settings.number(Setting::PollingRate), None);
        let mut draft = settings.clone();
        assert!(!draft.set(Setting::LiftOff, Value::Number(5)));
    }

    #[test]
    fn fast_switches_and_a_broken_report_are_not_disguised() {
        let mut mouse = FakeMouse::new();
        mouse.config[button(0) + FILTER] = 0xf0;
        let settings = Endgame(Sensor::Second).read(&mut mouse).unwrap();
        assert_eq!(settings.number(Setting::Debounce), None);
        mouse.config[offset::STAGE_COUNT] = 9;
        let broken = Endgame(Sensor::Second).read(&mut mouse);
        assert_eq!(broken.unwrap_err(), Error::UnexpectedReply);
    }

    #[test]
    fn a_cut_report_is_never_padded_and_stored() {
        let mut mouse = FakeMouse::new();
        let before = Endgame(Sensor::Second).read(&mut mouse).unwrap();
        let mut after = before.clone();
        assert!(after.set(Setting::AngleSnapping, Value::Toggle(true)));
        for length in [0, 131, SIZE - 1] {
            mouse.length = length;
            let family = Endgame(Sensor::Second);
            let read = family.read(&mut mouse);
            assert_eq!(read.unwrap_err(), Error::UnexpectedReply);
            let write = family.write(&mut mouse, &before, &after);
            assert_eq!(write, Err(Error::UnexpectedReply));
        }
        assert_eq!(mouse.stores, 0);
    }

    /// Przywracanie ustawień, odczyt wersji i aktualizacja.
    #[test]
    fn forbidden_commands_do_not_exist() {
        for command in [Command::Store, Command::Load] {
            match command {
                Command::Store | Command::Load => {}
            }
            assert!(![0x02, 0x13].contains(&(command as u8)));
        }
    }
}
