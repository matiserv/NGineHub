//! Zircon 500 pierwszej wersji (248A:5B2E, 248A:5B2F, 331A:5024).
//! Mysz podaje tylko aktywny poziom, liczbę poziomów i baterię. Resztę
//! ustawień przyjmuje, ale nie pozwala ich odczytać.

use std::{
    sync::{Arc, LazyLock},
    time::Duration,
};

use ngine_core::{
    config::Rgb,
    device::{Choice, Error, Input, MouseButton, Origin, Setting, Settings, Storage, Unit},
    protocols::{
        effects::{Effect, Effects, Look, Paint, is_changed},
        mouse,
        reports::{Place, Port},
    },
    t,
};

use super::Family;

const REPORT: u8 = 0x0c;
const REPORT_SIZE: usize = 33;
const PAYLOAD: usize = 7;
const WRITE_DELAY: Duration = Duration::from_millis(60);
const REPLY_DELAY: Duration = Duration::from_millis(15);
/// Program producenta pyta dwa razy. Dajemy uśpionej myszy trochę więcej czasu.
const STATUS_ATTEMPTS: usize = 4;

/// Oznaczenia oprogramowania Zircona 500, przez kabel i przez odbiornik.
const TAGS: [&[u8]; 2] = [b"M147", b"M137"];
/// Dla tego czujnika znamy tabelę czułości.
const SENSOR: u8 = 0x25;

/// Pełna lista wysyłanych poleceń. Mysz zna też przywracanie ustawień
/// fabrycznych i makra. Celowo ich tu nie ma.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Command {
    Button = 0x04,
    Dpi = 0x05,
    DpiColours = 0x06,
    PollingRate = 0x07,
    Lighting = 0x08,
    LiftOff = 0x09,
    Debounce = 0x0a,
    Sleep = 0x0b,
    Status = 0x20,
}

/// Położenie pól w odpowiedzi na `Command::Status`, razem z numerem raportu.
mod field {
    pub const COMMAND: usize = 2;
    pub const LENGTH: usize = 6;
    pub const TAG: std::ops::Range<usize> = 8..12;
    pub const SENSOR: usize = 15;
    pub const STAGES: usize = 16;
    pub const BATTERY: usize = 18;
    pub const CHARGING: usize = 19;
}

const STAGES: u8 = 8;
const USUAL_DPI: [u32; STAGES as usize] = [400, 700, 1100, 1500, 2400, 2500, 2500, 2500];
const USUAL_COLOURS: [Rgb; STAGES as usize] = [
    Rgb(255, 0, 0),
    Rgb(0, 255, 0),
    Rgb(0, 0, 255),
    Rgb(255, 0, 255),
    Rgb(0, 255, 255),
    Rgb(255, 255, 0),
    Rgb(255, 255, 255),
    Rgb(255, 255, 255),
];
const RATES: [(u32, u8); 4] = [(125, 8), (250, 4), (500, 2), (1000, 1)];

/// Czułości czujnika. Kod w protokole to kolejny numer, liczony od 1.
static DPI: LazyLock<Vec<(u32, String)>> = LazyLock::new(|| {
    let even = (200..=5000).step_by(100);
    let high = [5500, 6000, 6400, 7000, 7500, 8000, 8500, 9000, 9500, 10_000];
    even.chain(high)
        .map(|dpi| (dpi, Unit::Dpi.format(dpi)))
        .collect()
});

fn dpi_choices() -> Arc<[Choice]> {
    DPI.iter()
        .map(|(value, label)| Choice {
            value: *value,
            label,
        })
        .collect()
}

fn dpi_code(dpi: u32) -> Result<u8, Error> {
    let place = DPI.iter().position(|(known, _)| *known == dpi);
    place
        .map(|index| index as u8 + 1)
        .ok_or(Error::UnexpectedReply)
}

const FLOW: u8 = 1;
const BREATHING: u8 = 2;
const STATIC: u8 = 3;

static EFFECTS: Effects = Effects {
    list: &[
        Effect::off(0, || t!("device.light.off")),
        Effect::still(STATIC, || t!("device.light.static")).painted(Paint::Chosen(1)),
        Effect::moving(FLOW, || t!("device.light.flow")).directed(&[
            (0, || t!("device.light.clockwise")),
            (1, || t!("device.light.counterclockwise")),
        ]),
        Effect::moving(BREATHING, || t!("device.light.breathing")).painted(Paint::Chosen(1)),
        Effect::moving(4, || t!("device.light.neon")),
        Effect::moving(5, || t!("device.light.snake")),
        Effect::still(6, || t!("device.light.static_colours")).painted(Paint::Chosen(7)),
        Effect::moving(7, || t!("device.light.flicker")).painted(Paint::Chosen(2)),
        Effect::moving(8, || t!("device.light.stars")),
        Effect::moving(9, || t!("device.light.waves")),
    ],
    brightness: 1..=4,
    speed: 1..=5,
};

/// Działanie przycisku to trzy bajty z protokołu.
const fn action(kind: u8, first: u8, second: u8) -> u32 {
    u32::from_be_bytes([kind, first, second, 0])
}

const RIGHT_CLICK: u32 = action(0x10, 0x02, 0);
const MIDDLE_CLICK: u32 = action(0x10, 0x04, 0);
const BACK: u32 = action(0x10, 0x08, 0);
const FORWARD: u32 = action(0x10, 0x10, 0);
const NEXT_DPI: u32 = action(0x40, 0x01, 0);

/// Przyciski, ich miejsca w protokole i zwykłe działanie. Lewego nie ma na
/// liście, bo nie wiemy, co teraz robi, a bez niego trudno cokolwiek cofnąć.
const BUTTONS: [(MouseButton, u8, u32); 5] = [
    (MouseButton::Right, 1, RIGHT_CLICK),
    (MouseButton::Middle, 2, MIDDLE_CLICK),
    (MouseButton::Back, 3, BACK),
    (MouseButton::Forward, 4, FORWARD),
    (MouseButton::Dpi, 5, NEXT_DPI),
];

fn actions() -> Arc<[Choice]> {
    let special = [
        (0, t!("device.key.disabled")),
        (action(0x10, 0x01, 0), t!("device.key.left_click")),
        (RIGHT_CLICK, t!("device.key.right_click")),
        (MIDDLE_CLICK, t!("device.key.middle_click")),
        (BACK, t!("device.mouse.back")),
        (FORWARD, t!("device.mouse.forward")),
        (NEXT_DPI, t!("device.mouse.next_dpi")),
        (action(0x40, 0x02, 0), t!("device.mouse.dpi_up")),
        (action(0x40, 0x03, 0), t!("device.mouse.dpi_down")),
        (action(0x80, 0xe9, 0), t!("device.key.volume_up")),
        (action(0x80, 0xea, 0), t!("device.key.volume_down")),
        (action(0x80, 0xe2, 0), t!("device.key.mute")),
        (action(0x80, 0xcd, 0), t!("device.key.play")),
        (action(0x80, 0xb5, 0), t!("device.key.next")),
        (action(0x80, 0xb6, 0), t!("device.key.previous")),
    ];
    let keys = mouse::keys().map(|(code, name)| (action(0x70, 0, code), name));
    let all: Vec<_> = special.into_iter().chain(keys).collect();
    Choice::list(&all)
}

fn frame(command: Command, sequence: u8, payload: &[u8]) -> [u8; REPORT_SIZE] {
    let mut report = [0; REPORT_SIZE];
    let writes = command != Command::Status;
    report[..PAYLOAD].copy_from_slice(&[
        REPORT,
        0x01,
        command as u8,
        0,
        sequence,
        writes.into(),
        payload.len() as u8,
    ]);
    report[PAYLOAD..PAYLOAD + payload.len()].copy_from_slice(payload);
    report
}

struct Status {
    active: u8,
    count: u8,
    battery: Option<u8>,
}

/// Czyta stan i przy okazji sprawdza, czy to na pewno Zircon 500.
fn status(port: &mut dyn Port) -> Result<Status, Error> {
    for attempt in 0..STATUS_ATTEMPTS {
        port.send_feature(&frame(Command::Status, attempt as u8, &[]))?;
        port.pause(REPLY_DELAY);
        let reply = port.feature(REPORT, REPORT_SIZE)?;
        if reply.len() <= field::CHARGING || reply[field::COMMAND] != Command::Status as u8 {
            return Err(Error::UnexpectedReply);
        }
        if reply[field::LENGTH] != 0 {
            return parse_status(&reply);
        }
    }
    Err(Error::Asleep)
}

fn parse_status(reply: &[u8]) -> Result<Status, Error> {
    const FULLY_CHARGED: u8 = 2;
    if !TAGS.contains(&&reply[field::TAG]) || reply[field::SENSOR] != SENSOR {
        return Err(Error::OtherModel);
    }
    let active = reply[field::STAGES] >> 4;
    let count = reply[field::STAGES] & 0x0f;
    if !(1..=STAGES).contains(&count) || !(1..=count).contains(&active) {
        return Err(Error::UnexpectedReply);
    }
    let battery = match reply[field::CHARGING] {
        FULLY_CHARGED => Some(100),
        _ => Some(reply[field::BATTERY]).filter(|level| (1..=100).contains(level)),
    };
    Ok(Status {
        active,
        count,
        battery,
    })
}

fn describe(status: &Status) -> Settings {
    let level = |value: u8| Input::range(value.into(), 1..=STAGES.into(), 1, Unit::Level);
    let mut settings = Settings::new(Storage::Device, Origin::Assumed)
        .with(Setting::ActiveDpiStage, level(status.active))
        .with(Setting::DpiStageCount, level(status.count))
        .with(Setting::PollingRate, mouse::polling_rate(1000, 1000))
        .with(Setting::LiftOff, mouse::lift_off(1))
        .with(
            Setting::Debounce,
            Input::range(12, 2..=20, 1, Unit::Milliseconds),
        )
        .with(
            Setting::SleepTime,
            Input::range(6, 1..=60, 1, Unit::MinutesOrOff),
        );
    settings.battery_percent = status.battery;
    settings.notice = Some(t!("genesis.notice.zircon_500"));
    let choices = dpi_choices();
    for ((dpi, colour), number) in USUAL_DPI.into_iter().zip(USUAL_COLOURS).zip(1..) {
        settings = settings
            .with(Setting::DpiStage(number), Input::choice(dpi, &choices))
            .with(Setting::DpiStageColour(number), Input::Colour(colour));
    }
    let actions = actions();
    for (button, _, usual) in BUTTONS {
        settings = settings.with(Setting::Button(button), Input::choice(usual, &actions));
    }
    EFFECTS.describe(settings, &EFFECTS.usual(STATIC))
}

/// Mysz przyjmuje wszystkie poziomy naraz.
fn dpi_payload(settings: &Settings) -> Result<Vec<u8>, Error> {
    let number = |setting| settings.number(setting).ok_or(Error::UnexpectedReply);
    let active = number(Setting::ActiveDpiStage)? as u8;
    let count = number(Setting::DpiStageCount)? as u8;
    let enabled = u8::MAX >> (STAGES - count);
    let mut payload = vec![active << 4 | count, enabled];
    for stage in 1..=STAGES {
        let code = dpi_code(number(Setting::DpiStage(stage))?)?;
        // Osobno dla osi poziomej i pionowej.
        payload.extend([code, code]);
    }
    Ok(payload)
}

fn colours_payload(settings: &Settings) -> Vec<u8> {
    (1..=STAGES)
        .map(|stage| settings.colour(Setting::DpiStageColour(stage)))
        .flat_map(|colour| {
            let Rgb(red, green, blue) = colour.unwrap_or_default();
            [red, green, blue]
        })
        .collect()
}

fn lighting_payload(look: &Look) -> Result<Vec<u8>, Error> {
    let effect = EFFECTS.find(look.effect).ok_or(Error::UnexpectedReply)?;
    let mut payload = vec![effect.code, (look.brightness << 4 | look.speed) as u8];
    match effect.code {
        FLOW => payload.push(look.direction),
        // Liczba kolorów, między którymi oddycha.
        BREATHING => payload.push(1),
        _ => {}
    }
    if let Paint::Chosen(count) = effect.paint {
        for Rgb(red, green, blue) in look.colours.into_iter().take(count.into()) {
            payload.extend([red, green, blue]);
        }
    }
    Ok(payload)
}

/// Układa polecenia przed wysłaniem pierwszego, żeby błąd nie zostawił myszy
/// z połową zmian.
fn commands(before: &Settings, after: &Settings) -> Result<Vec<(Command, Vec<u8>)>, Error> {
    let changes = after.changed_from(before);
    let mut commands = Vec::new();
    let any = |matches: fn(&Setting) -> bool| changes.iter().any(matches);
    if any(|setting| {
        matches!(
            setting,
            Setting::ActiveDpiStage | Setting::DpiStageCount | Setting::DpiStage(_)
        )
    }) {
        commands.push((Command::Dpi, dpi_payload(after)?));
    }
    if any(|setting| matches!(setting, Setting::DpiStageColour(_))) {
        commands.push((Command::DpiColours, colours_payload(after)));
    }
    if is_changed(&changes) {
        commands.push((Command::Lighting, lighting_payload(&EFFECTS.look(after))?));
    }
    for &setting in &changes {
        let number = after.number(setting).unwrap_or_default();
        let single = number as u8;
        match setting {
            Setting::PollingRate => {
                let code = mouse::rate_code(&RATES, number).ok_or(Error::UnexpectedReply)?;
                commands.push((Command::PollingRate, vec![code]));
            }
            Setting::LiftOff => commands.push((Command::LiftOff, vec![single, 0])),
            Setting::Debounce => commands.push((Command::Debounce, vec![single])),
            // Drugi bajt gasi światło podczas ruchu. Nie wiemy, jak jest ustawiony.
            Setting::SleepTime => commands.push((Command::Sleep, vec![single, 0])),
            Setting::Button(button) => {
                let place = BUTTONS.iter().find(|(other, ..)| *other == button);
                let (_, slot, _) = place.ok_or(Error::UnexpectedReply)?;
                let [kind, first, second, _] = number.to_be_bytes();
                commands.push((Command::Button, vec![*slot, kind, first, second]));
            }
            _ => {}
        }
    }
    Ok(commands)
}

pub struct Zircon500;

impl Family for Zircon500 {
    const PLACE: Place = Place {
        interface: Some(1),
        usages: &[(0xff00, Some(0x01))],
    };

    fn read(&self, port: &mut dyn Port) -> Result<Settings, Error> {
        Ok(describe(&status(port)?))
    }

    fn write(&self, port: &mut dyn Port, before: &Settings, after: &Settings) -> Result<(), Error> {
        status(port)?;
        for (sequence, (command, payload)) in (0..).zip(commands(before, after)?) {
            port.send_feature(&frame(command, sequence, &payload))?;
            port.pause(WRITE_DELAY);
        }
        Ok(())
    }

    fn reshape(&self, changed: Setting, draft: Settings) -> Settings {
        EFFECTS.reshape(changed, mouse::keep_active_stage(changed, draft))
    }

    fn reports(&self, setting: Setting) -> bool {
        matches!(setting, Setting::ActiveDpiStage | Setting::DpiStageCount)
    }
}

#[cfg(test)]
mod tests {
    use super::{super::save, *};
    use ngine_core::device::Value;

    struct FakeMouse {
        tag: [u8; 4],
        sensor: u8,
        stages: u8,
        silent_replies: usize,
        /// Zapisy bez numeru kolejnego i zer na końcu.
        writes: Vec<Vec<u8>>,
    }

    impl FakeMouse {
        fn new() -> Self {
            Self {
                tag: *b"M147",
                sensor: SENSOR,
                stages: 0x26,
                silent_replies: 1,
                writes: Vec::new(),
            }
        }
    }

    impl Port for FakeMouse {
        fn send_feature(&mut self, report: &[u8]) -> Result<(), Error> {
            assert_eq!(report.len(), REPORT_SIZE);
            assert_eq!((report[0], report[1], report[3]), (REPORT, 1, 0));
            if report[2] == 0x20 {
                assert_eq!(report[5..7], [0, 0]);
                return Ok(());
            }
            assert!((0x04..=0x0b).contains(&report[2]) && report[5] == 1);
            let end = PAYLOAD + usize::from(report[6]);
            assert!(report[end..].iter().all(|byte| *byte == 0));
            if report[2] == 0x05 {
                self.stages = report[PAYLOAD];
            }
            self.writes
                .push([&report[2..3], &report[PAYLOAD..end]].concat());
            Ok(())
        }

        fn feature(&mut self, id: u8, length: usize) -> Result<Vec<u8>, Error> {
            let mut reply = vec![0; length];
            reply[..3].copy_from_slice(&[id, 1, 0x20]);
            if self.silent_replies > 0 {
                self.silent_replies -= 1;
                return Ok(reply);
            }
            reply[6] = 0x0f;
            reply[8..12].copy_from_slice(&self.tag);
            reply[15] = self.sensor;
            reply[16] = self.stages;
            reply[18] = 64;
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
    fn only_reported_values_are_presented_as_known() {
        let settings = Zircon500.read(&mut FakeMouse::new()).unwrap();
        assert_eq!(settings.origin, Origin::Assumed);
        assert!(settings.notice.is_some());
        assert_eq!(settings.battery_percent, Some(64));
        assert_eq!(settings.number(Setting::ActiveDpiStage), Some(2));
        assert_eq!(settings.number(Setting::DpiStageCount), Some(6));
    }

    #[test]
    fn all_levels_travel_in_one_command() {
        let mut mouse = FakeMouse::new();
        let changes = [
            (Setting::DpiStage(1), Value::Number(10_000)),
            (Setting::DpiStage(2), Value::Number(200)),
            (Setting::DpiStageCount, Value::Number(3)),
        ];
        save(&Zircon500, &mut mouse, &changes).unwrap();
        let codes = [59, 59, 1, 1, 10, 10, 14, 14, 23, 23, 24, 24, 24, 24, 24, 24];
        let expected = [&[0x05, 0x23, 0x07], codes.as_slice()].concat();
        assert_eq!(mouse.writes, [expected]);
    }

    #[test]
    fn a_smaller_count_moves_the_active_level() {
        let mut mouse = FakeMouse::new();
        let change = (Setting::DpiStageCount, Value::Number(1));
        let saved = save(&Zircon500, &mut mouse, &[change]).unwrap();
        assert_eq!(saved.number(Setting::ActiveDpiStage), Some(1));
        assert_eq!(mouse.writes[0][1], 0x11);
    }

    #[test]
    fn single_settings_match_the_documented_packets() {
        let mut mouse = FakeMouse::new();
        let volume = Value::Number(action(0x80, 0xe9, 0));
        let changes = [
            (Setting::PollingRate, Value::Number(500)),
            (Setting::LiftOff, Value::Number(2)),
            (Setting::Debounce, Value::Number(4)),
            (Setting::SleepTime, Value::Number(10)),
            (Setting::Button(MouseButton::Forward), volume),
        ];
        save(&Zircon500, &mut mouse, &changes).unwrap();
        mouse.writes.sort();
        let expected: [&[u8]; 5] = [
            &[0x04, 4, 0x80, 0xe9, 0],
            &[0x07, 2],
            &[0x09, 2, 0],
            &[0x0a, 4],
            &[0x0b, 10, 0],
        ];
        assert_eq!(mouse.writes, expected);
    }

    #[test]
    fn effects_send_as_many_bytes_as_documented() {
        let length = |code: u8| lighting_payload(&EFFECTS.usual(code)).unwrap().len();
        let lengths = [2, 3, 6, 5, 2, 2, 23, 8, 2, 2];
        for (code, expected) in (0..).zip(lengths) {
            assert_eq!(length(code), expected, "efekt {code}");
        }
    }

    #[test]
    fn sister_mice_with_the_same_usb_number_receive_no_settings() {
        // Inphic IN9 oraz nieznany czujnik w znanej myszy.
        for (tag, sensor) in [(*b"M909", SENSOR), (*b"M147", 0x95)] {
            let mut mouse = FakeMouse::new();
            let settings = Zircon500.read(&mut mouse).unwrap();
            mouse.tag = tag;
            mouse.sensor = sensor;
            let mut after = settings.clone();
            assert!(after.set(Setting::Debounce, Value::Number(5)));
            let result = Zircon500.write(&mut mouse, &settings, &after);
            assert_eq!(result.unwrap_err(), Error::OtherModel);
            assert!(mouse.writes.is_empty());
        }
    }

    #[test]
    fn nothing_is_written_without_a_change_or_to_a_sleeping_mouse() {
        let mut mouse = FakeMouse::new();
        save(&Zircon500, &mut mouse, &[]).unwrap();
        assert!(mouse.writes.is_empty());
        mouse.silent_replies = STATUS_ATTEMPTS;
        assert_eq!(Zircon500.read(&mut mouse).err(), Some(Error::Asleep));
    }

    #[test]
    fn factory_reset_and_macros_do_not_exist() {
        use Command::*;
        let sent = [
            Button,
            Dpi,
            DpiColours,
            PollingRate,
            Lighting,
            LiftOff,
            Debounce,
            Sleep,
            Status,
        ];
        for command in sent {
            // Nowy wariant wymusi świadome uzupełnienie tej listy.
            match command {
                Button | Dpi | DpiColours | PollingRate | Lighting | LiftOff | Debounce | Sleep
                | Status => {}
            }
            assert!(![0x0e, 0x0f].contains(&(command as u8)));
        }
    }
}
