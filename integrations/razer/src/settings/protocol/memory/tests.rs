use super::super::{Model, Report, State, checksum, run};
use super::*;

struct Mouse {
    active: u8,
    inventory: [u8; 3],
    sides: [[[u8; 7]; 2]; 5],
    table: [u8; 38],
    writes: Vec<Report>,
    ignore: bool,
    fault: Option<(u8, usize)>,
}

impl Default for Mouse {
    fn default() -> Self {
        let mut table = [0; 38];
        table[..3].copy_from_slice(&[0, 7, 5]);
        for (row, token) in table[3..].chunks_exact_mut(7).zip([2, 4, 7, 8, 9]) {
            row.copy_from_slice(&[token, 3, 32, 6, 64, 0, 0]);
        }
        let mut sides = [[[1, 1, 4, 0, 0, 0, 0], [1, 1, 5, 0, 0, 0, 0]]; 5];
        sides[2][0] = [1, 1, 3, 0, 0, 0, 0];
        Self {
            active: 1,
            inventory: [5, 1, 3],
            sides,
            table,
            writes: vec![],
            ignore: false,
            fault: None,
        }
    }
}

impl Transport for Mouse {
    fn exchange(&mut self, request: &Report) -> Result<Report, Error> {
        assert_eq!(request[..5], [0, 0x1f, 0, 0, 0]);
        assert_eq!(request[88], checksum(request));
        let mut reply = *request;
        reply[0] = 2;
        let bank = usize::from(self.active - 1);
        if request[7] < 0x80 {
            self.writes.push(*request);
            if self.ignore {
                return Ok(reply);
            }
        }
        match request[5..8] {
            [0, 5, 0x80] => reply[8] = 2,
            [0, 5, 0x81] => {
                reply[5] = 3;
                reply[8..11].copy_from_slice(&self.inventory);
            }
            [0, 5, 0x84] => reply[8] = self.active,
            [1, 5, 4] => self.active = request[8],
            [10, 2, op @ (0x8c | 0x0c)] => {
                assert_eq!(request[8], self.active);
                assert_eq!(request[10], 0);
                let i = usize::from(request[9] - 4);
                if op == 0x8c {
                    assert_eq!(request[11..18], [0; 7]);
                    reply[11..18].copy_from_slice(&self.sides[bank][i]);
                } else {
                    self.sides[bank][i].copy_from_slice(&request[11..18]);
                }
            }
            [38, 4, 0x86] => {
                assert_eq!(request[8], self.active);
                reply[9..46].copy_from_slice(&self.table[1..]);
            }
            [38, 4, 6] => {
                assert_eq!(request[8], self.active);
                self.table.copy_from_slice(&request[8..46]);
            }
            _ => panic!("unexpected command"),
        }
        if let Some((op, byte)) = self.fault
            && request[7] == op
        {
            reply[byte] ^= 1;
        }
        reply[88] = checksum(&reply);
        Ok(reply)
    }
}

fn read(mouse: &mut Mouse) -> Result<Snapshot, Error> {
    let model = Model::from_pid(0x00aa).unwrap();
    assert!(model.accepts(0, 1, 2));
    let State::Onboard(data) = run(mouse, model, None)? else {
        panic!()
    };
    Ok(data)
}

fn write(mouse: &mut Mouse, current: Snapshot, new: Snapshot) -> Result<Snapshot, Error> {
    let model = Model::from_pid(0x00ab).unwrap();
    assert!(model.accepts(0, 1, 2));
    let change = (State::Onboard(current), State::Onboard(new));
    let State::Onboard(data) = run(mouse, model, Some(change))? else {
        panic!()
    };
    Ok(data)
}

#[test]
fn profile_selection_requires_assigned_id_and_reloads_new_bindings() {
    let mut mouse = Mouse::default();
    let initial = read(&mut mouse).unwrap();
    assert_eq!(initial.assigned, [true, false, true, false, false]);
    assert_eq!(initial.binding(0), Some(Binding::Back));
    for active in [0, 2, 4, 5, 6] {
        let new = Snapshot { active, ..initial };
        assert_eq!(write(&mut mouse, initial, new), Err(Error::Invalid));
    }
    assert!(mouse.writes.is_empty());
    let selected = write(
        &mut mouse,
        initial,
        Snapshot {
            active: 3,
            ..initial
        },
    )
    .unwrap();
    assert_eq!(mouse.writes[0][5..9], [1, 5, 4, 3]);
    assert_eq!(selected.active, 3);
    assert_eq!(selected.binding(0), Some(Binding::Middle));
    assert_eq!(
        write(
            &mut mouse,
            selected,
            Snapshot {
                active: 1,
                ..selected
            }
        ),
        Ok(initial)
    );
}

#[test]
fn side_button_write_targets_one_profile_and_regular_layer_only() {
    let mut mouse = Mouse {
        active: 3,
        ..Default::default()
    };
    let initial = read(&mut mouse).unwrap();
    let mut new = initial;
    new.bind(1, Binding::COPY);
    assert_eq!(write(&mut mouse, initial, new), Ok(new));
    assert_eq!(
        mouse.writes[0][5..18],
        [10, 2, 12, 3, 5, 0, 2, 2, 1, 6, 0, 0, 0]
    );
    assert_eq!(mouse.sides[0][1], [1, 1, 5, 0, 0, 0, 0]);
    assert_eq!(write(&mut mouse, new, initial), Ok(initial));
}

#[test]
fn keyboard_blocks_are_lossless_for_every_supported_key_and_modifier() {
    let mut keys = 0;
    for hid in u8::MIN..=u8::MAX {
        let Some(key) = Shortcut::new(hid, 0) else {
            continue;
        };
        keys += 1;
        assert_eq!(key.hid(), hid);
        for mask in u8::MIN..=u8::MAX {
            let shortcut = key.toggle(mask);
            assert_eq!(shortcut.modifiers(), mask);
            let binding = Binding::Keyboard(shortcut);
            let data = [2, 2, mask, hid, 0, 0, 0];
            assert_eq!(binding.bytes(), data);
            assert_eq!(Binding::decode(data), Some(binding));
        }
    }
    assert_eq!(keys, 104);
    for invalid in [
        [2, 1, 0, 0x1e, 0, 0, 0], // Krótka postać tylko na płytce Naga.
        [2, 2, 1, 0, 0, 0, 0],    // Sam modyfikator.
        [2, 2, 1, 0xe2, 0, 0, 0], // Alt w polu klawisza.
        [2, 2, 0, 0x74, 0, 0, 0],
        [2, 2, 0, 0x68, 0, 1, 0],
        [0x0d, 2, 1, 0x68, 0, 0, 0], // Turbo.
    ] {
        assert_eq!(Binding::decode(invalid), None);
    }
}

#[test]
fn profile_shortcuts_cover_function_keys_and_both_modifier_sides() {
    let mut mouse = Mouse {
        active: 3,
        ..Default::default()
    };
    let initial = read(&mut mouse).unwrap();
    for (hid, mask) in [(0x68, 0x03), (0x73, 0xc0), (0x17, 0x03), (0x1e, 0)] {
        let mut draft = initial;
        let key = Shortcut::new(hid, mask).unwrap();
        draft.bind(0, Binding::Keyboard(key));
        let result = write(&mut mouse, initial, draft).unwrap();
        assert_eq!(
            mouse.writes.last().unwrap()[8..18],
            [3, 4, 0, 2, 2, mask, hid, 0, 0, 0]
        );
        assert_eq!(result.binding(0), Some(Binding::Keyboard(key)));
        assert_eq!(write(&mut mouse, result, initial), Ok(initial));
    }
}

#[test]
fn unknown_macros_and_concurrent_changes_are_preserved() {
    let mut mouse = Mouse::default();
    mouse.sides[0][0] = [3, 3, 0, 1, 2, 0, 0];
    let initial = read(&mut mouse).unwrap();
    assert!(initial.binding(0).is_none());
    let mut draft = initial;
    draft.bind(0, Binding::Back);
    assert_eq!(write(&mut mouse, initial, draft), Err(Error::Invalid));
    draft = initial;
    draft.bind(1, Binding::PASTE);
    draft.active = 3;
    assert_eq!(write(&mut mouse, initial, draft), Err(Error::Invalid));
    draft.active = 1;
    mouse.active = 3;
    assert_eq!(write(&mut mouse, initial, draft), Err(Error::Changed));
    assert!(mouse.writes.is_empty());
}

#[test]
fn stages_preserve_tokens_active_row_and_untouched_axes() {
    let mut mouse = Mouse::default();
    let initial = read(&mut mouse).unwrap();
    assert!(initial.stages.unwrap().is_active(2));
    let mut new = initial;
    new.stages.as_mut().unwrap().rows[0].dpi[0] = 1200;
    assert_eq!(write(&mut mouse, initial, new), Ok(new));
    assert_eq!(
        mouse.writes[0][5..18],
        [38, 4, 6, 1, 7, 5, 2, 4, 176, 6, 64, 0, 0]
    );
    assert_eq!(write(&mut mouse, new, initial), Ok(initial));
    for token in [2, 3] {
        new.stages.as_mut().unwrap().rows[1].token = token;
        assert_eq!(write(&mut mouse, initial, new), Err(Error::Invalid));
    }
    assert_eq!(mouse.writes.len(), 2);
    mouse.table[2] = 3;
    assert!(read(&mut mouse).unwrap().stages.is_none());
}

#[test]
fn inconsistent_inventory_and_wrong_echo_never_allow_a_write() {
    let mut mouse = Mouse::default();
    for inventory in [[5, 1, 1], [5, 1, 0], [5, 1, 6], [1, 1, 3]] {
        mouse.inventory = inventory;
        assert_eq!(read(&mut mouse), Err(Error::Invalid));
    }
    mouse.inventory = [5, 1, 3];
    for fault in [(0x8c, 8), (0x8c, 9), (0x8c, 10), (0x86, 8), (0x84, 8)] {
        mouse.fault = Some(fault);
        assert_eq!(read(&mut mouse), Err(Error::Invalid));
    }
    assert!(mouse.writes.is_empty());
}

#[test]
fn success_requires_readback_and_matching_ack_without_retries() {
    for op in [4, 6, 0x0c] {
        for ignore in [false, true] {
            let mut mouse = Mouse {
                ignore,
                fault: Some((op, 8)).filter(|_| !ignore),
                ..Default::default()
            };
            let initial = read(&mut mouse).unwrap();
            let mut draft = initial;
            match op {
                4 => draft.active = 3,
                6 => draft.stages.as_mut().unwrap().rows[0].dpi = [400, 400],
                _ => draft.bind(1, Binding::Back),
            }
            assert_eq!(write(&mut mouse, initial, draft), Err(Error::Unconfirmed));
            assert_eq!(mouse.writes.len(), 1);
        }
    }
}
