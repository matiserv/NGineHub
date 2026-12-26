//! Urządzenie w pamięci i testy samej rozmowy.

use std::collections::{HashMap, VecDeque};

use super::*;

pub struct FakeDevice {
    pub values: HashMap<(u8, u8), u32>,
    pub wire: Wire,
    /// Te właściwości przyjmuje tylko w trybie programu.
    pub guarded: Vec<u8>,
    /// Te właściwości są tylko do odczytu.
    pub fixed: Vec<u8>,
    /// Czułość z profilu, do której wraca przy zmianie trybu.
    pub profile_dpi: Option<u32>,
    pub canvases: Vec<u8>,
    pub open: bool,
    pub pixels: Vec<u8>,
    pub sent: Vec<Vec<u8>>,
    /// Cele, które śpią.
    pub silent: Vec<u8>,
    pub input: VecDeque<Vec<u8>>,
}

impl Default for FakeDevice {
    fn default() -> Self {
        Self {
            values: HashMap::from([((SELF, 0x03), 1)]),
            wire: Wire::Plain,
            guarded: Vec::new(),
            fixed: Vec::new(),
            profile_dpi: None,
            canvases: vec![0x01],
            open: false,
            pixels: Vec::new(),
            sent: Vec::new(),
            silent: Vec::new(),
            input: VecDeque::new(),
        }
    }
}

impl FakeDevice {
    pub fn with(values: &[(u8, u32)]) -> Self {
        Self::behind(SELF, values)
    }

    pub fn behind(target: u8, values: &[(u8, u32)]) -> Self {
        let mut device = Self::default();
        device.values.insert((target, 0x03), 1);
        device.add(target, values);
        device
    }

    pub fn add(&mut self, target: u8, values: &[(u8, u32)]) {
        let own = values.iter().map(|&(id, value)| ((target, id), value));
        self.values.extend(own);
    }

    pub fn value(&self, target: u8, id: u8) -> Option<u32> {
        self.values.get(&(target, id)).copied()
    }

    pub fn mode(&self, target: u8) -> u32 {
        self.value(target, 0x03).unwrap()
    }

    /// Zapisy właściwości w kolejności: cel, numer i wartość.
    pub fn writes(&self) -> Vec<(u8, u8, u32)> {
        let sets = self.sent.iter().filter(|packet| packet[1] == 0x01);
        sets.map(|packet| {
            let value = packet[4..8].try_into().unwrap();
            (packet[0], packet[2], u32::from_le_bytes(value))
        })
        .collect()
    }

    fn set(&mut self, target: u8, id: u8, value: u32) -> u8 {
        if !self.values.contains_key(&(target, id)) {
            return 0x05;
        }
        if self.guarded.contains(&id) && self.mode(target) != 2 {
            return 0x09;
        }
        if self.fixed.contains(&id) {
            return 0x01;
        }
        self.values.insert((target, id), value);
        if id == 0x03
            && let Some(dpi) = self.profile_dpi
        {
            for axis in [0x20, 0x21, 0x22] {
                self.values
                    .entry((target, axis))
                    .and_modify(|now| *now = dpi);
            }
        }
        0x00
    }

    fn handle(&mut self, packet: &[u8]) -> (u8, Vec<u8>) {
        let target = packet[0];
        match packet[1] {
            0x02 => match self.value(target, packet[2]) {
                Some(value) => (0x00, value.to_le_bytes().to_vec()),
                None => (0x05, Vec::new()),
            },
            0x01 => {
                let value = u32::from_le_bytes(packet[4..8].try_into().unwrap());
                (self.set(target, packet[2], value), Vec::new())
            }
            0x0d if self.open => (0x03, Vec::new()),
            0x0d => {
                self.open = self.canvases.contains(&packet[3]) && self.mode(target) == 2;
                (if self.open { 0x00 } else { 0x06 }, Vec::new())
            }
            0x05 => {
                self.open = false;
                (0x00, Vec::new())
            }
            0x06 if self.open => {
                self.pixels = packet[7..].to_vec();
                (0x00, Vec::new())
            }
            0x07 if self.open => {
                self.pixels.extend_from_slice(&packet[3..]);
                (0x00, Vec::new())
            }
            0x12 => (0x00, Vec::new()),
            _ => (0x03, Vec::new()),
        }
    }
}

impl Port for FakeDevice {
    fn room(&self) -> usize {
        match self.wire {
            Wire::Plain => 64,
            Wire::Headset => 63,
        }
    }

    fn send(&mut self, number: u8, data: &[u8]) -> Result<(), Error> {
        assert!(data.len() <= self.room());
        let (output, input): (u8, &[u8]) = match self.wire {
            Wire::Plain => (0x00, &[]),
            Wire::Headset => (0x02, &[0x01]),
        };
        assert_eq!(number, output);
        assert!(self.input.is_empty(), "została stara odpowiedź");
        self.sent.push(data.to_vec());
        if !self.silent.contains(&data[0]) {
            let (status, value) = self.handle(data);
            let mut reply = [input, &[data[0] & 7, data[1], status], &value].concat();
            reply.resize(64, 0);
            self.input.push_back(reply);
        }
        Ok(())
    }

    fn receive(&mut self, _: Duration) -> Result<Option<Vec<u8>>, Error> {
        Ok(self.input.pop_front())
    }

    fn send_feature(&mut self, _: u8, _: &[u8]) -> Result<(), Error> {
        unreachable!("Bragi nie używa raportów Feature")
    }

    fn feature(&mut self, _: u8) -> Result<Vec<u8>, Error> {
        unreachable!("Bragi nie używa raportów Feature")
    }

    fn pause(&mut self, _: Duration) {}
}

pub fn link(device: &mut FakeDevice, target: u8) -> Link<'_> {
    let wire = device.wire;
    Link {
        port: device,
        wire,
        target,
    }
}

#[test]
fn every_command_has_the_documented_bytes() {
    let bytes = |command: Command| command.bytes();
    assert_eq!(bytes(Command::Get(Property::Mode)), [0x02, 0x03, 0]);
    assert_eq!(bytes(Command::Ask(Fact::Battery)), [0x02, 0x0f, 0]);
    assert_eq!(
        bytes(Command::Set(Property::SleepTime, 0x0012_3456)),
        [0x01, 0x0e, 0, 0x56, 0x34, 0x12, 0x00]
    );
    assert_eq!(bytes(Command::Open(Canvas::Planes)), [0x0d, 0, 0x01, 0]);
    assert_eq!(bytes(Command::Close), [0x05, 0x01, 0]);
    assert_eq!(
        bytes(Command::Write(0x0102, &[7, 8])),
        [0x06, 0, 0x02, 0x01, 0, 0, 7, 8]
    );
    assert_eq!(bytes(Command::Continue(&[7, 8])), [0x07, 0, 7, 8]);
    assert_eq!(bytes(Command::Ping), [0x12]);
}

/// Pliki profili w pamięci, parowanie i reset odbiornika są poza listą.
#[test]
fn nothing_outside_the_allow_list_can_be_written() {
    use Property::*;
    let writable = [
        PollingRate,
        Brightness,
        Mode,
        AngleSnapping,
        SleepEnabled,
        SleepTime,
        Dpi,
        DpiX,
        DpiY,
        BrightnessLevel,
        WindowsLock,
        SidetoneOff,
        SidetoneLevel,
        NoiseCancelling,
    ];
    let readable = [Fact::Battery, Fact::ProductId, Fact::Children];
    // Nowy wariant bez wpisu powyżej zatrzyma tu kompilację.
    for property in writable {
        match property {
            PollingRate | Brightness | Mode | AngleSnapping | SleepEnabled | SleepTime | Dpi
            | DpiX | DpiY | BrightnessLevel | WindowsLock | SidetoneOff | SidetoneLevel
            | NoiseCancelling => {}
        }
        assert_ne!(property as u8, 0x17);
    }
    let resources = [Canvas::Planes, Canvas::Triplets];
    for resource in resources {
        assert!(![0x05, 0x06, 0x0f].contains(&(resource as u8)));
        assert_eq!(Command::Open(resource).bytes()[3], 0);
    }
    let commands = (writable.into_iter())
        .flat_map(|property| [Command::Get(property), Command::Set(property, u32::MAX)])
        .chain(readable.map(Command::Ask))
        .chain(resources.map(Command::Open))
        .chain([
            Command::Close,
            Command::Write(3, &[0x0b; 3]),
            Command::Continue(&[0x0c; 3]),
            Command::Ping,
        ]);
    for command in commands {
        let code = match command {
            Command::Get(_) | Command::Ask(_) => 0x02,
            Command::Set(..) => 0x01,
            Command::Open(_) => 0x0d,
            Command::Close => 0x05,
            Command::Write(..) => 0x06,
            Command::Continue(_) => 0x07,
            Command::Ping => 0x12,
        };
        assert_eq!(command.bytes()[0], code);
        assert!(![0x0b, 0x0c].contains(&code));
    }
}

#[test]
fn late_and_foreign_reports_never_answer_a_question() {
    let mut device = FakeDevice::with(&[(0x0f, 870)]);
    // Spóźniona odpowiedź na inne pytanie, które też było odczytem.
    device.input.push_back(vec![0, 0x02, 0, 0x64, 0, 0, 0]);
    assert_eq!(link(&mut device, SELF).battery(), Ok(Some(87)));

    let answers = |report: &[u8], target| {
        let mut device = FakeDevice::default();
        let link = link(&mut device, target);
        link.reply_to(0x02, report).is_some()
    };
    assert!(answers(&[0, 0x02, 0, 1], SELF));
    assert!(!answers(&[1, 0x02, 0, 1], SELF));
    assert!(answers(&[1, 0x02, 0, 1], SELF | 1));
    assert!(!answers(&[0, 0x01, 0, 1], SELF));
    assert!(!answers(&[0, 0x02], SELF));
}

#[test]
fn a_missing_property_is_not_an_error_but_silence_is() {
    let mut device = FakeDevice::default();
    assert_eq!(link(&mut device, SELF).get(Property::Brightness), Ok(None));
    device.silent = vec![SELF, SELF | 1];
    let mut port = link(&mut device, SELF);
    assert_eq!(port.battery(), Err(Error::Unavailable));
    assert_eq!(port.aimed(SELF | 1).battery(), Err(Error::Asleep));
}

#[test]
fn software_mode_is_used_only_for_what_needs_it() {
    let mut device = FakeDevice::with(&[(0x07, 0), (0x02, 1000)]);
    let changes = [(Property::AngleSnapping, 1), (Property::Brightness, 500)];
    link(&mut device, SELF).apply(&changes).unwrap();
    assert_eq!(device.writes(), [(8, 0x07, 1), (8, 0x02, 500)]);

    device.guarded = vec![0x02];
    device.sent.clear();
    link(&mut device, SELF).apply(&changes).unwrap();
    assert_eq!(
        device.writes(),
        [
            (8, 0x07, 1),
            (8, 0x02, 500),
            (8, 0x03, 2),
            (8, 0x02, 500),
            (8, 0x03, 1)
        ]
    );
}

#[test]
fn a_failed_write_still_returns_to_hardware_mode() {
    let mut device = FakeDevice {
        guarded: vec![0x02],
        fixed: vec![0x02],
        ..FakeDevice::with(&[(0x02, 1000)])
    };
    let result = link(&mut device, SELF).apply(&[(Property::Brightness, 500)]);
    assert_eq!(result, Err(Error::NotConfirmed));
    assert_eq!(device.mode(SELF), 1);
}

#[test]
fn a_running_animation_keeps_software_mode() {
    let mut device = FakeDevice {
        guarded: vec![0x02],
        ..FakeDevice::with(&[(0x02, 1000), (0x03, 2)])
    };
    let changes = [(Property::Brightness, 500)];
    link(&mut device, SELF).apply(&changes).unwrap();
    assert_eq!(device.writes(), [(8, 0x02, 500)]);
}

#[test]
fn the_receiver_enters_first_and_leaves_last() {
    let mut device = FakeDevice {
        guarded: vec![0x0e],
        ..FakeDevice::behind(9, &[(0x0e, 0)])
    };
    link(&mut device, 9)
        .apply(&[(Property::SleepTime, 60_000)])
        .unwrap();
    let modes: Vec<_> = (device.writes().into_iter())
        .filter(|(_, id, _)| *id == 0x03)
        .collect();
    assert_eq!(modes, [(8, 3, 2), (9, 3, 2), (9, 3, 1), (8, 3, 1)]);
}
