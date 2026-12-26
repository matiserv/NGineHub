//! Kone Pro Air, kablem i przez odbiornik. Raport nie ma numeru, więc zaczyna
//! się od zera. Kolorów na żywo nie wysyłamy, bo nikt nie opisał, jak oddać
//! potem diody myszy.

use std::time::Duration;

use ngine_core::{
    adapters::UsbInstance,
    device::{Battery, Error, Input, Origin, Setting, Settings, Storage, Unit},
    protocols::{
        mouse,
        reports::{Place, Port},
    },
};

use super::Family;

pub const RECEIVER: Place = Place {
    interface: Some(2),
    usages: &[(0xff00, Some(1))],
};
pub const CABLE: Place = Place {
    interface: Some(1),
    usages: &[(0xff13, Some(1))],
};

const ASK_SETTINGS: [u8; 9] = [0, 0x90, 0x00, 0x04, 0x00, 0x18, 0x25, 0x51, 0x32];
const ASK_BATTERY: [u8; 3] = [0, 0x90, 0x0a];
const WRITE: [u8; 5] = [0, 0x10, 0x50, 0x14, 0x00];

/// Pola ustawień w kolejności zapisu, liczone od pierwszego bajtu po nagłówku.
/// Pozostałe bajty odsyłamy takie, jakie podała mysz.
const RATE: usize = 1;
const SNAPPING: usize = 2;
const DPI: usize = 4;
const LIGHT_TIMEOUT: usize = 17;
const DEBOUNCE: usize = 19;
const LENGTH: usize = 20;
type Fields = [u8; LENGTH];

const RATE_CODES: [(u32, u8); 4] = [(1000, 0), (500, 1), (250, 2), (125, 3)];
const STAGES: u8 = 5;
const STEP: u32 = 50;
const HIGHEST: u32 = 19_000;

pub struct KoneProAir(pub Place);

/// Mysz dorzuca od siebie inne raporty, więc czekamy na właściwy.
fn ask(
    port: &mut dyn Port,
    request: &[u8],
    is_answer: fn(&[u8]) -> bool,
) -> Result<Vec<u8>, Error> {
    const ATTEMPTS: usize = 12;
    const REPLY: Duration = Duration::from_millis(100);
    let mut report = [0; 65];
    report[..request.len()].copy_from_slice(request);
    port.send_output(&report)?;
    for _ in 0..ATTEMPTS {
        if let Some(reply) = port.input(0, REPLY)?
            && is_answer(&reply)
        {
            return Ok(reply);
        }
    }
    Err(Error::Asleep)
}

fn dpi(fields: &Fields, stage: u8) -> u32 {
    let at = DPI + 2 * usize::from(stage);
    u32::from(u16::from_le_bytes([fields[at], fields[at + 1]])) * STEP
}

fn fields(port: &mut dyn Port) -> Result<Fields, Error> {
    let reply = ask(port, &ASK_SETTINGS, |reply| {
        matches!(reply, [0x90, _, 0x26, ..]) && reply.len() > 41
    })?;
    let mut fields = [0; LENGTH];
    fields[..DEBOUNCE].copy_from_slice(&reply[10..10 + DEBOUNCE]);
    fields[DEBOUNCE] = reply[41];
    let valid = fields[RATE] < 4
        && fields[SNAPPING] < 2
        && (0..STAGES).all(|stage| (STEP..=HIGHEST).contains(&dpi(&fields, stage)))
        && fields[LIGHT_TIMEOUT] <= 30
        && fields[DEBOUNCE] <= 10;
    valid.then_some(fields).ok_or(Error::UnexpectedReply)
}

impl Family for KoneProAir {
    fn open(&self, usb: &UsbInstance) -> Result<Box<dyn Port>, Error> {
        Ok(Box::new(self.0.open(usb)?))
    }

    fn read(&self, port: &mut dyn Port) -> Result<Settings, Error> {
        let fields = fields(port)?;
        let rate = mouse::rate_from_code(&RATE_CODES, fields[RATE]);
        let rate = mouse::polling_rate(rate.ok_or(Error::UnexpectedReply)?, 1000);
        let mut sheet = Settings::new(Storage::Device, Origin::Device)
            .with(Setting::PollingRate, rate)
            .with(Setting::AngleSnapping, Input::Toggle(fields[SNAPPING] != 0))
            .with(
                Setting::LightingTimeout,
                Input::range(fields[LIGHT_TIMEOUT].into(), 0..=30, 1, Unit::MinutesOrOff),
            )
            .with(
                Setting::Debounce,
                Input::range(fields[DEBOUNCE].into(), 0..=10, 1, Unit::Milliseconds),
            );
        for stage in 0..STAGES {
            let input = mouse::dpi(dpi(&fields, stage), STEP..=HIGHEST, STEP);
            sheet = sheet.with(Setting::DpiStage(stage + 1), input);
        }
        sheet.battery_percent = self.battery(port)?.map(|battery| battery.percent);
        Ok(sheet)
    }

    fn write(&self, port: &mut dyn Port, before: &Settings, after: &Settings) -> Result<(), Error> {
        let changed = after.changed_from(before);
        if changed.is_empty() {
            return Ok(());
        }
        let mut fields = fields(port)?;
        for setting in changed {
            let number = after.number(setting);
            let byte = || number.and_then(|number| u8::try_from(number).ok());
            let (at, value) = match setting {
                Setting::DpiStage(stage) => {
                    let code = number.and_then(|dpi| u16::try_from(dpi / STEP).ok());
                    let [low, high] = code.ok_or(Error::NotConfirmed)?.to_le_bytes();
                    let at = DPI + 2 * usize::from(stage - 1);
                    fields[at + 1] = high;
                    (at, Some(low))
                }
                Setting::PollingRate => {
                    let code = number.and_then(|rate| mouse::rate_code(&RATE_CODES, rate));
                    (RATE, code)
                }
                Setting::AngleSnapping => (SNAPPING, after.is_on(setting).map(u8::from)),
                Setting::LightingTimeout => (LIGHT_TIMEOUT, byte()),
                Setting::Debounce => (DEBOUNCE, byte()),
                _ => return Err(Error::NotConfirmed),
            };
            fields[at] = value.ok_or(Error::NotConfirmed)?;
        }
        let mut report = [0; 65];
        report[..WRITE.len()].copy_from_slice(&WRITE);
        report[WRITE.len()..][..LENGTH].copy_from_slice(&fields);
        port.send_output(&report)?;
        port.pause(Duration::from_millis(100));
        Ok(())
    }

    fn battery(&self, port: &mut dyn Port) -> Result<Option<Battery>, Error> {
        let reply = ask(port, &ASK_BATTERY, |reply| {
            matches!(reply, [0x90, 0x0a, ..]) && reply.len() > 10
        })?;
        let percent = Some(reply[10]).filter(|percent| (1..=100).contains(percent));
        Ok(percent.map(|percent| Battery {
            percent,
            charging: None,
        }))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::protocols::{
        change,
        fake::{Fake, State},
    };
    use ngine_core::device::Value;

    fn settings_reply(fields: &[u8]) -> Vec<u8> {
        let mut reply = vec![0; 64];
        reply[..3].copy_from_slice(&[0x90, 0, 0x26]);
        reply[10..10 + DEBOUNCE].copy_from_slice(&fields[..DEBOUNCE]);
        reply[41] = fields[DEBOUNCE];
        reply
    }

    /// Mysz, która pamięta ostatni zapis i między odpowiedzi wtrąca swoje.
    fn react(state: &mut State, report: &[u8]) {
        state.inputs.push_back(vec![0x90, 0x70, 0, 0]);
        if report.starts_with(&WRITE) {
            state.features.insert(0, report[5..25].to_vec());
        } else if report.starts_with(&ASK_SETTINGS) {
            let reply = settings_reply(&state.features[&0]);
            state.inputs.push_back(reply);
        } else if report.starts_with(&ASK_BATTERY) {
            let mut reply = vec![0; 64];
            (reply[0], reply[1], reply[10]) = (0x90, 0x0a, 73);
            state.inputs.push_back(reply);
        }
    }

    fn awake() -> Fake {
        let fake = Fake::new(react);
        let fields = [
            1, 0, 0, 0, 8, 0, 16, 0, 24, 0, 32, 0, 64, 0, 7, 0, 0x80, 15, 0, 10,
        ];
        fake.0.borrow_mut().features.insert(0, fields.to_vec());
        fake
    }

    #[test]
    fn unknown_bytes_go_back_unchanged() {
        let mut fake = awake();
        let changes = [
            (Setting::DpiStage(5), Value::Number(19_000)),
            (Setting::PollingRate, Value::Number(125)),
            (Setting::Debounce, Value::Number(2)),
        ];
        let saved = change(&KoneProAir(CABLE), &mut fake, &changes).unwrap();
        assert_eq!(saved.battery_percent, Some(73));
        let sent = fake.sent();
        let written = sent.iter().find(|report| report[1] == 0x10).unwrap();
        assert_eq!(
            written[..25],
            [
                0, 0x10, 0x50, 0x14, 0, 1, 3, 0, 0, 8, 0, 16, 0, 24, 0, 32, 0, 0x7c, 1, 7, 0, 0x80,
                15, 0, 2
            ]
        );
        assert!(sent.iter().all(|report| report.len() == 65));
    }

    #[test]
    fn a_sleeping_mouse_and_strange_answers_change_nothing() {
        let mouse = KoneProAir(RECEIVER);
        assert_eq!(mouse.read(&mut Fake::default()), Err(Error::Asleep));
        for (at, value) in [(RATE, 9), (DPI + 1, 0xff), (DEBOUNCE, 200)] {
            let mut fake = awake();
            fake.0.borrow_mut().features.get_mut(&0).unwrap()[at] = value;
            assert_eq!(mouse.read(&mut fake), Err(Error::UnexpectedReply));
        }
    }

    /// Znamy trzy polecenia i żadne inne nie może wyjść z tego pliku.
    #[test]
    fn only_known_commands_are_sent() {
        let mut fake = awake();
        let changes = [(Setting::AngleSnapping, Value::Toggle(true))];
        change(&KoneProAir(CABLE), &mut fake, &changes).unwrap();
        for report in fake.sent() {
            assert!(
                [&ASK_SETTINGS[..], &ASK_BATTERY, &WRITE]
                    .iter()
                    .any(|command| report.starts_with(command))
            );
        }
    }
}
