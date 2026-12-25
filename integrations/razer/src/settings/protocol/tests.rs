use super::*;

/// Wirtualny sensor i tryb gry klawiatury.
/// Zapis jest widoczny dopiero w następnym odczycie.
struct Virtual {
    dpi: [u16; 2],
    rate: u8,
    game: bool,
    writes: Vec<Report>,
    ignore_changes: bool,
}

impl Default for Virtual {
    fn default() -> Self {
        Self {
            dpi: [800, 1600],
            rate: 1,
            game: false,
            writes: vec![],
            ignore_changes: false,
        }
    }
}

impl Transport for Virtual {
    fn exchange(&mut self, request: &Report) -> Result<Report, Error> {
        assert_eq!(request[0], 0);
        assert_eq!(request[88], checksum(request));
        let mut reply = *request;
        reply[0] = 2;
        if request[7] < 0x80 {
            self.writes.push(*request);
            if self.ignore_changes {
                return Ok(reply);
            }
        }
        match request[5..8] {
            [7, 4, 0x85] => {
                assert_eq!(request[8..15], [0; 7]);
                reply[9..11].copy_from_slice(&self.dpi[0].to_be_bytes());
                reply[11..13].copy_from_slice(&self.dpi[1].to_be_bytes());
            }
            [7, 4, 5] => {
                assert_eq!((request[8], request[13], request[14]), (1, 0, 0));
                self.dpi = [
                    u16::from_be_bytes([request[9], request[10]]),
                    u16::from_be_bytes([request[11], request[12]]),
                ];
            }
            [1, 0, 0x85] => reply[8] = self.rate,
            [1, 0, 5] => self.rate = request[8],
            [1, 0, 0xc0] => {
                assert_eq!(request[1], 0x1f);
                reply[5] = 2;
                reply[9] = self.rate;
            }
            [2, 0, 0x40] => self.rate = request[9],
            [3, 3, 0x80] => {
                let storage = if request[1] == 0x1f { 0 } else { 1 };
                assert_eq!(request[8..11], [storage, 8, 0]);
                reply[10] = u8::from(self.game);
            }
            [3, 3, 0] => self.game = request[10] == 1,
            _ => panic!("unexpected command"),
        }
        reply[88] = checksum(&reply);
        Ok(reply)
    }
}

fn mouse() -> Model {
    Model::from_pid(0x0084).unwrap()
}

#[test]
fn standard_sensor_families_preserve_both_axes_and_all_three_rates() {
    for pid in [
        0x0043, 0x0050, 0x005c, 0x0060, 0x0064, 0x0065, 0x006e, 0x0071, 0x0078, 0x007a, 0x007c,
        0x0084, 0x0085, 0x008a, 0x008c, 0x0098, 0x0099, 0x00cb,
    ] {
        let model = Model::from_pid(pid).unwrap();
        let transaction = match pid {
            0x0043 | 0x006e | 0x0071 | 0x0078 | 0x007a | 0x008a | 0x0098 => 0xff,
            0x0085 | 0x0099 | 0x00cb => 0x1f,
            _ => 0x3f,
        };
        assert_eq!(
            model.wait_ms,
            if matches!(pid, 0x007a | 0x007c) {
                60
            } else {
                1
            }
        );
        assert_eq!(model.accepts(0, 1, 2), !matches!(pid, 0x0099 | 0x00cb));
        assert_eq!(model.accepts(3, 0x0c, 1), matches!(pid, 0x0099 | 0x00cb));
        let mut device = Virtual::default();
        let original = run(&mut device, model, None).unwrap();
        assert_eq!(
            original,
            State::Mouse {
                dpi: [800, 1600],
                hz: Some(1000)
            }
        );
        assert!(device.writes.is_empty());
        let desired = State::Mouse {
            dpi: [400, 3200],
            hz: Some(125),
        };
        assert_eq!(
            run(&mut device, model, Some((original, desired))),
            Ok(desired)
        );
        assert_eq!(device.writes.len(), 2);
        let packet = device.writes[0];
        assert_eq!(
            packet[..15],
            [0, transaction, 0, 0, 0, 7, 4, 5, 1, 1, 0x90, 12, 0x80, 0, 0]
        );
        assert_eq!(packet[88], 0x1a);
        assert_eq!(device.writes[1][1], transaction);
        assert_eq!(device.writes[1][5..9], [1, 0, 5, 8]);
        let slower = State::Mouse {
            dpi: [400, 3200],
            hz: Some(500),
        };
        assert_eq!(run(&mut device, model, Some((desired, slower))), Ok(slower));
        assert_eq!(device.writes.len(), 3); // bez kolejnego zapisu DPI
        assert_eq!(device.writes[2][8], 2);
        assert_eq!(
            run(&mut device, model, Some((slower, original))),
            Ok(original)
        );
        assert_eq!(device.dpi, [800, 1600]);
        assert_eq!(device.rate, 1);
    }
}

#[test]
fn all_enabled_sensors_and_keyboards_round_trip_within_their_limits() {
    let (mut mice, mut standard, mut extended, mut high_rate, mut keyboards) = (0, 0, 0, 0, 0);
    for pid in 0..=u16::MAX {
        let Some(model) = Model::from_pid(pid) else {
            continue;
        };
        let mut device = Virtual::default();
        let desired = match model.feature {
            Feature::Mouse { max_dpi } => {
                mice += 1;
                let hz = match model.polling {
                    Polling::None => None,
                    Polling::Standard { .. } => {
                        standard += 1;
                        Some(125)
                    }
                    Polling::Extended { .. } => {
                        extended += 1;
                        device.rate = 8;
                        high_rate += usize::from(model.polling.supports_8k());
                        Some(if model.polling.supports_8k() {
                            8000
                        } else {
                            500
                        })
                    }
                };
                State::Mouse {
                    dpi: [100, max_dpi],
                    hz,
                }
            }
            Feature::Game { .. } => {
                keyboards += 1;
                State::Game(true)
            }
            _ => continue,
        };
        let first = run(&mut device, model, None).unwrap();
        assert_eq!(
            run(&mut device, model, Some((first, desired))),
            Ok(desired),
            "{pid:04X}"
        );
        assert_eq!(
            run(&mut device, model, Some((desired, first))),
            Ok(first),
            "{pid:04X}"
        );
    }
    assert_eq!(
        (mice, standard, extended, high_rate, keyboards),
        (96, 86, 8, 7, 68)
    );
}

#[test]
fn polling_uses_distinct_transactions_and_verifies_before_persisting() {
    for (pid, tx) in [(0x0044, 0x3f), (0x006c, 0xff), (0x0086, 0x1f)] {
        let model = Model::from_pid(pid).unwrap();
        let mut device = Virtual::default();
        let before = run(&mut device, model, None).unwrap();
        let desired = State::Mouse {
            dpi: device.dpi,
            hz: Some(500),
        };
        assert_eq!(
            run(&mut device, model, Some((before, desired))),
            Ok(desired)
        );
        assert_eq!(device.writes[0][1], tx);
    }
    for (pid, tx) in [(0x0091, 0xff), (0x00b2, 0x1f), (0x00c3, 0xff)] {
        let model = Model::from_pid(pid).unwrap();
        let mut device = Virtual {
            rate: 8,
            ..Default::default()
        };
        let before = run(&mut device, model, None).unwrap();
        let desired = State::Mouse {
            dpi: device.dpi,
            hz: Some(4000),
        };
        assert_eq!(
            run(&mut device, model, Some((before, desired))),
            Ok(desired)
        );
        assert_eq!(device.writes[0][1..10], [0x1f, 0, 0, 0, 2, 0, 0x40, 0, 2]);
        assert_eq!(device.writes[1][1..10], [tx, 0, 0, 0, 2, 0, 0x40, 1, 2]);
        device.ignore_changes = true;
        assert_eq!(
            run(&mut device, model, Some((desired, before))),
            Err(Error::Unconfirmed)
        );
        assert_eq!(device.writes.len(), 3);
    }
}

#[test]
fn independent_stage_tables_keep_short_layout_and_reject_incomplete_entries() {
    struct Table([u8; 38]);
    impl Transport for Table {
        fn exchange(&mut self, req: &Report) -> Result<Report, Error> {
            assert_eq!(req[8], 1);
            let mut answer = *req;
            answer[0] = 2;
            match req[5..8] {
                [38, 4, 0x86] => answer[8..46].copy_from_slice(&self.0),
                [38, 4, 6] => self.0.copy_from_slice(&req[8..46]),
                _ => panic!(),
            }
            answer[88] = checksum(&answer);
            Ok(answer)
        }
    }
    let mut device = Table([0; 38]);
    device.0[..17].copy_from_slice(&[1, 2, 2, 1, 3, 32, 3, 32, 0, 0, 2, 6, 64, 6, 64, 0, 0]);
    let mut count = 0;
    for pid in 0..=u16::MAX {
        let Some(model) = Model::stages(pid) else {
            continue;
        };
        count += 1;
        let initial = run(&mut device, model, None).unwrap();
        let State::Stages(mut stages) = initial else {
            panic!()
        };
        assert_eq!(stages.visible().len(), 2);
        assert!(stages.is_active(1));
        stages.rows[0].dpi[0] = 400;
        let desired = State::Stages(stages);
        assert_eq!(
            run(&mut device, model, Some((initial, desired))),
            Ok(desired)
        );
        assert_eq!(
            run(&mut device, model, Some((desired, initial))),
            Ok(initial)
        );
    }
    assert_eq!(count, 62);
    device.0[17] = 10;
    assert_eq!(
        run(&mut device, Model::stages(0x0099).unwrap(), None),
        Err(Error::Invalid)
    );
}

#[test]
fn extra_buttons_allow_only_documented_slots_and_preserve_unknown_blocks() {
    struct Button {
        short: bool,
        slot: u8,
        block: [u8; 7],
        writes: usize,
    }
    impl Transport for Button {
        fn exchange(&mut self, req: &Report) -> Result<Report, Error> {
            assert_eq!(req[1], 0x1f);
            let mut answer = *req;
            answer[0] = 2;
            match req[5..8] {
                [0, 5, 0x84 | 0x80] => answer[8] = 1,
                [0, 5, 0x81] => answer[8..10].copy_from_slice(&[5, 1]),
                [10, 2, 0x8c] => {
                    assert_eq!(req[8..11], [1, self.slot, 0]);
                    let start = if self.short {
                        answer[5] = 9;
                        10
                    } else {
                        11
                    };
                    answer[start..start + 7].copy_from_slice(&self.block);
                }
                [10, 2, 12] => {
                    assert_eq!(req[8..11], [1, self.slot, 0]);
                    self.writes += 1;
                    self.block.copy_from_slice(&req[11..18]);
                }
                _ => panic!(),
            }
            answer[88] = checksum(&answer);
            Ok(answer)
        }
    }
    for pid in [0x00aa, 0x00ab, 0x00cb, 0x00b9, 0x00a8, 0x00e8] {
        let mut model = Model::buttons(pid).unwrap();
        let Feature::Button { layout, .. } = model.feature else {
            panic!()
        };
        for &slot in layout.slots() {
            assert!(!matches!(slot, 1 | 2 | 0x0e | 0x6a));
            let mut device = Button {
                short: pid == 0x00b9,
                slot,
                block: [1, 1, 4, 0, 0, 0, 0],
                writes: 0,
            };
            model.feature = Feature::Button { layout, slot };
            let first = run(&mut device, model, None).unwrap();
            let State::Button(original) = first else {
                panic!()
            };
            let desired = State::Button(original.remap(layout, memory::Binding::PASTE));
            assert_eq!(run(&mut device, model, Some((first, desired))), Ok(desired));
            assert_eq!(device.block, [2, 2, 1, 0x19, 0, 0, 0]);
            assert_eq!(run(&mut device, model, Some((desired, first))), Ok(first));
            let shortcut = memory::Binding::Keyboard(memory::Shortcut::new(0x73, 0x21).unwrap());
            let mapped = State::Button(original.remap(layout, shortcut));
            assert_eq!(run(&mut device, model, Some((first, mapped))), Ok(mapped));
            assert_eq!(device.block, [2, 2, 0x21, 0x73, 0, 0, 0]);
            assert_eq!(run(&mut device, model, Some((mapped, first))), Ok(first));
            if matches!(slot, 0x40..=0x4b | 0x50..=0x55) {
                let native = [2, 1, 0, 0x1e, 0, 0, 0];
                device.block = native;
                let initial = run(&mut device, model, None).unwrap();
                let State::Button(factory) = initial else {
                    panic!()
                };
                let digit = factory.display_binding(layout).unwrap();
                assert_eq!(
                    digit,
                    memory::Binding::Keyboard(memory::Shortcut::new(0x1e, 0).unwrap())
                );
                assert_eq!(factory.remap(layout, digit), factory);
                assert_eq!(run(&mut device, model, Some((initial, mapped))), Ok(mapped));
                assert_eq!(
                    run(&mut device, model, Some((mapped, initial))),
                    Ok(initial)
                );
                assert_eq!(device.block, native);
            }
            let writes = device.writes;
            device.block = [3, 3, 0, 1, 2, 0, 0];
            let foreign = run(&mut device, model, None).unwrap();
            assert_eq!(
                run(&mut device, model, Some((foreign, desired))),
                Err(Error::Invalid)
            );
            assert_eq!(device.writes, writes);
        }
    }
    for pid in [0x00a7, 0x00e7, 0x0099, 0x0084] {
        assert!(Model::buttons(pid).is_none());
    }
}

#[test]
fn keyboard_families_require_their_own_collection_and_storage_selector() {
    let keyboards = [
        0x0243, 0x024e, 0x0257, 0x0258, 0x025a, 0x025d, 0x0266, 0x026b, 0x026c, 0x0282, 0x0287,
        0x028d, 0x028f, 0x0292, 0x0293, 0x0295, 0x0298, 0x02a1, 0x02a3, 0x02a5, 0x02a6, 0x02a7,
        0x02d4, 0x02d7, 0x0a24,
    ];
    for pid in keyboards {
        let model = Model::from_pid(pid).unwrap();
        let mi2 = matches!(
            pid,
            0x0243 | 0x0257 | 0x025a | 0x025d | 0x028f | 0x0293 | 0x02a1 | 0x02a3 | 0x0a24
        );
        assert_eq!(model.accepts(2, 1, 2), mi2);
        assert_eq!(model.accepts(3, 0x0c, 1), !mi2 && pid != 0x02a5);
        assert_eq!(
            model.accepts(3, 1, 0),
            matches!(pid, 0x0287 | 0x028d | 0x02a5)
        );
        assert!(!model.accepts(0, 1, 2));
        let mut device = Virtual::default();
        let change = (State::Game(false), State::Game(true));
        assert_eq!(run(&mut device, model, Some(change)), Ok(change.1));
        let packet = device.writes[0];
        let (transaction, storage) = if matches!(pid, 0x026b | 0x026c) {
            (0x1f, 0)
        } else {
            (0xff, 1)
        };
        assert_eq!(packet[1], transaction);
        assert_eq!(packet[8..11], [storage, 8, 1]);
        assert_eq!(
            run(&mut device, model, Some((change.1, change.0))),
            Ok(change.0)
        );
    }
}

#[test]
fn empty_ack_only_confirms_a_write_when_followed_by_a_matching_read() {
    struct EmptyAck(Virtual);
    impl Transport for EmptyAck {
        fn exchange(&mut self, request: &Report) -> Result<Report, Error> {
            let mut response = self.0.exchange(request)?;
            if request[7] & 0x80 == 0 {
                response[5] = 0;
                response[8..88].fill(0);
                response[88] = checksum(&response);
            }
            Ok(response)
        }
    }
    let model = Model::from_pid(0x0287).unwrap();
    let change = (State::Game(false), State::Game(true));
    let mut device = EmptyAck(Virtual::default());
    assert_eq!(run(&mut device, model, Some(change)), Ok(change.1));
    device.0.ignore_changes = true;
    assert_eq!(
        run(&mut device, model, Some((change.1, change.0))),
        Err(Error::Unconfirmed)
    );
}

#[test]
fn huntsman_game_mode_uses_volatile_slot_and_requires_readback() {
    for pid in [0x026b, 0x026c] {
        let keyboard = Model::from_pid(pid).unwrap();
        let mut device = Virtual::default();
        for enabled in [true, false] {
            let change = (State::Game(!enabled), State::Game(enabled));
            assert_eq!(run(&mut device, keyboard, Some(change)), Ok(change.1));
        }
        assert_eq!(device.writes[0][..11], [0, 0x1f, 0, 0, 0, 3, 3, 0, 0, 8, 1]);
        assert_eq!(device.writes[0][88], 9);
        assert!(!device.game);
    }
}

#[test]
fn stale_values_invalid_ranges_and_model_mismatch_never_write() {
    let mut device = Virtual::default();
    let current = run(&mut device, mouse(), None).unwrap();
    let limited = Model::from_pid(0x0065).unwrap();
    for invalid in [
        State::Game(true),
        State::Mouse {
            dpi: [0, 400],
            hz: Some(125),
        },
        State::Mouse {
            dpi: [800, 6500],
            hz: Some(500),
        },
        State::Mouse {
            dpi: [800, 800],
            hz: Some(250),
        },
    ] {
        assert_eq!(
            run(&mut device, limited, Some((current, invalid))),
            Err(Error::Invalid)
        );
    }
    assert_eq!(
        run(&mut device, mouse(), Some((current, current))),
        Ok(current)
    );
    device.dpi = [400, 400];
    assert_eq!(
        run(&mut device, mouse(), Some((current, current))),
        Err(Error::Changed)
    );
    assert!(device.writes.is_empty());
}

#[test]
fn false_acknowledgement_stops_before_changing_polling_rate() {
    let mut device = Virtual {
        ignore_changes: true,
        ..Default::default()
    };
    let original = run(&mut device, mouse(), None).unwrap();
    let desired = State::Mouse {
        dpi: [400, 400],
        hz: Some(125),
    };
    assert_eq!(
        run(&mut device, mouse(), Some((original, desired))),
        Err(Error::Unconfirmed)
    );
    assert_eq!(device.writes.len(), 1);
    assert_eq!(device.rate, 1);
}

#[test]
fn rejects_stale_malformed_or_corrupt_replies() {
    struct Fault(usize);
    impl Transport for Fault {
        fn exchange(&mut self, request: &Report) -> Result<Report, Error> {
            let mut reply = Virtual::default().exchange(request)?;
            reply[self.0] ^= 1;
            if self.0 != 88 {
                reply[88] = checksum(&reply);
            }
            Ok(reply)
        }
    }
    for byte in [0, 1, 2, 3, 4, 5, 6, 7, 88] {
        assert_eq!(run(&mut Fault(byte), mouse(), None), Err(Error::Invalid));
    }
}
