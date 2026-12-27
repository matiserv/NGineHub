use super::*;
use ngine_core::{config::Rgb, live::Frame};
use std::sync::Arc;

#[derive(Default)]
struct Bus {
    reports: Vec<Vec<u8>>,
    fault: Option<usize>,
    paired: u16,
    wrong_reply: bool,
    event: bool,
    not_connected: bool,
    wrong_feature: bool,
}

#[derive(Clone, Default)]
struct Fake(Arc<Mutex<Bus>>);

impl Fake {
    fn reports(&self) -> Vec<Vec<u8>> {
        self.0.lock().unwrap().reports.clone()
    }

    fn lamp(&self, id: &str, kind: Kind) -> live::Live<Fake> {
        let peer = Peer {
            kind,
            pid: 0,
            path: 0,
            serial: Vec::new(),
        };
        live::Live::new(self.clone(), peer, 0, id, || false)
    }
}

impl Port for Fake {
    fn room(&self) -> usize {
        64
    }
    fn pause(&mut self, _: Duration) {
        unreachable!()
    }
    fn send(&mut self, n: u8, data: &[u8]) -> Result<(), Error> {
        assert!(data.len() <= self.room());
        let mut bus = self.0.lock().unwrap();
        bus.reports.push([&[n][..], data].concat());
        if bus.fault == Some(bus.reports.len()) {
            return Err(Error::Unavailable);
        }
        Ok(())
    }
    fn receive(&mut self, wait: Duration) -> Result<Option<Vec<u8>>, Error> {
        if wait.is_zero() {
            return Ok(None);
        }
        let mut bus = self.0.lock().unwrap();
        if std::mem::take(&mut bus.event) {
            return Ok(Some(vec![9, 1, 8, 7, 0]));
        }
        let data = &bus.reports.last().unwrap()[1..];
        let mut response = vec![0; 64];
        if bus.wrong_reply {
            return Ok(Some(vec![0; 2]));
        }
        if data[0] == 8 {
            response[1] = data[1];
            response[6] = match data[1] {
                3 => u8::from(!bus.not_connected),
                4 => 67,
                _ => 0,
            };
        } else if data[2] == 2 {
            response[1] = data[3];
            match data[3] {
                2 => response[3] = 3,
                8 => {
                    let [lo, hi] = bus.paired.to_le_bytes();
                    response[5] = 1;
                    response[7..17].copy_from_slice(&[1, 0x1c, 0x1b, 0, 0, lo, hi, 2, 1, 77]);
                }
                _ => {}
            }
        } else {
            response[..4].copy_from_slice(&[data[0], 0, 1, data[3]]);
            if data[3] == 2 {
                response[5..7].copy_from_slice(&800u16.to_le_bytes());
            }
        }
        Ok(Some(response))
    }
    fn send_feature(&mut self, n: u8, data: &[u8]) -> Result<(), Error> {
        self.send(n, data)
    }
    fn feature(&mut self, _: u8) -> Result<Vec<u8>, Error> {
        let bus = self.0.lock().unwrap();
        let mut data = bus.reports.last().unwrap()[1..].to_vec();
        if bus.wrong_feature {
            data[0] = 0;
        }
        data[8] = 1;
        data[4] = 3;
        Ok(data)
    }
}

fn frame() -> Frame {
    Frame {
        keys: vec![(4, Rgb(1, 2, 3)), (44, Rgb(4, 5, 6)), (225, Rgb(7, 8, 9))],
        zones: vec![Rgb(1, 2, 3), Rgb(4, 5, 6), Rgb(7, 8, 9)],
    }
}

#[test]
fn headset_uses_numbered_reports_and_returns_to_hardware_once() {
    let spy = Fake::default();
    let mut lamp = spy.lamp("hs80", Kind::Hs80);
    lamp.send(&frame()).unwrap();
    lamp.release().unwrap();
    drop(lamp);
    assert_eq!(
        spy.reports(),
        vec![
            vec![0xc8, 0],
            vec![0xc8, 1],
            vec![0xc9, 0x64],
            vec![0xc9, 0x66],
            vec![0xcb, 3, 0x1c, 1, 0x16, 2, 0x17, 3],
            vec![0xc8, 0]
        ]
    );
}

#[test]
fn dark_core_requires_feature_identity_and_uses_three_zone_types() {
    let mut spy = Fake::default();
    spy.0.lock().unwrap().wrong_feature = true;
    assert!(matches!(
        Kind::DarkCore.probe(&mut spy, 0x1b4b),
        Err(Error::OtherModel)
    ));
    assert_eq!(spy.reports().len(), 1);
    spy.0.lock().unwrap().wrong_feature = false;
    let peer = Kind::DarkCore.probe(&mut spy, 0x1b4b).unwrap();
    assert_eq!(peer.battery(&mut spy), Ok(Some(75)));
    let mut lamp = spy.lamp("dark-core", Kind::DarkCore);
    lamp.send(&frame()).unwrap();
    drop(lamp);
    let data = spy.reports();
    assert_eq!(data[3], [0, 7, 4, 2]);
    assert_eq!(
        data[4],
        [0, 7, 0xaa, 0, 0, 1, 7, 0, 0, 100, 1, 2, 3, 1, 2, 3, 3]
    );
    assert_eq!((data[5][5], data[5][16]), (4, 5));
    assert_eq!((data[6][5], data[6][16]), (2, 4));
    assert_eq!(data[7], [0, 7, 4, 1]);
}

#[test]
fn clipper_has_a_complete_colour_payload_split_at_hid_boundaries() {
    let spy = Fake::default();
    let mut lamp = spy.lamp("clipper", Kind::Clipper);
    lamp.send(&frame()).unwrap();
    assert!(lamp.refresh_at().is_some());
    lamp.release().unwrap();
    let data = spy.reports();
    assert_eq!(data[0], [0, 0, 1, 1, 1, 3, 0, 2]);
    assert_eq!(data[1], [0, 0, 1, 1, 13, 1, 0x22]);
    assert_eq!(data[2][4..6], [6, 1]);
    assert!(data[3..10].iter().all(|r| r[4..6] == [7, 1]));
    let payload: Vec<_> = data[2..10]
        .iter()
        .flat_map(|r| r[6..].iter().copied())
        .collect();
    assert_eq!(payload.len(), 419);
    assert_eq!(&payload[..6], &[0x9d, 1, 0, 0, 0x12, 0]);
    let image = &payload[6..];
    for offset in [0, 3, 132] {
        assert_eq!(&image[offset..offset + 3], &[4, 5, 6]);
    }
    assert_eq!(&image[12..15], &[1, 2, 3]);
    assert_eq!(&image[318..321], &[7, 8, 9]);
    assert_eq!(data[10], [0, 0, 1, 1, 1, 3, 0, 1]);
}

#[test]
fn failed_colour_write_releases_after_partial_takeover() {
    let spy = Fake::default();
    spy.0.lock().unwrap().fault = Some(3);
    let mut lamp = spy.lamp("nightsword", Kind::Nightsword);
    assert_eq!(lamp.send(&frame()), Err(Error::Unavailable));
    let data = spy.reports();
    assert_eq!(
        &data[2][4..],
        &[6, 0, 9, 0, 0, 0, 1, 4, 7, 2, 5, 8, 3, 6, 9]
    );
    assert_eq!(data[3], [0, 0, 1, 1, 1, 3, 0, 1]);
    assert!(lamp.refresh_at().is_none());
}

#[test]
fn receiver_rechecks_pairing_before_writing_and_before_restoring() {
    let mut spy = Fake::default();
    spy.0.lock().unwrap().paired = 0x2b1c;
    let peer = Kind::Receiver.probe(&mut spy, 0x2b1b).unwrap();
    assert_eq!(peer.kind, Kind::Nightsword);
    let mut lamp = live::Live::new(spy.clone(), peer, 0x2b1b, "slipstream-switch", || false);
    lamp.send(&frame()).unwrap();
    let before = spy.reports().len();
    spy.0.lock().unwrap().event = true;
    for _ in 0..30 {
        lamp.send(&frame()).unwrap();
    }
    assert_eq!(spy.reports().len() - before, 30);
    lamp.verified = None;
    let old_len = spy.reports().len();
    spy.0.lock().unwrap().paired = 0x2b43;
    assert_eq!(lamp.send(&frame()), Err(Error::ChangedMeanwhile));
    assert_eq!(lamp.release(), Err(Error::ChangedMeanwhile));
    drop(lamp);
    assert!(
        spy.reports()[old_len..]
            .iter()
            .all(|r| r[1] == 0 || r[4] == 2)
    );
}

#[test]
fn wrong_replies_and_sleeping_receivers_cannot_receive_writes() {
    let mut spy = Fake::default();
    spy.0.lock().unwrap().not_connected = true;
    for pid in [0x2b2a, 0x2b34, 0x2b35] {
        assert!(matches!(
            Kind::Sabre2Receiver.probe(&mut spy, pid),
            Err(Error::Asleep)
        ));
    }
    spy.0.lock().unwrap().wrong_reply = true;
    assert!(matches!(
        Kind::Sabre3.probe(&mut spy, 0x2b43),
        Err(Error::UnexpectedReply)
    ));
    assert!(spy.reports().iter().all(|r| r[2] == 3 || r[4] == 2));
}

#[test]
fn sabre_v2_only_sends_changed_fields_and_separates_instances() {
    let mut spy = Fake::default();
    let panel = Panel {
        kind: Kind::Sabre2Receiver,
        pid: 0x2b34,
        id: "sabremg".into(),
    };
    let before = panel.read(&mut spy).unwrap();
    assert_eq!(before.own_name, Some("SABRE V2 PRO Wireless MG"));
    assert_eq!(before.battery_percent, Some(67));
    assert_eq!(before.origin, Origin::Assumed);
    let mut after = before.clone();
    assert!(after.set(Setting::DpiStage(2), Value::Number(1200)));
    panel.write(&mut spy, &before, &after).unwrap();
    let actual = panel
        .read(&mut spy)
        .unwrap()
        .confirm(&before, &after)
        .unwrap();
    assert_eq!(actual.number(Setting::DpiStage(2)), Some(1200));
    assert_eq!(spy.reports().iter().filter(|r| r[2] == 7).count(), 1);
    let other = Panel {
        id: "sabremg-2".into(),
        ..panel
    };
    assert_eq!(
        other.read(&mut spy).unwrap().number(Setting::DpiStage(2)),
        Some(800)
    );
}
