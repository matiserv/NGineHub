use std::sync::{Arc, Mutex};

use ngine_core::adapters::UsbInstance;

use super::*;

/// Pad z pamięcią działającą i trwałą, jak w opisie protokołu.
#[derive(Clone, Debug, PartialEq)]
struct Memory {
    kind: Kind,
    year: [u8; 4],
    battery: u8,
    working: Vec<u16>,
    stored: Vec<u16>,
    is_open: bool,
    /// Odblokowanie nic nie daje, choć pad przyjmuje polecenie.
    ignores_unlock: bool,
    /// Koniec kalibracji zgłasza błąd.
    fails_end: bool,
    running: Option<u8>,
    ends: u8,
    samples: u8,
    reply: Vec<u8>,
    restarts: u8,
    log: Vec<Vec<u8>>,
    tilt: Option<[u8; 4]>,
}

const FACTORY: [u16; 12] = [10, 11, 12, 13, 1000, 1001, 1002, 1003, 500, 501, 502, 503];

#[derive(Clone)]
struct Fake(Arc<Mutex<Memory>>);

impl Fake {
    fn new(kind: Kind) -> Self {
        Self(Arc::new(Mutex::new(Memory {
            kind,
            year: *b"2024",
            battery: 0x18,
            working: FACTORY.to_vec(),
            stored: FACTORY.to_vec(),
            is_open: false,
            ignores_unlock: false,
            fails_end: false,
            running: None,
            ends: 0,
            samples: 0,
            reply: vec![0; 64],
            restarts: 0,
            log: Vec::new(),
            tilt: Some([0x80; 4]),
        })))
    }

    fn with(self, change: impl FnOnce(&mut Memory)) -> Self {
        change(&mut self.0.lock().unwrap());
        self
    }

    fn see<T>(&self, look: impl FnOnce(&Memory) -> T) -> T {
        look(&self.0.lock().unwrap())
    }

    fn session(&self, tuning: Tuning) -> Result<Running<Fake>, Error> {
        let kind = self.see(|memory| memory.kind);
        Running::start(pad(kind), self.clone(), tuning, None)
    }
}

fn pad(kind: Kind) -> Sony {
    Sony {
        kind,
        usb: UsbInstance {
            vid: 0x054c,
            pid: 1,
            id: "kalibracja".into(),
        },
        is_bluetooth: false,
    }
}

impl Memory {
    fn lock(&mut self, is_open: bool) {
        let is_open = is_open && !self.ignores_unlock;
        // Zamknięcie po otwarciu zapisuje to, co działa.
        if self.is_open && !is_open {
            self.stored = self.working.clone();
        }
        self.is_open = is_open;
    }

    fn restart(&mut self) {
        self.working = self.stored.clone();
        self.running = None;
        self.restarts += 1;
    }

    fn calibrate(&mut self, action: u8, what: u8) -> u8 {
        match action {
            1 => {
                self.running = Some(what);
                self.ends = 0;
                1
            }
            3 => {
                assert_eq!(self.running, Some(what));
                self.samples += 1;
                1
            }
            2 if self.fails_end => 9,
            2 => {
                self.ends += 1;
                if self.kind == Kind::Edge && self.ends == 1 {
                    return 1;
                }
                self.running = None;
                self.working = vec![77; 12];
                if self.kind == Kind::Edge { 3 } else { 2 }
            }
            _ => panic!("nieznane działanie {action}"),
        }
    }
}

impl Port for Fake {
    fn send_feature(&mut self, report: &[u8]) -> Result<(), Error> {
        let mut memory = self.0.lock().unwrap();
        memory.log.push(report.to_vec());
        let mut reply = vec![0; 64];
        match (memory.kind.is_dualsense(), report) {
            (true, [0x80, rest @ ..]) => {
                assert_eq!(report.len(), 64);
                reply[..4].copy_from_slice(&[0x81, rest[0], rest[1], 2]);
                match rest {
                    [3, 1, ..] => memory.lock(false),
                    [3, 2, 0x65, 0x32, 0x40, 0x0c, ..] => memory.lock(true),
                    [3, 3, ..] => reply[4] = u8::from(!memory.is_open),
                    [1, 1, ..] => memory.restart(),
                    [0x0c, 1, values @ ..] => {
                        let (words, _) = values[..24].as_chunks();
                        memory.working = words.iter().copied().map(u16::from_le_bytes).collect();
                    }
                    [0x0c, action @ (2 | 4), ..] => {
                        assert_eq!(*action == 4, memory.kind == Kind::Edge);
                        for (place, value) in memory.working.iter().enumerate() {
                            reply[4 + 2 * place..][..2].copy_from_slice(&value.to_le_bytes());
                        }
                    }
                    _ => panic!("polecenie spoza opisu: {rest:02x?}"),
                }
            }
            (true, [0x82, action, 1, what, ..]) => {
                assert_eq!(report.len(), 10);
                let state = memory.calibrate(*action, *what);
                reply[..4].copy_from_slice(&[0x83, 1, *what, state]);
            }
            (false, [0x90, action, 1, what, ..]) => {
                assert_eq!(report.len(), 6);
                let state = memory.calibrate(*action, *what);
                reply = vec![1, *what, state];
            }
            (false, [0x08, 0xff, 0, 0x0c]) => {}
            (false, [0xa0, 0x0a, 1, 0, 0, 0, 0]) => memory.lock(false),
            (false, [0xa0, 0x0a, 2, 0x3e, 0x71, 0x7f, 0x89]) => memory.lock(true),
            (false, [0xa0, 4, 1, 0, 0, 0, 0]) => memory.restart(),
            _ => panic!("raport spoza opisu: {report:02x?}"),
        }
        memory.reply = reply;
        Ok(())
    }

    fn feature(&mut self, id: u8, _: usize) -> Result<Vec<u8>, Error> {
        let memory = self.0.lock().unwrap();
        Ok(match (memory.kind.is_dualsense(), id) {
            (true, 0x20) => {
                let mut info = vec![0; 64];
                info[0] = 0x20;
                info[1..8].copy_from_slice(b"Jan 29 ");
                info[8..12].copy_from_slice(&memory.year);
                info
            }
            (true, 0x81 | 0x83) => memory.reply.clone(),
            (false, 0xa3) => {
                let mut info = vec![0; 49];
                info[0] = 0xa3;
                info
            }
            (false, 0x81) => vec![0x81, 0, 0, 0, 0, 0, 0],
            (false, 0x11) => vec![0x11, u8::from(!memory.is_open), 0],
            (false, 0x91) => [&[0x91][..], &memory.reply].concat(),
            (false, 0x92) => {
                let is_end = memory.reply[2] == 2;
                vec![0x92, 1, memory.reply[1], if is_end { 1 } else { 0xff }]
            }
            _ => panic!("odczyt spoza opisu: {id:02x}"),
        })
    }

    fn send_output(&mut self, _: &[u8]) -> Result<(), Error> {
        panic!("kalibracja nie zmienia świateł ani silników")
    }

    fn input(&mut self, _: u8, _: Duration) -> Result<Option<Vec<u8>>, Error> {
        unreachable!()
    }

    fn stream(&mut self, _: &[u8], _: Duration) -> Result<Option<Vec<u8>>, Error> {
        let memory = self.0.lock().unwrap();
        let mut report = vec![0; 64];
        report[0] = 1;
        let Some(tilt) = memory.tilt else {
            return Ok(None);
        };
        report[1..5].copy_from_slice(&tilt);
        report[if memory.kind.is_dualsense() { 53 } else { 30 }] = memory.battery;
        Ok(Some(report))
    }

    fn pause(&mut self, _: Duration) {}
}

/// Obie gałki po krawędzi, tyle próbek na obrót.
fn rotate(fake: &Fake, session: &mut Running<Fake>, samples: usize) {
    for sample in 0..samples {
        let turn = sample as f32 / 96. * std::f32::consts::TAU;
        let axis = |value: f32| (127.5 + value * 127.) as u8;
        let (x, y) = (axis(turn.cos()), axis(turn.sin()));
        fake.0.lock().unwrap().tilt = Some([x, y, x, y]);
        assert!(session.state().unwrap().is_some());
    }
}

const REAL: [Kind; 3] = [Kind::DualSense, Kind::Edge, Kind::DualShock4];

#[test]
fn the_centre_takes_four_samples_and_stays_temporary_until_kept() {
    for kind in REAL {
        let fake = Fake::new(kind);
        let mut session = fake.session(Tuning::Centre).unwrap();
        for sample in 2..=4 {
            let expected = Step::Release { sample, of: 4 };
            assert_eq!(session.advance(), Ok(expected), "{kind:?}");
        }
        assert_eq!(session.advance(), Ok(Step::Check), "{kind:?}");
        fake.see(|memory| {
            assert_eq!(memory.samples, 4);
            assert_eq!(memory.working, [77; 12]);
            assert_eq!(memory.stored, FACTORY);
            assert!(!memory.is_open);
        });
        // Dalsze kliknięcia niczego już nie zmieniają.
        assert_eq!(session.advance(), Ok(Step::Check));
        drop(session);
        fake.see(|memory| {
            assert_eq!(memory.working, FACTORY, "{kind:?}");
            assert_eq!(memory.stored, FACTORY);
            assert_eq!(memory.restarts, u8::from(kind == Kind::DualShock4));
        });
    }
}

#[test]
fn the_range_does_not_end_before_a_whole_turn() {
    for kind in REAL {
        let fake = Fake::new(kind);
        let mut session = fake.session(Tuning::Range).unwrap();
        rotate(&fake, &mut session, 48);
        assert_eq!(session.advance(), Ok(Step::Rotate), "{kind:?}");
        fake.see(|memory| assert_eq!(memory.running, Some(2)));
        rotate(&fake, &mut session, 96);
        assert_eq!(session.advance(), Ok(Step::Check), "{kind:?}");
    }
    // Pad, który w trakcie milczy, musi dostać na obroty dość czasu.
    let fake = Fake::new(Kind::DualSense);
    let mut session = fake.session(Tuning::Range).unwrap();
    assert_eq!(session.advance(), Ok(Step::Rotate));
    session.began -= BLIND_ROTATION;
    assert_eq!(session.advance(), Ok(Step::Check));
}

#[test]
fn leaving_or_failing_in_the_middle_brings_the_old_values_back() {
    for kind in REAL {
        for tuning in [Tuning::Centre, Tuning::Range] {
            let fake = Fake::new(kind);
            drop(fake.session(tuning).unwrap());
            fake.see(|memory| {
                assert_eq!(memory.working, FACTORY, "{kind:?} {tuning:?}");
                assert_eq!(memory.stored, FACTORY);
                assert_eq!(memory.running, None);
            });
        }
        let fake = Fake::new(kind).with(|memory| memory.fails_end = true);
        let mut session = fake.session(Tuning::Centre).unwrap();
        for _ in 0..3 {
            session.advance().unwrap();
        }
        assert_eq!(session.advance(), Err(Error::NotConfirmed), "{kind:?}");
        drop(session);
        fake.see(|memory| assert_eq!(memory.working, FACTORY));
    }
}

#[test]
fn a_permanent_save_is_confirmed_and_always_locked_again() {
    for kind in [Kind::DualSense, Kind::DualShock4] {
        let fake = Fake::new(kind);
        let port = &mut fake.clone();
        fake.0.lock().unwrap().working = vec![88; 12];
        make_permanent(kind, port).unwrap();
        fake.see(|memory| {
            assert_eq!(memory.stored, [88; 12], "{kind:?}");
            assert!(!memory.is_open);
        });
        // Samo przyjęcie polecenia to jeszcze nie zapis.
        let fake = Fake::new(kind).with(|memory| {
            memory.working = vec![88; 12];
            memory.ignores_unlock = true;
        });
        let result = make_permanent(kind, &mut fake.clone());
        assert_eq!(result, Err(Error::NotConfirmed), "{kind:?}");
        fake.see(|memory| {
            assert_eq!(memory.stored, FACTORY);
            assert!(!memory.is_open);
        });
    }
}

#[test]
fn a_pad_left_unlocked_is_locked_before_anything_else() {
    for kind in [Kind::DualSense, Kind::DualShock4] {
        let fake = Fake::new(kind).with(|memory| memory.is_open = true);
        let session = fake.session(Tuning::Centre).unwrap();
        fake.see(|memory| {
            assert!(!memory.is_open, "{kind:?}");
            assert_eq!(memory.stored, FACTORY);
        });
        drop(session);
    }
}

#[test]
fn an_edge_only_keeps_the_result_until_it_is_turned_off() {
    let fake = Fake::new(Kind::Edge);
    let mut session = fake.session(Tuning::Centre).unwrap();
    for _ in 0..4 {
        session.advance().unwrap();
    }
    assert!(!session.lasts());
    Box::new(session).keep().unwrap();
    fake.see(|memory| {
        assert_eq!(memory.working, [77; 12]);
        assert_eq!(memory.stored, FACTORY);
        // Ani jednego odblokowania pamięci.
        let unlocks = |report: &Vec<u8>| report.starts_with(&[0x80, 3, 2]);
        assert!(!memory.log.iter().any(unlocks));
    });
    let session = Fake::new(Kind::DualSense).session(Tuning::Centre).unwrap();
    assert!(session.lasts());
    // Przed końcem kroków nie ma czego zapisywać.
    assert_eq!(Box::new(session).keep(), Err(Error::NotConfirmed));
}

#[test]
fn clones_old_firmware_and_a_low_battery_are_refused_untouched() {
    let untouched = |fake: &Fake| {
        fake.see(|memory| {
            let begins = |report: &Vec<u8>| [0x82, 0x90].contains(&report[0]);
            assert!(!memory.log.iter().any(begins));
            assert_eq!(memory.working, FACTORY);
        });
    };
    for (year, reason) in [
        (b"2020", Error::OldFirmware),
        (b"2021", Error::OldFirmware),
        (b"2019", Error::OtherModel),
        (b"    ", Error::OtherModel),
    ] {
        let fake = Fake::new(Kind::DualSense).with(|memory| memory.year = *year);
        let refused = fake.session(Tuning::Centre).err();
        assert_eq!(refused, Some(reason));
        untouched(&fake);
    }
    // Puste ograniczniki podają tylko zamienniki.
    let fake = Fake::new(Kind::DualSense).with(|memory| memory.working = vec![0; 12]);
    assert_eq!(
        fake.session(Tuning::Centre).err(),
        Some(Error::UnexpectedReply)
    );
    for kind in REAL {
        let fake = Fake::new(kind).with(|memory| memory.battery = 0x11);
        assert_eq!(fake.session(Tuning::Range).err(), Some(Error::LowBattery));
        untouched(&fake);
        let fake = Fake::new(kind).with(|memory| memory.tilt = None);
        assert_eq!(fake.session(Tuning::Range).err(), Some(Error::Asleep));
        untouched(&fake);
    }
}

#[test]
fn stored_limits_are_written_back_only_under_the_lock() {
    let values: Vec<_> = (100..112).collect();
    let fake = Fake::new(Kind::DualSense);
    write_limits(Kind::DualSense, &mut fake.clone(), &values).unwrap();
    fake.see(|memory| {
        assert_eq!(memory.working, values);
        assert_eq!(memory.stored, FACTORY);
    });
    let open = Fake::new(Kind::DualSense).with(|memory| memory.is_open = true);
    let refused = write_limits(Kind::DualSense, &mut open.clone(), &values);
    assert_eq!(refused, Err(Error::NotConfirmed));
    open.see(|memory| assert_eq!(memory.working, FACTORY));
    let short = write_limits(Kind::DualSense, &mut fake.clone(), &values[..11]);
    assert_eq!(short, Err(Error::NotConfirmed));
}
