//! Urządzenie w pamięci i testy samych poleceń.

use std::collections::{HashMap, VecDeque};

use super::*;
use crate::protocols::save;
use ngine_core::device::Value;

#[derive(Default)]
pub struct FakeDevice {
    /// Wartości od piątego bajtu odpowiedzi.
    pub sensor: HashMap<u8, Vec<u8>>,
    pub interval: u8,
    pub product: u16,
    /// Starsze oprogramowanie odpowiada tylko w raporcie Feature.
    pub old: bool,
    pub sent: Vec<Report>,
    input: VecDeque<Vec<u8>>,
    feature: Option<Vec<u8>>,
}

impl FakeDevice {
    pub fn mouse() -> Self {
        let stage = |split: u8, x: u16, y: u16| {
            let ([a, b], [c, d]) = (x.to_le_bytes(), y.to_le_bytes());
            vec![split, a, b, c, d, 1, 2, 3]
        };
        Self {
            sensor: HashMap::from([
                (0x02, vec![2]),
                (0x03, vec![3]),
                (0x04, vec![0]),
                (0x05, vec![0b1111]),
                (0xd1, stage(0, 800, 800)),
                (0xd2, stage(0, 1600, 1600)),
                (0xd3, stage(1, 2400, 1200)),
                (0xd4, stage(0, 400, 400)),
                (0xd5, stage(0, 400, 400)),
            ]),
            interval: 1,
            ..Default::default()
        }
    }

    /// Zapisy czujnika bez końcowych zer.
    pub fn writes(&self) -> Vec<Vec<u8>> {
        let sets = self
            .sent
            .iter()
            .filter(|report| report[..2] == [0x07, 0x13]);
        sets.map(|report| report[..12].to_vec()).collect()
    }

    fn reply(&mut self, request: &Report) {
        let mut reply = [0; REPORT];
        reply[..4].copy_from_slice(&request[..4]);
        if request[1] == 0x01 {
            reply[12..14].copy_from_slice(&0x1b1cu16.to_le_bytes());
            reply[14..16].copy_from_slice(&self.product.to_le_bytes());
            reply[16] = self.interval;
        } else if let Some(value) = self.sensor.get(&request[2]) {
            reply[4..4 + value.len()].copy_from_slice(value);
        }
        if self.old {
            self.feature = Some(reply.to_vec());
        } else {
            self.input.push_back(reply.to_vec());
        }
    }
}

impl Port for FakeDevice {
    fn room(&self) -> usize {
        REPORT
    }

    fn send(&mut self, number: u8, data: &[u8]) -> Result<(), Error> {
        let report: Report = data.try_into().unwrap();
        assert_eq!(number, 0);
        self.sent.push(report);
        match report[..2] {
            [0x0e, _] => self.reply(&report),
            [0x07, 0x13] => {
                let room = self.sensor[&report[2]].len();
                let value = report[4..4 + room].to_vec();
                self.sensor.insert(report[2], value);
            }
            [0x07, 0x0a] => self.interval = report[4],
            _ => {}
        }
        Ok(())
    }

    fn receive(&mut self, _: Duration) -> Result<Option<Vec<u8>>, Error> {
        Ok(self.input.pop_front())
    }

    fn send_feature(&mut self, _: u8, _: &[u8]) -> Result<(), Error> {
        unreachable!("polecenia idą raportem wyjściowym")
    }

    fn feature(&mut self, _: u8) -> Result<Vec<u8>, Error> {
        self.feature.take().ok_or(Error::Unavailable)
    }

    fn pause(&mut self, _: Duration) {}
}

#[test]
fn wireless_keyboard_receiver_requires_a_matching_nxp_identity() {
    let mut device = FakeDevice {
        product: 0x1b50,
        interval: 2,
        ..Default::default()
    };
    let settings = K63Receiver.read(&mut device).unwrap();
    assert_eq!(settings.details[0].1, "500 Hz");
    assert_eq!(settings.value(Setting::PollingRate), None);
    assert!(
        K63Receiver
            .write(&mut device, &settings, &settings)
            .is_err()
    );
    device.product = 0x1b45;
    assert!(matches!(
        K63Receiver.read(&mut device),
        Err(Error::OtherModel)
    ));
    assert!(device.sent.iter().all(|report| report[..2] == [0xe, 1]));
}

#[test]
fn every_command_has_the_documented_bytes() {
    let bytes = |command: Command, expected: &[u8]| {
        let report = command.report();
        assert_eq!(report[..expected.len()], *expected);
        assert!(report[expected.len()..].iter().all(|byte| *byte == 0));
    };
    bytes(Command::Identify, &[0x0e, 0x01]);
    bytes(
        Command::Read(Sensor::Stage(1), true),
        &[0x0e, 0x13, 0xd1, 1],
    );
    bytes(
        Command::Read(Sensor::Stage(1), false),
        &[0x0e, 0x13, 0xd1, 0],
    );
    bytes(Command::ButtonsToHardware, &[0x07, 0x04, 0x01]);
    bytes(Command::ButtonsToProgram, &[0x07, 0x04, 0x02]);
    let lights = [
        (Lamp::Mouse, 0x01),
        (Lamp::Keyboard, 0x03),
        (Lamp::Mousepad, 0x04),
    ];
    for (lamp, code) in lights {
        bytes(Command::LightsToProgram(lamp), &[0x07, 0x05, 0x02, 0, code]);
    }
    bytes(Command::Interval(2), &[0x07, 0x0a, 0, 0, 2]);
    bytes(
        Command::Zones(&[[1, 9, 8, 7], [2, 6, 5, 4]]),
        &[0x07, 0x22, 2, 1, 1, 9, 8, 7, 2, 6, 5, 4],
    );
    bytes(Command::Strip(&[[9, 8, 7]]), &[0x07, 0x22, 1, 0, 9, 8, 7]);
    bytes(
        Command::Part(3, &[5; 24]),
        &[&[0x7f, 0x03, 0x18, 0][..], &[5; 24]].concat(),
    );
    bytes(Command::ShowPart(Channel::Red), &[0x07, 0x28, 1, 3, 1]);
    bytes(Command::ShowPart(Channel::Green), &[0x07, 0x28, 2, 3, 1]);
    bytes(Command::ShowPart(Channel::Blue), &[0x07, 0x28, 3, 3, 2]);
}

/// Reset, aktualizacja i zapis profili klawiatury są poza listą.
#[test]
fn nothing_outside_the_allow_list_can_be_written() {
    let sensors = [
        Sensor::CurrentStage,
        Sensor::LiftOff,
        Sensor::AngleSnapping,
        Sensor::EnabledStages,
        Sensor::Stage(5),
        Sensor::Stage(u8::MAX),
    ];
    let commands = [
        Command::Identify,
        Command::ButtonsToProgram,
        Command::ButtonsToHardware,
        Command::LightsToProgram(Lamp::Mouse),
        Command::Interval(1),
        Command::Zones(&[[1; 4]]),
        Command::Strip(&[[1; 3]]),
        Command::ThreeZones([[1; 3]; 3]),
        Command::Part(1, &[1; 60]),
        Command::ShowPart(Channel::Blue),
    ];
    let sensors = sensors.iter().flat_map(|sensor| {
        [
            Command::Read(*sensor, true),
            Command::Read(*sensor, false),
            Command::Write(*sensor, true, &[1; 8]),
        ]
    });
    for command in sensors.chain(commands) {
        // Nowy wariant bez wpisu poniżej zatrzyma tu kompilację.
        let allowed: &[u8] = match command {
            Command::Identify => &[0x0e, 0x01],
            Command::Read(..) => &[0x0e, 0x13],
            Command::Write(..) => &[0x07, 0x13],
            Command::ButtonsToProgram | Command::ButtonsToHardware => &[0x07, 0x04],
            Command::LightsToProgram(_) => &[0x07, 0x05],
            Command::Interval(_) => &[0x07, 0x0a],
            Command::Zones(_) | Command::Strip(_) => &[0x07, 0x22],
            Command::ThreeZones(_) => &[0x07, 0x25],
            Command::Part(..) => &[0x7f],
            Command::ShowPart(_) => &[0x07, 0x28],
        };
        let report = command.report();
        assert_eq!(report[..allowed.len()], *allowed);
        if report[..2] == [0x07, 0x13] {
            assert!([2, 3, 4, 5, 0xd5].contains(&report[2]));
        }
        assert!(!(report[0] == 0x07 && [0x02, 0x0c, 0x0d, 0x14, 0x17].contains(&report[1])));
    }
}

#[test]
fn old_firmware_answers_through_a_feature_report() {
    let mut device = FakeDevice {
        old: true,
        ..FakeDevice::mouse()
    };
    let settings = Keyboard.read(&mut device).unwrap();
    assert_eq!(settings.number(Setting::PollingRate), Some(1000));
}

#[test]
fn a_key_press_or_an_older_reply_is_not_an_answer() {
    let mut device = FakeDevice::mouse();
    device.input.push_back(vec![0x0e; REPORT]);
    let lift = ask(&mut device, Command::Read(Sensor::LiftOff, true)).unwrap();
    assert_eq!(lift[4], 3);
    let request = Command::Read(Sensor::LiftOff, true).report();
    assert!(answers(&request, &[0x03; REPORT]).is_none());
    assert!(
        answers(
            &request,
            &Command::Read(Sensor::CurrentStage, true).report()
        )
        .is_none()
    );
    assert!(answers(&request, &request[..10]).is_none());
}

#[test]
fn only_known_intervals_reach_the_device() {
    let mut device = FakeDevice::mouse();
    let slower = [(Setting::PollingRate, Value::Number(250))];
    save(&Keyboard, &mut device, &slower).unwrap();
    assert_eq!(device.interval, 4);
    device.interval = 3;
    assert_eq!(Keyboard.read(&mut device), Err(Error::UnexpectedReply));
}
