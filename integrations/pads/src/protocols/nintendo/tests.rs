use std::{
    collections::BTreeMap,
    sync::{Arc, Mutex},
};

use super::{sticks::*, *};
use ngine_core::{device::Value, gamepad::Step};

/// Pad z pamięcią, trybem raportów i gałkami.
struct Memory {
    kind: u8,
    status: u8,
    mode: u8,
    player: u8,
    raw: [[u16; 2]; 2],
    flash: BTreeMap<u32, u8>,
    answer: Vec<u8>,
    sent: Vec<Vec<u8>>,
    /// Zapis kończy się potwierdzeniem, ale pamięć zostaje bez zmian.
    ignores_writes: bool,
    has_cable: bool,
    is_greeted: bool,
    pauses: Duration,
}

#[derive(Clone)]
struct Fake(Arc<Mutex<Memory>>);

const LEFT: Limits = Limits {
    above: [0x5a0, 0x5b0],
    centre: [0x7f0, 0x810],
    below: [0x590, 0x560],
};
const LEFT_BYTES: [u8; 9] = [0xa0, 0x05, 0x5b, 0xf0, 0x07, 0x81, 0x90, 0x05, 0x56];
const RIGHT_BYTES: [u8; 9] = [0xf0, 0x07, 0x81, 0x90, 0x05, 0x56, 0xa0, 0x05, 0x5b];

impl Fake {
    fn new(kind: Kind) -> Self {
        let mut flash = BTreeMap::new();
        for (start, bytes) in [(0x603d, LEFT_BYTES), (0x6046, RIGHT_BYTES)] {
            flash.extend((start..).zip(bytes));
        }
        flash.extend((0x8010..0x8026).map(|address| (address, 0xff)));
        Self(Arc::new(Mutex::new(Memory {
            kind: kind as u8,
            status: 0x80,
            mode: SIMPLE,
            player: 0x01,
            raw: [LEFT.centre; 2],
            flash,
            answer: Vec::new(),
            sent: Vec::new(),
            ignores_writes: false,
            has_cable: false,
            is_greeted: false,
            pauses: Duration::ZERO,
        })))
    }

    fn with(self, change: impl FnOnce(&mut Memory)) -> Self {
        change(&mut self.0.lock().unwrap());
        self
    }

    fn see<T>(&self, look: impl FnOnce(&mut Memory) -> T) -> T {
        look(&mut self.0.lock().unwrap())
    }

    fn talk(&self) -> Talk<Self> {
        let has_cable = self.see(|memory| memory.has_cable);
        Talk::new(self.clone(), !has_cable)
    }

    fn block(&self, address: u32) -> Vec<u8> {
        self.see(|memory| {
            (address..address + 11)
                .map(|at| memory.flash[&at])
                .collect()
        })
    }

    /// Nazwy poleceń w kolejności wysłania.
    fn commands(&self) -> Vec<u8> {
        self.see(|memory| {
            let commands = memory.sent.iter().filter(|report| report[0] == 1);
            commands.map(|report| report[10]).collect()
        })
    }
}

impl Memory {
    fn state(&self, id: u8) -> Vec<u8> {
        let mut report = vec![0; 49];
        (report[0], report[2]) = (id, self.status);
        report[6..9].copy_from_slice(&pack(self.raw[0]));
        report[9..12].copy_from_slice(&pack(self.raw[1]));
        report
    }

    fn obey(&mut self, name: u8, data: &[u8]) {
        let mut answer = self.state(ANSWER);
        (answer[13], answer[14]) = (0x80, name);
        match name {
            command::INFO => answer[17] = self.kind,
            command::MODE => self.mode = data[0],
            command::SET_PLAYER => self.player = data[0],
            command::PLAYER => answer[15] = self.player,
            command::VIBRATION => assert_eq!(data[0], 1),
            command::READ_FLASH => {
                let address = u32::from_le_bytes(data[..4].try_into().unwrap());
                answer[15..20].copy_from_slice(&data[..5]);
                for place in 0..u32::from(data[4]) {
                    answer[20 + place as usize] = self.flash[&(address + place)];
                }
            }
            command::WRITE_FLASH => {
                let address = u32::from_le_bytes(data[..4].try_into().unwrap());
                let is_allowed = [0x8010, 0x801b].contains(&address) && data[4] == 11;
                assert!(
                    is_allowed,
                    "zapis poza kalibracją: {address:04x} {}",
                    data[4]
                );
                if !self.ignores_writes {
                    self.flash
                        .extend((address..).zip(data[5..16].iter().copied()));
                }
            }
            _ => panic!("polecenie spoza opisu: {name:02x}"),
        }
        self.answer = answer;
    }
}

impl Port for Fake {
    fn send_feature(&mut self, _: &[u8]) -> Result<(), Error> {
        panic!("te raporty dają dostęp do oprogramowania pada")
    }
    fn feature(&mut self, _: u8, _: usize) -> Result<Vec<u8>, Error> {
        panic!("te raporty dają dostęp do oprogramowania pada")
    }

    fn send_output(&mut self, report: &[u8]) -> Result<(), Error> {
        let mut memory = self.0.lock().unwrap();
        memory.sent.push(report.to_vec());
        assert_eq!(report.len(), if memory.has_cable { 64 } else { 49 });
        match report[0] {
            0x01 if !memory.has_cable || memory.is_greeted => {
                let data = report[11..].to_vec();
                memory.obey(report[10], &data);
            }
            0x80 => {
                assert!(memory.has_cable);
                memory.answer = vec![0x81, report[1]];
                memory.is_greeted |= report[1] == 4;
            }
            0x10 => assert!(report[3] <= 0xc8 && report[5] <= 0x72),
            _ => panic!("raport spoza opisu: {:02x}", report[0]),
        }
        Ok(())
    }

    fn input(&mut self, id: u8, _: Duration) -> Result<Option<Vec<u8>>, Error> {
        let answer = std::mem::take(&mut self.0.lock().unwrap().answer);
        Ok((answer.first() == Some(&id)).then_some(answer))
    }

    fn stream(&mut self, ids: &[u8], _: Duration) -> Result<Option<Vec<u8>>, Error> {
        let memory = self.0.lock().unwrap();
        Ok(ids
            .contains(&memory.mode)
            .then(|| memory.state(memory.mode)))
    }

    fn pause(&mut self, time: Duration) {
        self.0.lock().unwrap().pauses += time;
    }
}

fn pad(kind: Kind) -> Nintendo {
    Nintendo {
        kind,
        usb: UsbInstance {
            vid: 0x057e,
            pid: 0x2009,
            id: "switch".into(),
        },
        is_bluetooth: true,
    }
}

const KINDS: [Kind; 3] = [Kind::Left, Kind::Right, Kind::Pro];

#[test]
fn both_sticks_keep_their_own_order_in_the_memory() {
    let raw = [0x7f0, 0x810];
    assert_eq!(unpack(&pack(raw)), raw);
    assert_eq!(pack([0xabc, 0x123]), [0xbc, 0x3a, 0x12]);
    let fake = Fake::new(Kind::Pro);
    let all = read(Kind::Pro, &mut fake.talk()).unwrap();
    assert_eq!(all, [Some(LEFT); 2]);
    assert_eq!(
        read(Kind::Left, &mut fake.talk()).unwrap(),
        [Some(LEFT), None]
    );
}

#[test]
fn the_battery_comes_without_changing_the_mode() {
    let fake = Fake::new(Kind::Pro).with(|memory| memory.status = 0x50);
    let battery = fake.talk().battery().unwrap().unwrap().battery();
    assert_eq!((battery.percent, battery.charging), (50, Some(true)));
    assert_eq!(fake.commands(), [command::INFO]);
    assert_eq!(fake.see(|memory| memory.mode), SIMPLE);
    // Pełny tryb wystarczy podsłuchać.
    let full = Fake::new(Kind::Pro).with(|memory| memory.mode = 0x30);
    assert_eq!(
        full.talk().battery().unwrap().unwrap().battery().percent,
        100
    );
    assert!(full.see(|memory| memory.sent.is_empty()));
    // W tle kablem niczego nie wysyłamy.
    let cable = Fake::new(Kind::Pro).with(|memory| memory.has_cable = true);
    assert_eq!(cable.talk().battery(), Ok(None));
    assert!(cable.see(|memory| memory.sent.is_empty()));
}

#[test]
fn a_cable_starts_with_a_greeting_and_never_uses_the_simple_mode() {
    let fake = Fake::new(Kind::Pro).with(|memory| memory.has_cable = true);
    let watch = Watch::start(pad(Kind::Pro), fake.talk()).unwrap();
    let greetings: Vec<_> = fake.see(|memory| {
        let greetings = memory.sent.iter().filter(|report| report[0] == 0x80);
        greetings.map(|report| report[1]).collect()
    });
    assert_eq!(greetings, [2, 3, 2, 4]);
    drop(watch);
    assert_eq!(fake.see(|memory| memory.mode), 0x30);
}

#[test]
fn watching_leaves_the_pad_in_the_mode_it_had() {
    for before in [SIMPLE, 0x30] {
        let fake = Fake::new(Kind::Pro).with(|memory| {
            memory.mode = before;
            memory.raw = [[0x7f0 - 0x590, 0x810 + 0x5b0], [0x7f0, 0x810]];
        });
        let mut watch = Watch::start(pad(Kind::Pro), fake.talk()).unwrap();
        let state = watch.state().unwrap().unwrap();
        let left = state.sticks[0].unwrap();
        assert_eq!((left.x, left.y), (-1., -1.));
        assert_eq!(state.sticks[1].unwrap().length(), 0.);
        assert_eq!(state.triggers, [None, None]);
        drop(watch);
        assert_eq!(fake.see(|memory| memory.mode), before);
    }
}

#[test]
fn buttons_stay_on_their_half() {
    let mut report = vec![0; 49];
    report[0] = 0x30;
    report[3..6].copy_from_slice(&[0x48, 0x31, 0xc2]);
    let limits = [Some(LEFT); 2];
    let pressed = |kind| pad(kind).state(&limits, &report).unwrap().buttons;
    let left = [
        Button::Up,
        Button::LeftShoulder,
        Button::LeftTrigger,
        Button::Select,
        Button::Capture,
    ];
    let right = [Button::East, Button::RightShoulder, Button::Home];
    assert_eq!(pressed(Kind::Left), left.into_iter().collect());
    assert_eq!(pressed(Kind::Right), right.into_iter().collect());
    assert_eq!(pressed(Kind::Pro), left.into_iter().chain(right).collect());
    assert!(pad(Kind::Pro).state(&limits, &[SIMPLE; 12]).is_none());
}

#[test]
fn player_lights_are_read_back() {
    let fake = Fake::new(Kind::Right);
    let pad = pad(Kind::Right);
    let before = pad.settings(&mut fake.talk()).unwrap();
    assert_eq!(before.number(Setting::PlayerLights), Some(1));
    let mut after = before.clone();
    assert!(after.set(Setting::PlayerLights, Value::Number(4)));
    let saved = pad.save(&mut fake.talk(), &before, &after).unwrap();
    assert_eq!(saved.number(Setting::PlayerLights), Some(4));
    assert_eq!(fake.see(|memory| memory.player), 0x0f);
    // Migające lampki zostają na liście jako inna wartość.
    fake.see(|memory| memory.player = 0xf0);
    let other = pad.settings(&mut fake.talk()).unwrap();
    assert_eq!(other.number(Setting::PlayerLights), Some(u32::MAX));
}

#[test]
fn vibration_ends_with_silence() {
    for motor in [Motor::Strong, Motor::Weak] {
        let fake = Fake::new(Kind::Pro);
        fake.talk().vibrate(motor).unwrap();
        fake.see(|memory| {
            let last = memory.sent.last().unwrap();
            assert_eq!((last[0], &last[2..10]), (0x10, &STILL[..]));
        });
    }
}

fn start(fake: &Fake, kind: Kind, tuning: Tuning) -> Result<Running<Fake>, Error> {
    Running::start(pad(kind), fake.talk(), tuning, None)
}

fn is_own(fake: &Fake, stick: Stick) -> bool {
    fake.block(stick.address())[..2] == [0xb2, 0xa1]
}

fn centre(fake: &Fake, session: &mut Running<Fake>, around: [u16; 2]) -> Result<Step, Error> {
    let mut step = session.step();
    for shift in [0, 4, 8, 12] {
        let raw = [around[0] + shift, around[1] + shift];
        fake.see(|memory| memory.raw = [raw; 2]);
        step = session.advance()?;
    }
    Ok(step)
}

#[test]
fn a_new_centre_keeps_the_edges_and_only_own_sticks_are_saved() {
    for kind in KINDS {
        let fake = Fake::new(kind);
        let mut session = start(&fake, kind, Tuning::Centre).unwrap();
        assert_eq!(centre(&fake, &mut session, [0x800, 0x800]), Ok(Step::Check));
        // Do kliknięcia zapisu pamięć jest nietknięta.
        assert!(!is_own(&fake, Stick::Left) && !is_own(&fake, Stick::Right));
        let shown = session.state().unwrap().unwrap();
        let first = kind.sticks()[0] as usize;
        assert!(shown.sticks[first].unwrap().length() < 0.01);
        Box::new(session).keep().unwrap();
        for stick in [Stick::Left, Stick::Right] {
            assert_eq!(is_own(&fake, stick), kind.sticks().contains(&stick));
        }
        let limits = read(kind, &mut fake.talk()).unwrap()[first].unwrap();
        assert_eq!(limits.centre, [0x806, 0x806]);
        for axis in 0..2 {
            let low = LEFT.centre[axis] - LEFT.below[axis];
            let high = LEFT.centre[axis] + LEFT.above[axis];
            assert_eq!(limits.centre[axis] - limits.below[axis], low);
            assert_eq!(limits.centre[axis] + limits.above[axis], high);
        }
        assert_eq!(fake.see(|memory| memory.mode), SIMPLE);
        // Powrót do fabrycznej kasuje tylko własną kalibrację.
        forget(kind, &mut fake.talk()).unwrap();
        assert!(!is_own(&fake, Stick::Left) && !is_own(&fake, Stick::Right));
        assert_eq!(read(kind, &mut fake.talk()).unwrap()[first], Some(LEFT));
    }
}

fn rotate(fake: &Fake, session: &mut Running<Fake>, radius: f32, samples: usize) {
    for sample in 0..samples {
        let turn = sample as f32 / 96. * std::f32::consts::TAU;
        let axis = |value: f32| (2048. + value * radius) as u16;
        fake.see(|memory| memory.raw = [[axis(turn.cos()), axis(turn.sin())]; 2]);
        session.state().unwrap();
    }
}

#[test]
fn a_new_range_needs_a_whole_wide_turn() {
    let fake = Fake::new(Kind::Pro);
    let mut session = start(&fake, Kind::Pro, Tuning::Range).unwrap();
    rotate(&fake, &mut session, 1600., 40);
    assert_eq!(session.advance(), Ok(Step::Rotate));
    rotate(&fake, &mut session, 1600., 96);
    assert_eq!(session.advance(), Ok(Step::Check));
    Box::new(session).keep().unwrap();
    let limits = read(Kind::Pro, &mut fake.talk()).unwrap()[1].unwrap();
    assert!(limits.below.into_iter().all(|length| length > 1500));
    // Konsola odrzuciłaby tak mały zasięg, więc go nie zapisujemy.
    let fake = Fake::new(Kind::Pro);
    let mut session = start(&fake, Kind::Pro, Tuning::Range).unwrap();
    rotate(&fake, &mut session, 1100., 96);
    assert_eq!(session.advance(), Err(Error::NotConfirmed));
    drop(session);
    assert!(!fake.commands().contains(&command::WRITE_FLASH));
}

#[test]
fn an_unconfirmed_write_is_an_error_and_the_old_values_stay() {
    let fake = Fake::new(Kind::Pro);
    let mut session = start(&fake, Kind::Pro, Tuning::Centre).unwrap();
    centre(&fake, &mut session, [0x800, 0x800]).unwrap();
    fake.see(|memory| memory.ignores_writes = true);
    assert_eq!(Box::new(session).keep(), Err(Error::NotConfirmed));
    assert_eq!(fake.block(0x8010), [0xff; 11]);
    assert_eq!(fake.see(|memory| memory.mode), SIMPLE);
}

#[test]
fn licensed_pads_and_a_low_battery_are_refused_before_any_write() {
    let refuse = |fake: &Fake, error| {
        assert_eq!(start(fake, Kind::Pro, Tuning::Range).err(), Some(error));
        assert_eq!(forget(Kind::Pro, &mut fake.talk()), Err(error));
        assert!(!fake.commands().contains(&command::WRITE_FLASH));
    };
    let licensed = Fake::new(Kind::Pro).with(|memory| memory.kind = 6);
    refuse(&licensed, Error::OtherModel);
    let low = Fake::new(Kind::Pro).with(|memory| memory.status = 0x20);
    refuse(&low, Error::LowBattery);
    // Kabel wystarcza zamiast baterii.
    let cable = Fake::new(Kind::Pro).with(|memory| memory.status = 0x31);
    assert!(start(&cable, Kind::Pro, Tuning::Range).is_ok());
}
