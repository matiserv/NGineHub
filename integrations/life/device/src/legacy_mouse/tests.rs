use super::*;
use ngine_core::device::Value;

#[test]
fn temporary_shift_requires_readback_and_a_known_profile() {
    struct Dpi([u8; 3], u8);
    impl Port for Dpi {
        fn request(&mut self, frame: &[u8]) -> Result<Vec<u8>, Error> {
            match frame {
                [16, 0, 0x81, 0x0f, 0, 0, 0] => Ok(self.0.to_vec()),
                [16, 0, 0x83, 0x63, 0, 0, 0] => Ok(vec![self.1, 0, self.1, 0]),
                [17, 0, 0x82, 0x63, x, 0, y, 0, ..] if x == y => {
                    self.1 = *x;
                    Ok(vec![0; 3])
                }
                _ => panic!("unexpected command {frame:?}"),
            }
        }
    }
    let mut device = Dpi([1, 4, 0], 16);
    let (page, old) = live_resolution(&mut device, G700S).unwrap();
    assert_eq!(old, 800);
    set_live(&mut device, 400).unwrap();
    assert_eq!(live_resolution(&mut device, G700S), Ok((page, 400)));
    device.0[1] += 1;
    assert_ne!(live_resolution(&mut device, G700S), Ok((page, 400)));
    device.0 = [0xff; 3];
    assert_eq!(
        live_resolution(&mut device, G700S),
        Err(Error::EmptyProfile)
    );
    for pid in [G400, G700S, G500S] {
        assert!(
            Mouse::new(pid, "mouse".into())
                .unwrap()
                .dpi_shift()
                .is_some()
        );
    }
    for pid in [0xc24c, G9, C531] {
        assert!(
            Mouse::new(pid, "mouse".into())
                .unwrap()
                .dpi_shift()
                .is_none()
        );
    }
}
struct Fake(Vec<Vec<u8>>);
impl Port for Fake {
    fn request(&mut self, frame: &[u8]) -> Result<Vec<u8>, Error> {
        self.0.push(frame.to_vec());
        match frame {
            [16, 0, 0x83, 0x63, 0, 0, 0] => Ok(vec![16, 0, 16, 0]),
            [17, 0, 0x82, 0x63, ..] => Ok(vec![0; 3]),
            _ => Err(Error::UnexpectedReply),
        }
    }
}

#[test]
fn g9x_mw3_reads_sensor_and_rate_from_hidpp_1_registers() {
    // libratbag #959, ratbagd-45e00ac.log, 046d:c249.
    struct Replay;
    impl Port for Replay {
        fn request(&mut self, frame: &[u8]) -> Result<Vec<u8>, Error> {
            let reply = match frame {
                [0x10, 0, 0x83, 0x63, 0, 0, 0] => {
                    let mut data = vec![0; 20];
                    data[..10].copy_from_slice(&[0x11, 0, 0x83, 0x63, 0x6a, 0, 0x6a, 0, 0x80, 1]);
                    data
                }
                [0x10, 0, 0x81, 0x64, 0, 0, 0] => vec![0x10, 0, 0x81, 0x64, 1, 0, 0],
                [0x10, 0, 0x81, 0x0f, 0, 0, 0] => vec![0x10, 0, 0x81, 0x0f, 0, 0, 0],
                [0x10, 0, 0x83, 0xa2, ..] => return Err(Error::Unavailable),
                _ => panic!("unexpected register request {frame:02x?}"),
            };
            matches_answer(frame, &reply).unwrap()
        }
    }
    let settings = read(&mut Replay, 0xc249).unwrap();
    assert!(settings.details.iter().any(|(_, v)| v == "2500 × 2500"));
    assert!(settings.details.iter().any(|(_, v)| v == "1000 Hz"));
    assert!(settings.value(DPI).is_none());
}

#[test]
fn separate_g400_protocol_roundtrips_and_preserves_frozen_mode() {
    let normal = g400_state(2, 3).unwrap();
    assert_eq!(normal.number(DPI), Some(400));
    assert_eq!(g400_packet(DPI, &normal).unwrap(), [0x8e, 3]);
    assert_eq!(
        g400_packet(Setting::PollingRate, &normal).unwrap(),
        [0x20, 2]
    );
    assert!(g400_state(0, 7).unwrap().value(DPI).is_none());
    assert!(g400_state(0, 8).is_err());
    assert!(Mouse::new(0xc24c, "g400s".into()).is_some());
}

#[test]
fn only_equal_axes_on_the_two_supported_models_can_be_written() {
    let mut f = Fake(vec![]);
    let before = read(&mut f, G500S).unwrap();
    let mut after = before.clone();
    assert!(after.set(DPI, Value::Number(1200)));
    for pid in [G5, G9, 0xc066, 0xc06b, 0xc068, 0xc249] {
        assert!(write_dpi(&mut f, pid, &before, &after).is_err());
    }
    assert!(f.0.iter().all(|v| v[0] == 16));
    for pid in [G500S, G700S] {
        write_dpi(&mut f, pid, &before, &after).unwrap();
        let data = f.0.last().unwrap();
        assert_eq!(data.len(), 20);
        assert_eq!(data[..8], [17, 0, 130, 99, 24, 0, 24, 0]);
        assert!(data[8..].iter().all(|v| *v == 0));
    }
}

#[test]
fn long_answers_must_match_the_register_and_device() {
    let request = [16, 0, 131, 99, 0, 0, 0];
    assert!(matches_answer(&request, &[17, 1, 131, 99, 0, 0, 0]).is_none());
    assert!(
        matches_answer(&request, &[17, 0, 131, 99, 0])
            .unwrap()
            .is_err()
    );
    assert!(
        matches_answer(&request, &[16, 0, 143, 131, 99, 2])
            .unwrap()
            .is_err()
    );
    assert_eq!(dpi(G5, 0x83), Some(2000));
    assert_eq!(dpi(G9, 0x8f), Some(3200));
    assert_eq!(dpi(0xc066, 110), Some(5700));
    assert_eq!(dpi(0xc068, 242), Some(5700));
}
