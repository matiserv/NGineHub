use std::{
    collections::{HashMap, VecDeque},
    time::Duration,
};

use ngine_core::device::{MouseButton, Value};

use super::*;

/// Testy, które zmieniają światła, mają własne numery.
const ID: &str = "mouse";

#[test]
fn dpi_shift_uses_live_stage_only_and_restores_before_a_manual_save() {
    let mut mouse = Versa::new();
    let id = "live-versa";
    let before = read(&mut mouse, id).unwrap();
    let _hold = shift::press(&mut mouse, id, 760, || true).unwrap().unwrap();
    assert_eq!(mouse.writes, [(0, 6, vec![2])]);
    let after = changed(&before, &[(Setting::PollingRate, Value::Number(500))]);
    write(&mut mouse, id, &before, &after).unwrap();
    assert_eq!(
        mouse.writes,
        [
            (0, 6, vec![2]),
            (0, 6, vec![4]),
            (0, 9, vec![2]),
            (0, 2, vec![])
        ]
    );
    shift::before_save(&mut mouse, id).unwrap();
    assert_eq!(mouse.writes.len(), 4);
}

#[test]
fn dpi_shift_detects_manual_versa_stage_profile_and_axis_changes() {
    let id = "manual-versa";
    for (field, bytes) in [
        ((6, 0), vec![3]),
        ((4, 0), vec![2]),
        ((7, 1), vec![1, 0, 4, 0, 5]),
    ] {
        let mut mouse = Versa::new();
        let _hold = shift::press(&mut mouse, id, 400, || true).unwrap().unwrap();
        mouse.values.insert(field, bytes);
        shift::before_save(&mut mouse, id).unwrap();
        assert_eq!(mouse.writes, [(0, 6, vec![1])]);
    }
}

/// Mysz w pamięci. Zna tylko ramki widziane na nagraniu i odrzuca pozostałe.
struct Versa {
    values: HashMap<(u8, u8), Vec<u8>>,
    replies: VecDeque<Vec<u8>>,
    /// Zapisy: polecenie i dane.
    writes: Vec<(u8, u8, Vec<u8>)>,
    /// Polecenia świateł od numeru grupy.
    lights: Vec<Vec<u8>>,
    is_asleep: bool,
    /// Zapis tego polecenia mysz potwierdza, ale go nie wykonuje.
    ignored: Option<u8>,
}

fn hex(text: &str) -> Vec<u8> {
    let bytes = text.split_whitespace();
    bytes.map(|b| u8::from_str_radix(b, 16).unwrap()).collect()
}

impl Versa {
    fn new() -> Self {
        let mut values = HashMap::new();
        // Stan myszy z nagrania, polecenie i dane odpowiedzi.
        for (command, data) in [
            (0x04, "01"),
            (0x05, "44 02"),
            (0x06, "04"),
            (0x07, "01 00 04 00 04"),
            (0x07, "02 00 08 00 08"),
            (0x07, "03 00 10 00 10"),
            (0x07, "04 00 20 00 20"),
            (0x07, "05 00 40 00 40"),
            (0x09, "03"),
            (0x0a, "02"),
            (0x0b, "01"),
            (0x0c, "01"),
            (0x0d, "01"),
            (0x0e, "02"),
        ] {
            let data = hex(data);
            values.insert((command, if command == 0x07 { data[0] } else { 0 }), data);
        }
        for button in 0xb0..=0xbc {
            values.insert((0x08, button), vec![button, button]);
        }
        Self {
            values,
            replies: VecDeque::new(),
            writes: Vec::new(),
            lights: Vec::new(),
            is_asleep: false,
            ignored: None,
        }
    }

    fn reply(kind: u8, group: u8, command: u8, data: &[u8]) -> Vec<u8> {
        let mut frame = vec![0x0d, 0xb0, kind, 0, 0, group, command, data.len() as u8];
        frame.extend(data);
        frame.resize(64, 0);
        frame
    }
}

impl Port for Versa {
    fn send_output(&mut self, report: &[u8]) -> Result<(), Error> {
        assert_eq!(report.len(), 65);
        assert_eq!(report[..3], [0, 0x0d, 0xb0]);
        assert_eq!(report[4..6], [0, 0], "polecenie dla odbiornika");
        let (kind, group, command) = (report[3], report[6], report[7]);
        let end = 9 + usize::from(report[8]);
        let data = report[9..end].to_vec();
        if self.is_asleep {
            return Ok(());
        }
        // Zapis świateł ma zerową długość, a po niej jeszcze trójkę.
        let is_light =
            group == 1 || (kind, group, command, data.len(), report[9]) == (2, 0, 2, 0, 3);
        if is_light {
            assert_eq!(kind, 2, "po pytaniu o światła mysz się zawiesza");
            self.lights.push(report[6..23].to_vec());
            self.replies.push_back(report[1..].to_vec());
            return Ok(());
        }
        assert!(report[end..].iter().all(|byte| *byte == 0));
        let has_index = matches!(command, 0x07 | 0x08);
        let key = (command, if has_index { data[0] } else { 0 });
        let answer = match (kind, group) {
            (1, 0) => self.values[&key].clone(),
            (2, 0 | 2) => {
                if group == 0 && command != 0x02 && self.ignored != Some(command) {
                    self.values.insert(key, data.clone());
                }
                self.writes.push((group, command, data.clone()));
                data
            }
            _ => panic!("nieznane polecenie {kind}:{group}:{command}"),
        };
        self.replies
            .push_back(Self::reply(kind, group, command, &answer));
        Ok(())
    }

    fn input(&mut self, id: u8, _: Duration) -> Result<Option<Vec<u8>>, Error> {
        assert_eq!(id, 0);
        Ok(self.replies.pop_front())
    }

    fn send_feature(&mut self, _: &[u8]) -> Result<(), Error> {
        unreachable!()
    }

    fn feature(&mut self, _: u8, _: usize) -> Result<Vec<u8>, Error> {
        unreachable!()
    }

    fn pause(&mut self, _: Duration) {}
}

fn changed(before: &Settings, edits: &[(Setting, Value)]) -> Settings {
    let mut after = before.clone();
    for (setting, value) in edits {
        assert!(after.set(*setting, *value), "{setting:?} odrzuca {value:?}");
    }
    after
}

#[test]
fn the_recorded_state_is_read_without_a_single_write() {
    let mut mouse = Versa::new();
    let now = read(&mut mouse, ID).unwrap();
    assert!(mouse.writes.is_empty());
    assert_eq!((now.battery_percent, now.charging), (Some(68), Some(false)));
    assert_eq!(
        now.profiles,
        Some(Profiles {
            active: 1,
            count: 3
        })
    );
    for (stage, dpi) in (1..).zip([400, 800, 1600, 3200, 6400]) {
        assert_eq!(now.number(Setting::DpiStage(stage)), Some(dpi));
    }
    for (setting, number) in [
        (Setting::ActiveDpiStage, 4),
        (Setting::PollingRate, 1000),
        (Setting::LiftOff, 1),
        (Setting::PerformanceMode, 2),
        (Setting::Button(MouseButton::Back), 0xb3),
        (Setting::Button(MouseButton::Mute), 0xb8),
    ] {
        assert_eq!(now.number(setting), Some(number), "{setting:?}");
    }
    assert_eq!(now.is_on(Setting::AngleSnapping), Some(false));
    assert_eq!(now.is_on(Setting::MotionSync), Some(true));
    assert_eq!(now.is_on(Setting::LightingTimeout), Some(true));
}

#[test]
fn every_change_sends_the_recorded_frame_and_then_stores_it() {
    let back = Setting::Button(MouseButton::Back);
    let mute = Setting::Button(MouseButton::Mute);
    let dpi = Setting::Button(MouseButton::Dpi);
    let wheel = Setting::Button(MouseButton::WheelUp);
    for (setting, value, frames) in [
        (Setting::PollingRate, Value::Number(125), vec!["09 00"]),
        (Setting::PollingRate, Value::Number(500), vec!["09 02"]),
        (Setting::LiftOff, Value::Number(2), vec!["0b 02"]),
        (Setting::AngleSnapping, Value::Toggle(true), vec!["0a 01"]),
        (Setting::MotionSync, Value::Toggle(false), vec!["0c 02"]),
        (
            Setting::LightingTimeout,
            Value::Toggle(false),
            vec!["0d 00"],
        ),
        (Setting::PerformanceMode, Value::Number(3), vec!["0e 03"]),
        (Setting::ActiveDpiStage, Value::Number(3), vec!["06 03"]),
        (
            Setting::DpiStage(5),
            Value::Number(26_000),
            vec!["07 05 01 04 01 04"],
        ),
        (back, Value::Number(0xe8), vec!["02 00 b3", "08 b3 e8"]),
        (mute, Value::Number(0xb3), vec!["02 00 b8", "08 b8 b3"]),
        (dpi, Value::Number(0xea), vec!["02 00 b7", "08 b7 ea"]),
        // Klawisz B i prawy Ctrl z nagrania.
        (mute, Value::Number(0x05), vec!["02 00 b8", "08 b8 05"]),
        (mute, Value::Number(0xa4), vec!["02 00 b8", "08 b8 a4"]),
        (wheel, Value::Number(0xff), vec!["02 00 bb", "08 bb ff"]),
    ] {
        let mut mouse = Versa::new();
        let before = read(&mut mouse, ID).unwrap();
        let after = changed(&before, &[(setting, value)]);
        let now = write(&mut mouse, ID, &before, &after).unwrap();
        assert_eq!(now.value(setting), Some(value));
        let sent: Vec<_> = mouse
            .writes
            .iter()
            .map(|(_, command, data)| [&[*command], &data[..]].concat())
            .collect();
        let mut wanted: Vec<_> = frames.into_iter().map(hex).collect();
        wanted.push(vec![0x02]);
        assert_eq!(sent, wanted, "{setting:?}");
        // Odpięcie makra ma ten sam numer co zapis do pamięci, lecz inną grupę.
        assert!(mouse.writes.iter().all(|(group, command, data)| {
            (*group == 2) == (*command == 0x02 && !data.is_empty())
        }));
    }
}

#[test]
fn an_unchanged_draft_sends_nothing() {
    let mut mouse = Versa::new();
    let before = read(&mut mouse, ID).unwrap();
    write(&mut mouse, ID, &before, &before).unwrap();
    assert!(mouse.writes.is_empty());
}

#[test]
fn a_repeated_old_reply_is_not_taken_for_the_answer() {
    let mut mouse = Versa::new();
    // Tak odpowiedziała prawdziwa mysz: poziom 3 zamiast 4, a potem właściwy.
    mouse
        .replies
        .push_back(Versa::reply(1, 0, 0x07, &hex("03 00 10 00 10")));
    assert_eq!(dpi(&mut mouse, 4), Ok(3200));
}

#[test]
fn a_change_made_on_the_mouse_stops_the_write() {
    let mut mouse = Versa::new();
    let before = read(&mut mouse, ID).unwrap();
    let after = changed(&before, &[(Setting::ActiveDpiStage, Value::Number(1))]);
    mouse.values.insert((0x06, 0), vec![2]);
    assert_eq!(
        write(&mut mouse, ID, &before, &after).unwrap_err(),
        Error::ChangedMeanwhile
    );
    mouse.values.insert((0x06, 0), vec![4]);
    mouse.values.insert((0x04, 0), vec![2]);
    assert_eq!(
        write(&mut mouse, ID, &before, &after).unwrap_err(),
        Error::ChangedMeanwhile
    );
    assert!(mouse.writes.is_empty());
}

#[test]
fn a_confirmed_but_ignored_change_is_reported() {
    let mut mouse = Versa::new();
    let before = read(&mut mouse, ID).unwrap();
    let after = changed(&before, &[(Setting::PollingRate, Value::Number(250))]);
    mouse.ignored = Some(0x09);
    assert_eq!(
        write(&mut mouse, ID, &before, &after).unwrap_err(),
        Error::NotConfirmed
    );
}

#[test]
fn a_sleeping_mouse_is_not_an_unknown_one() {
    let mut mouse = Versa::new();
    mouse.is_asleep = true;
    assert_eq!(read(&mut mouse, ID).unwrap_err(), Error::Asleep);
}

#[test]
fn profiles_are_switched_and_stored() {
    let mut mouse = Versa::new();
    let now = select_profile(&mut mouse, ID, 2).unwrap();
    assert_eq!(now.profiles.map(|profiles| profiles.active), Some(2));
    assert_eq!(mouse.writes, [(0, 0x04, vec![2]), (0, 0x02, vec![])]);
    assert_eq!(
        select_profile(&mut mouse, ID, 4).unwrap_err(),
        Error::Unavailable
    );
}

#[test]
fn a_new_effect_is_stored_like_mystic_light_does_and_the_mouse_is_never_asked() {
    let id = "effect";
    let mut mouse = Versa::new();
    let before = read(&mut mouse, id).unwrap();
    assert_eq!(before.number(Setting::Effect), Some(5));
    assert!(before.not_reported.contains(&Setting::Effect));
    assert!(!before.not_reported.contains(&Setting::DpiStage(1)));
    assert!(mouse.lights.is_empty());

    let draft = changed(&before, &[(Setting::Effect, Value::Number(6))]);
    let draft = Model::Mouse.reshape(Setting::Effect, draft);
    let wanted = [
        (Setting::Speed, Value::Number(3)),
        (Setting::Direction, Value::Number(2)),
    ];
    let after = changed(&draft, &wanted);
    let now = write(&mut mouse, id, &before, &after).unwrap();
    assert_eq!(now.number(Setting::Effect), Some(6));
    let effect = hex("01 02 20 06 03 03 02 02 02 00 00 ff ff 00 00 00 00");
    let store = hex("00 02 00 03 00 00 00 00 00 00 00 00 00 00 00 00 00");
    assert_eq!(mouse.lights, [effect.clone(), store, effect]);
    // Same światła nie zapisują pozostałych ustawień.
    assert!(mouse.writes.is_empty());
    // Usypianie świateł leży na tej samej karcie i ma przetrwać zmianę efektu.
    assert_eq!(now.is_on(Setting::LightingTimeout), Some(true));
    assert_eq!(read(&mut mouse, id).unwrap(), now);
}

#[test]
fn every_button_offers_keys_and_only_one_name_per_function() {
    let mut mouse = Versa::new();
    let now = read(&mut mouse, ID).unwrap();
    for (setting, input) in now.topics().into_iter().flat_map(|(_, all)| all) {
        let (Setting::Button(button), ngine_core::device::Input::Choice { selected, options }) =
            (setting, input)
        else {
            continue;
        };
        let mut codes: Vec<_> = options.iter().map(|option| option.value).collect();
        let mut names: Vec<_> = options.iter().map(|option| option.label).collect();
        assert!(codes.contains(selected) && !names.contains(&t!("device.other")));
        for code in [
            0x04, 0x1d, 0x3a, 0x65, 0xa0, 0xa7, 0xb0, 0xe8, 0xea, 0xf6, 0xff,
        ] {
            assert!(codes.contains(&code), "{button:?} {code:02x}");
        }
        assert!(!names.contains(&"?"), "{button:?}");
        let count = codes.len();
        codes.sort_unstable();
        codes.dedup();
        names.sort_unstable();
        names.dedup();
        assert_eq!((codes.len(), names.len()), (count, count), "{button:?}");
    }
}

#[test]
fn one_left_click_always_stays() {
    let mut mouse = Versa::new();
    let left = Setting::Button(MouseButton::Left);
    let right = Setting::Button(MouseButton::Right);
    let before = read(&mut mouse, ID).unwrap();
    assert_eq!(before.number(left), Some(0xb0));
    // Lewy klik na samej rolce to za mało, żeby cofnąć zmianę.
    let wheel = Setting::Button(MouseButton::WheelDown);
    let only_wheel = [(left, Value::Number(0xb1)), (wheel, Value::Number(0xb0))];
    let after = changed(&before, &only_wheel);
    assert_eq!(
        write(&mut mouse, ID, &before, &after).unwrap_err(),
        Error::LastLeftClick
    );
    let after = changed(&before, &[(left, Value::Number(0xb1))]);
    assert_eq!(
        write(&mut mouse, ID, &before, &after).unwrap_err(),
        Error::LastLeftClick
    );
    assert!(mouse.writes.is_empty());
    // Dla leworęcznych: oba przyciski zmieniają się jednym zapisem.
    let after = changed(&after, &[(right, Value::Number(0xb0))]);
    let swapped = write(&mut mouse, ID, &before, &after).unwrap();
    assert_eq!(swapped.number(left), Some(0xb1));
    assert_eq!(swapped.number(right), Some(0xb0));
}

#[test]
fn a_momentary_zero_is_not_a_flat_battery() {
    let mut mouse = Versa::new();
    mouse.values.insert((0x05, 0), vec![0, 2]);
    assert_eq!(link::battery(&mut mouse), Ok(None));
    mouse.values.insert((0x05, 0), vec![100, 1]);
    let full = link::battery(&mut mouse).unwrap().unwrap();
    assert_eq!((full.percent, full.charging), (100, Some(true)));
}

fn connected() -> Mouse {
    let scan = ngine_core::adapters::HardwareSnapshot::default();
    let mut usb = scan.usb().iter();
    let usb = usb.find(|usb| (usb.vid, usb.pid) == (0x0db0, 0x1fc6));
    Mouse(usb.expect("brak myszy").clone())
}

/// Sam odczyt podłączonej myszy.
#[test]
#[ignore = "needs a connected VERSA PRO WIRELESS"]
fn connected_mouse_reads() {
    let mouse = connected();
    let started = std::time::Instant::now();
    let now = mouse.read().unwrap();
    println!("{:?}", started.elapsed());
    println!("{:?} {:?}", mouse.battery().unwrap(), now.profiles);
    for setting in now.changed_from(&Settings::new(Storage::Device, Origin::Device)) {
        println!("{setting:?} = {:?}", now.value(setting));
    }
}

/// Zapisuje bieżące wartości, potem na chwilę zmienia odpytywanie i je
/// przywraca.
#[test]
#[ignore = "needs a connected VERSA PRO WIRELESS and writes to it"]
fn connected_mouse_keeps_what_was_written() {
    let mouse = connected();
    let before = mouse.read().unwrap();
    let mut all = before.changed_from(&Settings::new(Storage::Device, Origin::Device));
    // Światła zapisuje osobne polecenie, sprawdzane niżej.
    all.retain(|setting| !light::is_control(setting));
    link::talk(&mouse.0, |port| {
        for &setting in &all {
            for (command, data) in encode(setting, &before)? {
                link::send(port, command, &data)?;
            }
        }
        link::send(port, Command::Store, &[])
    })
    .unwrap();
    assert!(before.changed_from(&mouse.read().unwrap()).is_empty());

    let silver = Setting::Button(MouseButton::Mute);
    let after = changed(
        &before,
        &[
            (silver, Value::Number(0x05)),
            (Setting::Speed, Value::Number(3)),
        ],
    );
    let written = mouse.write(&before, &after);
    let restored = mouse.read().and_then(|now| mouse.write(&now, &before));
    let now = restored.expect("srebrny przycisk mógł zostać klawiszem B");
    assert_eq!(written.unwrap().number(silver), Some(0x05));
    assert!(before.changed_from(&now).is_empty());

    let rate = before.number(Setting::PollingRate).unwrap();
    let other = if rate == 500 { 1000 } else { 500 };
    let after = changed(&before, &[(Setting::PollingRate, Value::Number(other))]);
    let written = mouse.write(&before, &after);
    let restored = mouse.read().and_then(|now| mouse.write(&now, &before));
    let now = restored.expect("mysz mogła zostać na innym odpytywaniu");
    assert_eq!(written.unwrap().number(Setting::PollingRate), Some(other));
    assert!(before.changed_from(&now).is_empty());
}
