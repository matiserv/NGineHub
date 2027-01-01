use std::collections::BTreeMap;

use ngine_core::config::Rgb;
use ngine_core::device::{Error, Input, MouseButton, Origin, Setting, Settings, Storage, Value};

use super::*;

mod buttons;
mod coverage;
mod lighting;
mod models;
mod sensitivity;

/// Bajt odpowiedzi do przekłamania w poleceniu o tym numerze.
#[derive(Clone, Copy)]
struct Fault {
    command: u8,
    byte: usize,
}

/// Wirtualne urządzenie. Zmiana jest widoczna dopiero w następnym odczycie.
struct Virtual {
    dpi: [u16; 2],
    volatile_dpi: bool,
    stages: [u8; 38],
    /// Krótsza tabela w odpowiedzi i numery od zera w zapisie.
    lists_stages: bool,
    rate: u8,
    game: bool,
    active_profile: u8,
    profile_replies: std::collections::VecDeque<u8>,
    assigned: Vec<u8>,
    buttons: BTreeMap<(u8, u8), [u8; 7]>,
    /// Basilisk V3 X pomija w odpowiedzi numer warstwy.
    short_buttons: bool,
    /// Stacja dokująca podaje w odpowiedzi zawsze diodę 0F.
    is_dock: bool,
    /// Numer polecenia zapisu i numer pamięci wskazują wartość przełącznika.
    switches: BTreeMap<(u8, u8), u8>,
    effects: BTreeMap<(u8, u8), Vec<u8>>,
    brightness: BTreeMap<(u8, u8), u8>,
    sleep: [u8; 2],
    low_battery: u8,
    writes: Vec<Report>,
    ignore_changes: bool,
    /// Jeden bit odpowiedzi na to polecenie jest przekłamany.
    fault: Option<Fault>,
    /// Kod stanu zamiast odpowiedzi na polecenie o tej klasie i numerze.
    refused: Option<(u8, u8, u8)>,
}

impl Default for Virtual {
    fn default() -> Self {
        let mut stages = [0; 38];
        stages[..3].copy_from_slice(&[1, 7, 5]);
        for (row, token) in stages[3..]
            .as_chunks_mut::<7>()
            .0
            .iter_mut()
            .zip([2, 4, 7, 8, 9])
        {
            row.copy_from_slice(&[token, 3, 32, 6, 64, 0, 0]);
        }
        Self {
            dpi: [800, 1600],
            volatile_dpi: false,
            stages,
            lists_stages: false,
            rate: 8,
            game: false,
            active_profile: 1,
            profile_replies: Default::default(),
            assigned: vec![1, 3],
            buttons: BTreeMap::new(),
            short_buttons: false,
            is_dock: false,
            switches: BTreeMap::new(),
            effects: BTreeMap::new(),
            brightness: BTreeMap::new(),
            sleep: [1, 44],
            low_battery: 38,
            writes: Vec::new(),
            ignore_changes: false,
            fault: None,
            refused: None,
        }
    }
}

/// Zapis dla diody 00 dotyczy wszystkich stref.
fn set_light<T>(lights: &mut BTreeMap<(u8, u8), T>, place: (u8, u8), value: T) {
    if place.1 == 0 {
        lights.retain(|(bank, _), _| *bank != place.0);
    }
    lights.insert(place, value);
}

fn light<T: Clone>(lights: &BTreeMap<(u8, u8), T>, place: (u8, u8)) -> Option<T> {
    lights.get(&place).or(lights.get(&(place.0, 0))).cloned()
}

impl Virtual {
    fn for_model(pid: u16) -> Self {
        let mut stages = Self::default().stages;
        let lists_stages = model(pid).lists_stages();
        if lists_stages {
            stages[1] = 3;
            for (number, row) in (1..).zip(stages[3..].as_chunks_mut::<7>().0) {
                row[0] = number;
            }
        }
        Self {
            stages,
            short_buttons: pid == 0x00b9,
            is_dock: pid == 0x00a4,
            lists_stages,
            ..Self::default()
        }
    }

    fn answer(&mut self, request: &Report, reply: &mut Report) {
        let arguments = &request[8..];
        let place = (arguments[0], arguments[1]);
        match (request[6], request[7], request[5]) {
            // Simulate older firmware. The supported V3 response is exercised
            // separately in analog's packet tests.
            (2, 0x99 | 0x9a, _) => reply[0] = status::UNSUPPORTED,
            (11, 0x85, 5) => reply[8..13].fill(0),
            (4, 0x85, 7) => {
                reply[9..11].copy_from_slice(&self.dpi[0].to_be_bytes());
                reply[11..13].copy_from_slice(&self.dpi[1].to_be_bytes());
            }
            (4, 5, 7) => {
                let expected = u8::from(!self.volatile_dpi);
                assert_eq!((arguments[0], &arguments[5..7]), (expected, &[0, 0][..]));
                self.dpi = [
                    u16::from_be_bytes([arguments[1], arguments[2]]),
                    u16::from_be_bytes([arguments[3], arguments[4]]),
                ];
            }
            (4, 0x86, 38) => {
                reply[8..46].copy_from_slice(&self.stages);
                reply[8] = arguments[0];
            }
            (4, 6, 38) if !self.lists_stages => self.stages.copy_from_slice(&arguments[..38]),
            (4, 0x86, 80) => {
                let used = 3 + usize::from(self.stages[2]) * 7;
                reply[5] = used as u8;
                reply[8..8 + used].copy_from_slice(&self.stages[..used]);
                reply[8] = arguments[0];
            }
            (4, 6, size) => {
                let rows = usize::from(arguments[2]);
                assert_eq!(usize::from(size), 3 + rows * 7);
                self.stages[1..3].copy_from_slice(&arguments[1..3]);
                for index in 0..rows {
                    let row = 3 + index * 7;
                    assert_eq!(usize::from(arguments[row]), index);
                    self.stages[row + 1..row + 7].copy_from_slice(&arguments[row + 1..row + 7]);
                }
            }
            (0, 0x85, 1) => reply[8] = self.rate,
            (0, 5, 1) => self.rate = arguments[0],
            (0, 0xc0, 1 | 2) | (0, 0x8e, 2) => {
                reply[5] = 2;
                reply[9] = self.rate;
            }
            (0, 0x40 | 0x0e, 2) => self.rate = arguments[1],
            (0, 4, 2) => assert_eq!(place, (0, 0)),
            (7, 0x84, 2) => reply[9] = 1,
            (7, 0x93, 3) => {
                reply[9] = *self.switches.get(&(0x13, 0)).unwrap_or(&0);
                reply[10] = *self.switches.get(&(0x13, 1)).unwrap_or(&1);
            }
            (7, 0x13, 3) => {
                self.switches.insert((0x13, 0), arguments[1]);
                self.switches.insert((0x13, 1), arguments[2]);
            }
            (2, 0x82, 4) => {
                let timing = if self.switches.get(&(2, 0)) == Some(&1) {
                    [1, 20, 25, 40]
                } else {
                    [0, 20, 0, 40]
                };
                reply[8..12].copy_from_slice(&timing);
            }
            (2, 2, 4) => {
                self.switches.insert((2, 0), arguments[0]);
            }
            (2, 0x86, 2) => reply[9] = *self.switches.get(&(6, 0)).unwrap_or(&0),
            (2, 6, 2) => {
                self.switches.insert((6, 0), arguments[1]);
            }
            (2, 0xa8, 1) | (0, 0xd5, 1) => reply[8] = *self.switches.get(&(0, 0)).unwrap_or(&0),
            (2, 0x28, 1) | (0, 0x55, 1) => {
                self.switches.insert((0, 0), arguments[0]);
            }
            (3, 0x81, 5) => {
                let colour = self
                    .effects
                    .get(&place)
                    .map_or(&[0, 255, 0][..], Vec::as_slice);
                reply[10..13].copy_from_slice(colour);
            }
            (3, 1, 5) => {
                self.effects.insert(place, arguments[2..5].to_vec());
            }
            (3, 0x82, 3) => {
                reply[10] = self
                    .switches
                    .get(&(2, arguments[1]))
                    .copied()
                    .unwrap_or_default()
            }
            (3, 2, 3) => {
                self.switches.insert((2, arguments[1]), arguments[2]);
            }
            (3, 0x80, 3) if arguments[1] != 8 => {
                reply[10] = *self.switches.get(&place).unwrap_or(&0)
            }
            (3, 0, 3) if arguments[1] != 8 => {
                self.switches.insert(place, arguments[2]);
            }
            (3, 0x80, 3) => reply[10] = u8::from(self.game),
            (3, 0, 3) => self.game = arguments[2] == 1,
            (5, 0x80, 0) => reply[8] = self.assigned.len() as u8,
            (5, 0x81, 0) => {
                reply[5] = 1 + self.assigned.len() as u8;
                reply[8] = 5;
                reply[9..9 + self.assigned.len()].copy_from_slice(&self.assigned);
            }
            (5, 0x84, 0 | 1) => {
                reply[8] = self
                    .profile_replies
                    .pop_front()
                    .unwrap_or(self.active_profile)
            }
            (5, 4, 1) => self.active_profile = arguments[0],
            (2, 0x8c, 10) => {
                assert_eq!(arguments[2], 0);
                let start = if self.short_buttons {
                    reply[5] = 9;
                    10
                } else {
                    11
                };
                let block = self.buttons.get(&place).unwrap_or(&[1, 1, 4, 0, 0, 0, 0]);
                reply[start..start + 7].copy_from_slice(block);
            }
            (2, 0x0c, 10) => {
                assert_eq!(arguments[2], 0);
                self.buttons
                    .insert(place, arguments[3..10].try_into().unwrap());
            }
            (2, command @ (0x94 | 0x96 | 0x97), 2) => {
                let state = self.switches.get(&(command & 0x7f, arguments[0]));
                reply[9] = state.copied().unwrap_or(0);
            }
            (2, command @ (0x14 | 0x16 | 0x17), 2) => {
                self.switches.insert((command, arguments[0]), arguments[1]);
            }
            (7, 0x80, 2) => reply[9] = 108,
            (7, 0x83, 2) => reply[8..10].copy_from_slice(&self.sleep),
            (7, 3, 2) => self.sleep = [arguments[0], arguments[1]],
            (7, 0x81, 1 | 2) => reply[8] = self.low_battery,
            (7, 1, 1 | 2) => self.low_battery = arguments[0],
            (3, 12, 50) => assert_eq!(&arguments[..2], &[0, 20]),
            (3, 11, 70) => assert_eq!(arguments[0], 255),
            (3, 10, 2) => assert_eq!(&arguments[..2], &[5, 0]),
            (15, 3, 50 | 71 | 74) => assert_eq!(&arguments[..2], &[0, 0]),
            (15, 2, 12) => assert_eq!(&arguments[..3], &[0, 0, 8]),
            (0x0f, 0x82, 12) => {
                let effect = light(&self.effects, place).unwrap_or(vec![0; 10]);
                if self.is_dock {
                    reply[9] = 0x0f;
                }
                // Odczyt zapisanego efektu podaje w tym miejscu zero.
                reply[8] = 0;
                reply[10..10 + effect.len()].copy_from_slice(&effect);
            }
            (0x0f, 2, 6 | 9) => {
                let effect = arguments[2..usize::from(request[5])].to_vec();
                set_light(&mut self.effects, place, effect);
            }
            (0x0f, 0x84, 3) | (3, 0x83, 3) => {
                reply[10] = light(&self.brightness, place).unwrap_or(255);
            }
            (0x0f, 4, 3) | (3, 3, 3) => {
                set_light(&mut self.brightness, place, arguments[2]);
            }
            other => panic!("unexpected command {other:x?}"),
        }
    }
}

impl Transport for Virtual {
    fn exchange(&mut self, request: &Report) -> Result<Report, Error> {
        assert_eq!(request[0], 0);
        assert_eq!(request[2..5], [0; 3]);
        assert_eq!(request[88], checksum(request));
        let mut reply = *request;
        reply[0] = status::DONE;
        let is_write = request[7] < 0x80;
        if is_write {
            self.writes.push(*request);
        }
        let refused = self
            .refused
            .filter(|(class, command, _)| request[6..8] == [*class, *command]);
        match refused {
            Some((_, _, code)) => reply[0] = code,
            None if is_write && self.ignore_changes => {}
            None => self.answer(request, &mut reply),
        }
        let fault = self.fault.filter(|fault| fault.command == request[7]);
        if let Some(fault) = fault {
            reply[fault.byte] ^= 1;
        }
        if fault.is_none_or(|fault| fault.byte != 88) {
            reply[88] = checksum(&reply);
        }
        Ok(reply)
    }
}

fn model(pid: u16) -> Model {
    Model::from_pid(pid).unwrap()
}

fn open(device: &mut Virtual, pid: u16) -> Settings {
    read(device, model(pid)).unwrap()
}

/// Zmienia ustawienia tak jak panel, razem z dopasowaniem kontrolek.
fn edit(pid: u16, before: &Settings, changes: &[(Setting, Value)]) -> Settings {
    changes
        .iter()
        .fold(before.clone(), |mut draft, (setting, value)| {
            assert!(draft.set(*setting, *value), "{pid:04X} {setting:?}");
            reshape(model(pid), *setting, draft)
        })
}

fn save(
    device: &mut Virtual,
    pid: u16,
    before: &Settings,
    changes: &[(Setting, Value)],
) -> Result<Settings, Error> {
    let after = edit(pid, before, changes);
    write(device, model(pid), before, &after)
}

/// Długość, klasa, polecenie i argumenty wysłanego raportu.
fn body(report: &Report) -> &[u8] {
    &report[5..8 + usize::from(report[5])]
}

fn all_models() -> impl Iterator<Item = (u16, Model)> {
    (0..=u16::MAX).filter_map(|pid| Some((pid, Model::from_pid(pid)?)))
}

/// Każda inna wartość, którą panel pozwala wybrać.
fn another(input: &Input) -> Option<Value> {
    Some(match input {
        Input::Toggle(on) => Value::Toggle(!on),
        Input::Colour(_) => Value::Colour(Rgb(9, 8, 7)),
        Input::Range {
            value, min, max, ..
        } => Value::Number(if value == min { *max } else { *min }),
        Input::Choice { selected, options } => Value::Number(
            options
                .iter()
                .find(|option| option.value != *selected)?
                .value,
        ),
    })
}

#[test]
fn two_colour_hardware_uses_an_exact_palette_and_keeps_other_zones() {
    use ngine_core::device::LightZone;
    let mut device = Virtual::for_model(0x004d);
    let before = open(&mut device, 0x004d);
    let key = Setting::ZoneColour(LightZone::Wheel);
    let changed = save(&mut device, 0x004d, &before, &[(key, Value::Number(3))]).unwrap();
    assert_eq!(changed.number(key), Some(3));
    assert_eq!(
        changed.number(Setting::ZoneColour(LightZone::Logo)),
        Some(1)
    );
    assert_eq!(device.writes.len(), 1);
    assert_eq!(&device.writes[0][5..13], &[5, 3, 1, 1, 1, 0, 255, 255]);
    device.effects.insert((1, 1), vec![255, 0, 0]);
    assert!(open(&mut device, 0x004d).value(key).is_none());
}
#[test]
fn every_offered_setting_can_be_saved_and_restored_on_every_model() {
    for (pid, model) in all_models() {
        let mut device = Virtual::for_model(pid);
        let original = read(&mut device, model).unwrap();
        assert!(
            !original.is_empty() || original.battery_percent.is_some(),
            "{pid:04X}"
        );
        assert!(device.writes.is_empty(), "{pid:04X}");
        for (_, controls) in original.topics() {
            for (setting, input) in controls {
                let Some(value) = another(input) else {
                    continue;
                };
                let saved = save(&mut device, pid, &original, &[(setting, value)])
                    .unwrap_or_else(|error| panic!("{pid:04X} {setting:?} {error:?}"));
                assert!(!device.writes.is_empty(), "{pid:04X} {setting:?}");
                // Nieznanego efektu nie da się przywrócić, bo mysz go nie podała.
                if original.number(Setting::Effect) == Some(u32::MAX) && setting == Setting::Effect
                {
                    device = Virtual::for_model(pid);
                    continue;
                }
                let restored = write(&mut device, model, &saved, &original).unwrap();
                assert!(restored.changed_from(&original).is_empty(), "{pid:04X}");
                device.writes.clear();
            }
        }
    }
}

#[test]
fn saving_without_a_change_sends_nothing() {
    for (pid, model) in all_models() {
        let mut device = Virtual::for_model(pid);
        let settings = read(&mut device, model).unwrap();
        assert_eq!(
            write(&mut device, model, &settings, &settings),
            Ok(settings.clone())
        );
        assert!(device.writes.is_empty());
    }
}

#[test]
fn a_change_the_memory_cannot_hold_is_not_reported_as_saved() {
    let mut device = Virtual::default();
    let before = open(&mut device, 0x005c);
    // Ten model nie ma dźwięku, więc nie ma dokąd zapisać tej wartości.
    let after = before.clone().with(Setting::Volume, Input::Toggle(true));
    let result = write(&mut device, model(0x005c), &before, &after);
    assert_eq!(result, Err(Error::NotConfirmed));
    assert!(device.writes.is_empty());
}

#[test]
fn settings_changed_by_someone_else_are_never_overwritten() {
    let mut device = Virtual::default();
    let before = open(&mut device, 0x005c);
    device.dpi = [400, 400];
    let faster = [(Setting::PollingRate, Value::Number(1000))];
    assert_eq!(
        save(&mut device, 0x005c, &before, &faster),
        Err(Error::ChangedMeanwhile)
    );
    assert!(device.writes.is_empty());
}

#[test]
fn false_acknowledgement_stops_before_the_next_command() {
    let mut device = Virtual {
        ignore_changes: true,
        ..Default::default()
    };
    let before = open(&mut device, 0x0084);
    let changes = [
        (Setting::DpiStage(1), Value::Number(400)),
        (Setting::PollingRate, Value::Number(1000)),
    ];
    assert_eq!(
        save(&mut device, 0x0084, &before, &changes),
        Err(Error::NotConfirmed)
    );
    assert_eq!(device.writes.len(), 1);
    assert_eq!(open(&mut device, 0x0084), before);
}

#[test]
fn empty_acknowledgement_is_enough_when_the_next_read_agrees() {
    struct EmptyAck(Virtual);
    impl Transport for EmptyAck {
        fn exchange(&mut self, request: &Report) -> Result<Report, Error> {
            let mut reply = self.0.exchange(request)?;
            if request[7] < 0x80 {
                reply[5] = 0;
                reply[8..88].fill(0);
                reply[88] = checksum(&reply);
            }
            Ok(reply)
        }
    }
    let mut device = EmptyAck(Virtual::default());
    let before = read(&mut device, model(0x0287)).unwrap();
    let after = edit(0x0287, &before, &[(Setting::GameMode, Value::Toggle(true))]);
    let saved = write(&mut device, model(0x0287), &before, &after);
    assert_eq!(saved.unwrap().is_on(Setting::GameMode), Some(true));
}

#[test]
fn malformed_replies_are_rejected() {
    // Transakcja, licznik pakietów, wersja protokołu, polecenie i suma.
    for byte in [1, 2, 3, 4, 6, 7, 88] {
        let mut device = Virtual {
            fault: Some(Fault {
                command: 0x85,
                byte,
            }),
            ..Default::default()
        };
        assert_eq!(
            read(&mut device, model(0x0084)),
            Err(Error::UnexpectedReply),
            "{byte}"
        );
    }
}

#[test]
fn a_reply_meant_for_shared_lighting_is_asked_for_again() {
    struct Crossed {
        device: Virtual,
        exchanges: usize,
    }
    impl Transport for Crossed {
        fn exchange(&mut self, request: &Report) -> Result<Report, Error> {
            self.exchanges += 1;
            let mut reply = self.device.exchange(request)?;
            if self.exchanges % 2 == 1 {
                reply[6..8].copy_from_slice(&[0x0f, 3]);
                reply[88] = checksum(&reply);
            }
            Ok(reply)
        }
    }
    let mut device = Crossed {
        device: Virtual::default(),
        exchanges: 0,
    };
    let settings = read(&mut device, model(0x0084)).unwrap();
    assert_eq!(settings.number(Setting::DpiStage(1)), Some(800));
}

#[test]
fn a_command_unknown_to_the_firmware_only_hides_its_own_setting() {
    for code in [status::FAILED, status::UNSUPPORTED] {
        let mut device = Virtual {
            refused: Some((7, 0x83, code)),
            ..Default::default()
        };
        let settings = open(&mut device, 0x00c1);
        assert_eq!(settings.number(Setting::SleepTime), None);
        assert_eq!(settings.number(Setting::LowBatteryWarning), Some(15));
    }
}

#[test]
fn sleeping_device_is_reported_as_asleep() {
    let mut device = Virtual {
        refused: Some((7, 0x80, status::TIMED_OUT)),
        ..Default::default()
    };
    assert_eq!(read(&mut device, model(0x00c1)), Err(Error::Asleep));
}

#[test]
fn one_empty_battery_reply_is_not_a_low_charge_alarm() {
    struct Wake(u8);
    impl Transport for Wake {
        fn exchange(&mut self, query: &Report) -> Result<Report, Error> {
            let mut answer = *query;
            answer[0] = status::DONE;
            answer[9] = self.0;
            self.0 = 153;
            answer[88] = checksum(&answer);
            Ok(answer)
        }
    }
    assert_eq!(
        battery(&mut Wake(0), model(0x00c1))
            .unwrap()
            .unwrap()
            .percent,
        60
    );
}
#[test]
fn battery_zero_requires_a_complete_reply_and_charge_uses_the_right_selector() {
    struct Probe(u8, u8);
    impl Transport for Probe {
        fn exchange(&mut self, query: &Report) -> Result<Report, Error> {
            let mut answer = *query;
            answer[0] = self.0;
            answer[8] = self.1;
            answer[9] = if query[7] == 0x84 { 4 } else { 0 };
            answer[88] = checksum(&answer);
            Ok(answer)
        }
    }
    for pid in [0x00e2, 0x0075, 0x02c9] {
        let m = model(pid);
        let reading = battery(&mut Probe(2, 0), m).unwrap().unwrap();
        assert_eq!(reading.percent, 0);
        assert_eq!(reading.charging, (pid != 0x00e2).then_some(true));
        assert!(battery(&mut Probe(2, 1), m).unwrap().is_none());
        assert_eq!(
            battery(&mut Probe(status::TIMED_OUT, 0), m),
            Err(Error::Asleep)
        );
    }
}

#[test]
fn viper_power_preserves_protocol_padding_and_high_polling_lock() {
    let mut device = Virtual::default();
    let before = open(&mut device, 0x00c1);
    let change = (Setting::LowBatteryWarning, Value::Number(30));
    save(&mut device, 0x00c1, &before, &[change]).unwrap();
    assert_eq!(body(&device.writes[0]), [2, 7, 1, 77, 0]);
    device.writes.clear();
    let current = open(&mut device, 0x00c1);
    assert!(
        save(
            &mut device,
            0x00c1,
            &current,
            &[
                (Setting::PollingRate, Value::Number(4000)),
                (Setting::LowBatteryWarning, Value::Number(5))
            ]
        )
        .is_err()
    );
    assert!(device.writes.is_empty());
    device.rate = 2;
    assert_eq!(
        open(&mut device, 0x00c1).number(Setting::LowBatteryWarning),
        None
    );
}
#[test]
fn battery_sleep_and_warning_use_the_transactions_of_the_model() {
    let mut device = Virtual::default();
    let before = open(&mut device, 0x00cd);
    assert_eq!(before.battery_percent, Some(42));
    assert_eq!(before.number(Setting::SleepTime), Some(5));
    let changes = [
        (Setting::SleepTime, Value::Number(15)),
        (Setting::LowBatteryWarning, Value::Number(5)),
    ];
    save(&mut device, 0x00cd, &before, &changes).unwrap();
    assert_eq!(device.writes[0][1], 0x1f);
    assert_eq!(body(&device.writes[0]), [2, 7, 3, 3, 0x84]);
    assert_eq!(device.writes[1][1], 0xff);
    assert_eq!(body(&device.writes[1]), [1, 7, 1, 0x0c]);
}

#[test]
fn wheel_settings_go_to_the_memory_of_the_active_profile() {
    for (pid, bank) in [(0x0099, 1), (0x00ab, 3)] {
        let mut device = Virtual {
            active_profile: 3,
            ..Default::default()
        };
        let before = open(&mut device, pid);
        let changes = [
            (Setting::WheelMode, Value::Number(1)),
            (Setting::WheelAcceleration, Value::Toggle(true)),
            (Setting::SmartWheel, Value::Toggle(true)),
        ];
        save(&mut device, pid, &before, &changes).unwrap();
        let sent: Vec<_> = device.writes.iter().map(body).collect();
        assert_eq!(
            sent,
            [
                [2, 2, 0x14, bank, 1],
                [2, 2, 0x16, bank, 1],
                [2, 2, 0x17, bank, 1]
            ]
        );
    }
}
