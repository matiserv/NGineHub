//! Selected wire facts from the recordings indexed in docs/usb-corsair.md.
//! Each expected request is independent of the production encoder.

use std::{collections::VecDeque, time::Duration};

use ngine_core::device::{Error, Setting};

use super::{
    Family,
    bragi::{Fact, Link, Property, Sensitivity, Wire},
    port::Port,
};
use crate::catalog::{CORSAIR, Driver, Model};

pub(super) struct Replay {
    room: usize,
    feature: bool,
    pairs: VecDeque<(Vec<u8>, Vec<u8>)>,
    reply: Option<Vec<u8>>,
}

impl Replay {
    pub(super) fn new(room: usize, feature: bool) -> Self {
        Self {
            room,
            feature,
            pairs: VecDeque::new(),
            reply: None,
        }
    }

    // Omit zero padding and unrelated identity bytes. An empty reply
    // denotes a one-way write, not a successful zero-valued status.
    pub(super) fn expect(&mut self, out: &[u8], reply: &[u8]) {
        assert!(out.len() <= self.room && reply.len() <= self.room);
        self.pairs.push_back((out.to_vec(), reply.to_vec()));
    }

    pub(super) fn done(self) {
        assert!(self.pairs.is_empty() && self.reply.is_none());
    }

    fn check(&mut self, number: u8, data: &[u8]) {
        assert_eq!(number, 0);
        assert!(self.reply.is_none());
        assert!(data.len() <= self.room);
        let (expected, mut reply) = self.pairs.pop_front().expect("unexpected write");
        assert_eq!(data.get(..expected.len()), Some(expected.as_slice()));
        assert!(data[expected.len()..].iter().all(|&b| b == 0));
        if !reply.is_empty() {
            reply.resize(self.room, 0);
            self.reply = Some(reply);
        }
    }

    fn link(&mut self, target: u8) -> Link<'_> {
        Link {
            port: self,
            target,
            wire: Wire::Plain,
        }
    }
}

impl Port for Replay {
    fn room(&self) -> usize {
        self.room
    }
    fn send(&mut self, number: u8, data: &[u8]) -> Result<(), Error> {
        assert!(!self.feature);
        if data[0] == 0x0e {
            assert_eq!(data.len(), 64);
        }
        self.check(number, data);
        Ok(())
    }
    fn receive(&mut self, _: Duration) -> Result<Option<Vec<u8>>, Error> {
        assert!(!self.feature);
        Ok(self.reply.take())
    }
    fn send_feature(&mut self, number: u8, data: &[u8]) -> Result<(), Error> {
        assert!(self.feature);
        assert_eq!(data.len(), 64);
        self.check(number, data);
        Ok(())
    }
    fn feature(&mut self, number: u8) -> Result<Vec<u8>, Error> {
        assert!(self.feature);
        assert_eq!(number, 0);
        self.reply.take().ok_or(Error::UnexpectedReply)
    }
    fn pause(&mut self, _: Duration) {}
}

#[test]
fn k100_air_properties_in_nginehub_read_order() {
    let keyboard = Model::find(CORSAIR, 0x1bab).unwrap().peripheral().unwrap();
    let mut trace = Replay::new(1024, false);
    trace.expect(&[8, 2, 0x0f], &[0, 2, 0, 0x98, 3]);
    trace.expect(&[8, 2, 2], &[0, 2, 0, 0xe8, 3]);
    trace.expect(&[8, 2, 0x45], &[0, 2, 0, 0]);
    trace.expect(&[8, 2, 1], &[0, 2, 0, 4]);
    trace.expect(&[8, 2, 0x0d], &[0, 2, 0, 1]);
    trace.expect(&[8, 2, 0x0e], &[0, 2, 0, 0xa0, 0xbb, 0x0d]);
    let settings = keyboard.read(&mut trace).unwrap();
    assert_eq!(settings.battery_percent, Some(92));
    assert_eq!(settings.number(Setting::Brightness), Some(100));
    assert_eq!(settings.is_on(Setting::LockWindowsKey), Some(false));
    assert_eq!(settings.number(Setting::PollingRate), Some(1000));
    assert_eq!(settings.number(Setting::SleepTime), Some(15));
    trace.done();
}

#[test]
fn k100_rgb_brightness_write_uses_a_little_endian_property() {
    assert!(matches!(
        Model::find(CORSAIR, 0x1b7c).unwrap().driver,
        Driver::BragiKeyboard(_)
    ));
    let mut trace = Replay::new(1024, false);
    trace.expect(&[8, 1, 2, 0, 0xd0, 2], &[0, 1, 0]);
    trace.link(8).apply(&[(Property::Brightness, 720)]).unwrap();
    trace.done();
}

#[test]
fn k57_distinguishes_the_cable_and_the_receiver_slot() {
    assert!(matches!(
        Model::find(CORSAIR, 0x1b62).unwrap().driver,
        Driver::Wireless(_)
    ));
    assert!(matches!(
        Model::find(CORSAIR, 0x1b6e).unwrap().driver,
        Driver::BragiKeyboard(_)
    ));
    let mut trace = Replay::new(64, false);
    trace.expect(&[8, 2, 0x44], &[0, 2, 0, 2]);
    trace.expect(&[8, 2, 0x36], &[0, 2, 0, 2]);
    trace.expect(&[9, 2, 0x12], &[1, 2, 0, 0x6e, 0x1b]);
    trace.expect(&[9, 2, 0x0f], &[1, 2, 0, 0xe8, 3]);
    trace.expect(&[9, 2, 0x44], &[1, 2, 0, 1]);
    assert_eq!(trace.link(8).get(Property::BrightnessLevel), Ok(Some(2)));
    assert_eq!(trace.link(8).ask(Fact::Children), Ok(Some(2)));
    assert_eq!(trace.link(9).ask(Fact::ProductId), Ok(Some(0x1b6e)));
    assert_eq!(trace.link(9).battery(), Ok(Some(100)));
    assert_eq!(trace.link(9).get(Property::BrightnessLevel), Ok(Some(1)));
    trace.done();
}

#[test]
fn ironclaw_wireless_over_usb_reports_and_accepts_settings() {
    assert!(matches!(
        Model::find(CORSAIR, 0x1b4c).unwrap().driver,
        Driver::BragiMouse(..)
    ));
    let mut trace = Replay::new(64, false);
    trace.expect(&[8, 2, 0x0f], &[0, 2, 0, 0xe8, 3]);
    trace.expect(&[8, 1, 7, 0, 1], &[0, 1, 0]);
    trace.expect(&[8, 1, 1, 0, 3], &[0, 1, 0]);
    assert_eq!(trace.link(8).battery(), Ok(Some(100)));
    trace
        .link(8)
        .apply(&[(Property::AngleSnapping, 1), (Property::PollingRate, 3)])
        .unwrap();
    trace.done();
}

#[test]
fn scimitar_elite_rgb_axis_writes_are_separate() {
    assert!(matches!(
        Model::find(CORSAIR, 0x1be3).unwrap().driver,
        Driver::BragiMouse(..)
    ));
    let mut trace = Replay::new(128, false);
    trace.expect(&[8, 2, 0x12], &[0, 2, 0, 0xe3, 0x1b]);
    trace.expect(&[8, 1, 0x21, 0, 0xb0, 4], &[0, 1, 0]);
    trace.expect(&[8, 1, 0x22, 0, 0xdc, 5], &[0, 1, 0]);
    assert_eq!(trace.link(8).ask(Fact::ProductId), Ok(Some(0x1be3)));
    let split = Sensitivity {
        x: 1200,
        y: Some(1500),
    };
    trace.link(8).apply(&split.changes()).unwrap();
    trace.done();
}

#[test]
fn k55_pro_k70_pro_tkl_and_katar_pro_xt_hid_reports() {
    for (pid, size) in [(0x1ba4, 64), (0x2b14, 256), (0x1bac, 64)] {
        let model = Model::find(CORSAIR, pid).unwrap();
        assert!(model.peripheral().is_some());
        let mut trace = Replay::new(size, false);
        trace.expect(&[8, 2, 3], &[0, 2, 0, 1]);
        trace.expect(&[8, 2, 1], &[0, 2, 0, 4]);
        assert_eq!(trace.link(8).get(Property::Mode), Ok(Some(1)));
        assert_eq!(trace.link(8).get(Property::PollingRate), Ok(Some(4)));
        if pid == 0x1bac {
            trace.expect(&[8, 2, 0x21], &[0, 2, 0, 0xdc, 5]);
            assert_eq!(trace.link(8).get(Property::DpiX), Ok(Some(1500)));
        }
        trace.done();
    }
}
