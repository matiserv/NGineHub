use std::collections::BTreeMap;

use ngine_core::device::Value;

use super::{super::change, *};

const BUTTONS: [(MouseButton, u8); 3] = [
    (MouseButton::Left, 0x01),
    (MouseButton::Right, 0x02),
    (MouseButton::Dpi, 0x0b),
];

const fn body(pid: u16, name: &'static str, lift_off: LiftOff, wireless: bool) -> Body {
    Body {
        pid,
        name,
        dpi: (100, 32_000),
        dpi_step: 10,
        longest_debounce: 20,
        lift_off,
        buttons: &BUTTONS,
        wireless,
    }
}

static WIRED: Body = body(0x1404, "Wired", LiftOff::Index, false);
static BEHIND: [Body; 2] = [
    body(
        0x3409,
        "X3",
        LiftOff::Tenths(&[(7, "0.7 mm"), (10, "1 mm")]),
        true,
    ),
    body(0x3402, "X2 V3", LiftOff::Unknown, true),
];

const CABLE: Sonix = Sonix {
    link: Link::Cable(&WIRED),
    highest_rate: 1000,
};
const RECEIVER: Sonix = Sonix {
    link: Link::SharedReceiver(&BEHIND),
    highest_rate: 8000,
};

/// Rejestr, profil i numer z danych. Numer mają tylko kolory i przyciski.
type Place = ([u8; 2], u8, u8);

struct FakeMouse {
    memory: BTreeMap<Place, Vec<u8>>,
    pid: u16,
    percent: u8,
    /// Tyle odczytów mysz pracuje nad każdym poleceniem.
    busy: usize,
    /// Tyle najbliższych poleceń mysz zgubi.
    loses: usize,
    /// Rejestry, których ta mysz nie zna.
    refuses: Vec<[u8; 2]>,
    /// Potwierdza zapis, którego nie robi.
    forgets: bool,
    linked: bool,
    /// Numer myszy przychodzi pod nagłówkiem poprzedniego pytania.
    stale_identity: bool,
    reply: Vec<u8>,
    waiting: usize,
    cut_table: Option<usize>,
    bad_sum: bool,
    switch_after_write: bool,
    writes: Vec<Vec<u8>>,
    asked: Vec<[u8; 3]>,
}

impl FakeMouse {
    fn new() -> Self {
        let stages = [
            2, 3, 1, 0x90, 1, 0x90, 1, 2, 0x20, 3, 0x20, 3, 3, 0x40, 6, 0x80, 0x0c,
        ];
        let mut memory = BTreeMap::from([
            (([0x02, 0x06], 0, 0), vec![1]),
            (([0x01, 0x09], 0, 0), vec![0x08]),
            (([0x04, 0x03], 0, 0), vec![4]),
            (([0x07, 0x04], 0, 0), vec![0]),
            (([0x07, 0x03], 0, 0), vec![0]),
            (([0x07, 0x05], 0, 0), vec![1]),
            (([0x08, 0x05], 0, 0), vec![60, 0]),
        ]);
        for profile in 1..=2 {
            memory.insert(([0x05, 0x04], profile, 0), stages.to_vec());
            memory.insert(([0x07, 0x02], profile, 0), vec![2, 10]);
            for stage in 1..=3 {
                memory.insert(([0x05, 0x05], profile, stage), vec![stage, 10, 20, 30]);
            }
            for (_, number) in BUTTONS {
                let action = match number {
                    0x0b => [0x09, 0x03, 0],
                    number => [0x01, number, 0],
                };
                let record = [[number].as_slice(), &action].concat();
                memory.insert(([0x04, 0x01], profile, number), record);
            }
        }
        Self {
            memory,
            pid: 0x3409,
            percent: 84,
            busy: 1,
            loses: 0,
            refuses: Vec::new(),
            forgets: false,
            linked: true,
            stale_identity: false,
            reply: vec![0; REPORT],
            waiting: 0,
            cut_table: None,
            bad_sum: false,
            switch_after_write: false,
            writes: Vec::new(),
            asked: Vec::new(),
        }
    }

    fn wired() -> Self {
        let mut mouse = Self::new();
        for profile in 1..=2 {
            let lift_off = ([0x07, 0x02], profile, 0);
            mouse.memory.insert(lift_off, vec![0, 0]);
        }
        mouse
    }

    fn at(&self, category: u8, register: u8, profile: u8) -> &[u8] {
        &self.memory[&([category, register], profile, 0)]
    }

    fn answer(&mut self, frame: &[u8]) {
        let opcode = [frame[1], frame[2], frame[3]];
        let profile = frame[PROFILE];
        let register = [frame[1], frame[2] & !READ];
        let mut reply = frame.to_vec();
        reply[PROFILE..].fill(0);
        reply[PROFILE] = profile;
        reply[0] = if !self.linked {
            status::NO_LINK
        } else if self.refuses.contains(&register) {
            status::REFUSED
        } else {
            status::DONE
        };
        let numbered = matches!(register, [0x05, 0x05] | [0x04, 0x01]);
        let place = if numbered { frame[DATA] } else { 0 };
        if frame[2] & READ == 0 {
            self.writes.push(frame[1..].to_vec());
            if !self.forgets {
                self.store(register, profile, place, frame);
                if self.switch_after_write {
                    self.memory.insert(([2, 6], 0, 0), vec![2]);
                }
            }
        } else if let Some(answer) = self.special(opcode) {
            reply[PROFILE..PROFILE + answer.len()].copy_from_slice(&answer);
            if self.stale_identity && opcode == Question::PairedMouse.opcode() {
                reply[1..4].copy_from_slice(&Question::Firmware.opcode());
            }
        } else if let Some(data) = self.memory.get(&(register, profile, place)) {
            let at = if register == [0x02, 0x06] {
                PROFILE
            } else {
                DATA
            };
            reply[at..at + data.len()].copy_from_slice(data);
            // Tabela poziomów odpowiada innym trzecim bajtem.
            if register == [0x05, 0x04] {
                reply[3] = 0x21;
            }
        }
        self.reply = [&[0], reply.as_slice()].concat();
        self.waiting = self.busy;
    }

    fn special(&self, opcode: [u8; 3]) -> Option<Vec<u8>> {
        Some(match opcode {
            [0x01, 0x87, 0x04] => vec![1, 0, 0, 1],
            [0x01, 0x84, 0x04] => [PULSAR, self.pid].map(u16::to_le_bytes).concat(),
            [0x02, 0x82, 0x10] => vec![2, 1, 2],
            [0x08, 0x81, 0x01] => vec![self.percent],
            [0x08, 0x83, 0x01] => vec![1],
            _ => return None,
        })
    }

    fn store(&mut self, register: [u8; 2], profile: u8, place: u8, frame: &[u8]) {
        if register == [0x02, 0x06] {
            self.memory.insert((register, 0, 0), vec![profile]);
            return;
        }
        let known = self.memory.get_mut(&(register, profile, place));
        let known = known.expect("zapis pod nieznanym adresem");
        let length = known.len();
        known.copy_from_slice(&frame[DATA..DATA + length]);
    }
}

impl Port for FakeMouse {
    fn send_feature(&mut self, report: &[u8]) -> Result<(), Error> {
        assert_eq!((report.len(), report[0]), (REPORT, 0));
        let frame = &report[1..];
        let sum: u16 = frame[..CHECKSUM].iter().map(|byte| u16::from(*byte)).sum();
        assert_eq!(frame[CHECKSUM..], sum.to_le_bytes());
        self.asked.push([frame[1], frame[2], frame[3]]);
        if self.loses > 0 {
            self.loses -= 1;
            return Ok(());
        }
        self.answer(frame);
        Ok(())
    }

    fn feature(&mut self, id: u8, length: usize) -> Result<Vec<u8>, Error> {
        assert_eq!((id, length), (0, REPORT));
        let mut reply = self.reply.clone();
        if self.waiting > 0 {
            self.waiting -= 1;
            reply[1] = status::PENDING;
        }
        let sum: u16 = reply[1..=CHECKSUM].iter().map(|n| u16::from(*n)).sum();
        reply[1 + CHECKSUM..].copy_from_slice(&sum.to_le_bytes());
        if reply[2..4] == [5, 4 | READ] {
            if self.bad_sum {
                reply[1 + CHECKSUM] ^= 1;
            }
            if let Some(len) = self.cut_table {
                reply.truncate(len);
            }
        }
        Ok(reply)
    }

    fn send_output(&mut self, _: &[u8]) -> Result<(), Error> {
        unreachable!()
    }

    fn input(&mut self, _: u8, _: Duration) -> Result<Option<Vec<u8>>, Error> {
        unreachable!()
    }

    fn pause(&mut self, _: Duration) {}
}

#[test]
fn a_mouse_behind_the_receiver_is_named_and_described() {
    let settings = RECEIVER.read(&mut FakeMouse::new()).unwrap();
    let number = |setting| settings.number(setting);
    assert_eq!(settings.own_name, Some("X3"));
    assert_eq!(settings.identity, Identity::Own("3409".into()));
    assert_eq!(settings.battery_percent, Some(84));
    assert_eq!(settings.charging, Some(true));
    let (active, count) = (1, 2);
    assert_eq!(settings.profiles, Some(Profiles { active, count }));
    assert_eq!(number(Setting::ActiveDpiStage), Some(2));
    assert_eq!(number(Setting::DpiStage(1)), Some(400));
    assert_eq!(number(Setting::DpiStageVertical(1)), Some(400));
    assert!(
        settings
            .topics()
            .iter()
            .flat_map(|(_, fields)| fields)
            .all(|(key, _)| *key != Setting::DpiStageVertical(1))
    );
    assert_eq!(number(Setting::DpiStage(3)), Some(1600));
    assert_eq!(number(Setting::DpiStageVertical(3)), Some(3200));
    assert_eq!(number(Setting::DpiStage(4)), None);
    let colour = settings.colour(Setting::DpiStageColour(2));
    assert_eq!(colour, Some(Rgb(10, 20, 30)));
    assert_eq!(number(Setting::LiftOff), Some(10));
    assert_eq!(number(Setting::PollingRate), Some(1000));
    assert_eq!(number(Setting::SleepTime), Some(60));
    assert_eq!(settings.is_on(Setting::MotionSync), Some(true));
    assert_eq!(settings.is_on(Setting::RippleControl), Some(false));
    // Lewego kliknięcia nie da się stracić.
    assert_eq!(number(Setting::Button(MouseButton::Left)), None);
    assert!(number(Setting::Button(MouseButton::Right)).is_some());
}

#[test]
fn a_wired_mouse_has_neither_battery_nor_sleep() {
    let mut mouse = FakeMouse::wired();
    let settings = CABLE.read(&mut mouse).unwrap();
    assert_eq!(settings.battery_percent, None);
    assert_eq!(settings.own_name, None);
    assert_eq!(settings.number(Setting::SleepTime), None);
    assert_eq!(settings.number(Setting::LiftOff), Some(0));
    assert!(!mouse.asked.iter().any(|opcode| opcode[0] == 0x08));
}

#[test]
fn only_changed_fields_are_written() {
    let mut mouse = FakeMouse::new();
    let changes = [
        (Setting::DpiStage(2), Value::Number(26_000)),
        (Setting::LiftOff, Value::Number(7)),
        (Setting::MotionSync, Value::Toggle(false)),
        (Setting::PollingRate, Value::Number(8000)),
        (Setting::SleepTime, Value::Number(300)),
    ];
    change(&RECEIVER, &mut mouse, &changes).unwrap();
    let written: Vec<_> = mouse.writes.iter().map(|write| &write[..3]).collect();
    let expected = [
        [0x07, 0x02, 0x03],
        [0x07, 0x05, 0x02],
        [0x01, 0x09, 0x02],
        [0x08, 0x05, 0x03],
        [0x05, 0x04, 0x21],
    ];
    assert_eq!(written, expected);
    assert_eq!(mouse.at(0x07, 0x02, 1), [2, 7]);
    assert_eq!(mouse.at(0x01, 0x09, 0), [0x40]);
    assert_eq!(mouse.at(0x08, 0x05, 0), [0x2c, 1]);
    // Reszta tabeli wraca bez zmian, także osobna oś pionowa.
    let stages = [
        2, 3, 1, 0x90, 1, 0x90, 1, 2, 0x90, 0x65, 0x90, 0x65, 3, 0x40, 6, 0x80, 0x0c,
    ];
    assert_eq!(mouse.at(0x05, 0x04, 1), stages);
    assert_ne!(mouse.at(0x05, 0x04, 2), stages);
}

#[test]
fn nothing_is_written_without_a_change() {
    let mut mouse = FakeMouse::new();
    change(&RECEIVER, &mut mouse, &[]).unwrap();
    assert!(mouse.writes.is_empty());
}

#[test]
fn a_button_keeps_its_number_and_the_wired_lift_off_is_repeated() {
    let mut mouse = FakeMouse::wired();
    let changes = [
        (Setting::LiftOff, Value::Number(1)),
        (
            Setting::Button(MouseButton::Dpi),
            // Caps Lock.
            Value::Number(action::pack([0x02, 0, 0x39])),
        ),
    ];
    change(&CABLE, &mut mouse, &changes).unwrap();
    assert_eq!(mouse.at(0x07, 0x02, 1), [1, 1]);
    let button = &mouse.memory[&([0x04, 0x01], 1, 0x0b)];
    assert_eq!(button, &[0x0b, 0x02, 0, 0x39]);
}

#[test]
fn a_lost_question_is_repeated() {
    let mut mouse = FakeMouse::new();
    mouse.loses = 2;
    assert!(RECEIVER.battery(&mut mouse).unwrap().is_some());
    assert_eq!(mouse.asked[..3], [[0x08, 0x81, 0x01]; 3]);
}

#[test]
fn an_answer_under_the_previous_heading_still_names_the_mouse() {
    let mut mouse = FakeMouse::new();
    mouse.stale_identity = true;
    mouse.pid = 0x3402;
    let settings = RECEIVER.read(&mut mouse).unwrap();
    assert_eq!(settings.own_name, Some("X2 V3"));
    // Zapisu tej wysokości nikt nie opisał.
    assert_eq!(settings.number(Setting::LiftOff), None);
}

#[test]
fn an_unknown_mouse_shows_only_its_battery_and_takes_no_changes() {
    let mut mouse = FakeMouse::new();
    mouse.pid = 0x9999;
    let settings = RECEIVER.read(&mut mouse).unwrap();
    assert!(settings.is_empty());
    assert_eq!(settings.battery_percent, Some(84));
    let known = RECEIVER.read(&mut FakeMouse::new()).unwrap();
    let mut after = known.clone();
    assert!(after.set(Setting::Debounce, Value::Number(8)));
    let refused = RECEIVER.write(&mut mouse, &known, &after);
    assert_eq!(refused.unwrap_err(), Error::OtherModel);
    // Podmieniona mysz tej samej serii też nie dostanie cudzych ustawień.
    mouse.pid = 0x3402;
    let refused = RECEIVER.write(&mut mouse, &known, &after);
    assert_eq!(refused.unwrap_err(), Error::OtherModel);
    assert!(mouse.writes.is_empty());
}

#[test]
fn a_mouse_switched_off_is_asleep() {
    let mut mouse = FakeMouse::new();
    mouse.linked = false;
    assert_eq!(RECEIVER.read(&mut mouse).unwrap_err(), Error::Asleep);
    for percent in [0, 0xff] {
        let mut mouse = FakeMouse::new();
        mouse.percent = percent;
        assert_eq!(RECEIVER.battery(&mut mouse).unwrap_err(), Error::Asleep);
    }
}

#[test]
fn a_refused_field_is_hidden_and_a_forgotten_write_is_reported() {
    let mut mouse = FakeMouse::new();
    mouse.refuses = vec![[0x07, 0x05]];
    let settings = RECEIVER.read(&mut mouse).unwrap();
    assert_eq!(settings.is_on(Setting::MotionSync), None);
    assert_eq!(settings.is_on(Setting::AngleSnapping), Some(false));

    let mut mouse = FakeMouse::new();
    mouse.forgets = true;
    let changes = [(Setting::Debounce, Value::Number(8))];
    let lost = change(&RECEIVER, &mut mouse, &changes);
    assert_eq!(lost.unwrap_err(), Error::NotConfirmed);
}

#[test]
fn a_profile_changed_on_the_mouse_stops_the_write() {
    let mut mouse = FakeMouse::new();
    let before = RECEIVER.read(&mut mouse).unwrap();
    let mut after = before.clone();
    assert!(after.set(Setting::DpiStage(1), Value::Number(800)));
    RECEIVER.select_profile(&mut mouse, &before, 2).unwrap();
    mouse.writes.clear();
    let refused = RECEIVER.write(&mut mouse, &before, &after);
    assert_eq!(refused.unwrap_err(), Error::ChangedMeanwhile);
    assert!(mouse.writes.is_empty());
}

#[test]
fn a_new_stage_does_not_bring_back_the_rest_of_an_old_page() {
    let mut mouse = FakeMouse::new();
    let before = RECEIVER.read(&mut mouse).unwrap();
    let mut after = before.clone();
    assert!(after.set(Setting::DpiStage(2), Value::Number(1000)));
    // W międzyczasie przycisk wybrał poziom 3, a poziom 1 dostał 500 DPI.
    let meanwhile = [
        3, 3, 1, 0xf4, 1, 0xf4, 1, 2, 0x20, 3, 0x20, 3, 3, 0x40, 6, 0x80, 0x0c,
    ];
    let table = ([0x05, 0x04], 1, 0);
    mouse.memory.insert(table, meanwhile.to_vec());
    RECEIVER.write(&mut mouse, &before, &after).unwrap();
    let mut expected = meanwhile;
    expected[8..12].copy_from_slice(&[0xe8, 3, 0xe8, 3]);
    assert_eq!(mouse.at(0x05, 0x04, 1), expected);
}

#[test]
fn a_stage_that_no_longer_exists_stops_the_write_before_it_starts() {
    let mut mouse = FakeMouse::new();
    let before = RECEIVER.read(&mut mouse).unwrap();
    let mut after = before.clone();
    assert!(after.set(Setting::DpiStage(3), Value::Number(1000)));
    assert!(after.set(Setting::MotionSync, Value::Toggle(false)));
    let table = ([0x05, 0x04], 1, 0);
    let shorter = [1, 1, 1, 0x90, 1, 0x90, 1];
    mouse.memory.insert(table, shorter.to_vec());
    let refused = RECEIVER.write(&mut mouse, &before, &after);
    assert_eq!(refused.unwrap_err(), Error::ChangedMeanwhile);
    assert!(mouse.writes.is_empty());
}

#[test]
fn an_unlisted_bank_is_checked_before_and_after_a_save() {
    let mut mouse = FakeMouse::wired();
    mouse.refuses.push([2, 2]);
    let before = CABLE.read(&mut mouse).unwrap();
    assert!(before.profiles.is_none());
    let mut after = before.clone();
    assert!(after.set(Setting::DpiStage(1), Value::Number(1200)));
    mouse.memory.insert(([2, 6], 0, 0), vec![2]);
    assert_eq!(
        super::super::save(&CABLE, &mut mouse, &before, &after),
        Err(Error::ChangedMeanwhile)
    );
    assert!(mouse.writes.is_empty());
    let second = CABLE.read(&mut mouse).unwrap();
    assert!(
        !ngine_core::device::history::Point::of(&before)
            .unwrap()
            .fits(&second)
    );
    mouse.memory.insert(([2, 6], 0, 0), vec![1]);
    mouse.switch_after_write = true;
    let mut global = before.clone();
    assert!(global.set(Setting::PollingRate, Value::Number(500)));
    assert_eq!(
        super::super::save(&CABLE, &mut mouse, &before, &global),
        Err(Error::NotConfirmed)
    );
    assert_eq!(mouse.writes.len(), 1);
}

#[test]
fn the_same_sonix_bank_survives_a_missing_then_returning_list() {
    use ngine_core::device::history::Point;
    let mut mouse = FakeMouse::wired();
    mouse.refuses.push([2, 2]);
    let hidden = CABLE.read(&mut mouse).unwrap();
    let mut wanted = hidden.clone();
    assert!(wanted.set(Setting::PollingRate, Value::Number(500)));
    mouse.refuses.clear();
    let listed = super::super::save(&CABLE, &mut mouse, &hidden, &wanted).unwrap();
    assert!(hidden.profiles.is_none() && listed.profiles.is_some());
    assert_eq!(listed.physical_profile, Some(1));
    assert!(Point::of(&hidden).unwrap().fits(&listed));
    mouse.refuses.push([2, 2]);
    let mut wanted = listed.clone();
    assert!(wanted.set(Setting::PollingRate, Value::Number(1000)));
    let hidden_again = super::super::save(&CABLE, &mut mouse, &listed, &wanted).unwrap();
    assert!(hidden_again.profiles.is_none());
    assert!(Point::of(&listed).unwrap().fits(&hidden_again));
}

#[test]
fn replacing_a_mouse_blocks_even_a_listed_profile() {
    let mut mouse = FakeMouse::new();
    let before = RECEIVER.read(&mut mouse).unwrap();
    for pid in [0x9999, 0x3402] {
        mouse.pid = pid;
        assert_eq!(
            RECEIVER.select_profile(&mut mouse, &before, 2),
            Err(Error::OtherModel)
        );
        assert!(mouse.writes.is_empty());
    }
}

#[test]
fn a_short_or_corrupt_stage_table_never_reaches_a_store() {
    let mut mouse = FakeMouse::wired();
    let before = CABLE.read(&mut mouse).unwrap();
    let mut draft = before.clone();
    assert!(draft.set(Setting::DpiStage(1), Value::Number(1200)));
    let original = mouse.memory.clone();
    for len in 1 + DATA + 2 + 2 * STAGE..REPORT {
        mouse.cut_table = Some(len);
        assert_eq!(
            super::super::save(&CABLE, &mut mouse, &before, &draft),
            Err(Error::UnexpectedReply)
        );
    }
    mouse.cut_table = None;
    mouse.bad_sum = true;
    assert_eq!(
        super::super::save(&CABLE, &mut mouse, &before, &draft),
        Err(Error::UnexpectedReply)
    );
    mouse.bad_sum = false;
    assert_eq!(mouse.memory, original);
    for dpi in [0_u16, 99, 32_001] {
        mouse.memory.get_mut(&([5, 4], 1, 0)).unwrap()[15..17].copy_from_slice(&dpi.to_le_bytes());
        assert_eq!(
            super::super::save(&CABLE, &mut mouse, &before, &draft),
            Err(Error::UnexpectedReply)
        );
    }
    assert!(mouse.writes.is_empty());
    mouse.memory = original;
    super::super::save(&CABLE, &mut mouse, &before, &draft).unwrap();
    assert_eq!(mouse.writes.len(), 1);
}

#[test]
fn equal_axes_can_be_confirmed_and_restored_from_history() {
    use ngine_core::device::{Connection, history::Point};
    struct Draft;
    impl Connection for Draft {
        fn read(&self) -> Result<Settings, Error> {
            unreachable!()
        }
        fn write(&self, _: &Settings, _: &Settings) -> Result<Settings, Error> {
            unreachable!()
        }
    }
    let mut mouse = FakeMouse::wired();
    let original = CABLE.read(&mut mouse).unwrap();
    let point = Point::of(&original).unwrap();
    let y = Setting::DpiStageVertical(3);
    let aligned = change(&CABLE, &mut mouse, &[(y, Value::Number(1600))]).unwrap();
    assert_eq!(aligned.number(y), Some(1600));
    let wanted = point.apply(&aligned, &Draft);
    assert_eq!(wanted.changed_from(&aligned), [y]);
    let restored = super::super::save(&CABLE, &mut mouse, &aligned, &wanted).unwrap();
    assert_eq!(restored, original);
    assert_eq!(mouse.writes.len(), 2);
}

#[test]
fn only_a_listed_profile_can_be_chosen() {
    let mut mouse = FakeMouse::new();
    let before = RECEIVER.read(&mut mouse).unwrap();
    let refused = RECEIVER.select_profile(&mut mouse, &before, 3);
    assert_eq!(refused.unwrap_err(), Error::EmptyProfile);
    assert!(mouse.writes.is_empty());
    RECEIVER.select_profile(&mut mouse, &before, 2).unwrap();
    assert_eq!(mouse.at(0x02, 0x06, 0), [2]);
}

#[test]
fn a_lift_off_saved_by_another_program_is_shown_but_not_offered() {
    let mut mouse = FakeMouse::new();
    mouse.memory.insert(([0x07, 0x02], 1, 0), vec![1, 1]);
    let settings = RECEIVER.read(&mut mouse).unwrap();
    let height = settings.number(Setting::LiftOff).unwrap();
    assert!(![7, 10].contains(&height));
    assert!(!settings.clone().set(Setting::LiftOff, Value::Number(20)));
}

/// Przywracanie ustawień kasuje też wspólne ustawienia wszystkich profili.
#[test]
fn a_factory_reset_does_not_exist() {
    use Field::*;
    let fields = [
        ActiveProfile,
        Rate,
        Debounce,
        Snapping,
        RippleControl,
        MotionSync,
        Sleep,
        LiftOff,
        Stages,
        StageColour,
        Button,
    ];
    for field in fields {
        // Nowy wariant wymusi świadome uzupełnienie tej listy.
        match field {
            ActiveProfile | Rate | Debounce | Snapping | RippleControl | MotionSync | Sleep
            | LiftOff | Stages | StageColour | Button => {}
        }
        assert_ne!(field.write()[..2], [0x02, 0x05]);
        assert_eq!(field.write()[1] & READ, 0);
    }
}
