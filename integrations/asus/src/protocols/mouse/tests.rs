use ngine_core::{
    config::Rgb,
    device::{Error, MouseButton, Setting, Settings, Value},
};
use ngine_ui::DeviceKind;

use crate::{
    catalog,
    parts::VID,
    protocols::{
        Family,
        fake::{Fake, Memory},
        link::{Address, Link},
        select_profile, write,
    },
};

/// Mysz o czterech poziomach, zapisana tak, jak podają ją odpowiedzi.
#[derive(Clone)]
struct Mouse {
    identity: [u8; 16],
    performance: [u8; 16],
    split: [u8; 16],
    colours: [u8; 12],
    lift_off: [u8; 8],
    zones: [[u8; 9]; 3],
    power: [u8; 10],
    main_buttons: [u16; 8],
    side_buttons: [u16; 8],
    saves: u32,
    /// Zmiany, które mysz przyjmuje, ale po cichu pomija.
    ignores: Option<u8>,
}

impl Default for Mouse {
    fn default() -> Self {
        let stages = [799u16, 1599, 3199, 6399].map(|dpi| (dpi + 1) / 50 - 1);
        let mut performance = [0; 16];
        let mut split = [0; 16];
        for (index, raw) in stages.into_iter().enumerate() {
            let bytes = raw.to_le_bytes();
            performance[2 * index..][..2].copy_from_slice(&bytes);
            split[4 * index..][..2].copy_from_slice(&bytes);
            split[4 * index + 2..][..2].copy_from_slice(&bytes);
        }
        performance[8] = 3;
        Self {
            identity: [1, 0, 0, 0, 5, 0, 0, 1, 0, 0, 0, 0, 0, 0, 4, 0],
            performance,
            split,
            colours: [255, 0, 0, 0, 255, 0, 0, 0, 255, 9, 9, 9],
            lift_off: [1, 0xff, 0xff, 0, 0, 0, 0, 0],
            zones: [[0, 100, 255, 0, 0, 0, 0, 0, 0]; 3],
            power: [77, 2, 20, 0, 0, 0, 1, 1, 7, 8],
            main_buttons: [
                0x01f0, 0x01f1, 0x01f2, 0x01e4, 0x01e5, 0x01e6, 0x01e8, 0x01e9,
            ],
            side_buttons: [0, 0, 0x01ea, 0x01eb, 0x01ec, 0x01ed, 0, 0],
            saves: 0,
            ignores: None,
        }
    }
}

fn words(values: [u16; 8]) -> Vec<u8> {
    values.into_iter().flat_map(u16::to_le_bytes).collect()
}

impl Mouse {
    fn set_performance(&mut self, field: u8, data: &[u8]) {
        if self.ignores == Some(field) {
            return;
        }
        let index = usize::from(field & 3);
        match field {
            0..=3 => self.performance[2 * index..][..2].copy_from_slice(&data[..2]),
            4 => self.performance[8] = data[0],
            5 => self.performance[10] = data[0],
            6 => self.performance[12] = data[0],
            9 => self.identity[7] = data[0],
            0x0a => self.identity[14] = data[0],
            0x0c..=0x0f => {
                self.split[4 * index..][..4].copy_from_slice(&data[..4]);
                self.colours[3 * index..][..3].copy_from_slice(&data[4..7]);
            }
            _ => panic!("nieznane pole {field}"),
        }
    }

    fn set_button(&mut self, data: &[u8]) {
        let code = u16::from_le_bytes([data[0], data[1]]);
        let action = u16::from_le_bytes([data[2], data[3]]);
        let factory = Self::default();
        let slots = [
            (&mut self.main_buttons, factory.main_buttons),
            (&mut self.side_buttons, factory.side_buttons),
        ];
        for (buttons, codes) in slots {
            if let Some(slot) = codes.iter().position(|other| *other == code) {
                buttons[slot] = action;
            }
        }
    }
}

impl Memory for Mouse {
    fn answer(&mut self, command: &[u8]) -> Option<Vec<u8>> {
        let (index, data) = (command[2], &command[4..]);
        Some(match (command[0], command[1], index) {
            (0x12, 0x00, 0) => self.identity.to_vec(),
            (0x12, 0x04, 0) => self.performance.to_vec(),
            (0x12, 0x04, 2) => self.split.to_vec(),
            (0x12, 0x04, 3) => self.colours.to_vec(),
            (0x12, 0x05, 0) => words(self.main_buttons),
            (0x12, 0x05, 1) => words(self.side_buttons),
            (0x12, 0x06, 0) => self.lift_off.to_vec(),
            (0x12, 0x07, 0) => self.power.to_vec(),
            (0x12, 0x03, zone) => {
                let [effect, brightness, r, g, b, _, direction, random, speed] =
                    self.zones[usize::from(zone)];
                vec![effect, brightness, r, g, b, 0, direction, random, speed]
            }
            (0x50, 0x02, profile) => {
                self.identity[6] = profile;
                vec![]
            }
            (0x50, 0x03, 0) => {
                self.saves += 1;
                vec![]
            }
            (0x51, 0x21, 0) => {
                self.set_button(data);
                vec![]
            }
            (0x51, 0x28, zone) => {
                let [effect, brightness, r, g, b, direction, random, speed] =
                    data[..8].try_into().unwrap();
                self.zones[usize::from(zone)] =
                    [effect, brightness, r, g, b, 0, direction, random, speed];
                vec![]
            }
            (0x51, 0x31, field) => {
                self.set_performance(field, data);
                vec![]
            }
            (0x51, 0x35, 0xff) => {
                self.lift_off[3] = data[1];
                vec![]
            }
            (0x51, 0x37, 0) => {
                self.power[1] = data[0];
                self.power[2] = data[2];
                self.power[6..10].copy_from_slice(&data[3..7]);
                vec![]
            }
            _ => return None,
        })
    }
}

const CABLE: Address = Address {
    report: 0,
    wireless: false,
};

fn family(pid: u16) -> &'static dyn Family {
    let found = catalog::find(VID, pid).unwrap();
    assert_eq!(found.model.kind, DeviceKind::Mouse);
    found.family().unwrap()
}

fn read(pid: u16, fake: &mut Fake<impl Memory>) -> Result<Settings, Error> {
    let mut link = Link {
        port: fake,
        address: CABLE,
    };
    family(pid).read(&mut link, None)
}

/// Odczytuje mysz, zmienia ustawienia tak jak panel i zapisuje.
fn save(
    pid: u16,
    fake: &mut Fake<impl Memory>,
    changes: &[(Setting, Value)],
) -> Result<Settings, Error> {
    let before = read(pid, fake)?;
    let after = changes
        .iter()
        .fold(before.clone(), |mut draft, (setting, value)| {
            assert!(draft.set(*setting, *value), "{setting:?}");
            family(pid).reshape(*setting, draft)
        });
    fake.sent.clear();
    let mut link = Link {
        port: fake,
        address: CABLE,
    };
    write(family(pid), &mut link, &before, &after)
}

const HARPE_ACE: u16 = 0x1a92;
const KERIS_II_ORIGIN: u16 = 0x1c0c;

#[test]
fn md200_has_two_levels_and_four_performance_slots() {
    let mut fake = Fake::new(Mouse::default());
    fake.memory.performance[8] = 1;
    let settings = read(0x1a24, &mut fake).unwrap();
    assert_eq!(settings.number(Setting::PollingRate), Some(250));
    assert_eq!(settings.number(Setting::DpiStage(2)), Some(1600));
    assert_eq!(settings.number(Setting::DpiStage(3)), None);
    assert_eq!(settings.profiles.unwrap().count, 4);
    assert_eq!(settings.battery_percent, Some(77));
    assert_eq!(settings.number(Setting::SleepTime), None);
    let changed = save(
        0x1a24,
        &mut fake,
        &[
            (Setting::PollingRate, Value::Number(125)),
            (Setting::DpiStage(1), Value::Number(4200)),
        ],
    )
    .unwrap();
    assert_eq!(changed.number(Setting::DpiStage(1)), Some(4200));
    assert_eq!(fake.memory.performance[8], 0);
    assert_eq!(
        fake.memory.performance[4..8],
        Mouse::default().performance[4..8]
    );
}

#[test]
fn a_current_mouse_shows_everything_it_reports() {
    let settings = read(KERIS_II_ORIGIN, &mut Fake::new(Mouse::default())).unwrap();
    assert_eq!(settings.battery_percent, Some(77));
    let profiles = settings.profiles.unwrap();
    assert_eq!((profiles.active, profiles.count), (1, 5));
    assert_eq!(settings.number(Setting::DpiStage(2)), Some(1600));
    assert_eq!(settings.number(Setting::DpiStageVertical(4)), Some(6400));
    let green = settings.colour(Setting::DpiStageColour(2));
    assert_eq!(green, Some(Rgb(0, 255, 0)));
    assert_eq!(settings.number(Setting::PollingRate), Some(1000));
    assert_eq!(settings.number(Setting::LiftOff), Some(0));
    assert_eq!(settings.number(Setting::SleepTime), Some(2));
    assert_eq!(settings.number(Setting::Effect), Some(0));
    assert_eq!(settings.notice, None);
}

#[test]
fn one_click_saves_once_after_every_change_was_confirmed() {
    let mut fake = Fake::new(Mouse::default());
    let changes = [
        (Setting::DpiStage(1), Value::Number(1200)),
        (Setting::PollingRate, Value::Number(500)),
        (Setting::AngleSnapping, Value::Toggle(true)),
        (Setting::SleepTime, Value::Number(4)),
    ];
    let saved = save(KERIS_II_ORIGIN, &mut fake, &changes).unwrap();
    assert_eq!(saved.number(Setting::DpiStage(1)), Some(1200));
    assert_eq!(fake.memory.saves, 1);
    let sent = fake.changes();
    assert_eq!(sent.last().unwrap()[..2], [0x50, 0x03]);
    // Poziom wraca z niezmienioną osią pionową i kolorem.
    assert_eq!(
        sent[0][..11],
        [0x51, 0x31, 0x0c, 0, 23, 0, 15, 0, 255, 0, 0]
    );
    // Rodzaj baterii i światła ładowania zostają takie, jakie były.
    assert_eq!(fake.memory.power[6..], [1, 1, 7, 8]);
}

#[test]
fn nothing_is_sent_without_a_change() {
    let mut fake = Fake::new(Mouse::default());
    save(KERIS_II_ORIGIN, &mut fake, &[]).unwrap();
    assert!(fake.changes().is_empty());
}

#[test]
fn an_ignored_change_is_never_saved() {
    let mut fake = Fake::new(Mouse {
        ignores: Some(4),
        ..Mouse::default()
    });
    let change = [(Setting::PollingRate, Value::Number(500))];
    let result = save(KERIS_II_ORIGIN, &mut fake, &change);
    assert_eq!(result, Err(Error::NotConfirmed));
    assert_eq!(fake.memory.saves, 0);
}

#[test]
fn a_mouse_changed_by_its_own_button_is_left_alone() {
    let mut fake = Fake::new(Mouse::default());
    let before = read(KERIS_II_ORIGIN, &mut fake).unwrap();
    let mut after = before.clone();
    assert!(after.set(Setting::PollingRate, Value::Number(500)));
    fake.memory.identity[7] = 3;
    fake.sent.clear();
    let mut link = Link {
        port: &mut fake,
        address: CABLE,
    };
    let result = write(family(KERIS_II_ORIGIN), &mut link, &before, &after);
    assert_eq!(result, Err(Error::ChangedMeanwhile));
    assert!(fake.changes().is_empty());
}

#[test]
fn a_new_stage_count_sends_every_stage_again() {
    let mut fake = Fake::new(Mouse::default());
    let change = [(Setting::DpiStageCount, Value::Number(2))];
    save(KERIS_II_ORIGIN, &mut fake, &change).unwrap();
    let fields: Vec<_> = fake
        .changes()
        .iter()
        .map(|command| (command[1], command[2]))
        .collect();
    let expected = [
        (0x31, 0x0a),
        (0x31, 0x0c),
        (0x31, 0x0d),
        (0x31, 0x0e),
        (0x31, 0x0f),
        (0x03, 0),
    ];
    assert_eq!(fields, expected);
}

#[test]
fn a_chosen_surface_hides_the_lift_off_distance() {
    let mut mouse = Mouse::default();
    mouse.lift_off[1] = 0;
    let settings = read(HARPE_ACE, &mut Fake::new(mouse)).unwrap();
    assert_eq!(settings.number(Setting::LiftOff), None);

    let mut fake = Fake::new(Mouse::default());
    let change = [(Setting::LiftOff, Value::Number(1))];
    save(HARPE_ACE, &mut fake, &change).unwrap();
    assert_eq!(
        fake.changes()[0][..10],
        [0x51, 0x35, 0xff, 0, 0xff, 1, 0, 0, 0, 0]
    );
}

#[test]
fn the_last_left_click_cannot_be_reassigned() {
    let left = Setting::Button(MouseButton::Left);
    let middle = Setting::Button(MouseButton::Middle);
    let settings = read(HARPE_ACE, &mut Fake::new(Mouse::default())).unwrap();
    assert_eq!(settings.value(left), None);
    assert!(settings.value(middle).is_some());

    // Lewy klik przeniesiony na środkowy przycisk też musi zostać.
    let mut moved = Mouse::default();
    moved.main_buttons[0] = 0x01f1;
    moved.main_buttons[2] = 0x01f0;
    let settings = read(HARPE_ACE, &mut Fake::new(moved)).unwrap();
    assert!(settings.value(left).is_some());
    assert_eq!(settings.value(middle), None);
}

#[test]
fn a_button_keeps_its_code_and_gets_a_keyboard_key() {
    let mut fake = Fake::new(Mouse::default());
    let back = Setting::Button(MouseButton::Back);
    save(HARPE_ACE, &mut fake, &[(back, Value::Number(0x04))]).unwrap();
    assert_eq!(
        fake.changes()[0][..8],
        [0x51, 0x21, 0, 0, 0xe4, 0x01, 0x04, 0]
    );
}

#[test]
fn chakram_x_wireless_distinguishes_power_refusal_from_a_real_reading() {
    // G-Helper #2692. Its log includes a leading zero for unnumbered
    // reports. HIDAPI omits that zero on input, and requires it on output.
    let address = Address {
        report: 0,
        wireless: true,
    };
    let mut refused = crate::protocols::fake::Script::new([Some(vec![0xff, 0xaa]), None]);
    let power = crate::protocols::command::Question::MousePower;
    let mut link = Link {
        port: &mut refused,
        address,
    };
    assert_eq!(link.ask_if_known(power).unwrap(), None);
    let mut request = vec![0; 65];
    request[..3].copy_from_slice(&[0, 0x12, 0x07]);
    assert_eq!(refused.sent, [request.clone()]);

    // Only the power payload is from the log. Unrelated settings come
    // from the ordinary fake mouse so the full model reader can run.
    let mut fake = Fake::new(Mouse {
        power: [0x3a, 0, 0, 0x17, 0x0f, 0, 0, 0, 0, 0],
        ..Mouse::default()
    });
    let mut link = Link {
        port: &mut fake,
        address,
    };
    let settings = family(0x1a1a).read(&mut link, None).unwrap();
    assert_eq!(settings.battery_percent, Some(58));
    assert!(fake.sent.contains(&request));
    assert!(fake.changes().is_empty());
}

#[test]
fn chakram_x_reads_its_side_buttons_from_the_second_group() {
    let chakram_x = 0x1a18;
    let mut fake = Fake::new(Mouse::default());
    let third = Setting::Button(MouseButton::Extra(3));
    save(chakram_x, &mut fake, &[(third, Value::Number(0x01ff))]).unwrap();
    assert_eq!(fake.memory.side_buttons[4], 0x01ff);
    // Źródła różnie przeliczają jej DPI, więc wartości nie pokazujemy.
    let settings = read(chakram_x, &mut fake).unwrap();
    assert_eq!(settings.number(Setting::DpiStage(1)), None);
    assert!(settings.number(Setting::ActiveDpiStage).is_some());
}

#[test]
fn light_goes_to_every_zone_and_warns_when_they_differ() {
    let mut mouse = Mouse::default();
    mouse.zones[2] = [2, 50, 0, 0, 0, 0, 0, 0, 0];
    let mut fake = Fake::new(mouse);
    assert!(read(KERIS_II_ORIGIN, &mut fake).unwrap().notice.is_some());

    let blue = Value::Colour(Rgb(0, 0, 255));
    let changes = [
        (Setting::Effect, Value::Number(1)),
        (Setting::Colour(1), blue),
        (Setting::Brightness, Value::Number(40)),
    ];
    let saved = save(KERIS_II_ORIGIN, &mut fake, &changes).unwrap();
    assert_eq!(saved.notice, None);
    for zone in fake.memory.zones {
        assert_eq!(zone[..5], [1, 40, 0, 0, 255]);
    }
    assert_eq!(fake.memory.saves, 1);
}

#[test]
fn the_newest_mice_count_every_single_dpi() {
    let mut mouse = Mouse::default();
    let raw = 1599u16.to_le_bytes();
    mouse.split = std::array::from_fn(|index| raw[index % 2]);
    let settings = read(0x1e2f, &mut Fake::new(mouse)).unwrap();
    assert_eq!(settings.number(Setting::DpiStage(1)), Some(1600));
    assert_eq!(settings.number(Setting::LiftOff), None);
}

#[test]
fn profiles_are_counted_from_one_and_checked() {
    let mut fake = Fake::new(Mouse::default());
    let mut link = Link {
        port: &mut fake,
        address: CABLE,
    };
    let harpe = family(HARPE_ACE);
    let settings = select_profile(harpe, &mut link, 3).unwrap();
    assert_eq!(settings.profiles.unwrap().active, 3);
    assert_eq!(select_profile(harpe, &mut link, 6), Err(Error::Unavailable));
    assert_eq!(fake.memory.identity[6], 2);
    assert_eq!(fake.memory.saves, 0);
}

/// Najstarsze myszy: dwa poziomy i wszystkie strefy światła w jednej odpowiedzi.
struct TwoStages {
    performance: [u8; 12],
    lights: [u8; 20],
}

impl Memory for TwoStages {
    fn answer(&mut self, command: &[u8]) -> Option<Vec<u8>> {
        let (index, data) = (command[2], &command[4..]);
        Some(match (command[0], command[1]) {
            (0x12, 0x00) => vec![0, 0, 0, 0, 1, 0, 0, 1],
            (0x12, 0x04) => self.performance.to_vec(),
            (0x12, 0x03) => self.lights.to_vec(),
            (0x50, 0x03) => vec![],
            (0x51, 0x31) => {
                self.performance[2 * usize::from(index)] = data[0];
                vec![]
            }
            _ => return None,
        })
    }
}

#[test]
fn buzzard_uses_two_slots_and_no_unconfirmed_light_or_button_fields() {
    let mut fake = Fake::new(TwoStages {
        performance: [15, 0, 163, 0, 3, 0, 2, 0, 1, 0, 0, 0],
        lights: [0; 20],
    });
    let settings = read(0x1816, &mut fake).unwrap();
    assert_eq!(settings.number(Setting::DpiStage(1)), Some(800));
    assert_eq!(settings.number(Setting::DpiStage(2)), Some(8200));
    assert_eq!(settings.number(Setting::DpiStage(3)), None);
    assert_eq!(settings.number(Setting::PollingRate), Some(1000));
    assert_eq!(settings.number(Setting::Debounce), None);
    assert_eq!(settings.profiles.unwrap().count, 3);
    assert!(fake.changes().is_empty());
}

#[test]
fn two_stage_mice_use_their_own_places() {
    let mut fake = Fake::new(TwoStages {
        performance: [7, 0, 15, 0, 3, 0, 2, 0, 0, 0, 0, 0],
        lights: [0; 20],
    });
    let origin = 0x1877;
    let settings = read(origin, &mut fake).unwrap();
    assert_eq!(settings.number(Setting::DpiStage(2)), Some(1600));
    assert_eq!(settings.number(Setting::PollingRate), Some(1000));
    assert_eq!(settings.number(Setting::Debounce), Some(2));
    assert_eq!(settings.number(Setting::DpiStage(3)), None);

    let changes = [
        (Setting::PollingRate, Value::Number(250)),
        (Setting::AngleSnapping, Value::Toggle(true)),
    ];
    save(origin, &mut fake, &changes).unwrap();
    let fields: Vec<_> = fake.changes().iter().map(|command| command[2]).collect();
    assert_eq!(fields.len(), 3);
    assert!(fields.contains(&2) && fields.contains(&4));
}

#[test]
fn a_surface_chosen_in_another_program_is_not_erased() {
    let mut fake = Fake::new(Mouse::default());
    let before = read(HARPE_ACE, &mut fake).unwrap();
    let mut after = before.clone();
    assert!(after.set(Setting::LiftOff, Value::Number(1)));
    fake.memory.lift_off[1] = 0;
    fake.sent.clear();
    let mut link = Link {
        port: &mut fake,
        address: CABLE,
    };
    let result = write(family(HARPE_ACE), &mut link, &before, &after);
    assert_eq!(result, Err(Error::ChangedMeanwhile));
    assert!(fake.changes().is_empty());
}
