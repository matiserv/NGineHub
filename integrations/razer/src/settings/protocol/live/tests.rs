use super::super::{Report, checksum};
use super::*;

#[derive(Default)]
struct Fixture {
    active: Vec<u8>,
    lengths: [u8; 3],
    sent: Vec<Vec<u8>>,
    changed: bool,
}

impl Transport for Fixture {
    fn exchange(&mut self, q: &Report) -> Result<Report, Error> {
        assert_eq!(q[1], 31);
        assert_eq!(q[88], checksum(q));
        let mut r = *q;
        r[0] = 2;
        r[8..88].fill(0);
        let data = match (q[6], q[7]) {
            (0, 0xb5) => vec![3, 3, 0, 45, 0, 0, 0, 60],
            (15, 0x88) => vec![
                3,
                27,
                self.lengths[1],
                28,
                self.lengths[2],
                26,
                self.lengths[0],
            ],
            (15, 8) => {
                assert_eq!(&q[8..10], &[3, 26]);
                self.lengths = [q[10], q[12], q[14]];
                self.sent.push(q[8..15].to_vec());
                vec![]
            }
            (15, 0x80) => vec![4, 1, 3, 0, 0],
            (15, 0x81) => vec![4, 0, 1, 8],
            (15, 0x82) => {
                assert_eq!(&q[8..10], &[0, 4]);
                self.active.clone()
            }
            (15, 2) => {
                assert_eq!(q[8], 0);
                assert_eq!(q[9], 4);
                let cmd = q[8..8 + usize::from(q[5])].to_vec();
                self.sent.push(cmd.clone());
                if !self.changed {
                    self.active = cmd;
                }
                vec![]
            }
            other => panic!("Unexpected command {other:?}"),
        };
        r[5] = data.len() as u8;
        r[8..8 + data.len()].copy_from_slice(&data);
        r[88] = checksum(&r);
        Ok(r)
    }
}

fn usb() -> UsbInstance {
    UsbInstance {
        vid: 0x1532,
        pid: 0x0063,
        id: "mock".into(),
    }
}

#[test]
fn failed_restore_keeps_the_original_across_handles_and_respects_new_owner() {
    struct Sleeping;
    impl Transport for Sleeping {
        fn exchange(&mut self, _: &Report) -> Result<Report, Error> {
            Err(Error::Asleep)
        }
    }
    let id = "fixture-restore";
    let saved = vec![0, 4, 0, 0, 0, 0];
    let last = vec![0, 4, 1, 0, 0, 1, 25, 26, 27];
    for conflict in [false, true] {
        let mut regions = [Region {
            saved: saved.clone(),
            last: Some(last.clone()),
        }];
        assert_eq!(
            restore_regions(id, 31, &mut Sleeping, &mut regions),
            Err(Error::Asleep)
        );
        assert_eq!(regions[0].last.as_ref(), Some(&last));
        let mut new = Fixture {
            active: last.clone(),
            ..Fixture::default()
        };
        if conflict {
            new.active[6] = 100;
        }
        let result = retry_release(id, 31, &mut new);
        if conflict {
            assert_eq!(result, Err(Error::ChangedMeanwhile));
            assert!(new.sent.is_empty());
        } else {
            assert_eq!(result, Ok(()));
            assert_eq!(new.active, saved);
        }
        assert!(!OWED.lock().unwrap().contains_key(id));
    }
}

#[test]
fn no_pid_uses_two_rgb_drivers() {
    for model in crate::catalog::MODELS {
        assert!(
            !(supports(model.pid) && model.shared_rgb),
            "{:04X}",
            model.pid
        );
    }
    assert!(supports(0x0f2c));
    assert!(!supports(0x0f1f));
    assert!(!supports(0xffff));
}

#[test]
fn direct_mode_left_by_closed_program_can_be_reclaimed() {
    let mut device = Fixture {
        active: vec![0, 4, 8, 0, 0, 0],
        ..Fixture::default()
    };
    let mut output = Device::prepare(&usb(), &mut device, 31).unwrap();
    output
        .apply(
            &mut device,
            &Frame {
                zones: vec![Rgb(1, 2, 3)],
                keys: vec![],
            },
        )
        .unwrap();
    assert_eq!(device.sent.len(), 1);
}
#[test]
fn another_controller_taking_over_before_or_during_a_stream_stops_writes() {
    let frame = Frame {
        zones: vec![Rgb(1, 2, 3)],
        keys: vec![],
    };
    for during in [false, true] {
        let mut f = Fixture {
            active: vec![0, 4, 0, 0, 0, 0],
            ..Fixture::default()
        };
        let mut output = Device::prepare(&usb(), &mut f, 31).unwrap();
        if during {
            output.apply(&mut f, &frame).unwrap();
            output.checked = Some(Instant::now() - Duration::from_secs(1));
        }
        f.active = vec![0, 4, 8, 0, 0, 0];
        let other = Frame {
            zones: vec![Rgb(3, 4, 5)],
            keys: vec![],
        };
        assert!(matches!(
            output.apply(&mut f, &other),
            Err(Error::ChangedMeanwhile)
        ));
        assert_eq!(f.sent.len(), usize::from(during));
    }
}

#[test]
fn shared_color_is_volatile_and_restored_only_while_owned() {
    let saved = vec![0, 4, 0, 0, 0, 0];
    let mut f = Fixture {
        active: saved.clone(),
        ..Fixture::default()
    };
    let mut d = Device::prepare(&usb(), &mut f, 31).unwrap();
    let frame = Frame {
        zones: vec![Rgb(1, 2, 3)],
        keys: vec![],
    };
    d.apply(&mut f, &frame).unwrap();
    d.apply(&mut f, &frame).unwrap();
    assert_eq!(f.sent, vec![vec![0, 4, 1, 0, 0, 1, 1, 2, 3]]);
    d.regions[0]
        .restore(&mut Session { device: &mut f }, 31)
        .unwrap();
    assert_eq!(f.active, saved);
    d.apply(&mut f, &frame).unwrap();
    f.active[7] = 19;
    assert_eq!(
        d.regions[0].restore(&mut Session { device: &mut f }, 31),
        Err(Error::ChangedMeanwhile)
    );
    assert_eq!(f.active[7], 19);
    assert_eq!(f.sent.len(), 3);
}

#[test]
fn unsupported_or_malformed_region_is_not_overwritten() {
    for active in [
        vec![0, 4, 7, 0, 0, 0],
        vec![1, 4, 1, 0, 0, 0],
        vec![0, 4, 1, 0, 0, 2],
        vec![0, 5, 0, 0, 0, 0],
    ] {
        let mut f = Fixture {
            active,
            ..Fixture::default()
        };
        assert!(Device::prepare(&usb(), &mut f, 31).is_err());
        assert!(f.sent.is_empty());
    }
}

#[test]
fn wireless_config_is_preserved_resized_and_rechecked() {
    let mut f = Fixture {
        lengths: [32, 0, 0],
        ..Fixture::default()
    };
    let mut s = Session { device: &mut f };
    let p = Ports::read(&mut s).unwrap();
    assert_eq!(p.physical, [45, 0, 60]);
    assert_eq!(p.configured, [32, 0, 0]);
    let descriptors = p.descriptors("razer-wireless-fixture");
    let lengths = argb::validate(&descriptors, &Default::default()).unwrap();
    assert_eq!(lengths, [32, 0, 60]);
    p.resize(&mut s, [32, 0, 60]).unwrap();
    assert!(f.sent.is_empty());
    let mut s = Session { device: &mut f };
    assert!(p.resize(&mut s, [121, 0, 60]).is_err());
    assert!(p.resize(&mut s, [12, 15, 60]).is_err());
    p.resize(&mut s, [120, 0, 120]).unwrap();
    assert_eq!(p.resize(&mut s, [110, 0, 60]), Err(Error::ChangedMeanwhile));
    assert_eq!(f.sent, vec![vec![3, 26, 120, 27, 0, 28, 120]]);
}

#[test]
fn wireless_rejects_duplicate_selectors_and_budget_overflows() {
    let d = [3, 3, 0, 60, 0, 60, 0, 120];
    let c = [3, 26, 0, 27, 0, 28, 0];
    assert!(Ports::decode(&d, &c).is_ok());
    assert!(Ports::decode(&d, &[3, 26, 0, 26, 0, 28, 0]).is_err());
    assert!(Ports::decode(&d, &[3, 26, 70, 27, 51, 28, 120]).is_err());
    assert!(Ports::decode(&[3, 3, 0, 61, 0, 60, 0, 120], &c).is_err());
    assert!(Ports::decode(&[3, 3, 0, 0, 0, 0, 0, 121], &c).is_err());
}

#[test]
fn wireless_zeroes_unused_leds_and_latches_only_the_last_packet() {
    let colors = [Rgb(1, 2, 3), Rgb(4, 5, 6), Rgb(7, 8, 9)];
    let frames = rows([1, 0, 2], &colors).unwrap();
    assert_eq!(&frames[0][..9], &[0, 4, 0, 0, 0, 119, 1, 2, 3]);
    assert!(frames[0][9..].iter().all(|n| *n == 0));
    assert_eq!(&frames[1][..6], &[0, 4, 1, 1, 0, 119]);
    assert!(frames[1][6..].iter().all(|n| *n == 0));
    assert_eq!(&frames[2][..12], &[0, 0x84, 2, 2, 0, 119, 4, 5, 6, 7, 8, 9]);
    assert!(rows([1, 1, 2], &colors).is_err());
    assert!(rows([120, 120, 1], &[Rgb(0, 0, 0); 241]).is_err());
}
