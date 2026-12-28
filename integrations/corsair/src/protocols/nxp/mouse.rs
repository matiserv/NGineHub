//! Ustawienia czujnika. Profile trwałe i bieżące opisuje docs/usb-corsair.md.

use std::time::Duration;

use ngine_core::{
    adapters::UsbInstance,
    config::Rgb,
    device::{Error, Input, Origin, Setting, Settings, Storage, Unit},
    protocols::mouse as shared,
};

use super::{
    Command, INTERVALS, PLACE, Report, Sensor, answers, ask, polling_rate, send, set_polling_rate,
};
use crate::protocols::{
    After, Family,
    port::{HidPort, Port, Usage},
};

const STAGES: u8 = 5;
const LOWEST_DPI: u32 = 100;
const DPI_STEP: u32 = 50;

pub struct Mouse {
    pub pid: u16,
    /// `None`, gdy źródła nie podają zakresu czujnika.
    pub highest_dpi: Option<u32>,
    pub notice: Option<fn() -> &'static str>,
}

/// Jeden poziom: rozdzielone osie, x, y i kolor wskaźnika.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct Stage {
    split: bool,
    x: u16,
    y: u16,
    colour: Rgb,
}

impl Stage {
    fn read(mouse: &Mouse, port: &mut dyn Port, number: u8) -> Result<Self, Error> {
        let reply = mouse.sensor(port, Sensor::Stage(number))?;
        // W tych dwóch modelach tylko odczyt DPI używa dużego końca.
        // Zapis, VID i PID zawsze zaczynają się od młodszego bajtu.
        let decode = if mouse.live() {
            u16::from_be_bytes
        } else {
            u16::from_le_bytes
        };
        Ok(Self {
            split: reply[4] != 0,
            x: decode([reply[5], reply[6]]),
            y: decode([reply[7], reply[8]]),
            colour: Rgb(reply[9], reply[10], reply[11]),
        })
    }

    fn bytes(self) -> [u8; 8] {
        let ([xl, xh], [yl, yh]) = (self.x.to_le_bytes(), self.y.to_le_bytes());
        let Rgb(r, g, b) = self.colour;
        [self.split.into(), xl, xh, yl, yh, r, g, b]
    }
}

/// Ile pierwszych poziomów jest w obiegu. Mysz pozwala też włączyć na przykład
/// tylko drugi i czwarty, czego wspólny panel nie opisuje.
fn stage_count(enabled: u8) -> Option<u8> {
    let stages = enabled >> 1 & 0x1f;
    let count = stages.trailing_ones() as u8;
    (count > 0 && stages >> count == 0).then_some(count)
}

fn with_stage_count(enabled: u8, count: u32) -> u8 {
    // Pozostałe bity, w tym snajper, należą do użytkownika.
    enabled & !0x3e | ((1 << count.min(STAGES.into())) - 1) << 1
}

impl Mouse {
    fn live(&self) -> bool {
        matches!(self.pid, 0x1b5c | 0x1b5d)
    }

    fn stages(&self) -> u8 {
        // IRONCLAW RGB przyjmuje flagi d4 i d5, ale zwraca dla nich 0 DPI.
        if self.pid == 0x1b5d { 3 } else { STAGES }
    }

    fn feature_read(port: &mut dyn Port, command: Command) -> Result<Report, Error> {
        let request = command.report();
        port.send_feature(0, &request)?;
        port.pause(Duration::from_millis(20));
        answers(&request, &port.feature(0)?).ok_or(Error::UnexpectedReply)
    }

    fn live_rate(&self, port: &mut dyn Port) -> Result<u32, Error> {
        let info = Self::feature_read(port, Command::Identify)?;
        if info[12..14] != [0x1c, 0x1b] || info[14..16] != self.pid.to_le_bytes() {
            return Err(Error::OtherModel);
        }
        shared::rate_from_code(&INTERVALS, info[16]).ok_or(Error::UnexpectedReply)
    }

    fn sensor(&self, port: &mut dyn Port, sensor: Sensor) -> Result<Report, Error> {
        if self.live() {
            Self::feature_read(port, Command::Read(sensor, false))
        } else {
            ask(port, Command::Read(sensor, true))
        }
    }

    fn sensitivity(
        &self,
        port: &mut dyn Port,
        highest: u32,
        mut sheet: Settings,
    ) -> Result<Settings, Error> {
        let enabled = self.sensor(port, Sensor::EnabledStages)?[4];
        let mut levels = Vec::new();
        for number in 1..=self.stages() {
            let stage = Stage::read(self, port, number)?;
            // Puste poziomy profilu bieżącego nie mogą trafić do obiegu.
            if self.live() && (stage.x == 0 || (stage.split && stage.y == 0)) {
                break;
            }
            levels.push(stage);
        }
        let limit = levels.len() as u8;
        if let Some(count) = stage_count(enabled).filter(|count| *count <= limit) {
            let active = self.sensor(port, Sensor::CurrentStage)?[4];
            let stages = |value: u8| Input::range(value.into(), 1..=limit.into(), 1, Unit::Level);
            sheet = sheet.with(Setting::DpiStageCount, stages(count));
            // Zero to chwilowo włączony snajper.
            if (1..=count).contains(&active) {
                sheet = sheet.with(Setting::ActiveDpiStage, stages(active));
            }
        }
        for (number, stage) in (1u8..).zip(levels) {
            let dpi = |value: u16| shared::dpi(value.into(), LOWEST_DPI..=highest, DPI_STEP);
            sheet = sheet
                .with(Setting::DpiStage(number), dpi(stage.x))
                .with(Setting::DpiStageColour(number), Input::Colour(stage.colour));
            if stage.split && stage.y != stage.x {
                sheet = sheet.with(Setting::DpiStageVertical(number), dpi(stage.y));
            }
        }
        Ok(sheet)
    }
    fn store(&self, port: &mut dyn Port, sensor: Sensor, value: &[u8]) -> Result<(), Error> {
        if self.live() {
            // SET nie ma odpowiedzi. Każdy zapis weryfikuje pełny odczyt Device.
            port.send_feature(0, &Command::Write(sensor, false, value).report())?;
            port.pause(Duration::from_millis(20));
            return Ok(());
        }
        send(port, Command::Write(sensor, true, value))?;
        send(port, Command::Write(sensor, false, value))
    }

    fn store_stage(&self, port: &mut dyn Port, number: u8, after: &Settings) -> Result<(), Error> {
        let dpi = |setting| match after.number(setting) {
            Some(value) => u16::try_from(value)
                .map_err(|_| Error::NotConfirmed)
                .map(Some),
            None => Ok(None),
        };
        // Znacznik rozdzielonych osi zostaje taki, jaki ma mysz.
        let mut stage = Stage::read(self, port, number)?;
        stage.x = dpi(Setting::DpiStage(number))?.ok_or(Error::NotConfirmed)?;
        stage.y = dpi(Setting::DpiStageVertical(number))?.unwrap_or(stage.x);
        if let Some(colour) = after.colour(Setting::DpiStageColour(number)) {
            stage.colour = colour;
        }
        self.store(port, Sensor::Stage(number), &stage.bytes())
    }

    /// Mysz nie może stać na wyłączonym poziomie, więc nowy włączamy przed
    /// przełączeniem, a stary wyłączamy po nim.
    fn store_order(&self, port: &mut dyn Port, after: &Settings) -> Result<(), Error> {
        let old = self.sensor(port, Sensor::EnabledStages)?[4];
        let count = after
            .number(Setting::DpiStageCount)
            .ok_or(Error::NotConfirmed)?;
        let active = after.number(Setting::ActiveDpiStage);
        if !(1..=self.stages().into()).contains(&count)
            || active.is_some_and(|n| !(1..=count).contains(&n))
        {
            return Err(Error::NotConfirmed);
        }
        let new = with_stage_count(old, count);
        if old | new != old {
            self.store(port, Sensor::EnabledStages, &[old | new])?;
        }
        if let Some(active) = active {
            self.store(port, Sensor::CurrentStage, &[active as u8])?;
        }
        if old | new != new {
            self.store(port, Sensor::EnabledStages, &[new])?;
        }
        Ok(())
    }
}

impl Family for Mouse {
    const PLACE: Usage = PLACE;

    fn open(&self, usb: &UsbInstance) -> Result<HidPort, Error> {
        // Na MI_00 jest też kolekcja 0xffc2 o funkcji 3, bez raportów Feature.
        let place = if self.live() {
            (0xffc2, Some(4))
        } else {
            PLACE
        };
        crate::protocols::open(usb, place, None)
    }

    fn read(&self, port: &mut dyn Port) -> Result<Settings, Error> {
        let mut sheet = if self.live() {
            let rate = self.live_rate(port)?;
            let mut sheet = Settings::new(Storage::UntilReconnected, Origin::Device);
            // Zmiana częstotliwości rozłącza mysz i może skasować ustawienia bieżące.
            sheet
                .details
                .push((Setting::PollingRate.label(), format!("{rate} Hz")));
            sheet
        } else {
            Settings::new(Storage::Device, Origin::Device)
                .with(Setting::PollingRate, polling_rate(port)?)
        };
        sheet.notice = self.notice.map(|text| text());
        let Some(highest) = self.highest_dpi else {
            return Ok(sheet);
        };
        let lift = self.sensor(port, Sensor::LiftOff)?[4];
        let snapping = self.sensor(port, Sensor::AngleSnapping)?[4];
        if (1..=5).contains(&lift) {
            let level = Input::range(lift.into(), 1..=5, 1, Unit::Level);
            sheet = sheet.with(Setting::LiftOff, level);
        }
        sheet = sheet.with(Setting::AngleSnapping, Input::Toggle(snapping != 0));
        self.sensitivity(port, highest, sheet)
    }

    fn write(
        &self,
        port: &mut dyn Port,
        before: &Settings,
        after: &Settings,
    ) -> Result<After, Error> {
        let changed = after.changed_from(before);
        if self.live() {
            if changed.contains(&Setting::PollingRate)
                || before.storage != Storage::UntilReconnected
                || after.storage != before.storage
            {
                return Err(Error::NotConfirmed);
            }
            // Po utracie zasilania ten sam egzemplarz może zgłosić inny
            // profil. Sprawdź także zniknięcie poziomów przed pierwszym SET.
            let current = self.read(port)?;
            if !before.changed_from(&current).is_empty() || !current.changed_from(before).is_empty()
            {
                return Err(Error::ChangedMeanwhile);
            }
        }
        for number in 1..=self.stages() {
            let stage = [
                Setting::DpiStage(number),
                Setting::DpiStageVertical(number),
                Setting::DpiStageColour(number),
            ];
            if stage.iter().any(|setting| changed.contains(setting)) {
                self.store_stage(port, number, after)?;
            }
        }
        let order = [Setting::DpiStageCount, Setting::ActiveDpiStage];
        if order.iter().any(|setting| changed.contains(setting)) {
            self.store_order(port, after)?;
        }
        if changed.contains(&Setting::LiftOff) {
            let level = after.number(Setting::LiftOff).ok_or(Error::NotConfirmed)?;
            self.store(port, Sensor::LiftOff, &[level as u8])?;
        }
        if changed.contains(&Setting::AngleSnapping) {
            let on = after.is_on(Setting::AngleSnapping);
            // Piąty bajt ma w ckb-next zawsze wartość 5.
            let on = on.ok_or(Error::NotConfirmed)?.into();
            self.store(port, Sensor::AngleSnapping, &[on, 5])?;
        }
        if changed.contains(&Setting::PollingRate) {
            return set_polling_rate(port, after);
        }
        Ok(After::Ready)
    }

    fn reshape(&self, changed: Setting, draft: Settings) -> Settings {
        shared::keep_active_stage(changed, draft)
    }
}

#[cfg(test)]
mod captures;
#[cfg(test)]
mod tests {
    use super::super::tests::FakeDevice;
    use super::*;
    use crate::protocols::save;
    use ngine_core::device::Value;

    const M65: Mouse = Mouse {
        pid: 0x1b2e,
        highest_dpi: Some(12_000),
        notice: None,
    };

    #[test]
    fn stages_colours_and_the_sensor_are_read_from_the_mouse() {
        let mut device = FakeDevice::mouse();
        let settings = M65.read(&mut device).unwrap();
        assert!(device.writes().is_empty());
        assert_eq!(settings.storage, Storage::Device);
        assert_eq!(settings.number(Setting::DpiStageCount), Some(3));
        assert_eq!(settings.number(Setting::ActiveDpiStage), Some(2));
        assert_eq!(settings.number(Setting::DpiStage(2)), Some(1600));
        assert_eq!(settings.number(Setting::DpiStageVertical(3)), Some(1200));
        assert_eq!(settings.number(Setting::DpiStageVertical(2)), None);
        assert_eq!(
            settings.colour(Setting::DpiStageColour(1)),
            Some(Rgb(1, 2, 3))
        );
        assert_eq!(settings.number(Setting::PollingRate), Some(1000));
    }

    #[test]
    fn one_changed_stage_is_stored_and_switched_on() {
        let mut device = FakeDevice::mouse();
        let changes = [(Setting::DpiStage(1), Value::Number(500))];
        save(&M65, &mut device, &changes).unwrap();
        // 500 = 0x01F4. Pierwszy zapis trafia do pamięci, drugi działa od razu.
        let stage = |stored| vec![0x07, 0x13, 0xd1, stored, 0, 0xf4, 1, 0xf4, 1, 1, 2, 3];
        assert_eq!(device.writes(), [stage(1), stage(0)]);
    }

    #[test]
    fn a_split_stage_keeps_its_other_axis() {
        let mut device = FakeDevice::mouse();
        let changes = [(Setting::DpiStage(3), Value::Number(800))];
        let settings = save(&M65, &mut device, &changes).unwrap();
        assert_eq!(settings.number(Setting::DpiStageVertical(3)), Some(1200));
        assert_eq!(device.writes()[0][4..9], [1, 0x20, 3, 0xb0, 4]);
    }

    #[test]
    fn the_mouse_never_stands_on_a_disabled_stage() {
        let orders = |device: &FakeDevice| {
            let writes = device.writes().into_iter();
            writes
                .filter(|write| write[3] == 1)
                .map(|write| (write[2], write[4]))
                .collect::<Vec<_>>()
        };
        let mut device = FakeDevice::mouse();
        let shorter = [(Setting::DpiStageCount, Value::Number(1))];
        save(&M65, &mut device, &shorter).unwrap();
        // Bit snajpera zostaje. Najpierw przełączenie, potem wyłączenie.
        assert_eq!(orders(&device), [(0x02, 1), (0x05, 0b11)]);

        let mut device = FakeDevice::mouse();
        let longer = [
            (Setting::DpiStageCount, Value::Number(5)),
            (Setting::ActiveDpiStage, Value::Number(5)),
        ];
        save(&M65, &mut device, &longer).unwrap();
        assert_eq!(orders(&device), [(0x05, 0b11_1111), (0x02, 5)]);
    }

    #[test]
    fn the_sensor_options_have_the_documented_bytes() {
        let mut device = FakeDevice::mouse();
        let changes = [
            (Setting::LiftOff, Value::Number(4)),
            (Setting::AngleSnapping, Value::Toggle(true)),
        ];
        save(&M65, &mut device, &changes).unwrap();
        let heads: Vec<_> = device.writes().iter().map(|w| w[..6].to_vec()).collect();
        assert_eq!(
            heads,
            [
                [0x07, 0x13, 0x03, 1, 4, 0],
                [0x07, 0x13, 0x03, 0, 4, 0],
                [0x07, 0x13, 0x04, 1, 1, 5],
                [0x07, 0x13, 0x04, 0, 1, 5],
            ]
        );
    }

    #[test]
    fn gaps_between_stages_are_not_disguised_as_a_count() {
        assert_eq!(stage_count(0b0000_1111), Some(3));
        assert_eq!(stage_count(0b0001_0101), None);
        assert_eq!(stage_count(0b0000_0001), None);
        assert_eq!(with_stage_count(0b0000_1111, 5), 0b0011_1111);
        assert_eq!(with_stage_count(0b0011_1110, 1), 0b0000_0010);
        let mut device = FakeDevice::mouse();
        device.sensor.insert(0x05, vec![0b1_0101]);
        let settings = M65.read(&mut device).unwrap();
        assert_eq!(settings.number(Setting::DpiStageCount), None);
        assert_eq!(settings.number(Setting::DpiStage(5)), Some(400));
    }

    #[test]
    fn a_mouse_with_an_unknown_sensor_offers_only_the_polling_rate() {
        let mouse = Mouse {
            pid: 0x1b12,
            highest_dpi: None,
            notice: None,
        };
        let mut device = FakeDevice::mouse();
        let settings = mouse.read(&mut device).unwrap();
        assert_eq!(settings.topics().len(), 1);
        assert_eq!(device.sent.len(), 1);
    }
}
