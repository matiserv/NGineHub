use super::*;
use std::collections::BTreeSet;

#[derive(Default)]
struct Fake(Vec<[u8; 65]>);
impl Transport for Fake {
    fn send(&mut self, report: &[u8; 65]) -> Result<(), Error> {
        self.0.push(*report);
        Ok(())
    }
}

#[test]
fn catalogue_status_requires_a_routable_controller_or_native_frame() {
    use ngine_ui::catalogue::Support;
    for row in crate::catalogue() {
        let (vid, pid) = row.usb.expect("missing Cooler Master USB variant");
        let controller = openrgb::Controller {
            name: row.name.clone(),
            location: format!(r"HID: \\?\hid#vid_{vid:04x}&pid_{pid:04x}&mi_01#simulation"),
            ..Default::default()
        };
        let sdk = crate::detect::matches(&controller);
        if sdk {
            assert_eq!(crate::detect::position(&controller), row.kind.art());
        }
        let native = Model::find(pid).is_some_and(|model| {
            assert_eq!(model.collection(pid).vid, vid);
            assert_eq!(row.kind, DeviceKind::Keyboard);
            let mut board = Live {
                model,
                device: Fake::default(),
                engaged: false,
                busy: || false,
            };
            let n = model.shape().spots().len();
            board
                .send(&Frame {
                    keys: Vec::new(),
                    zones: vec![Rgb(1, 2, 3); n],
                })
                .unwrap();
            n > 0 && !board.device.0.is_empty()
        });
        assert!(!(sdk && native), "two light routes for {}", row.name);
        assert_eq!(
            row.support != Support::Recognised,
            sdk || native || crate::mouse::has_settings(pid),
            "{}",
            row.name
        );
    }
}

#[test]
fn wired_boards_have_distinct_maps_and_releases() {
    for (pid, count, reports) in [
        (0x0069, 111, 10),
        (0x0157, 106, 11),
        (0x0159, 106, 11),
        (0x016b, 69, 5),
        (0x016d, 68, 5),
    ] {
        let model = Model::find(pid).unwrap();
        let _ = model.shape();
        assert_eq!(model.keys().len(), count);
        let mut keys = BTreeSet::new();
        let mut leds = BTreeSet::new();
        for &(key, address) in model.keys() {
            assert!(keys.insert(key) && leds.insert(address));
        }
        let mut board = Live {
            model,
            device: Fake::default(),
            engaged: false,
            busy: || false,
        };
        let frame = Frame {
            keys: Vec::new(),
            zones: vec![Rgb(1, 2, 3); count],
        };
        board.send(&frame).unwrap();
        board.send(&frame).unwrap();
        let sent = &board.device.0;
        assert_eq!(sent.len(), 2 + 2 * reports);
        match model {
            Model::Mk850 => {
                assert_eq!(sent[2][..8], [0, 0x56, 0x83, 1, 0, 1, 2, 3]);
                assert_eq!(sent[10][3], 9);
                assert_eq!(
                    sent[10][5..20],
                    [1, 2, 3, 1, 2, 3, 1, 2, 3, 0, 0, 0, 1, 2, 3]
                );
                assert_eq!(sent[11][..6], [0, 0x51, 0x28, 0, 0, 0xff]);
            }
            Model::Sk620 => {
                assert_eq!(sent[0][..3], [0, 0x41, 5]);
                assert_eq!(sent[1][9], 9);
                assert_eq!(sent[2][12], 193);
                assert_eq!(sent[2][25..28], [1, 2, 3]);
                assert_eq!(sent[3][3], 1);
                assert_eq!(sent[11][3], 9);
                assert_eq!(sent[12][..6], [0, 0x51, 0x28, 0, 0, 0xff]);
            }
            Model::Ck720 => {
                assert_eq!(sent[2][..12], [0, 0x56, 0x42, 0, 0, 2, 18, 0, 0, 1, 2, 3]);
                assert_eq!(sent[6][6..8], [8, 72]);
            }
            Model::Ck721 => {
                assert_eq!(sent[2][..11], [0, 12, 0x85, 0, 0, 0x1c, 1, 1, 2, 3, 255]);
                assert_eq!(sent[3][..9], [0, 12, 1, 0, 0, 1, 2, 3, 255]);
                assert_eq!(sent[6][2], 4);
            }
        }
        board.release().unwrap();
        let sent = &board.device.0;
        assert_eq!(
            sent.len(),
            2 + 2 * reports
                + match model {
                    Model::Mk850 => 2,
                    Model::Sk620 => 1,
                    _ => 5,
                }
        );
        let last = sent.last().unwrap();
        match model {
            Model::Sk620 => assert_eq!(last[..3], [0, 0x41, 0]),
            Model::Mk850 => assert_eq!(last[..6], [0, 0x51, 0x28, 0, 0, 1]),
            Model::Ck720 => assert!(last[9..].iter().all(|v| *v == 0)),
            Model::Ck721 => assert!(last[3..].iter().all(|v| matches!(*v, 0 | 255))),
        }
    }
    assert!(Model::find(0x01ee).is_none());
    assert!(Model::find(0x01c3).is_none());
}
