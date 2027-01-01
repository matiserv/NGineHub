use super::*;

fn firmware() -> Reply {
    let mut reply = [0; 64];
    reply[..6].copy_from_slice(b"4.16.8");
    reply
}

fn calibration(request: &Request, min: u16, max: u16) -> Reply {
    assert_eq!(&request[..3], &[0, 0xda, 4]);
    let mut reply = [0; 64];
    for (i, key) in [4, 7, 22, 26].into_iter().enumerate() {
        let start = i * 5;
        assert_eq!(&request[start + 3..start + 8], &[key, 0, 0, 0, 0]);
        reply[start] = key;
        reply[start + 1..start + 3].copy_from_slice(&max.to_le_bytes());
        reply[start + 3..start + 5].copy_from_slice(&min.to_le_bytes());
    }
    reply
}

fn start(request: &Request) -> Result<Reply, Error> {
    Ok(if request[1] == 0x90 {
        assert_eq!(request, &query(0x90, 0));
        firmware()
    } else {
        calibration(request, 500, 2500)
    })
}

fn bank(request: &Request) -> Reply {
    assert_eq!(&request[..2], &[0, 0xd7]);
    let mut reply = [0; 64];
    reply[..28].fill(5);
    let at = (usize::from(request[2]) - 1) * 14;
    for (index, adc) in [(16, 1000u16), (29, 100), (30, 1500), (31, 2800)] {
        if (at..at + 14).contains(&index) {
            let pos = 28 + (index - at) * 2;
            reply[pos..pos + 2].copy_from_slice(&adc.to_le_bytes());
        }
    }
    reply
}

#[test]
fn apex_requires_exact_command_collection_and_known_firmware() {
    let mut caps = hid::Shape {
        input: 65,
        output: 65,
        feature: 643,
        reports: vec![('i', 0), ('o', 0)],
    };
    for pid in [0x1610, 0x1614, 0x1640] {
        assert!(compatible(0x1038, pid, 0xffc0, 1, &caps));
    }
    for pid in [0x1628, 0x1642, 0x1612] {
        assert!(!compatible(0x1038, pid, 0xffc0, 1, &caps));
    }
    assert!(!compatible(0x1038, 0x1610, 0xffc0, 2, &caps));
    caps.feature = 645;
    assert!(!compatible(0x1038, 0x1610, 0xffc0, 1, &caps));
    let denied = Sensors::open(Mapping::default().keys, |request| {
        assert_eq!(request, &query(0x90, 0));
        let mut reply = firmware();
        reply[5] = b'9';
        Ok(reply)
    });
    assert!(matches!(denied, Err(Error::OtherModel)));
}

#[test]
fn scans_filtered_values_by_sensor_and_renews_extrema() {
    let mut sensors = Sensors::open(Mapping::default().keys, start).unwrap();
    let mut next = 1;
    let sample = sensors
        .scan(|request| {
            assert_eq!(request[2], next);
            next += 1;
            Ok(bank(request))
        })
        .unwrap();
    assert_eq!(next, 6);
    assert_eq!(sample, [0, 65535, 32768, 16384, 0, 0, 0, 0, 0, 0]);
    sensors.refreshed -= Duration::from_secs(3);
    let changed = sensors
        .scan(|request| {
            Ok(if request[1] == 0xda {
                calibration(request, 1000, 2000)
            } else {
                bank(request)
            })
        })
        .unwrap();
    assert_eq!(changed[3], 0);
}

#[test]
fn invalid_keys_missing_calibration_or_a_late_bank_never_produce_a_frame() {
    for key in [0xf0, 0x3a, 4] {
        let mut keys = Mapping::default().keys;
        keys[1] = key;
        assert!(Sensors::open(keys, |_| unreachable!()).is_err());
    }
    for (min, max, id) in [(2000, 1500, 4), (1500, 1500, 4), (500, 2000, 5)] {
        let rejected = Sensors::open(Mapping::default().keys, |request| {
            if request[1] == 0x90 {
                return Ok(firmware());
            }
            let mut answer = calibration(request, min, max);
            answer[0] = id;
            Ok(answer)
        });
        assert!(matches!(rejected, Err(Error::UnexpectedReply)));
    }
    for malformed in [true, false] {
        let mut sensors = Sensors::open(Mapping::default().keys, start).unwrap();
        assert!(
            sensors
                .scan(|request| {
                    assert!(request[2] <= 4);
                    let mut answer = bank(request);
                    if request[2] == 4 {
                        if !malformed {
                            return Err(Error::Unavailable);
                        }
                        answer[63] = 1;
                    }
                    Ok(answer)
                })
                .is_err()
        );
    }
}
