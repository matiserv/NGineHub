use std::{cell::RefCell, rc::Rc};

use super::*;
use crate::protocols::node::Model::{self, *};
use ngine_core::{
    adapters::UsbInstance,
    lights::argb::{self, Config, Setup},
};

#[derive(Default)]
struct Fake {
    size: usize,
    sent: Rc<RefCell<Vec<Vec<u8>>>>,
    pending: bool,
    stale: usize,
    fail_at: Option<(usize, Option<Vec<u8>>)>,
    /// Tyle prawdziwy kontroler myśli nad odpowiedzią.
    delay: Duration,
}

impl Port for Fake {
    fn room(&self) -> usize {
        self.size
    }

    fn send(&mut self, number: u8, data: &[u8]) -> Result<(), Error> {
        assert_eq!(number, 0);
        assert_eq!(data.len(), self.size);
        assert!(!self.pending);
        assert_eq!(self.stale, 0);
        // Brak komend obrotów, temperatury, resetu i profilu sprzętowego.
        let used = match data {
            [0x38, 0..=1, 1..=2, ..] => 3,
            [0x33, 0xff, ..] => 2,
            [0x32, 0..=1, _, n @ 1..=50, 0..=2, ..] => 5 + usize::from(*n),
            other => panic!("unexpected command {other:?}"),
        };
        assert!(data[used..].iter().all(|&byte| byte == 0));
        self.pending = true;
        self.sent.borrow_mut().push(data.to_vec());
        Ok(())
    }

    fn receive(&mut self, wait: Duration) -> Result<Option<Vec<u8>>, Error> {
        if wait.is_zero() {
            if self.stale > 0 {
                self.stale -= 1;
                return Ok(Some(vec![0x11; 16]));
            }
            return Ok(None);
        }
        assert!(self.pending && wait <= Duration::from_millis(200));
        self.pending = false;
        std::thread::sleep(self.delay);
        if let Some((at, reply)) = &self.fail_at
            && *at == self.sent.borrow().len()
        {
            return Ok(reply.clone());
        }
        Ok(Some(vec![0; 16]))
    }

    fn send_feature(&mut self, _: u8, _: &[u8]) -> Result<(), Error> {
        unreachable!()
    }
    fn feature(&mut self, _: u8) -> Result<Vec<u8>, Error> {
        unreachable!()
    }
    fn pause(&mut self, _: Duration) {
        unreachable!()
    }
}

fn live(id: &str, lengths: &[usize]) -> Live<Fake> {
    let fake = Fake {
        size: 64,
        ..Default::default()
    };
    Live::new(fake, id, lengths.to_vec(), || false).unwrap()
}

fn frame(n: usize) -> Frame {
    Frame {
        keys: Vec::new(),
        zones: (0..n)
            .map(|i| Rgb(i as u8, (i + 11) as u8, (i + 29) as u8))
            .collect(),
    }
}

fn heads(lights: &Live<Fake>) -> Vec<[u8; 3]> {
    lights
        .port
        .sent
        .borrow()
        .iter()
        .map(|r| r[..3].try_into().unwrap())
        .collect()
}

#[test]
fn limits_apply_to_the_chain_and_the_whole_hub() {
    let lengths = |model: Model, sizes: &[usize], devices| {
        let ports = model.ports("mock");
        let config: Config = ports
            .iter()
            .zip(sizes)
            .map(|(p, &n)| {
                (
                    p.id.clone(),
                    Setup {
                        length: Some(n),
                        devices,
                        ..Setup::default()
                    },
                )
            })
            .collect();
        argb::validate(&ports, &config)
    };
    for (model, maximum) in [
        (Core, &[204][..]),
        (Pro, &[102, 102]),
        (Commander, &[204, 204]),
        (Obsidian, &[204, 204]),
        (Omega, &[102, 102]),
        (Ls100, &[138, 54]),
        (Lt100, &[108]),
    ] {
        assert!(!model.note().is_empty());
        assert_eq!(model.ports("test").len(), maximum.len());
        assert_eq!(lengths(model, maximum, 1).unwrap(), maximum);
        assert!(model.limits().accepts(maximum));
        let mut too_many = maximum.to_vec();
        *too_many.last_mut().unwrap() += 1;
        assert!(lengths(model, &too_many, 1).is_none());
        assert!(!model.limits().accepts(&too_many));
    }
    assert_eq!(lengths(Core, &[6 * 34], 6).unwrap(), [204]);
    assert!(lengths(Core, &[7 * 8], 7).is_none());
    assert!(lengths(Pro, &[204, 1], 1).is_none());
    assert_eq!(lengths(Pro, &[0, 204], 6).unwrap(), [0, 204]);
    assert!(lengths(Ls100, &[139, 0], 1).is_none());
    assert_eq!(lengths(Ls100, &[54, 138], 1).unwrap(), [54, 138]);
    for towers in 1..=4 {
        assert_eq!(
            lengths(Lt100, &[27 * towers], towers).unwrap(),
            [27 * towers]
        );
    }
    assert!(lengths(Lt100, &[46], 1).is_none());
    assert!(lengths(Lt100, &[108], 5).is_none());
}

#[test]
fn channels_and_towers_have_separate_rows_and_columns() {
    let strip = Pro.layout(&[3, 2]);
    let spots = strip.spots();
    assert_eq!(spots.len(), 5);
    assert!(spots[2].x > spots[3].x && spots[2].y < spots[3].y);
    let towers = Lt100.layout(&[108]);
    let spots = towers.spots();
    assert_eq!(spots.len(), 108);
    assert!(spots[26].x < spots[27].x && spots[26].y < spots[27].y);
    assert_eq!(spots[0].y, spots[81].y);
}

#[test]
fn rejects_unknown_or_ambiguous_destinations_before_writing() {
    let usb = UsbInstance {
        vid: 0x1b1c,
        pid: 0x0c1b,
        id: "bootloader".into(),
    };
    assert!(matches!(Core.open(&usb), Err(Error::OtherModel)));
    let id = Debt::fresh().0;
    for size in [0, 62, 65, 512] {
        let port = Fake {
            size,
            ..Default::default()
        };
        assert!(matches!(
            Live::new(port, &id, vec![10], || false),
            Err(Error::Unavailable)
        ));
    }
    let mut first = live(&id, &[4]);
    let port = Fake {
        size: 64,
        ..Default::default()
    };
    assert!(matches!(
        Live::new(port, &id.to_uppercase(), vec![10], || false),
        Err(Error::Unavailable)
    ));
    assert_eq!(first.send(&frame(3)), Err(Error::UnexpectedReply));
    assert_eq!(first.send(&frame(5)), Err(Error::UnexpectedReply));
    assert!(heads(&first).is_empty());
    drop(first);
    assert!(heads(&live(&id, &[5])).is_empty());
}

#[test]
fn commander_uses_63_or_64_bytes_and_restarts_the_offset_on_output_two() {
    for size in [63, 64] {
        let mut lights = live(&Debt::fresh().0, &[204, 204]);
        lights.port.size = size;
        lights.port.stale = 2;
        let colors = frame(408);
        lights.send(&colors).unwrap();
        let sent = lights.port.sent.borrow();
        assert_eq!(sent.len(), 34);
        for channel in 0..=1 {
            let reports = &sent[channel * 17..][..17];
            assert_eq!(reports[0][..3], [0x38, channel as u8, 2]);
            assert_eq!(reports[16][..2], [0x33, 0xff]);
            for (i, report) in reports[1..16].iter().enumerate() {
                let offset = i / 3 * 50;
                let count = (204 - offset).min(50);
                assert_eq!(
                    report[..5],
                    [
                        0x32,
                        channel as u8,
                        offset as u8,
                        count as u8,
                        (i % 3) as u8
                    ]
                );
                for j in 0..count {
                    let Rgb(r, g, b) = colors.zones[channel * 204 + offset + j];
                    assert_eq!(report[5 + j], [r, g, b][i % 3]);
                }
            }
        }
    }
}

#[test]
fn unused_port_is_never_claimed_and_release_is_idempotent() {
    let mut lights = live(&Debt::fresh().0, &[0, 51]);
    lights.send(&frame(51)).unwrap();
    lights.release().unwrap();
    lights.release().unwrap();
    assert_eq!(
        heads(&lights),
        [
            [0x38, 1, 2],
            [0x32, 1, 0],
            [0x32, 1, 0],
            [0x32, 1, 0],
            [0x32, 1, 50],
            [0x32, 1, 50],
            [0x32, 1, 50],
            [0x33, 0xff, 0],
            [0x38, 1, 1],
            [0x33, 0xff, 0]
        ]
    );
    let mut off = live(&Debt::fresh().0, &[0, 0]);
    off.send(&frame(0)).unwrap();
    off.release().unwrap();
    assert!(heads(&off).is_empty());
}

#[test]
fn a_static_frame_needs_only_a_flush_until_resume() {
    let mut lights = live(&Debt::fresh().0, &[54]);
    let colors = frame(54);
    lights.send(&colors).unwrap();
    assert!(!lights.refresh());
    lights.last = Some(Instant::now() - REFRESH);
    assert!(lights.refresh());
    lights.send(&colors).unwrap();
    assert_eq!(&heads(&lights)[8..], [[0x33, 0xff, 0]]);
    lights.last = Some(Instant::now() - 3 * REFRESH);
    lights.send(&colors).unwrap();
    assert_eq!(&heads(&lights)[9..], &heads(&lights)[..8]);
    lights.release().unwrap();
    assert!(!lights.refresh());
}

#[test]
fn bad_status_short_reply_and_timeout_restore_all_touched_channels() {
    for reply in [Some(vec![0x01; 16]), Some(vec![0; 15]), None] {
        let mut lights = live(&Debt::fresh().0, &[1, 1]);
        lights.port.fail_at = Some((7, reply));
        assert!(lights.send(&frame(2)).is_err());
        assert_eq!(
            &heads(&lights)[7..],
            [[0x38, 0, 1], [0x38, 1, 1], [0x33, 0xff, 0]]
        );
        assert!(!lights.refresh());
        assert!(lights.channels.iter().all(|c| !c.debt.is_owed()));
    }
}

#[test]
fn busy_before_the_first_write_does_not_restore_an_unclaimed_channel() {
    let mut lights = live(&Debt::fresh().0, &[10]);
    lights.port.stale = 33;
    assert_eq!(lights.send(&frame(10)), Err(Error::Unavailable));
    lights.release().unwrap();
    assert!(heads(&lights).is_empty());
    lights.rival = || true;
    assert_eq!(lights.send(&frame(10)), Err(Error::Unavailable));
    assert!(heads(&lights).is_empty());
}

#[test]
fn loss_of_the_takeover_reply_returns_only_that_channel() {
    let mut lights = live(&Debt::fresh().0, &[1, 1]);
    lights.port.fail_at = Some((1, None));
    assert_eq!(lights.send(&frame(2)), Err(Error::Unavailable));
    assert_eq!(
        heads(&lights),
        [[0x38, 0, 2], [0x38, 0, 1], [0x33, 0xff, 0]]
    );
}

#[test]
fn failed_release_is_retried_and_external_owners_never_receive_an_override() {
    let mut lights = live(&Debt::fresh().0, &[2, 2]);
    lights.send(&frame(4)).unwrap();
    lights.port.fail_at = Some((11, None));
    assert!(lights.release().is_err());
    assert_eq!(
        &heads(&lights)[10..],
        [[0x38, 0, 1], [0x38, 1, 1], [0x33, 0xff, 0]]
    );
    lights.release().unwrap();
    assert!(lights.channels.iter().all(|c| !c.debt.is_owed()));
    lights.send(&frame(4)).unwrap();
    let sent = lights.port.sent.clone();
    let count = sent.borrow().len();
    lights.rival = || true;
    assert_eq!(lights.send(&frame(4)), Err(Error::Unavailable));
    drop(lights);
    assert_eq!(sent.borrow().len(), count);
}

#[test]
fn closing_returns_only_the_taken_port() {
    let mut lights = live(&Debt::fresh().0, &[1, 0]);
    let sent = lights.port.sent.clone();
    lights.send(&frame(1)).unwrap();
    drop(lights);
    let sent = sent.borrow();
    assert_eq!(sent[5][..3], [0x38, 0, 1]);
    assert_eq!(sent[6][..2], [0x33, 0xff]);
}

#[test]
fn two_identical_controllers_animate_side_by_side() {
    // Oba czekają na tę samą blokadę przy każdym pakiecie, więc żaden nie może
    // zabrać drugiemu kolejki ani oddać jego świateł.
    let started = std::sync::Barrier::new(2);
    let animate = |shade: u8| {
        let mut lights = live(&Debt::fresh().0, &[204]);
        lights.port.delay = Duration::from_millis(1);
        started.wait();
        let results: Vec<_> = (0..12)
            .map(|step| {
                let zones = vec![Rgb(shade, step, 0); 204];
                lights.send(&Frame {
                    keys: Vec::new(),
                    zones,
                })
            })
            .collect();
        let sent = lights.port.sent.borrow().clone();
        lights.release().unwrap();
        (results, sent)
    };
    let animate = &animate;
    let both = std::thread::scope(|scope| {
        let workers = [10, 20].map(|shade| (shade, scope.spawn(move || animate(shade))));
        workers.map(|(shade, worker)| (shade, worker.join().unwrap()))
    });
    for (shade, (results, sent)) in both {
        assert!(results.iter().all(Result::is_ok), "{results:?}");
        assert_eq!(sent.len(), 12 * 17);
        // Bez polecenia 38 00 01, które przywraca efekt producenta.
        assert!(sent.iter().all(|report| report[..3] != [0x38, 0, 1]));
        let reds = sent.iter().filter(|r| r[0] == 0x32 && r[4] == 0);
        assert!(reds.into_iter().all(|report| report[5] == shade));
    }
}
