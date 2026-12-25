use super::*;
use crate::device::Value;

const MODEL: Model = Model {
    name: "Test",
    cid: 0x0e,
    mids: &[0x02],
    transport: Transport::Feature,
    highest_dpi: 26_000,
    dpi_stages: 8,
    highest_rate: 1000,
    main_lighting: true,
    buttons: &[
        (MouseButton::Left, 0),
        (MouseButton::Right, 1),
        (MouseButton::Extra(4), 4),
        (MouseButton::Extra(5), 3),
    ],
};

static MODELS: &[Model] = &[MODEL];

/// Dwie myszy za jednym odbiornikiem, z krótszą listą poziomów w drugiej.
static SHARED_RECEIVER: &[Model] = &[
    Model {
        transport: Transport::Output,
        ..MODEL
    },
    Model {
        mids: &[0x05, 0x06],
        transport: Transport::Output,
        dpi_stages: 4,
        ..MODEL
    },
];

struct FakeMouse {
    transport: Transport,
    memory: Vec<u8>,
    id: [u8; 2],
    asleep: bool,
    /// Udaje pamięć, która gubi zapis.
    forgets: bool,
    program_active: bool,
    commands: Vec<u8>,
    writes: Vec<usize>,
    replies: Vec<Vec<u8>>,
}

impl FakeMouse {
    fn new() -> Self {
        let mut memory = Memory {
            main: vec![0xff; address::END],
            combinations: BTreeMap::new(),
        };
        memory.set_pair(address::RATE, 1);
        memory.set_pair(address::STAGE_COUNT, 6);
        memory.set_pair(address::ACTIVE_STAGE, 1);
        memory.set_pair(address::LIFT_OFF, 1);
        memory.set_pair(address::DEBOUNCE, 8);
        memory.set_pair(address::SLEEP, 30);
        memory.set_pair(address::ANGLE_SNAPPING, 0);
        for (stage, dpi) in [400, 800, 1600, 2400, 3200, 6400, 12_000, 19_000]
            .into_iter()
            .enumerate()
        {
            memory.set_record(stage_address(stage), record_from_dpi(dpi));
            memory.set_record(stage_colour_address(stage), [stage as u8, 2, 3]);
        }
        memory.set_record(button_address(0), [1, 1, 0]);
        memory.set_record(button_address(1), [1, 2, 0]);
        memory.set_record(button_address(3), [5, 0, 0]);
        memory.set_record(button_address(4), [5, 0, 0]);
        // Bajty odczytane z prawdziwej myszy: stały kolor, szósty stopień.
        let light = [0x02, 0x00, 0x54, 0xff, 0xff, 0x96, 0x6b];
        memory.main[address::LIGHTING..address::LIGHTING + LIGHTING].copy_from_slice(&light);
        let mut bytes = memory.main;
        bytes.resize(0x1000, 0xff);
        // H oraz Alt+F4, także z prawdziwej myszy.
        let h = [0x02, 0x81, 0x0b, 0, 0x41, 0x0b, 0, 0x7b];
        bytes[0x180..0x188].copy_from_slice(&h);
        let alt_f4 = [
            4, 0x80, 4, 0, 0x81, 0x3d, 0, 0x40, 4, 0, 0x41, 0x3d, 0, 0x4d,
        ];
        bytes[0x160..0x16e].copy_from_slice(&alt_f4);
        Self {
            transport: Transport::Feature,
            memory: bytes,
            id: [0x0e, 0x02],
            asleep: false,
            forgets: false,
            program_active: false,
            commands: Vec::new(),
            writes: Vec::new(),
            replies: Vec::new(),
        }
    }
}

impl FakeMouse {
    fn link(&mut self) -> Link<'_> {
        Link {
            transport: self.transport,
            port: self,
        }
    }

    fn answer(&mut self, report: &[u8]) -> Result<(), Error> {
        assert_eq!((report.len(), report[0]), (FRAME, REQUEST));
        assert_eq!(checksum(&report[..16]), report[16]);
        self.commands.push(report[1]);
        let mut reply = report.to_vec();
        reply[0] = self.transport.reply();
        let at = usize::from(u16::from_be_bytes([report[3], report[4]]));
        let length = usize::from(report[5]);
        match report[1] {
            0x01 => reply[10..12].copy_from_slice(&self.id),
            0x02 => self.program_active = report[6] == 1,
            0x03 => reply[6] = 1,
            0x04 => reply[6] = 87,
            0x07 | 0x08 if self.asleep => return Ok(()),
            0x07 => {
                assert!(self.program_active);
                self.writes.push(at);
                if !self.forgets {
                    self.memory[at..at + length].copy_from_slice(&report[6..6 + length]);
                }
            }
            0x08 => reply[6..6 + length].copy_from_slice(&self.memory[at..at + length]),
            other => panic!("niedozwolone polecenie {other:02x}"),
        }
        reply[16] = checksum(&reply[..16]);
        self.replies.push(reply);
        // Ruch myszy przychodzi między odpowiedziami. Kolejka od końca.
        self.replies.push(vec![0x05; 17]);
        Ok(())
    }
}

impl Port for FakeMouse {
    fn send_feature(&mut self, report: &[u8]) -> Result<(), Error> {
        assert_eq!(self.transport, Transport::Feature);
        self.answer(report)
    }

    fn send_output(&mut self, report: &[u8]) -> Result<(), Error> {
        assert_eq!(self.transport, Transport::Output);
        self.answer(report)
    }

    fn input(&mut self, id: u8, _: Duration) -> Result<Option<Vec<u8>>, Error> {
        assert_eq!(id, self.transport.reply());
        Ok(self.replies.pop())
    }

    fn feature(&mut self, _: u8, _: usize) -> Result<Vec<u8>, Error> {
        unreachable!()
    }

    fn pause(&mut self, _: Duration) {}
}

fn save(mouse: &mut FakeMouse, changes: &[(Setting, Value)]) -> Result<Settings, Error> {
    let before = read(MODELS, &mut mouse.link()).unwrap();
    let connection = CompxMouse::new(MODELS, 0x25a7, 0xfa7b, "one".into());
    let mut after = before.clone();
    for &(setting, value) in changes {
        assert!(after.set(setting, value), "{setting:?}");
        after = connection.reshape(setting, after);
    }
    mouse.writes.clear();
    write(MODELS, &mut mouse.link(), &before, &after)
}

#[test]
fn frames_match_the_captured_conversation() {
    let mut mouse = FakeMouse::new();
    let mut link = mouse.link();
    link.wait_for_mouse().unwrap();
    link.set_program_active(true).unwrap();
    // Sumy z przechwyconych ramek: 03, 02 [1] i odczyt spod adresu 4.
    let sums = [
        checksum(&[8, 3]),
        checksum(&[8, 2, 0, 0, 0, 1, 1]),
        checksum(&[8, 8, 0, 0, 4, 2]),
    ];
    assert_eq!(sums, [0x4a, 0x49, 0x3f]);
}

#[test]
fn a_mouse_is_described_from_its_memory() {
    let settings = read(MODELS, &mut FakeMouse::new().link()).unwrap();
    let number = |setting| settings.number(setting);
    assert_eq!(settings.battery_percent, Some(87));
    assert_eq!(number(Setting::PollingRate), Some(1000));
    assert_eq!(number(Setting::DpiStageCount), Some(6));
    assert_eq!(number(Setting::ActiveDpiStage), Some(2));
    assert_eq!(number(Setting::DpiStage(8)), Some(19_000));
    assert_eq!(number(Setting::SleepTime), Some(300));
    assert_eq!(number(Setting::Effect), Some(2));
    assert_eq!(number(Setting::Brightness), Some(6));
    assert_eq!(number(Setting::Speed), None);
    assert_eq!(
        settings.colour(Setting::Colour(1)),
        Some(Rgb(0, 0x54, 0xff))
    );
    // Lewego kliknięcia nie da się stracić.
    assert_eq!(number(Setting::Button(MouseButton::Left)), None);
    let h = number(Setting::Button(MouseButton::Extra(4)));
    assert_eq!(h, Some(0x0500_0b00));
}

#[test]
fn only_changed_fields_are_written_and_every_other_byte_survives() {
    let mut mouse = FakeMouse::new();
    let old = mouse.memory.clone();
    let caps = Value::Number(0x0500_3900);
    save(
        &mut mouse,
        &[
            (Setting::DpiStage(1), Value::Number(26_000)),
            (Setting::Effect, Value::Number(0)),
            (Setting::Speed, Value::Number(3)),
            (Setting::Button(MouseButton::Right), caps),
        ],
    )
    .unwrap();
    assert_eq!(
        mouse.writes,
        [
            0x120,
            stage_address(0),
            button_address(1),
            address::LIGHTING
        ]
    );
    assert_eq!(mouse.memory[0x0c..0x10], [0x07, 0x07, 0x88, 0xbf]);
    // Prismo ma własne tabele jasności i tempa, a kolor zostaje.
    assert_eq!(mouse.memory[0xa0..0xa6], [0, 0, 0x54, 0xff, 8, 0xac]);
    let changed = (0..old.len()).filter(|at| old[*at] != mouse.memory[*at]);
    let allowed = [0x0c..0x10, 0x64..0x68, 0xa0..0xa7, 0x120..0x128];
    for at in changed {
        assert!(allowed.iter().any(|range| range.contains(&at)), "{at:x}");
    }
}

#[test]
fn nothing_is_written_without_a_change() {
    let mut mouse = FakeMouse::new();
    save(&mut mouse, &[]).unwrap();
    assert!(mouse.writes.is_empty());
}

#[test]
fn a_shared_receiver_is_described_by_the_mouse_behind_it() {
    let mut mouse = FakeMouse::new();
    mouse.transport = Transport::Output;
    let stages = |mouse: &mut FakeMouse| {
        let settings = read(SHARED_RECEIVER, &mut mouse.link())?;
        let known = (1..=8).filter(|stage| settings.number(Setting::DpiStage(*stage)).is_some());
        Ok(known.count())
    };
    assert_eq!(stages(&mut mouse), Ok(8));
    mouse.id = [0x0e, 0x06];
    assert_eq!(stages(&mut mouse), Ok(4));
    mouse.id = [0x0e, 0x07];
    assert_eq!(stages(&mut mouse), Err(Error::OtherModel));
}

#[test]
fn each_transport_uses_its_own_collection_and_reply() {
    let feature = Transport::Feature;
    let output = Transport::Output;
    assert_eq!((feature.reply(), output.reply()), (0x09, 0x08));
    assert_eq!(feature.place().usages.len(), 2);
    assert_eq!(output.place().usages, [(0xff02, None)]);
}

#[test]
fn another_brand_is_refused_before_its_memory_is_touched() {
    for id in [[0x27, 0x01], [0x0e, 0x03]] {
        let mut mouse = FakeMouse::new();
        mouse.id = id;
        assert_eq!(
            read(MODELS, &mut mouse.link()).unwrap_err(),
            Error::OtherModel
        );
        assert_eq!(mouse.commands, [0x03, 0x01]);
    }
}

#[test]
fn the_mouse_is_released_even_after_an_error() {
    let mut mouse = FakeMouse::new();
    mouse.asleep = true;
    assert_eq!(read(MODELS, &mut mouse.link()).unwrap_err(), Error::Asleep);
    assert!(!mouse.program_active);

    let mut mouse = FakeMouse::new();
    mouse.forgets = true;
    let change = (Setting::Debounce, Value::Number(4));
    assert_eq!(
        save(&mut mouse, &[change]).unwrap_err(),
        Error::NotConfirmed
    );
    assert!(!mouse.program_active);
    assert_eq!(mouse.commands.last(), Some(&0x02));
}

#[test]
fn a_smaller_stage_count_moves_the_active_stage() {
    let mut mouse = FakeMouse::new();
    let saved = save(&mut mouse, &[(Setting::DpiStageCount, Value::Number(1))]).unwrap();
    assert_eq!(saved.number(Setting::ActiveDpiStage), Some(1));
}

#[test]
fn a_damaged_field_is_hidden_instead_of_guessed() {
    let mut mouse = FakeMouse::new();
    mouse.memory[address::DEBOUNCE + 1] ^= 1;
    mouse.memory[address::LIGHTING + 6] ^= 1;
    let settings = read(MODELS, &mut mouse.link()).unwrap();
    assert_eq!(settings.number(Setting::Debounce), None);
    assert_eq!(settings.number(Setting::Effect), None);
}

#[test]
fn sensitivity_survives_encoding() {
    for dpi in (50..=26_000).step_by(50) {
        assert_eq!(dpi_from_record(record_from_dpi(dpi)), dpi);
    }
    assert_eq!(record_from_dpi(400), [7, 7, 0]);
}

/// Parowanie, kasowanie pamięci, aktualizacja i zerwanie parowania.
#[test]
fn forbidden_commands_do_not_exist() {
    use Command::*;
    let sent = [Identify, ProgramActive, IsConnected, Battery, Write, Read];
    for command in sent {
        // Nowy wariant wymusi świadome uzupełnienie tej listy.
        match command {
            Identify | ProgramActive | IsConnected | Battery | Write | Read => {}
        }
        assert!(![0x05, 0x09, 0x0d, 0x13].contains(&(command as u8)));
    }
}
