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
const FAMILY: Family = usual(MODELS);

const fn usual(models: &'static [Model]) -> Family {
    let layout = Layout::USUAL;
    Family { models, layout }
}

/// Dwie myszy za jednym odbiornikiem, z krótszą listą poziomów w drugiej.
static SHARED_RECEIVER: &[Model] = &[
    Model {
        transport: Transport::Output,
        ..MODEL
    },
    Model {
        name: "Short",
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
    /// Czy zapis wymaga wcześniejszego `ProgramActive`.
    greeting: bool,
    /// Rodzaj połączenia z odpowiedzi na pytanie o model.
    connection: u8,
    /// Najdłuższy fragment pamięci, o jaki ktoś zapytał.
    longest_read: usize,
    commands: Vec<u8>,
    writes: Vec<usize>,
    replies: Vec<Vec<u8>>,
}

impl FakeMouse {
    fn new() -> Self {
        let mut memory = Memory {
            main: vec![0xff; address::END],
            fine_stages: Vec::new(),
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
            memory.set_record(stage_address(stage), DpiCode::Fifty.write(dpi));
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
        bytes.resize(0x1c00, 0xff);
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
            greeting: true,
            connection: 0,
            longest_read: 0,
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
            chunk: DATA,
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
            0x10 => {
                reply[5] = 2;
                reply[6..8].copy_from_slice(&self.id);
            }
            0x01 => {
                reply[10..12].copy_from_slice(&self.id);
                reply[12] = self.connection;
            }
            0x02 => self.program_active = report[6] == 1,
            0x03 => reply[6] = 1,
            // Prawdziwa odpowiedź: poziom, zasilanie i napięcie.
            0x04 => reply[6..10].copy_from_slice(&[87, 1, 0x10, 0x82]),
            0x07 | 0x08 if self.asleep => return Ok(()),
            0x07 => {
                assert!(self.program_active || !self.greeting);
                self.writes.push(at);
                if !self.forgets {
                    self.memory[at..at + length].copy_from_slice(&report[6..6 + length]);
                }
            }
            0x08 => {
                self.longest_read = self.longest_read.max(length);
                reply[6..6 + length].copy_from_slice(&self.memory[at..at + length]);
            }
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
        assert!(matches!(
            self.transport,
            Transport::Output | Transport::Areson
        ));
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
    save_as(FAMILY, mouse, changes)
}

fn save_as(
    family: Family,
    mouse: &mut FakeMouse,
    changes: &[(Setting, Value)],
) -> Result<Settings, Error> {
    let before = read(family, &mut mouse.link()).unwrap();
    let connection =
        CompxMouse::new(family.models, 0x25a7, 0xfa7b, "one".into()).with_layout(family.layout);
    let mut after = before.clone();
    for &(setting, value) in changes {
        assert!(after.set(setting, value), "{setting:?}");
        after = connection.reshape(setting, after);
    }
    mouse.writes.clear();
    write(family, &mut mouse.link(), &before, &after)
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
    let settings = read(FAMILY, &mut FakeMouse::new().link()).unwrap();
    let number = |setting| settings.number(setting);
    assert_eq!(settings.battery_percent, Some(87));
    assert_eq!(settings.charging, Some(true));
    assert_eq!(settings.own_name, None);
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
fn areson_uses_output_08_input_09_and_checks_ids_before_touching_memory() {
    static MICE: &[Model] = &[Model {
        transport: Transport::Areson,
        cid: 6,
        mids: &[4],
        ..MODEL
    }];
    let mut mouse = FakeMouse::new();
    mouse.transport = Transport::Areson;
    mouse.greeting = false;
    assert_eq!(mouse.transport.reply(), 9);
    assert_eq!(read(usual(MICE), &mut mouse.link()), Err(Error::OtherModel));
    assert_eq!(mouse.commands, [3, 1]);
    mouse.id = [6, 4];
    let settings = save_as(
        usual(MICE),
        &mut mouse,
        &[(Setting::DpiStage(2), Value::Number(16000))],
    )
    .unwrap();
    assert_eq!(settings.number(Setting::DpiStage(2)), Some(16000));
    assert_eq!(settings.battery_percent, Some(87));
    assert!(!mouse.commands.contains(&2));
}

#[test]
fn a_shared_receiver_is_described_by_the_mouse_behind_it() {
    let mut mouse = FakeMouse::new();
    mouse.transport = Transport::Output;
    let stages = |mouse: &mut FakeMouse| {
        let settings = read(usual(SHARED_RECEIVER), &mut mouse.link())?;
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
fn changes_never_reach_another_mouse_that_took_over_the_receiver() {
    let family = usual(SHARED_RECEIVER);
    let mut mouse = FakeMouse::new();
    mouse.transport = Transport::Output;
    let before = read(family, &mut mouse.link()).unwrap();
    // Marka nie podaje nazwy modelu, a strona po obu myszach wygląda tak samo.
    assert_eq!(before.own_name, None);
    let mut after = before.clone();
    assert!(after.set(Setting::DpiStage(1), Value::Number(26_000)));
    mouse.id = [0x0e, 0x06];
    // Odczyt drugiej myszy nie robi z tamtych ustawień jej własnych.
    let other = read(family, &mut mouse.link()).unwrap();
    assert_ne!(other.identity, before.identity);
    let refused = write(family, &mut mouse.link(), &before, &after);
    assert_eq!(refused.unwrap_err(), Error::ChangedMeanwhile);
    assert!(mouse.writes.is_empty() && !mouse.program_active);
}

#[test]
fn mice_of_one_name_differ_by_their_own_number() {
    static SAME_NAME: &[Model] = &[
        MODEL,
        Model {
            mids: &[0x7d],
            dpi_stages: 4,
            ..MODEL
        },
    ];
    let named = Family {
        models: SAME_NAME,
        layout: Layout {
            names_model: true,
            ..Layout::USUAL
        },
    };
    let mut mouse = FakeMouse::new();
    let first = read(named, &mut mouse.link()).unwrap();
    assert_eq!(first.identity, Identity::Own("0e:02".into()));
    mouse.id = [0x0e, 0x7d];
    let second = read(named, &mut mouse.link()).unwrap();
    assert_eq!(first.own_name, second.own_name);
    let mut after = first.clone();
    assert!(after.set(Setting::DpiStage(1), Value::Number(26_000)));
    let refused = write(named, &mut mouse.link(), &first, &after);
    assert_eq!(refused.unwrap_err(), Error::ChangedMeanwhile);
    assert!(mouse.writes.is_empty());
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
            read(FAMILY, &mut mouse.link()).unwrap_err(),
            Error::OtherModel
        );
        assert_eq!(mouse.commands, [0x03, 0x01]);
    }
}

#[test]
fn the_mouse_is_released_even_after_an_error() {
    let mut mouse = FakeMouse::new();
    mouse.asleep = true;
    assert_eq!(read(FAMILY, &mut mouse.link()).unwrap_err(), Error::Asleep);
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
    let settings = read(FAMILY, &mut mouse.link()).unwrap();
    assert_eq!(settings.number(Setting::Debounce), None);
    assert_eq!(settings.number(Setting::Effect), None);
}

#[test]
fn sensitivity_survives_encoding() {
    for dpi in (50..=26_000).step_by(50) {
        assert_eq!(DpiCode::Fifty.read(DpiCode::Fifty.write(dpi)), dpi);
    }
    let ten = DpiCode::Ten;
    for dpi in (10..=10_000)
        .step_by(10)
        .chain((10_050..=30_000).step_by(50))
    {
        assert_eq!(ten.read(ten.write(dpi)), dpi);
    }
    assert_eq!(DpiCode::Fifty.write(400), [7, 7, 0]);
    // 800 DPI z przechwyconej rozmowy i najniższa wartość z długim krokiem.
    assert_eq!(ten.write(800), [79, 79, 0]);
    assert_eq!(ten.write(10_050), [0, 0, 0x22]);
    // Tak mysz zapisuje 32 000 DPI, których panel nie proponuje.
    assert_eq!(ten.read([0x77, 0x77, 0x33]), 32_000);
}

/// Parowanie, kasowanie pamięci, aktualizacja i zerwanie parowania.
#[test]
fn forbidden_commands_do_not_exist() {
    use Command::*;
    let sent = [
        Identify,
        CidMid,
        ProgramActive,
        IsConnected,
        Battery,
        Write,
        Read,
    ];
    for command in sent {
        // Nowy wariant wymusi świadome uzupełnienie tej listy.
        match command {
            Identify | CidMid | ProgramActive | IsConnected | Battery | Write | Read => {}
        }
        assert!(![0x05, 0x09, 0x0d, 0x13].contains(&(command as u8)));
    }
}

/// Pary i rekord z prawdziwego odbiornika 3299:00a7, który nie zna powitania.
#[test]
fn a_mouse_without_a_greeting_gets_only_the_commands_from_its_description() {
    const LAYOUT: Layout = Layout {
        greeting: false,
        longest_debounce: 20,
        chunk: 8,
        hides: |setting| matches!(setting, Setting::LiftOff | Setting::DpiStageCount),
        ..Layout::USUAL
    };
    let family = Family {
        models: MODELS,
        layout: LAYOUT,
    };
    let mut mouse = FakeMouse::new();
    mouse.greeting = false;
    mouse.memory[..4].copy_from_slice(&[1, 84, 1, 84]);
    mouse.memory[12..16].copy_from_slice(&[8, 8, 0, 69]);
    let change = (Setting::Debounce, Value::Number(20));
    let settings = save_as(family, &mut mouse, &[change]).unwrap();
    // Taki numer USB ma tylko ten model, więc mysz nie musi się przedstawiać.
    assert_eq!(settings.identity, Identity::Usb);
    assert_eq!(settings.number(Setting::DpiStage(1)), Some(450));
    assert_eq!(settings.number(Setting::LiftOff), None);
    assert_eq!(settings.number(Setting::DpiStageCount), None);
    assert!(mouse.commands.iter().all(|sent| [4, 7, 8].contains(sent)));
    assert_eq!(mouse.longest_read, 8);
    assert_eq!(mouse.memory[address::DEBOUNCE..][..2], [20, 65]);
}

#[test]
fn one_sleep_time_can_live_in_two_places_past_the_usual_end() {
    const LAYOUT: Layout = Layout {
        names_model: true,
        rate_from_link: true,
        sleep: &[address::SLEEP, address::OTHER_SLEEP],
        longest_sleep: 180,
        ..Layout::USUAL
    };
    let family = Family {
        models: MODELS,
        layout: LAYOUT,
    };
    let mut mouse = FakeMouse::new();
    mouse.connection = 1;
    let changes = [
        (Setting::SleepTime, Value::Number(60)),
        (Setting::PollingRate, Value::Number(4000)),
    ];
    let saved = save_as(family, &mut mouse, &changes).unwrap();
    assert_eq!(saved.own_name, Some("Test"));
    assert_eq!(mouse.memory[..2], [0x20, 0x35]);
    for at in LAYOUT.sleep {
        assert_eq!(mouse.memory[*at..][..2], [6, 0x4f]);
    }
}

/// Tak trzyma poziomy Feinmann F01 Noctua. Bajty pochodzą z prawdziwej myszy.
#[test]
fn a_model_with_its_own_table_never_gets_its_levels_in_the_usual_place() {
    static FINE: Layout = Layout {
        dpi: DpiCode::One,
        ..Layout::USUAL
    };
    const LAYOUT: Layout = Layout {
        other: |model| model.mids.contains(&0x02).then_some(&FINE),
        ..Layout::USUAL
    };
    let family = Family {
        models: MODELS,
        layout: LAYOUT,
    };
    let mut mouse = FakeMouse::new();
    let table = usize::from(address::FINE_DPI);
    mouse.memory[table..table + 18].copy_from_slice(&[
        0x8f, 0x01, 0x8f, 0x01, 0, 0x35, 0x1f, 0x03, 0x1f, 0x03, 0, 0x11, 0xff, 0x31, 0xff, 0x31,
        0x11, 0xe4,
    ]);
    let usual = mouse.memory[address::DPI..address::DPI_COLOURS].to_vec();
    let settings = read(family, &mut mouse.link()).unwrap();
    assert_eq!(settings.number(Setting::DpiStage(1)), Some(400));
    assert_eq!(settings.number(Setting::DpiStage(2)), Some(800));
    // Podwojona wartość i pusty rekord.
    assert_eq!(settings.number(Setting::DpiStage(3)), None);
    assert_eq!(settings.number(Setting::DpiStage(4)), None);
    let change = (Setting::DpiStage(2), Value::Number(12_800));
    save_as(family, &mut mouse, &[change]).unwrap();
    assert_eq!(mouse.writes, [table + 6]);
    let saved = [0xff, 0x31, 0xff, 0x31, 0, 0xf5];
    assert_eq!(mouse.memory[table + 6..table + 12], saved);
    assert_eq!(mouse.memory[address::DPI..address::DPI_COLOURS], usual);
}

#[test]
fn sensor3955_crosses_42000_only_with_complete_even_steps() {
    let mut m = Memory {
        main: Vec::new(),
        fine_stages: vec![[0; 6]],
        combinations: BTreeMap::new(),
    };
    for (value, marker) in [(42000, 0), (42002, 0x11), (51998, 0x11)] {
        m.set_stage(DpiCode::Scaled, 0, value).unwrap();
        assert_eq!(m.fine_stages[0][4], marker);
        assert_eq!(m.stage(DpiCode::Scaled, 0), Some(value));
    }
    assert!(m.set_stage(DpiCode::Scaled, 0, 42003).is_err());
    m.fine_stages[0][3] ^= 1;
    assert_eq!(m.stage(DpiCode::Scaled, 0), None);
}
#[test]
fn sensor_toggles_appear_only_in_families_that_have_them() {
    let mut mouse = FakeMouse::new();
    mouse.memory[address::MOTION_SYNC..][..2].copy_from_slice(&[1, 0x54]);
    mouse.memory[address::RIPPLE_CONTROL..][..2].copy_from_slice(&[0, 0x55]);
    let usual = read(FAMILY, &mut mouse.link()).unwrap();
    assert_eq!(usual.is_on(Setting::MotionSync), None);
    assert_eq!(usual.is_on(Setting::AngleSnapping), Some(false));
    let family = Family {
        models: MODELS,
        layout: Layout {
            toggles: SENSOR_TOGGLES,
            ..Layout::USUAL
        },
    };
    let changes = [
        (Setting::MotionSync, Value::Toggle(false)),
        (Setting::RippleControl, Value::Toggle(true)),
    ];
    save_as(family, &mut mouse, &changes).unwrap();
    assert_eq!(mouse.memory[address::MOTION_SYNC..][..2], [0, 0x55]);
    assert_eq!(mouse.memory[address::RIPPLE_CONTROL..][..2], [1, 0x54]);
    assert_eq!(mouse.memory[address::ANGLE_SNAPPING..][..2], [0, 0x55]);
}

#[test]
fn a_faster_rate_than_the_link_allows_is_shown_but_not_offered() {
    let mut mouse = FakeMouse::new();
    mouse.memory[..2].copy_from_slice(&[0x40, 0x15]);
    let mut settings = read(FAMILY, &mut mouse.link()).unwrap();
    assert_eq!(settings.number(Setting::PollingRate), Some(8000));
    assert!(!settings.set(Setting::PollingRate, Value::Number(2000)));
}

#[test]
fn a_mouse_known_only_by_its_battery_is_asked_for_nothing_else() {
    let mut mouse = FakeMouse::new();
    let settings = only_battery(&mut mouse.link()).unwrap();
    assert!(settings.is_empty());
    assert_eq!(settings.battery_percent, Some(87));
    assert_eq!(mouse.commands, [4]);
}

#[test]
fn sparse_se_and_high_band_3950_have_distinct_encodings() {
    let mut m = Memory {
        main: vec![0; address::END],
        fine_stages: Vec::new(),
        combinations: BTreeMap::new(),
    };
    assert_eq!(DpiCode::se_codes().count(), 200);
    for dpi in (200..=10000)
        .step_by(50)
        .chain((10100..=18000).step_by(100))
    {
        m.set_stage(DpiCode::Se, 0, dpi).unwrap();
        assert_eq!(m.stage(DpiCode::Se, 0), Some(dpi))
    }
    m.set_stage(DpiCode::Se, 0, 800).unwrap();
    assert_eq!(m.record(address::DPI), Some([18, 18, 0]));
    m.set_record(address::DPI, [20, 20, 0]);
    assert_eq!(m.stage(DpiCode::Se, 0), None);
    assert!(m.set_stage(DpiCode::Se, 0, 10050).is_err());
    m.set_stage(DpiCode::Paw3950, 0, 36000).unwrap();
    assert_eq!(m.stage(DpiCode::Paw3950, 0), Some(36000));
}

#[test]
fn om76_preserves_both_axes_and_rejects_between_band_values() {
    let code = DpiCode::Om76;
    let mut m = Memory {
        main: vec![0; address::END],
        fine_stages: Vec::new(),
        combinations: BTreeMap::new(),
    };
    assert_eq!(code.write(28800), [32, 32, 0x66]);
    assert_eq!(code.write(36000), [180, 180, 0x33]);
    for value in (10..=10000)
        .step_by(10)
        .chain((10100..=30000).step_by(100))
        .chain((30200..=45000).step_by(200))
    {
        m.set_stage(code, 1, value).unwrap();
        assert_eq!(m.stage(code, 1), Some(value));
    }
    for value in [0, 35, 10010, 30100, 45200] {
        assert!(m.set_stage(code, 1, value).is_err());
    }
    m.set_record(stage_address(1), [12, 11, 0]);
    assert_eq!(m.stage(code, 1), None);
}
