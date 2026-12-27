use super::*;
use ngine_core::device::{Magnetic, Value};

#[derive(Default)]
struct Fake {
    packets: Vec<Vec<u8>>,
    model: u16,
    version: u16,
    pressure: u16,
    bank: u8,
    damage: bool,
}
impl Port for Fake {
    fn feature_size(&self, id: u8) -> Option<usize> {
        Some(if id == 0 { 65 } else { 264 })
    }
    fn send_feature(&mut self, data: &[u8]) -> Result<(), Error> {
        if data[0] == 0 {
            assert_eq!(data.len(), 65);
            assert_eq!(data[1..9].iter().copied().fold(0u8, u8::wrapping_add), 255);
            if data[1] == 0x65 {
                assert_eq!(&data[2..6], &[0, 0, 9, 1]);
                self.pressure = u16::from_le_bytes([data[9], data[10]]);
            }
        }
        self.packets.push(data.to_vec());
        Ok(())
    }
    fn feature(&mut self, id: u8, length: usize) -> Result<Vec<u8>, Error> {
        assert_eq!((id, length), (0, 65));
        let req = &self.packets.last().unwrap()[1..];
        let mut data = vec![0; 65];
        let body = &mut data[1..];
        match req[0] {
            0x8f => {
                body[0] = 0x8f;
                body[1..3].copy_from_slice(&self.model.to_le_bytes());
                body[7..9].copy_from_slice(&self.version.to_le_bytes());
            }
            0x80 => body[..3].copy_from_slice(&[0x80, 1, 2]),
            0x85 => body[0] = 0x85,
            0x84 => {
                body[0] = 0x84;
                body[1] = self.bank;
                body[7] = 123 - self.bank;
            }
            0x8a | 0x89 => {
                if req[if req[0] == 0x89 { 2 } else { 3 }] == 0 {
                    body[38] = 5
                }
            }
            0xe5 if req[3] == 0 => {
                if self.model == 1466 {
                    body[9] = if req[1] == 0 { self.pressure as u8 } else { 6 };
                } else {
                    let v = if req[1] == 0 { self.pressure } else { 149 };
                    body[18..20].copy_from_slice(&v.to_le_bytes());
                    if self.damage && self.pressure == 300 {
                        body[0] = 99
                    }
                }
            }
            0xe5 => {}
            _ => panic!("unexpected request"),
        }
        Ok(data)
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
fn attack_shark_obeys_the_firmware_scale_and_checks_the_other_slots() {
    let key = Setting::Magnetic(265, Magnetic::Actuation);
    for (pid, model, version, value, count) in [
        (0x502d, 2844, 0x0507, 151, 300),
        (0x502d, 2902, 0x0401, 75, 150),
        (0x4015, 1466, 0x0201, 6, 14),
    ] {
        let mut bus = Fake {
            model,
            version,
            pressure: value,
            ..Default::default()
        };
        let before = shark::settings(&mut bus, pid, None).unwrap();
        let mut after = before.clone();
        assert!(after.set(key, Value::Number(150)));
        let written = shark::settings(&mut bus, pid, Some((&before, &after))).unwrap();
        assert_eq!(written.number(key), Some(150));
        assert_eq!(bus.pressure, count);
        assert_eq!(bus.packets.iter().filter(|p| p[1] == 0x65).count(), 1);
    }
    let mut bus = Fake {
        model: 2844,
        version: 0x0506,
        pressure: 123,
        damage: true,
        ..Default::default()
    };
    let before = shark::settings(&mut bus, 0x502d, None).unwrap();
    let mut after = before.clone();
    assert!(after.set(key, Value::Number(150)));
    bus.bank = 1;
    assert_eq!(
        shark::settings(&mut bus, 0x502d, Some((&before, &after))),
        Err(Error::ChangedMeanwhile)
    );
    assert_eq!(bus.pressure, 123);
    bus.bank = 0;
    assert_eq!(
        shark::settings(&mut bus, 0x502d, Some((&before, &after))),
        Err(Error::NotConfirmed)
    );
}

#[test]
fn unsupported_shark_revisions_stop_at_the_identification_command() {
    for (model, version) in [(2844, 0), (2902, 0x0299), (2552, 0x0500), (1, 0x0310)] {
        let mut bus = Fake {
            model,
            version,
            ..Default::default()
        };
        assert_eq!(
            shark::settings(&mut bus, 0x502d, None),
            Err(Error::OtherModel)
        );
        assert_eq!(bus.packets.len(), 1);
    }
}

#[test]
fn glorious_profile_and_polling_frames_exclude_wireless_receivers_and_bootloaders() {
    let mut n = 0;
    for (vid, pid, name) in models().filter(|(_, _, name)| name.starts_with("Glorious")) {
        let mut bus = Fake::default();
        let unit = Device::for_usb(&UsbInstance {
            vid,
            pid,
            id: "test".into(),
        })
        .unwrap();
        let active = unit.switch(&mut bus, 3).unwrap();
        assert_eq!(active.own_name, Some(name));
        let first = &bus.packets[0];
        if unit.wire == Wire::Hall {
            assert_eq!(first[..4], [0, 5, 2, 0]);
        } else {
            assert_eq!(first[..4], [7, 1, 3, 1]);
            assert_eq!(first.len(), 264);
        }
        if unit.wire != Wire::Third {
            let mut wanted = active.clone();
            assert!(wanted.set(Setting::PollingRate, Value::Number(250)));
            unit.polling(&mut bus, &active, &wanted).unwrap();
            let sent = &bus.packets[1];
            if unit.wire == Wire::Hall {
                assert_eq!(sent[..4], [0, 4, 2, 5])
            } else {
                assert_eq!(sent[8..10], [2, 1])
            }
        }
        n += 1;
    }
    assert_eq!(n, 81);
    for (vid, pid) in [
        (0x342d, 0xe3e6),
        (0x342d, 0xe3fb),
        (0x3794, 0xb314),
        (0x320f, 0xb007),
    ] {
        assert!(identify(vid, pid).is_none())
    }
}
