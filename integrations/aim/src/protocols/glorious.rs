//! Myszy Glorious. Przewodowe na układzie SinoWealth trzymają ustawienia
//! w jednym bloku, który zapisuje się w całości. O bezprzewodowych wiadomo,
//! jak pytać o baterię. Opis bajtów i źródła: docs/protocols/glorious.md.

use std::time::Duration;

use ngine_core::{
    device::{Battery, Error, Input, Setting, Settings, Unit},
    protocols::{
        mouse,
        reports::{Place, Port},
    },
};

use super::{Family, sheet};

/// Mysz przewodowa i jedyna wersja oprogramowania, której blok ktoś opisał.
pub struct Wired {
    pub firmware: &'static [u8; 4],
}

/// Jedyne polecenia, jakie wysyła program. Mysz zna też przełączanie profili
/// i tryb aktualizacji, z którego wychodzi dopiero po odłączeniu. Celowo ich
/// tu nie ma.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Command {
    Firmware = 0x01,
    Config = 0x11,
}

const COMMAND: u8 = 0x05;
const COMMAND_SIZE: usize = 6;
/// Blok ma jeden z tych numerów, zależnie od myszy.
const BLOCKS: [u8; 2] = [0x04, 0x06];
const REPORT: usize = 520;
/// Windows oddaje cały raport zamiast bloku. Obie obsługiwane myszy mają
/// wtedy blok tej długości.
const USUAL_LENGTH: usize = 131;
const LENGTHS: std::ops::RangeInclusive<usize> = 123..=167;

/// Zaraz po zapisie mysz oddaje blok, w którym brakuje końca.
const SETTLE: Duration = Duration::from_millis(100);
const ATTEMPTS: usize = 5;

mod offset {
    /// Przy zapisie długość bloku bez ośmiu bajtów, przy odczycie zero.
    pub const LENGTH: usize = 3;
    pub const SENSOR: usize = 9;
    pub const RATE: usize = 10;
    pub const STAGES: usize = 11;
    pub const DISABLED: usize = 12;
    pub const DPI: usize = 13;
    /// Od tego miejsca niepełny odczyt ma same zera.
    pub const TAIL: usize = 0x2c;
}

const LOW: u8 = 0x0f;
const SEPARATE_AXES: u8 = 0x80;
const DPI_STEP: u32 = 100;
const RATES: [(u32, u8); 4] = [(125, 1), (250, 2), (500, 3), (1000, 4)];

#[derive(Clone, Copy)]
struct Sensor {
    highest: u32,
    /// Czy bajt liczy kroki od zera.
    from_zero: bool,
}

/// `None` oznacza czujnik, którego nikt nie opisał. Takiej myszy nie czytamy.
fn sensor(code: u8) -> Option<Sensor> {
    let (highest, from_zero) = match code {
        0x06 => (12_000, true),
        0x08 => (7200, false),
        0x0e => (10_200, true),
        0x0f => (16_000, false),
        _ => return None,
    };
    Some(Sensor { highest, from_zero })
}

impl Sensor {
    fn dpi(self, byte: u8) -> u32 {
        (u32::from(byte) + u32::from(self.from_zero)) * DPI_STEP
    }

    fn byte(self, dpi: u32) -> Option<u8> {
        let steps = (dpi / DPI_STEP).checked_sub(self.from_zero.into())?;
        steps.try_into().ok()
    }
}

/// Blok razem z numerem raportu, bez dopełnienia.
#[derive(Clone, Debug, PartialEq, Eq)]
struct Block(Vec<u8>);

impl Block {
    fn new(mut report: Vec<u8>) -> Option<Self> {
        if report.len() == REPORT {
            report.truncate(USUAL_LENGTH);
        }
        let whole = LENGTHS.contains(&report.len())
            && report[1] == Command::Config as u8
            && report[offset::TAIL..].iter().any(|byte| *byte != 0);
        if !whole {
            return None;
        }
        report[offset::LENGTH] = 0;
        Some(Self(report))
    }

    /// Miejsca włączonych poziomów. Puste, gdy bajty sobie przeczą.
    fn slots(&self) -> Vec<usize> {
        let slots = (0..8).filter(|slot| self.0[offset::DISABLED] & 1 << slot == 0);
        let slots: Vec<_> = slots.collect();
        let count = usize::from(self.0[offset::STAGES] & LOW);
        if slots.len() == count {
            slots
        } else {
            Vec::new()
        }
    }

    fn describe(&self, sensor: Sensor) -> Settings {
        let bytes = &self.0;
        let slots = self.slots();
        let mut settings = sheet(None);
        settings.dpi_slots.clone_from(&slots);
        let active = u32::from(bytes[offset::STAGES] >> 4);
        let count = slots.len() as u32;
        if (1..=count).contains(&active) {
            let input = Input::range(active, 1..=count, 1, Unit::Level);
            settings = settings.with(Setting::ActiveDpiStage, input);
        }
        // Przy osobnych osiach poziom zajmuje dwa bajty zamiast jednego.
        if bytes[offset::RATE] & SEPARATE_AXES == 0 {
            for (number, slot) in (1..).zip(slots) {
                let dpi = sensor.dpi(bytes[offset::DPI + slot]);
                let input = mouse::dpi(dpi, DPI_STEP..=sensor.highest, DPI_STEP);
                settings = settings.with(Setting::DpiStage(number), input);
            }
        }
        if let Some(hertz) = mouse::rate_from_code(&RATES, bytes[offset::RATE] & LOW) {
            settings = settings.with(Setting::PollingRate, mouse::polling_rate(hertz, 1000));
        }
        settings
    }

    fn apply(&mut self, sensor: Sensor, before: &Settings, after: &Settings) -> Result<(), Error> {
        let slots = self.slots();
        for setting in after.changed_from(before) {
            if matches!(setting, Setting::ActiveDpiStage | Setting::DpiStage(_))
                && (slots.is_empty()
                    || slots != before.dpi_slots
                    || matches!(setting, Setting::DpiStage(_))
                        && self.0[offset::RATE] & SEPARATE_AXES != 0)
            {
                return Err(Error::ChangedMeanwhile);
            }
            let number = after.number(setting).unwrap_or_default();
            match setting {
                Setting::ActiveDpiStage => {
                    let byte = &mut self.0[offset::STAGES];
                    *byte = *byte & LOW | (number as u8) << 4;
                }
                Setting::DpiStage(stage) => {
                    let slot = slots.get(usize::from(stage) - 1);
                    let slot = slot.ok_or(Error::ChangedMeanwhile)?;
                    let byte = sensor.byte(number).ok_or(Error::UnexpectedReply)?;
                    self.0[offset::DPI + slot] = byte;
                }
                Setting::PollingRate => {
                    let code = mouse::rate_code(&RATES, number).ok_or(Error::UnexpectedReply)?;
                    let byte = &mut self.0[offset::RATE];
                    *byte = *byte & !LOW | code;
                }
                _ => {}
            }
        }
        Ok(())
    }

    fn request(&self) -> Vec<u8> {
        let mut report = self.0.clone();
        report[offset::LENGTH] = (self.0.len() - 8) as u8;
        report.resize(REPORT, 0);
        report
    }
}

fn ask(port: &mut dyn Port, command: Command) -> Result<(), Error> {
    let mut request = [0; COMMAND_SIZE];
    request[..2].copy_from_slice(&[COMMAND, command as u8]);
    port.send_feature(&request)
}

impl Wired {
    fn load(&self, port: &mut dyn Port) -> Result<(Block, Sensor), Error> {
        ask(port, Command::Firmware)?;
        let version = port.feature(COMMAND, COMMAND_SIZE)?;
        if version.get(1..)
            != Some(
                [&[Command::Firmware as u8], &self.firmware[..]]
                    .concat()
                    .as_slice(),
            )
        {
            return Err(Error::OtherModel);
        }
        for _ in 0..ATTEMPTS {
            for id in BLOCKS {
                ask(port, Command::Config)?;
                let Ok(report) = port.feature(id, REPORT) else {
                    continue;
                };
                if let Some(block) = Block::new(report) {
                    if self.firmware == b"1009" && block.0[offset::SENSOR] != 0x06 {
                        // Eternal: we only have documentation for the PMW3360.
                        return Err(Error::OtherModel);
                    }
                    let sensor = sensor(block.0[offset::SENSOR]).ok_or(Error::OtherModel)?;
                    return Ok((block, sensor));
                }
            }
            port.pause(SETTLE);
        }
        Err(Error::UnexpectedReply)
    }
}

impl Family for Wired {
    fn place(&self) -> Place {
        Place {
            interface: None,
            usages: &[(0xff00, None)],
        }
    }

    fn read(&self, port: &mut dyn Port) -> Result<Settings, Error> {
        let (block, sensor) = self.load(port)?;
        Ok(block.describe(sensor))
    }

    fn battery(&self, _: &mut dyn Port) -> Result<Option<Battery>, Error> {
        Ok(None)
    }

    fn write(&self, port: &mut dyn Port, before: &Settings, after: &Settings) -> Result<(), Error> {
        let (old, sensor) = self.load(port)?;
        let mut new = old.clone();
        new.apply(sensor, before, after)?;
        if new == old {
            return Ok(());
        }
        port.send_feature(&new.request())?;
        for _ in 0..ATTEMPTS {
            port.pause(SETTLE);
            if self.load(port).is_ok_and(|(saved, _)| saved == new) {
                return Ok(());
            }
        }
        Err(Error::NotConfirmed)
    }
}

/// Bateria myszy bezprzewodowych, na kablu i przez odbiornik.
pub struct Wireless;

impl Wireless {
    const SIZE: usize = 65;
    const BATTERY: u8 = 0x83;
    const DELAY: Duration = Duration::from_millis(60);
}

impl Family for Wireless {
    fn place(&self) -> Place {
        Place {
            interface: Some(2),
            // Strona zależy od wersji oprogramowania.
            usages: &[(0xff01, None), (0xff00, None), (0xffff, None)],
        }
    }

    fn read(&self, port: &mut dyn Port) -> Result<Settings, Error> {
        let mut request = [0; Self::SIZE];
        request[3..7].copy_from_slice(&[0x02, 0x02, 0, Self::BATTERY]);
        port.send_feature(&request)?;
        for _ in 0..ATTEMPTS {
            port.pause(Self::DELAY);
            let reply = port.feature(0, Self::SIZE)?;
            // Inny rejestr to spóźniona odpowiedź na cudze pytanie.
            let &[
                _,
                state,
                _,
                _,
                _,
                _,
                Self::BATTERY,
                charging,
                percent @ 0..=100,
                ..,
            ] = reply.as_slice()
            else {
                continue;
            };
            return match state {
                0xa1 => Ok(sheet(Some(Battery {
                    percent,
                    charging: Some(charging == 1),
                }))),
                0xa0 | 0xa4 => Err(Error::Asleep),
                _ => Err(Error::UnexpectedReply),
            };
        }
        Err(Error::UnexpectedReply)
    }
}

#[cfg(test)]
mod tests {
    use super::{super::change, *};
    use ngine_core::device::Value;

    const MODEL_O: Wired = Wired { firmware: b"V103" };

    struct FakeMouse {
        block: Vec<u8>,
        /// Windows oddaje cały raport.
        pads: bool,
        id: u8,
        version: [u8; 4],
        command: u8,
        /// Tyle odczytów po zapisie nie ma końca bloku.
        incomplete: usize,
        stores: Vec<Vec<u8>>,
    }

    impl FakeMouse {
        fn new() -> Self {
            let mut block = vec![0x11; USUAL_LENGTH];
            block[..4].copy_from_slice(&[4, 0x11, 0, 0]);
            block[offset::SENSOR] = 0x06;
            block[offset::RATE] = 4;
            // Pięć włączonych poziomów, drugi w użyciu.
            block[offset::STAGES] = 0x25;
            block[offset::DISABLED] = 0xe0;
            block[offset::DPI..offset::DPI + 8].copy_from_slice(&[3, 7, 15, 31, 63, 0, 0, 0]);
            Self {
                block,
                pads: false,
                id: 4,
                version: *b"V103",
                command: 0,
                incomplete: 0,
                stores: Vec::new(),
            }
        }
    }

    impl Port for FakeMouse {
        fn send_feature(&mut self, report: &[u8]) -> Result<(), Error> {
            match (report[0], report[1], report.len()) {
                (COMMAND, command @ (0x01 | 0x11), COMMAND_SIZE) => self.command = command,
                (id, 0x11, REPORT) if id == self.id => {
                    assert_eq!(usize::from(report[3]), self.block.len() - 8);
                    assert!(report[self.block.len()..].iter().all(|byte| *byte == 0));
                    self.stores.push(report.to_vec());
                    let length = self.block.len();
                    self.block.copy_from_slice(&report[..length]);
                    self.block[3] = 0;
                    self.incomplete = 2;
                }
                other => panic!("niedozwolony raport {other:x?}"),
            }
            Ok(())
        }

        fn feature(&mut self, id: u8, _: usize) -> Result<Vec<u8>, Error> {
            if id == COMMAND {
                assert_eq!(self.command, 0x01);
                return Ok([&[COMMAND, 0x01], &self.version[..]].concat());
            }
            if id != self.id {
                return Err(Error::Unavailable);
            }
            assert_eq!(self.command, 0x11);
            let mut reply = self.block.clone();
            if self.incomplete > 0 {
                self.incomplete -= 1;
                reply[offset::TAIL..].fill(0);
            }
            if self.pads {
                reply.resize(REPORT, 0);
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
    fn a_changed_axis_layout_or_slot_map_blocks_a_stale_dpi_edit_before_store() {
        for split in [true, false] {
            let mut mouse = FakeMouse::new();
            let before = MODEL_O.read(&mut mouse).unwrap();
            let mut draft = before.clone();
            assert!(draft.set(Setting::DpiStage(2), Value::Number(1200)));
            if split {
                mouse.block[offset::RATE] |= SEPARATE_AXES;
            } else {
                mouse.block[offset::DISABLED] = 0xc1;
            }
            let bytes = mouse.block.clone();
            let saved = super::super::save(&MODEL_O, &mut mouse, &before, &draft);
            assert_eq!(saved, Err(Error::ChangedMeanwhile));
            assert_eq!(mouse.block, bytes);
            assert!(mouse.stores.is_empty());
            let mut rate = before.clone();
            assert!(rate.set(Setting::PollingRate, Value::Number(500)));
            super::super::save(&MODEL_O, &mut mouse, &before, &rate).unwrap();
            assert_eq!(mouse.stores.len(), 1);
            assert_eq!(
                mouse.block[offset::DPI..offset::DPI + 8],
                bytes[offset::DPI..offset::DPI + 8]
            );
        }
    }

    #[test]
    fn eternal_requires_both_firmware_and_sensor_and_preserves_unedited_bytes() {
        let driver = Wired { firmware: b"1009" };
        let mut mouse = FakeMouse::new();
        assert!(driver.read(&mut mouse).is_err());
        mouse.version = *b"1009";
        mouse.block[offset::SENSOR] = 0x03;
        assert!(driver.read(&mut mouse).is_err());
        mouse.block[offset::SENSOR] = 0x06;
        let before = driver.read(&mut mouse).unwrap();
        let mut draft = before.clone();
        assert!(draft.set(Setting::DpiStage(2), Value::Number(1200)));
        let mut expected = mouse.block.clone();
        expected[offset::DPI + 1] = 11;
        super::super::save(&driver, &mut mouse, &before, &draft).unwrap();
        assert_eq!(mouse.block, expected);
    }

    #[test]
    fn enabled_levels_are_described() {
        let settings = MODEL_O.read(&mut FakeMouse::new()).unwrap();
        let number = |setting| settings.number(setting);
        assert_eq!(number(Setting::ActiveDpiStage), Some(2));
        assert_eq!(number(Setting::DpiStage(1)), Some(400));
        assert_eq!(number(Setting::DpiStage(5)), Some(6400));
        assert_eq!(number(Setting::DpiStage(6)), None);
        assert_eq!(number(Setting::PollingRate), Some(1000));
    }

    #[test]
    fn a_store_keeps_every_other_byte_and_waits_for_the_whole_block() {
        for (pads, id) in [(false, 4), (true, 4), (false, 6)] {
            let mut mouse = FakeMouse::new();
            (mouse.pads, mouse.id, mouse.block[0]) = (pads, id, id);
            // Trzeci poziom wyłączony, więc panel numeruje dalsze o jeden niżej.
            mouse.block[offset::STAGES] = 0x24;
            mouse.block[offset::DISABLED] = 0xe4;
            let mut expected = mouse.block.clone();
            let changes = [
                (Setting::ActiveDpiStage, Value::Number(4)),
                (Setting::DpiStage(3), Value::Number(12_000)),
                (Setting::PollingRate, Value::Number(500)),
            ];
            change(&MODEL_O, &mut mouse, &changes).unwrap();
            assert_eq!(mouse.stores.len(), 1);
            expected[offset::STAGES] = 0x44;
            expected[offset::DPI + 3] = 119;
            expected[offset::RATE] = 3;
            assert_eq!(mouse.block, expected);
        }
    }

    #[test]
    fn nothing_is_stored_without_a_change() {
        let mut mouse = FakeMouse::new();
        change(&MODEL_O, &mut mouse, &[]).unwrap();
        assert!(mouse.stores.is_empty());
    }

    #[test]
    fn an_undescribed_firmware_or_sensor_is_refused() {
        let mut mouse = FakeMouse::new();
        mouse.version = *b"V104";
        assert_eq!(MODEL_O.read(&mut mouse).unwrap_err(), Error::OtherModel);
        let mut mouse = FakeMouse::new();
        mouse.block[offset::SENSOR] = 0x18;
        assert_eq!(MODEL_O.read(&mut mouse).unwrap_err(), Error::OtherModel);
    }

    #[test]
    fn contradictory_or_split_levels_are_hidden() {
        let mut mouse = FakeMouse::new();
        mouse.block[offset::STAGES] = 0x23;
        let settings = MODEL_O.read(&mut mouse).unwrap();
        assert_eq!(settings.number(Setting::DpiStage(1)), None);
        assert_eq!(settings.number(Setting::PollingRate), Some(1000));
        let mut mouse = FakeMouse::new();
        mouse.block[offset::RATE] |= SEPARATE_AXES;
        let settings = MODEL_O.read(&mut mouse).unwrap();
        assert_eq!(settings.number(Setting::DpiStage(1)), None);
        assert_eq!(settings.number(Setting::ActiveDpiStage), Some(2));
    }

    #[test]
    fn sensitivity_survives_encoding() {
        for code in [0x06, 0x08, 0x0e, 0x0f] {
            let sensor = sensor(code).unwrap();
            for dpi in (DPI_STEP..=sensor.highest).step_by(100) {
                assert_eq!(sensor.dpi(sensor.byte(dpi).unwrap()), dpi);
            }
        }
    }

    /// Przełączanie profilu, przyciski, makra i tryb aktualizacji.
    #[test]
    fn forbidden_commands_do_not_exist() {
        for command in [Command::Firmware, Command::Config] {
            match command {
                Command::Firmware | Command::Config => {}
            }
            let forbidden = [0x02, 0x12, 0x21, 0x30, 0x75];
            assert!(!forbidden.contains(&(command as u8)));
        }
    }

    struct Receiver(Vec<[u8; 9]>);

    impl Port for Receiver {
        fn send_feature(&mut self, report: &[u8]) -> Result<(), Error> {
            assert_eq!(report.len(), 65);
            assert_eq!(report[..7], [0, 0, 0, 2, 2, 0, 0x83]);
            Ok(())
        }

        fn feature(&mut self, _: u8, _: usize) -> Result<Vec<u8>, Error> {
            let next = if self.0.len() > 1 {
                self.0.remove(0)
            } else {
                self.0[0]
            };
            Ok(next.to_vec())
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
    fn a_wireless_mouse_gives_its_battery_after_a_stale_reply() {
        let stale = [0, 0xa1, 0, 2, 2, 0, 0x81, 1, 2];
        let awake = [0, 0xa1, 0, 2, 2, 0, 0x83, 1, 77];
        let settings = Wireless.read(&mut Receiver(vec![stale, awake])).unwrap();
        assert_eq!(settings.battery_percent, Some(77));
        assert_eq!(settings.charging, Some(true));
        let asleep = [0, 0xa4, 0, 2, 2, 0, 0x83, 0, 77];
        let read = Wireless.read(&mut Receiver(vec![asleep]));
        assert_eq!(read.unwrap_err(), Error::Asleep);
        let read = Wireless.read(&mut Receiver(vec![stale]));
        assert_eq!(read.unwrap_err(), Error::UnexpectedReply);
    }
}
