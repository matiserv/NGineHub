//! NXP fields measured on individual devices. See docs/usb-corsair.md.

use super::*;
use crate::{
    catalog::{CORSAIR, Driver, Model},
    protocols::{captures::Replay, nxp::Keyboard},
};
use ngine_core::device::Value;

fn mouse(pid: u16) -> Mouse {
    let Driver::NxpMouse(highest_dpi, _) = Model::find(CORSAIR, pid).unwrap().driver else {
        panic!("wrong driver for {pid:04x}")
    };
    Mouse {
        pid,
        highest_dpi,
        notice: None,
    }
}

fn identify(trace: &mut Replay, pid: u16, firmware: [u8; 4]) {
    let mut reply = [0x0e, 1, 0, 0, 1, 1, 0, 1, 0, 0, 0, 0, 0x1c, 0x1b, 0, 0, 1];
    if pid == 0x1b34 {
        reply[2] = 1;
    }
    reply[8..12].copy_from_slice(&firmware);
    reply[14..16].copy_from_slice(&pid.to_le_bytes());
    trace.expect(&[0x0e, 1], &reply);
}

#[test]
fn keyboard_identity_intervals_and_k95_unrelated_file_traffic() {
    for (pid, fw) in [
        (0x1b38, [4, 2, 0x14, 0]), // K70 RGB RAPIDFIRE
        (0x1b13, [5, 2, 0x11, 0]), // K70 RGB
        (0x1b33, [5, 2, 0x14, 0]), // K70 LUX RGB
        (0x1b2d, [8, 3, 4, 0]),    // K95 RGB PLATINUM
    ] {
        assert!(matches!(
            Model::find(CORSAIR, pid).unwrap().driver,
            Driver::NxpKeyboard(_)
        ));
        let mut trace = Replay::new(64, false);
        identify(&mut trace, pid, fw);
        let settings = Keyboard.read(&mut trace).unwrap();
        assert_eq!(settings.number(Setting::PollingRate), Some(1000));
        trace.done();
    }
    // The K95 PCAP concerns profile files. Its replies must not satisfy GET ID.
    let mut unrelated = [0u8; 64];
    unrelated[..8].copy_from_slice(&[0x0e, 0x17, 0x0d, 0, 0, 1, 0, 1]);
    assert!(answers(&Command::Identify.report(), &unrelated).is_none());
}

#[test]
fn m65_m65_pro_glaive_and_harpoon_identity_intervals() {
    for (pid, fw) in [
        (0x1b12, [0, 3, 0x23, 0]),
        (0x1b2e, [1, 3, 4, 0]),
        (0x1b34, [0, 3, 0x10, 0]),
        (0x1b3c, [8, 3, 3, 3]),
    ] {
        let family = mouse(pid);
        let mut trace = Replay::new(64, false);
        identify(&mut trace, pid, fw);
        if family.highest_dpi.is_none() {
            let settings = family.read(&mut trace).unwrap();
            assert_eq!(settings.number(Setting::PollingRate), Some(1000));
        } else {
            assert_eq!(
                polling_rate(&mut trace).unwrap().value(),
                Value::Number(1000)
            );
        }
        trace.done();
    }
}

#[test]
fn scimitar_rgb_stored_profile_preserves_the_five_little_endian_stages() {
    let mut trace = Replay::new(64, false);
    identify(&mut trace, 0x1b1e, [4, 3, 2, 0]);
    assert_eq!(
        polling_rate(&mut trace).unwrap().value(),
        Value::Number(1000)
    );
    trace.expect(&[14, 19, 5, 1], &[14, 19, 5, 1, 15]);
    for (slot, lo, hi, r, g, b) in [
        (0xd1, 0x90, 1, 255, 0, 0),
        (0xd2, 0x20, 3, 255, 255, 255),
        (0xd3, 0xdc, 5, 0, 255, 0),
        (0xd4, 0xb8, 11, 255, 255, 0),
        (0xd5, 0x70, 23, 0, 255, 255),
    ] {
        trace.expect(
            &[14, 19, slot, 1],
            &[14, 19, slot, 1, 0, lo, hi, lo, hi, r, g, b],
        );
    }
    trace.expect(&[14, 19, 2, 1], &[14, 19, 2, 1, 3]);
    let family = mouse(0x1b1e);
    let sheet = Settings::new(Storage::Device, Origin::Device);
    let settings = family
        .sensitivity(&mut trace, family.highest_dpi.unwrap(), sheet)
        .unwrap();
    assert_eq!(settings.number(Setting::DpiStageCount), Some(3));
    assert_eq!(settings.number(Setting::ActiveDpiStage), Some(3));
    for (i, dpi) in (1u8..).zip([400, 800, 1500, 3000, 6000]) {
        assert_eq!(settings.number(Setting::DpiStage(i)), Some(dpi));
    }
    assert_eq!(
        settings.colour(Setting::DpiStageColour(3)),
        Some(Rgb(0, 255, 0))
    );
    trace.done();
}

fn nightsword_snapshot(trace: &mut Replay, red: u8) {
    identify(trace, 0x1b5c, [0x41, 3, 8, 3]);
    trace.expect(&[14, 19, 3], &[14, 19, 3, 0, 5]);
    trace.expect(&[14, 19, 4], &[14, 19, 4, 0, 0]);
    trace.expect(&[14, 19, 5], &[14, 19, 5, 0, 15]);
    let first = [14, 19, 0xd1, 0, 0, 3, 0x20, 3, 0x20, red, 0xbf, 255];
    trace.expect(&[14, 19, 0xd1], &first);
    trace.expect(
        &[14, 19, 0xd2],
        &[14, 19, 0xd2, 0, 0, 9, 0x60, 9, 0x60, 0, 0xbf, 255],
    );
    trace.expect(
        &[14, 19, 0xd3],
        &[14, 19, 0xd3, 0, 0, 22, 0x44, 22, 0x44, 0, 0xbf, 255],
    );
    trace.expect(&[14, 19, 0xd4], &[14, 19, 0xd4]);
    trace.expect(&[14, 19, 2], &[14, 19, 2, 0, 2, 9, 0x60, 9, 0x60]);
}

#[test]
fn nightsword_live_get_is_big_endian_but_set_is_little_endian_and_keeps_rgb() {
    let family = mouse(0x1b5c);
    let mut trace = Replay::new(64, true);
    nightsword_snapshot(&mut trace, 0);
    let before = family.read(&mut trace).unwrap();
    assert_eq!(before.storage, Storage::UntilReconnected);
    assert_eq!(before.details[0].1, "1000 Hz");
    assert_eq!(before.number(Setting::LiftOff), Some(5));
    assert_eq!(before.number(Setting::ActiveDpiStage), Some(2));
    assert_eq!(before.number(Setting::DpiStage(1)), Some(800));
    assert_eq!(before.number(Setting::DpiStage(2)), Some(2400));
    assert_eq!(before.number(Setting::DpiStage(3)), Some(5700));
    assert_eq!(before.number(Setting::DpiStage(4)), None);
    let mut after = before.clone();
    assert!(!after.set(Setting::DpiStageCount, Value::Number(4)));
    assert!(after.set(Setting::DpiStage(1), Value::Number(1000)));
    nightsword_snapshot(&mut trace, 0);
    trace.expect(
        &[14, 19, 0xd1],
        &[14, 19, 0xd1, 0, 0, 3, 0x20, 3, 0x20, 0, 0xbf, 255],
    );
    trace.expect(&[7, 19, 0xd1, 0, 0, 0xe8, 3, 0xe8, 3, 0, 0xbf, 255], &[]);
    assert_eq!(family.write(&mut trace, &before, &after), Ok(After::Ready));
    trace.done();
}

fn ironclaw_snapshot(trace: &mut Replay, populated: bool) {
    identify(trace, 0x1b5d, [0x24, 3, 5, 3]);
    trace.expect(&[14, 19, 3], &[14, 19, 3]);
    trace.expect(&[14, 19, 4], &[14, 19, 4]);
    trace.expect(&[14, 19, 5], &[14, 19, 5, 0, 3]);
    trace.expect(
        &[14, 19, 0xd1],
        &[14, 19, 0xd1, 0, 0, 6, 0x40, 6, 0x40, 0, 0xbf, 255],
    );
    // The log gives d1 only. Fill d2/d3 synthetically to check the upper bound.
    if populated {
        for slot in [0xd2, 0xd3] {
            trace.expect(&[14, 19, slot], &[14, 19, slot, 0, 0, 3, 0x20, 3, 0x20]);
        }
    } else {
        trace.expect(&[14, 19, 0xd2], &[14, 19, 0xd2]);
    }
    trace.expect(&[14, 19, 2], &[14, 19, 2, 0, 1, 6, 0x40, 6, 0x40]);
}

#[test]
fn wired_ironclaw_live_profile_does_not_expose_sniper_or_slots_four_and_five() {
    let family = mouse(0x1b5d);
    let mut trace = Replay::new(64, true);
    ironclaw_snapshot(&mut trace, true);
    let mut settings = family.read(&mut trace).unwrap();
    assert_eq!(settings.storage, Storage::UntilReconnected);
    assert_eq!(settings.number(Setting::LiftOff), None);
    assert_eq!(settings.number(Setting::DpiStageCount), Some(1));
    assert_eq!(settings.number(Setting::DpiStage(0)), None);
    assert_eq!(settings.number(Setting::DpiStage(1)), Some(1600));
    assert_eq!(settings.number(Setting::DpiStage(4)), None);
    assert!(settings.set(Setting::DpiStageCount, Value::Number(3)));
    assert!(!settings.set(Setting::DpiStageCount, Value::Number(4)));
    trace.done();
}

#[test]
fn ironclaw_does_not_enable_a_stage_emptied_since_the_panel_opened() {
    let family = mouse(0x1b5d);
    let mut trace = Replay::new(64, true);
    ironclaw_snapshot(&mut trace, true);
    let before = family.read(&mut trace).unwrap();
    let mut after = before.clone();
    assert!(after.set(Setting::DpiStageCount, Value::Number(3)));
    assert!(after.set(Setting::ActiveDpiStage, Value::Number(2)));
    // Same device, mask and active stage, but d2 has become uninitialized.
    // No SET is queued. Sending even one would fail the replay.
    ironclaw_snapshot(&mut trace, false);
    assert_eq!(
        family.write(&mut trace, &before, &after),
        Err(Error::ChangedMeanwhile)
    );
    trace.done();
}

#[test]
fn nightsword_rejects_a_dpi_edit_if_the_stage_colour_changed() {
    let family = mouse(0x1b5c);
    let mut trace = Replay::new(64, true);
    nightsword_snapshot(&mut trace, 0);
    let before = family.read(&mut trace).unwrap();
    let mut after = before.clone();
    assert!(after.set(Setting::DpiStage(1), Value::Number(1000)));
    // Synthetic concurrent change. The stage write would replace its RGB.
    nightsword_snapshot(&mut trace, 255);
    assert_eq!(
        family.write(&mut trace, &before, &after),
        Err(Error::ChangedMeanwhile)
    );
    trace.done();
}

#[test]
fn live_sensor_rejects_another_model_and_a_stale_stored_profile_reply() {
    let mut trace = Replay::new(64, true);
    identify(&mut trace, 0x1b5d, [0x24, 3, 5, 3]);
    let family = mouse(0x1b5c);
    assert_eq!(family.read(&mut trace), Err(Error::OtherModel));
    trace.expect(&[14, 19, 3], &[14, 19, 3, 1, 5]);
    assert_eq!(
        family.sensor(&mut trace, Sensor::LiftOff),
        Err(Error::UnexpectedReply)
    );
    trace.done();
}
