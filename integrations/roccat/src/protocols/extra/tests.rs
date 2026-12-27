use super::*;
use crate::protocols::fake::Fake;
use ngine_core::{config::Rgb, device::Value, lights::Output, live::Frame};

fn lamp(p: Product, spy: &Fake, id: &str) -> live::Live {
    live::Live::new(p, Box::new(spy.clone()), id, || false)
}

fn frame() -> Frame {
    Frame {
        keys: vec![],
        zones: (1..=5).map(|i| Rgb(i, i + 10, i + 20)).collect(),
    }
}

#[test]
fn air_packets_are_volatile_and_do_not_touch_profiles_or_system_commands() {
    for (model, target, offset) in [
        (Product::BurstCable, 0, 5),
        (Product::BurstReceiver, 1, 5),
        (Product::XpCable, 0, 8),
        (Product::XpReceiver, 1, 8),
    ] {
        let spy = Fake::new(|state, p| {
            let mut answer = xp_air::packet(p[1], p[2], 8, &[1; 9]);
            answer[13] = 1;
            state.features.insert(6, answer.to_vec());
        });
        let mut lights = lamp(model, &spy, &format!("mouse-{model:?}"));
        lights.send(&frame()).unwrap();
        lights.send(&frame()).unwrap();
        lights.release().unwrap();
        let reports = spy.sent();
        assert!(
            reports
                .iter()
                .all(|p| p.len() == 30 && p[0] == 6 && matches!(p[2], 0 | 0x44 | 0x4d | 0x4e))
        );
        let colours: Vec<_> = reports.iter().filter(|p| p[2] == 0x4d).collect();
        assert_eq!(colours.len(), 2);
        assert_eq!(colours[0][1], target);
        assert_eq!(&colours[0][offset..offset + 3], &[1, 11, 21]);
        assert_eq!(
            reports.last().unwrap(),
            &xp_air::packet(target, 0x4e, 6, &[0, 0, 0, 255])
        );
    }
}

#[test]
fn headset_frames_black_out_on_release_without_writing_a_profile() {
    for (model, header) in [
        (Product::EloUsb, &[0xff, 4, 0, 0][..]),
        (Product::EloAir, &[0, 0xff, 4, 0, 0][..]),
        (Product::SynAir, &[0, 0xfe, 3, 0, 0][..]),
    ] {
        let spy = Fake::default();
        let mut lights = lamp(model, &spy, &format!("headset-{model:?}"));
        lights.send(&frame()).unwrap();
        assert_eq!(lights.refresh_at().is_some(), model == Product::SynAir);
        let data = spy.sent();
        let image = data.last().unwrap();
        assert!(image.starts_with(header));
        assert_eq!(&image[header.len()..header.len() + 3], &[1, 11, 21]);
        if model == Product::SynAir {
            assert_eq!(&image[8..11], &[2, 12, 22]);
        }
        drop(lights);
        let data = spy.sent();
        let off = data.last().unwrap();
        assert!(off.starts_with(header) && off[header.len()..].iter().all(|v| *v == 0));
    }
}

#[test]
fn dock_and_torch_use_different_frame_formats() {
    let spy = Fake::default();
    let mut dock = lamp(Product::Dock, &spy, "test-dock");
    dock.send(&frame()).unwrap();
    drop(dock);
    let data = spy.sent();
    assert_eq!(
        data[1],
        [
            3, 1, 11, 21, 255, 2, 12, 22, 255, 3, 13, 23, 255, 4, 14, 24, 255
        ]
    );
    assert!(
        data[2][1..]
            .as_chunks::<4>()
            .0
            .iter()
            .all(|p| *p == [0, 0, 0, 255])
    );
    let spy = Fake::default();
    let mut torch = lamp(Product::Torch, &spy, "test-torch");
    torch.send(&frame()).unwrap();
    drop(torch);
    let data = spy.sent();
    assert_eq!(data[4], [0, 0x80, 0, 2, 5, 0]);
    assert_eq!(data[6], [0, 0x80, 0, 0, 0, 0]);
}

#[test]
fn battery_ignores_invalid_first_reports_after_reconnection_and_keeps_real_zero() {
    let mut fake = Fake::default();
    for _ in 0..7 {
        fake.0
            .borrow_mut()
            .inputs
            .push_back(vec![0, 0x8a, 7, 6, 0, 6]);
    }
    fake.0
        .borrow_mut()
        .inputs
        .push_back(vec![0, 0x8a, 7, 6, 0, 0]);
    assert_eq!(Product::EloAir.power(&mut fake).unwrap().percent, 0);
    assert_eq!(fake.sent().len(), 8);
    fake.0
        .borrow_mut()
        .inputs
        .push_back(vec![0, 0xe6, 6, 4, 0, 0]);
    assert_eq!(Product::EloAir.power(&mut fake), Err(Error::Asleep));
    fake.0
        .borrow_mut()
        .inputs
        .push_back(vec![0xa1, 7, 6, 0x20, 0, 0, 0, 0, 0, 0, 5]);
    assert_eq!(Product::SynAir.power(&mut fake).unwrap().percent, 100);
    fake.0.borrow_mut().inputs.push_back(vec![0xa1, 7, 6, 0x20]);
    assert_eq!(
        Product::SynAir.power(&mut fake),
        Err(Error::UnexpectedReply)
    );
}

#[test]
fn elo_air_timeout_is_in_big_endian_seconds_and_marked_as_not_read_back() {
    let mut port = Fake::new(|state, data| {
        let response = if data[1] == 0x8a {
            vec![0x8a, 7, 6, 0, 3]
        } else {
            vec![0xa1, 4, 6, 0x54]
        };
        state.inputs.push_back(response);
    });
    let headset = Headset {
        model: Product::EloAir,
        minutes: Mutex::new(None),
    };
    let s = crate::protocols::change(
        &headset,
        &mut port,
        &[(Setting::SleepTime, Value::Number(12))],
    )
    .unwrap();
    assert_eq!(s.origin, Origin::Remembered);
    assert_eq!(s.not_reported, [Setting::SleepTime]);
    assert!(
        port.sent()
            .iter()
            .any(|p| p.starts_with(&[0, 0xa1, 4, 6, 0x54, 2, 0xd0]))
    );
}

#[test]
fn an_external_session_prevents_all_output() {
    let spy = Fake::default();
    let mut lights = live::Live::new(
        Product::Dock,
        Box::new(spy.clone()),
        "external-dock",
        || true,
    );
    assert_eq!(lights.send(&frame()), Err(Error::Unavailable));
    drop(lights);
    assert!(spy.sent().is_empty());
}
