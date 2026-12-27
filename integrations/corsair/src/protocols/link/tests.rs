use super::*;
use ngine_core::config::Rgb;
use std::{cell::RefCell, collections::VecDeque, rc::Rc};

#[derive(Clone, Default)]
pub(super) struct Fake {
    pub room: usize,
    pub sent: Rc<RefCell<Vec<Vec<u8>>>>,
    pub features: Rc<RefCell<Vec<Vec<u8>>>>,
    pub replies: VecDeque<Vec<u8>>,
    pub stale: VecDeque<Vec<u8>>,
}

impl Port for Fake {
    fn room(&self) -> usize {
        self.room
    }
    fn send(&mut self, number: u8, data: &[u8]) -> Result<(), Error> {
        assert_eq!(data.len(), self.room);
        self.sent.borrow_mut().push([&[number][..], data].concat());
        Ok(())
    }
    fn receive(&mut self, wait: Duration) -> Result<Option<Vec<u8>>, Error> {
        if wait.is_zero() {
            return Ok(self.stale.pop_front());
        }
        assert!(wait <= TIMEOUT);
        let Some(mut data) = self.replies.pop_front().filter(|data| !data.is_empty()) else {
            return Ok(None);
        };
        if data.len() == SIZE && data[..3] == [0, 0, 0] {
            data[..3].copy_from_slice(&self.sent.borrow().last().unwrap()[1..4]);
        }
        Ok(Some(data))
    }
    fn send_feature(&mut self, number: u8, data: &[u8]) -> Result<(), Error> {
        self.features
            .borrow_mut()
            .push([&[number][..], data].concat());
        Ok(())
    }
    fn feature(&mut self, _: u8) -> Result<Vec<u8>, Error> {
        panic!("no feature reads")
    }
    fn pause(&mut self, _: Duration) {
        panic!("no delay")
    }
}

fn lease() -> Lease {
    Lease::claim(&Debt::fresh().0).unwrap()
}

fn ack() -> Vec<u8> {
    vec![0; SIZE]
}

fn fw(major: u8, minor: u8) -> Vec<u8> {
    let mut data = ack();
    data[4..8].copy_from_slice(&[major, minor, 0x10, 0x02]);
    data
}

fn list(kinds: &[(u8, u8)], serial: &[u8]) -> Vec<u8> {
    let mut data = vec![0, 1, 8, 0, 0x21, 0, kinds.len() as u8];
    for &(kind, variant) in kinds {
        if kind == 0 {
            data.extend([0; 8]);
        } else {
            data.extend([0, 0, kind, variant, 0, 0, 0, serial.len() as u8]);
            data.extend_from_slice(serial);
        }
    }
    data
}

fn script(mut inventory: Vec<u8>) -> Fake {
    let mut mode = ack();
    mode[4] = 1;
    let mut replies = VecDeque::from([fw(4, 1), mode, ack(), ack(), ack()]);
    if inventory.len() > SIZE {
        let mut tail = vec![0, 1, 8, 0];
        tail.extend(inventory.split_off(SIZE));
        tail.resize(SIZE, 0);
        replies.push_back(inventory);
        replies.push_back(tail);
    } else {
        inventory.resize(SIZE, 0);
        replies.push_back(inventory);
    }
    replies.extend((0..32).map(|_| ack()));
    Fake {
        room: SIZE,
        replies,
        ..Default::default()
    }
}

fn parse(data: &[u8]) -> Scan {
    Layout::parse(Firmware::parse(&fw(4, 1))?, data)
}
#[test]
fn shared_hub_is_never_taken_from_another_cooling_owner() {
    let mut port = script(list(&[(1, 0)], b"F"));
    port.replies[1][4] = 2;
    let sent = port.sent.clone();
    assert!(Hub::start(port, lease(), || false).is_err());
    assert_eq!(sent.borrow().len(), 2);
    assert!(sent.borrow().iter().all(|p| p[3] == 2));
}
#[test]
fn delayed_foreign_ack_never_settles_our_release() {
    let mut port = script(list(&[(10, 0), (1, 0)], b"F"));
    port.stale.push_back(vec![99; SIZE]);
    let mut hub = Hub::start(port, lease(), || false).unwrap();
    assert_eq!(hub.layout.len(), 34);
    assert!(hub.port.stale.is_empty());
    let mut foreign = ack();
    foreign[..3].copy_from_slice(&[0, 1, 6]);
    let mut refused = ack();
    refused[..4].copy_from_slice(&[0, 1, 1, 5]);
    hub.port.replies.push_front(refused);
    hub.port.replies.push_front(foreign);
    assert_eq!(hub.release(), Err(Error::NotConfirmed));
    assert!(hub.debt.is_owed());
    hub.release().unwrap();
}

#[test]
fn all_radiators_match_their_variant_and_real_led_count() {
    for (kind, names) in [
        (7, ["H100i", "H115i", "H150i", "H170i", "H100i", "H150i"]),
        (
            0x11,
            [
                "TITAN 240",
                "TITAN 280",
                "TITAN 360",
                "TITAN 420",
                "TITAN 240",
                "TITAN 360",
            ],
        ),
    ] {
        for (variant, expected) in names.into_iter().enumerate() {
            let layout = parse(&list(&[(kind, variant as u8)], b"AB")).unwrap();
            assert_eq!(layout.modules[0].name, expected);
            assert_eq!(layout.len(), 20);
        }
    }
}

#[test]
fn sparse_layout_excludes_unlit_fans_and_keeps_dark_pixels_under_lcd() {
    let mut slots = [(0, 0); 15];
    slots[..6].copy_from_slice(&[(1, 0), (2, 0), (3, 0), (4, 0), (15, 0), (19, 0)]);
    slots[12..].copy_from_slice(&[(17, 2), (6, 0), (15, 0)]);
    let layout = parse(&list(&slots, b"secret")).unwrap();
    let ports = layout.ports();
    let counts = argb::validate(&ports, &Default::default()).unwrap();
    assert_eq!(counts, [34, 18, 8, 8, 16, 24, 8]);
    assert_eq!(ports[4].id, "output/link/2/13");
    assert!(
        ports
            .iter()
            .all(|p| p.min == p.max && !p.label.contains("secret"))
    );
    assert!(layout.hidden());
    let mut frame = Frame {
        keys: vec![],
        zones: vec![Rgb(1, 2, 3); layout.len()],
    };
    frame.zones[84] = Rgb(11, 12, 13);
    let data = layout.frame(&frame).unwrap();
    assert_eq!(data.len(), 6 + 120 * 3);
    let cut = 6 + 84 * 3;
    assert_eq!(&data[cut - 3..cut], &[1, 2, 3]);
    assert_eq!(&data[cut..cut + 12], &[0; 12]);
    assert_eq!(&data[cut + 12..cut + 15], &[11, 12, 13]);
    assert!(layout.frame(&Frame::default()).is_err());
}

#[test]
fn match_firmware_slots_and_uniform_brightness_limit() {
    let slots = list(&[(1, 0); 24], b"F");
    for (major, minor, expected) in [(1, 8, 7), (2, 3, 7), (2, 4, 12), (4, 1, 12)] {
        let version = Firmware::parse(&fw(major, minor)).unwrap();
        let layout = Layout::parse(version, &slots);
        if expected == 7 {
            assert!(layout.is_err());
            let small = Layout::parse(version, &list(&[(1, 0); 14], b"F")).unwrap();
            assert_eq!(small.modules[7].port, 2);
            assert_eq!(small.brightness, 100);
        } else {
            let layout = layout.unwrap();
            assert_eq!(layout.modules[12].port, 2);
            assert_eq!(layout.brightness, 33);
        }
    }
    let layout = parse(&list(&[(2, 0); 8], b"F")).unwrap();
    assert_eq!(layout.brightness, 90);
    assert!(parse(&list(&[(15, 0); 25], b"F")).is_err());
}

#[test]
fn multi_report_inventory_color_chunks_and_single_release() {
    let inventory = list(&[(1, 0); 24], b"fan identifier");
    assert!(inventory.len() > SIZE);
    let port = script(inventory);
    let saved = port.clone();
    let mut hub = Hub::start(port, lease(), || false).unwrap();
    let frame = Frame {
        keys: vec![],
        zones: vec![Rgb(50, 60, 70); 816],
    };
    hub.send(&frame).unwrap();
    hub.release().unwrap();
    drop(hub);
    let sent = saved.sent.borrow();
    assert!(sent.iter().all(|r| r.len() == 513 && r[..3] == [0, 0, 1]));
    let headers: Vec<_> = sent.iter().map(|r| &r[3..5]).collect();
    assert_eq!(
        headers,
        [
            [2, 0x13],
            [2, 3],
            [1, 3],
            [5, 1],
            [0x0d, 1],
            [8, 1],
            [8, 1],
            [5, 1],
            [5, 1],
            [0x0d, 0],
            [6, 0],
            [7, 0],
            [7, 0],
            [7, 0],
            [7, 0],
            [5, 1],
            [1, 3],
        ]
    );
    assert_eq!(&sent[2][3..7], &[1, 3, 0, 2]);
    assert_eq!(&sent[4][3..6], &[13, 1, 0x36]);
    assert_eq!(&sent[9][3..6], &[13, 0, 0x22]);
    let payload: Vec<_> = sent[10..15]
        .iter()
        .flat_map(|r| r[5..].iter().copied())
        .collect();
    assert_eq!(&payload[..6], &[0x92, 9, 0, 0, 0x12, 0]);
    assert_eq!(&payload[6..2454], [16, 19, 23].repeat(816));
    assert!(payload[2454..].iter().all(|v| *v == 0));
    assert_eq!(&sent.last().unwrap()[3..7], &[1, 3, 0, 1]);
}

#[test]
fn malformed_inventory_and_unknown_variants_never_shift_following_fans() {
    let data = list(&[(1, 0), (0x11, 1)], b"ACB");
    for n in 0..data.len() {
        assert!(parse(&data[..n]).is_err());
    }
    for slot in [(1, 0xff), (17, 6), (0x05, 0), (0xff, 0)] {
        let port = script(list(&[slot, (2, 0)], b"F"));
        let copy = port.clone();
        assert!(matches!(
            Hub::start(port, lease(), || false),
            Err(Problem::Unsupported { slot: 1, .. })
        ));
        let sent = copy.sent.borrow();
        assert_eq!(&sent.last().unwrap()[3..7], &[1, 3, 0, 1]);
        assert!(sent.iter().all(|r| !matches!(r[3], 6 | 7)));
    }
    assert!(matches!(
        parse(&list(&[(4, 0), (19, 0)], b"N")),
        Err(Problem::NoLights)
    ));
}

#[test]
fn error_including_lost_mode_ack_restores_hardware() {
    for step in [2, 4, 5, 8, 9] {
        let mut port = script(list(&[(15, 0)], b"F"));
        port.replies[step] = if step == 2 {
            vec![]
        } else {
            let mut e = ack();
            e[3] = 5;
            e
        };
        let copy = port.clone();
        let result = Hub::start(port, lease(), || false).and_then(|mut hub| {
            hub.send(&Frame {
                keys: vec![],
                zones: vec![Rgb(5, 6, 7); 8],
            })?;
            Ok(())
        });
        assert!(result.is_err());
        assert_eq!(&copy.sent.borrow().last().unwrap()[3..7], &[1, 3, 0, 1]);
    }
}

#[test]
fn no_packets_for_rivals_wrong_sizes_or_other_pids() {
    let port = script(list(&[(1, 0)], b"F"));
    let copy = port.clone();
    assert!(Hub::start(port.clone(), lease(), || true).is_err());
    assert!(Hub::start(Fake { room: 64, ..port }, lease(), || false).is_err());
    assert!(copy.sent.borrow().is_empty());
    for (vid, pid) in [(0, HUB), (CORSAIR, 0xffff)] {
        let usb = UsbInstance {
            vid,
            pid,
            id: String::new(),
        };
        assert!(matches!(open_lights(&usb), Err(Error::OtherModel)));
    }
    let current = lease();
    assert!(Lease::claim(&current.0).is_err());
}
