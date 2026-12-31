use std::{collections::VecDeque, time::Duration};

use super::*;
use ngine_core::device::Value;

/// Pad, który tylko wysyła podane raporty i zapisuje, co dostał.
#[derive(Default)]
struct Fake {
    reports: VecDeque<Vec<u8>>,
    /// Raporty po odczycie, który przełącza pad na pełne.
    full: VecDeque<Vec<u8>>,
    asked: Vec<u8>,
    sent: Vec<Vec<u8>>,
}

impl Port for Fake {
    fn send_feature(&mut self, _: &[u8]) -> Result<(), Error> {
        panic!("zwykła obsługa nie zapisuje raportów funkcji")
    }
    fn feature(&mut self, id: u8, _: usize) -> Result<Vec<u8>, Error> {
        self.asked.push(id);
        self.reports = std::mem::take(&mut self.full);
        let mut reply = vec![0; 64];
        reply[0] = id;
        reply[44..46].copy_from_slice(&0x0224_u16.to_le_bytes());
        Ok(reply)
    }
    fn send_output(&mut self, report: &[u8]) -> Result<(), Error> {
        self.sent.push(report.to_vec());
        Ok(())
    }
    fn input(&mut self, _: u8, _: Duration) -> Result<Option<Vec<u8>>, Error> {
        unreachable!("stan pada przychodzi strumieniem")
    }
    fn stream(&mut self, ids: &[u8], _: Duration) -> Result<Option<Vec<u8>>, Error> {
        let report = self.reports.pop_front();
        Ok(report.filter(|report| ids.is_empty() || ids.contains(&report[0])))
    }
    fn pause(&mut self, _: Duration) {}
}

fn pad(kind: Kind, is_bluetooth: bool) -> Sony {
    Sony {
        kind,
        usb: UsbInstance {
            vid: 0x054c,
            pid: 1,
            id: format!("{kind:?}{is_bluetooth}"),
        },
        is_bluetooth,
    }
}

fn from(reports: &[Vec<u8>]) -> Fake {
    Fake {
        reports: reports.iter().cloned().collect(),
        ..Fake::default()
    }
}

/// Pełny raport DualSense z bajtami wspólnymi od podanego miejsca.
fn sense(is_bluetooth: bool, changes: &[(usize, u8)]) -> Vec<u8> {
    let start = if is_bluetooth { 2 } else { 1 };
    let mut report = vec![0; if is_bluetooth { 74 } else { 64 }];
    report[0] = if is_bluetooth { 0x31 } else { 0x01 };
    report[start..start + 4].fill(0x80);
    report[start + 7] = 8;
    for &(place, value) in changes {
        report[start + place] = value;
    }
    if is_bluetooth {
        report.extend(output::crc(output::INPUT, &report));
    }
    report
}

fn shock(is_bluetooth: bool, changes: &[(usize, u8)]) -> Vec<u8> {
    let start = if is_bluetooth { 3 } else { 1 };
    let mut report = vec![0; if is_bluetooth { 74 } else { 64 }];
    report[0] = if is_bluetooth { 0x11 } else { 0x01 };
    report[start..start + 4].fill(0x80);
    report[start + 4] = 8;
    for &(place, value) in changes {
        report[start + place] = value;
    }
    if is_bluetooth {
        report.extend(output::crc(output::INPUT, &report));
    }
    report
}

const SHORT: [u8; 10] = [1, 0x80, 0x80, 0x80, 0x80, 8, 0, 0, 0, 0];

fn battery(pad: &Sony, report: &[u8]) -> Power {
    pad.parse(report).unwrap().power
}

fn known(percent: u8, charging: bool) -> Power {
    Power::Known(Battery {
        percent,
        charging: Some(charging),
    })
}

#[test]
fn the_checksum_matches_the_public_examples() {
    // Bajt nagłówka jest pierwszym znakiem znanego przykładu „123456789”.
    assert_eq!(
        output::crc(b'1', b"23456789"),
        0xcbf4_3926_u32.to_le_bytes()
    );
    let mut blue = [0; 74];
    (blue[0], blue[2], blue[4], blue[49]) = (0x31, 0x10, 0x04, 0xff);
    assert_eq!(output::crc(0xa2, &blue), [0xbf, 0x4a, 0x99, 0x81]);
    let mut old = [0; 74];
    (old[0], old[1], old[3], old[10]) = (0x11, 0xc4, 0x07, 0xff);
    assert_eq!(output::crc(0xa2, &old), [0x7c, 0x85, 0xab, 0xc4]);
}

#[test]
fn dualsense_battery_reads_the_same_over_cable_and_bluetooth() {
    for is_bluetooth in [false, true] {
        let pad = pad(Kind::DualSense, is_bluetooth);
        let at = |status| battery(&pad, &sense(is_bluetooth, &[(52, status)]));
        assert_eq!(at(0x07), known(75, false));
        assert_eq!(at(0x13), known(35, true));
        assert_eq!(at(0x0a), known(100, false));
        assert_eq!(at(0x28), known(100, false));
        for fault in [0xa3, 0xb3, 0xf0] {
            assert_eq!(at(fault), Power::Fault);
        }
    }
}

#[test]
fn dualshock_battery_knows_the_cable_and_an_empty_adapter() {
    for is_bluetooth in [false, true] {
        let pad = pad(Kind::DualShock4, is_bluetooth);
        let at = |status| battery(&pad, &shock(is_bluetooth, &[(29, status)]));
        assert_eq!(at(0x08), known(85, false));
        assert_eq!(at(0x14), known(45, true));
        assert_eq!(at(0x1a), known(100, true));
        assert_eq!(at(0x1b), known(100, false));
        assert_eq!(at(0x1e), Power::Fault);
        assert_eq!(at(0x0f), Power::Fault);
    }
    let adapter = pad(Kind::Adapter, false);
    let empty = shock(false, &[(29, 5), (30, 0x04)]);
    assert_eq!(battery(&adapter, &empty), Power::Absent);
    let mut port = from(&[empty]);
    assert_eq!(
        adapter.reading(&mut port, false).unwrap().power,
        Power::Absent
    );
    // Zwykły pad używa tego bitu do czegoś innego.
    let plain = pad(Kind::DualShock4, false);
    let report = shock(false, &[(29, 5), (30, 0x04)]);
    assert_eq!(battery(&plain, &report), known(55, false));
}

#[test]
fn damaged_and_foreign_reports_are_ignored() {
    let radio = pad(Kind::DualSense, true);
    let mut report = sense(true, &[(52, 5)]);
    report[10] ^= 1;
    assert_eq!(radio.parse(&report), None);
    assert_eq!(radio.parse(&[]), None);
    assert_eq!(radio.parse(&[0x31, 0, 0]), None);
    let cable = pad(Kind::DualSense, false);
    assert_eq!(cable.parse(&sense(true, &[])), None);
    assert_eq!(cable.parse(&[0x01, 0, 0]), None);
    assert_eq!(pad(Kind::DualShock4, true).parse(&sense(true, &[])), None);
}

#[test]
fn a_pad_already_in_full_mode_is_only_listened_to() {
    let pad = pad(Kind::DualSense, true);
    let mut port = from(&[sense(true, &[(52, 6)])]);
    assert_eq!(
        pad.reading(&mut port, false).unwrap().power,
        known(65, false)
    );
    assert!(port.asked.is_empty() && port.sent.is_empty());
}

#[test]
fn short_reports_switch_the_mode_only_outside_a_full_screen_program() {
    for (kind, question) in [(Kind::DualSense, 0x05), (Kind::DualShock4, 0x02)] {
        let pad = pad(kind, true);
        let full = match kind {
            Kind::DualSense => sense(true, &[(52, 4)]),
            _ => shock(true, &[(29, 4)]),
        };
        let mut port = from(&[SHORT.to_vec()]);
        port.full.push_back(full);
        assert_eq!(pad.reading(&mut port, true).unwrap().power, Power::Missing);
        assert!(port.asked.is_empty(), "w grze niczego nie wysyłamy");

        port.reports.push_back(SHORT.to_vec());
        assert_eq!(
            pad.reading(&mut port, false).unwrap().power,
            known(45, false)
        );
        assert_eq!(port.asked, [question]);
        assert!(port.sent.is_empty());
    }
    // Zamiennik, który zna tylko krótkie raporty, dalej działa bez baterii.
    let mut port = from(&[SHORT.to_vec()]);
    let reading = pad(Kind::DualShock4, true).reading(&mut port, false);
    assert_eq!(reading.unwrap().power, Power::Missing);
    let silent = pad(Kind::DualSense, true).reading(&mut from(&[]), false);
    assert_eq!(silent, Err(Error::Asleep));
}

#[test]
fn sticks_triggers_and_buttons_come_from_their_own_places() {
    let cable = pad(Kind::Edge, false);
    let report = sense(
        false,
        &[(0, 0), (3, 255), (4, 255), (7, 0x21), (8, 0x40), (9, 0x95)],
    );
    let state = cable.parse(&report).unwrap().state;
    assert_eq!(state.sticks[0].unwrap().x, -1.);
    assert_eq!(state.sticks[1].unwrap().y, 1.);
    assert_eq!(state.triggers, [Some(1.), Some(0.)]);
    let expected = [
        Button::Up,
        Button::Right,
        Button::South,
        Button::LeftStick,
        Button::Home,
        Button::Mute,
        Button::LowerLeft,
        Button::PaddleRight,
    ];
    assert_eq!(state.buttons, expected.into_iter().collect());
    assert!(
        state
            .buttons
            .iter()
            .all(|button| cable.buttons().has(button))
    );
    // Zwykły DualSense nie ma łopatek.
    let plain = pad(Kind::DualSense, false).parse(&report).unwrap().state;
    assert!(!plain.buttons.has(Button::PaddleRight));

    let mut short = SHORT;
    (short[5], short[6], short[9]) = (0x88, 0x01, 255);
    let state = pad(Kind::DualSense, true).parse(&short).unwrap().state;
    let expected = [Button::North, Button::LeftShoulder];
    assert_eq!(state.buttons, expected.into_iter().collect());
    assert_eq!(state.triggers, [Some(0.), Some(1.)]);
}

fn change(pad: &Sony, port: &mut Fake, changes: &[(Setting, Value)]) -> Settings {
    let before = initial(pad.kind);
    let mut after = before.clone();
    for &(setting, value) in changes {
        assert!(after.set(setting, value), "{setting:?}");
        after = reshape(setting, after);
    }
    pad.apply(port, &before, &after).unwrap()
}

#[test]
fn one_change_touches_only_its_own_part_of_the_report() {
    let cable = pad(Kind::DualSense, false);
    let state = sense(false, &[(52, 5)]);
    let mut port = from(&[state.clone(), state]);
    let colour = Value::Colour(Rgb(1, 2, 3));
    let settings = change(&cable, &mut port, &[(Setting::LightBar, colour)]);
    assert_eq!(settings.origin, Origin::Remembered);
    assert_eq!(settings.battery_percent, Some(55));
    let [take, light] = port.sent.as_slice() else {
        panic!("{:?}", port.sent)
    };
    let mut expected = vec![0; 48];
    (expected[0], expected[39], expected[42]) = (0x02, 0x02, 0x02);
    assert_eq!(*take, expected);
    let mut expected = vec![0; 48];
    (expected[0], expected[2]) = (0x02, 0x04);
    expected[45..].copy_from_slice(&[1, 2, 3]);
    assert_eq!(*light, expected);

    // Osłabienie wibracji nie dotyka świateł ani samych silników.
    let state = sense(false, &[(52, 5)]);
    let mut port = from(&[state.clone(), state]);
    let half = Value::Number(4);
    change(&cable, &mut port, &[(Setting::VibrationStrength, half)]);
    let mut expected = vec![0; 48];
    (expected[0], expected[2], expected[37]) = (0x02, 0x40, 0x04);
    assert_eq!(port.sent, [expected]);
}

#[test]
fn bluetooth_reports_have_a_number_and_a_checksum() {
    let output = Output::motors(0, 0, true);
    let first = output.dualsense_radio();
    let second = output.dualsense_radio();
    for report in [&first, &second] {
        assert_eq!((report.len(), report[0], report[2]), (78, 0x31, 0x10));
        assert_eq!(report[1] & 0x0f, 0);
        assert_eq!(report[74..], output::crc(0xa2, &report[..74]));
    }
    assert_ne!(first[1], second[1]);
    let old = output.dualshock_radio();
    assert_eq!((old.len(), old[0], old[1], old[3]), (78, 0x11, 0xc4, 0x01));
    assert_eq!(output.dualshock_usb().len(), 32);
}

#[test]
fn trigger_effects_match_the_published_bytes() {
    let effect = |effect: Effect, values: &[(TriggerPart, u32)]| {
        let part = |part| Setting::Trigger(Hand::Left, part);
        let mut settings = initial(Kind::DualSense);
        let kind = part(TriggerPart::Effect);
        assert!(settings.set(kind, Value::Number(effect as u32)));
        settings = reshape(kind, settings);
        for &(name, value) in values {
            assert!(settings.set(part(name), Value::Number(value)), "{name:?}");
            settings = reshape(part(name), settings);
        }
        output::trigger(&settings, Hand::Left).unwrap()
    };
    use TriggerPart::{End, Frequency, Start, Strength};
    let head = |bytes: &[u8]| {
        let mut data = [0; 11];
        data[..bytes.len()].copy_from_slice(bytes);
        data
    };
    assert_eq!(effect(Effect::Off, &[]), head(&[0x05]));
    assert_eq!(
        effect(Effect::Feedback, &[(Start, 3), (Strength, 8)]),
        head(&[0x21, 0xf8, 0x03, 0x00, 0xfe, 0xff, 0x3f])
    );
    assert_eq!(
        effect(Effect::Feedback, &[(Start, 0), (Strength, 4)]),
        head(&[0x21, 0xff, 0x03, 0xdb, 0xb6, 0x6d, 0x1b])
    );
    assert_eq!(
        effect(Effect::Weapon, &[(Start, 2), (End, 5), (Strength, 8)]),
        head(&[0x25, 0x24, 0x00, 0x07])
    );
    assert_eq!(
        effect(
            Effect::Vibration,
            &[(Start, 0), (Strength, 8), (Frequency, 30)]
        ),
        head(&[0x26, 0xff, 0x03, 0xff, 0xff, 0xff, 0x3f, 0, 0, 0x1e])
    );
}

#[test]
fn a_weapon_trigger_always_ends_after_it_starts() {
    let part = |part| Setting::Trigger(Hand::Right, part);
    let mut settings = initial(Kind::Edge);
    settings.set(part(TriggerPart::Effect), Value::Number(2));
    settings = reshape(part(TriggerPart::Effect), settings);
    assert!(settings.set(part(TriggerPart::Start), Value::Number(7)));
    settings = reshape(part(TriggerPart::Start), settings);
    assert_eq!(settings.number(part(TriggerPart::End)), Some(8));
    // Powrót do pustego efektu chowa suwaki, a drugi spust zostaje bez zmian.
    settings.set(part(TriggerPart::Effect), Value::Number(0));
    settings = reshape(part(TriggerPart::Effect), settings);
    assert_eq!(settings, initial(Kind::Edge));
}

#[test]
fn a_motor_test_always_ends_with_silence() {
    for kind in [Kind::DualSense, Kind::DualShock4, Kind::Edge] {
        let pad = pad(kind, false);
        let mut port = from(&[]);
        pad.vibrate(&mut port, Motor::Strong).unwrap();
        let [on, off] = port.sent.as_slice() else {
            panic!("{:?}", port.sent)
        };
        let (weak, strong) = match kind {
            Kind::DualShock4 => (4, 5),
            _ => (3, 4),
        };
        assert_eq!((on[weak], on[strong]), (0, 0xc0), "{kind:?}");
        assert_eq!((off[weak], off[strong]), (0, 0), "{kind:?}");
        // Zatrzymanie używa tych samych flag, inaczej pad by je pominął.
        assert_eq!((on[1], on[2]), (off[1], off[2]));
    }
}

#[test]
fn calibration_is_offered_only_where_it_can_work() {
    use ngine_core::gamepad::Gamepad;
    assert_eq!(pad(Kind::DualSense, false).tunings().len(), 2);
    assert!(pad(Kind::DualSense, true).tunings().is_empty());
    assert!(pad(Kind::DualSense, true).tuning_blocked().is_some());
    assert!(pad(Kind::Adapter, false).tunings().is_empty());
    assert!(pad(Kind::Adapter, false).tuning_blocked().is_none());
}
