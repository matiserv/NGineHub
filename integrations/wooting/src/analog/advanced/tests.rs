use super::super::{Profile, Wire, matrix, write};
use super::*;
use ngine_core::device::{Origin, Profiles, Storage, Stroke, Value, switches::Review};
use std::time::Duration;

#[derive(Default)]
struct Board {
    version: Option<[u8; 3]>,
    active: u8,
    namespace: u8,
    live: Bank,
    staged: Vec<Message>,
    waiting: Option<Vec<u8>>,
    commands: Vec<[u8; 8]>,
    outputs: Vec<Vec<u8>>,
    ignore: bool,
    swap: bool,
    truncate: bool,
}

impl Port for Board {
    fn wire(&self) -> Wire {
        Wire::Numbered
    }
    fn command(&mut self, report: &[u8; 8]) -> Result<(), Error> {
        self.commands.push(*report);
        assert_eq!(&report[..3], &[1, 0xd1, 0xda]);
        let version = self.version.unwrap_or([2, 13, 0]);
        let scale = Scale::for_firmware(version);
        let payload = match report[3] {
            1 => version.to_vec(),
            11 => vec![self.active, self.namespace],
            0x27 => {
                let mut values = Message::default();
                values.add(1, scale.raw(120)?);
                values.add(4, scale.raw(20)?);
                let mut message = Message::default();
                message.append(1, &values);
                message.bytes()
            }
            0x31 | 0x33 | 0x3d => vec![],
            0x34 => {
                let start = usize::from(report[6]);
                assert_eq!(report[5], 0);
                assert_eq!(report[7], 0);
                let mut message = self.live.header.clone();
                for item in self.live.items.iter().skip(start).take(CHUNK) {
                    message.append(1, item);
                }
                message.add(2, start as u32);
                message.add(3, self.live.items.len() as u32 + u32::from(self.truncate));
                message.bytes()
            }
            0x35 => {
                assert_eq!(&report[4..], &[self.active, 0, 0, 0]);
                if !self.ignore {
                    self.live.items = std::mem::take(&mut self.staged);
                }
                vec![]
            }
            _ => panic!("unexpected Feature command"),
        };
        let mut reply = vec![1, 0xd1, 0xda, report[3], 0x88];
        reply.extend((payload.len() as u16).to_le_bytes());
        reply.extend(payload);
        self.waiting = Some(reply);
        Ok(())
    }
    fn receive(&mut self, _: Duration) -> Result<Option<Vec<u8>>, Error> {
        Ok(self.waiting.take())
    }
    fn colours(&mut self, report: &[u8]) -> Result<(), Error> {
        assert_eq!(&report[1..5], &[0xd1, 0xda, 0x18, 0]);
        let len = usize::from(u16::from_le_bytes([report[5], report[6]]));
        let page = Message::parse(&report[7..7 + len])?;
        if len == 0 || page.number(2)? == Some(0) {
            self.staged.clear()
        }
        self.staged.extend(page.children(1)?);
        self.outputs.push(report.to_vec());
        if self.swap {
            self.active += 1;
        }
        Ok(())
    }
    fn pause(&mut self, _: Duration) {}
}

fn read(board: &mut Board) -> Settings {
    let slot = board.active;
    let profile = Profile::read(board, 0x1320, slot).unwrap();
    let mut settings = Settings::new(Storage::Device, Origin::Device);
    settings.profiles = Some(Profiles {
        active: slot + 1,
        count: 4,
    });
    profile.describe(settings)
}

fn change(saved: &Settings, mut draft: Settings, setting: Setting, value: Value) -> Settings {
    assert!(draft.set(setting, value));
    reshape(saved, setting, draft)
}

fn field(id: u16, f: Magnetic) -> Setting {
    Setting::Magnetic(id, f)
}
fn role(saved: &Settings, draft: Settings, id: u16, kind: u16) -> Settings {
    change(saved, draft, function(id), Value::Number(kind.into()))
}

fn opaque(cell: u32, layer: u32) -> Message {
    let mut extra = Message::default();
    extra.add(1, 119);
    let mut item = Message::default();
    item.append(3, &extra);
    item.add(8, cell);
    item.add(9, layer);
    item.add(16, 1234);
    item
}

#[test]
fn socd_and_dks_round_trip_on_nonzero_bank_preserving_other_layers() {
    let mut board = Board {
        active: 2,
        ..Default::default()
    };
    board.live.items.push(opaque(0x61, 1));
    board.live.items.push(opaque(0x44, 0));
    board.live.header.add(13, 913);
    let saved = read(&mut board);
    assert_eq!(saved.number(function(21)), None);
    let mut draft = role(&saved, saved.clone(), 4, SOCD);
    assert_eq!(draft.number(field(4, Magnetic::SocdPartner)), Some(7));
    assert!(draft.set(field(4, Magnetic::SocdBottom), Value::Toggle(true)));
    draft = role(&saved, draft, 26, DKS);
    assert!(draft.set(field(26, Magnetic::Dks(2, Stroke::Key)), Value::Number(225)));
    assert!(draft.set(
        field(26, Magnetic::Dks(2, Stroke::Moment)),
        Value::Number(0x7c)
    ));
    assert!(draft.set(field(26, Magnetic::DksFull), Value::Number(310)));
    write(&mut board, 0x1320, &saved, &draft).unwrap();
    assert_eq!(board.live.header.number(13), Ok(Some(913)));
    assert_eq!(board.live.items[..2], [opaque(0x61, 1), opaque(0x44, 0)]);
    let socd = &board.live.items[2];
    assert_eq!(position(socd), Ok((0x61, 0)));
    let data = socd.child(5).unwrap().unwrap();
    assert_eq!(data.number(1), Ok(Some(0x63)));
    assert_eq!(data.number(2), Ok(Some(4)));
    assert_eq!(data.number(3), Ok(Some(1)));
    let data = board.live.items[3].child(1).unwrap().unwrap();
    assert_eq!(data.octets(1), Ok([23, 100, 255, 255]));
    assert_eq!(data.octets(2), Ok([1, 4, 0, 10]));
    let live = read(&mut board).confirm(&saved, &draft).unwrap();
    for mode in 0..=4 {
        let saved = read(&mut board);
        let mut next = saved.clone();
        assert!(next.set(field(4, Magnetic::Socd), Value::Number(mode)));
        write(&mut board, 0x1320, &saved, &next).unwrap();
        read(&mut board).confirm(&saved, &next).unwrap();
    }
    let next = role(&live, live.clone(), 4, NONE);
    write(&mut board, 0x1320, &live, &next).unwrap();
    assert_eq!(board.live.items.len(), 3);
    assert_eq!(read(&mut board).number(function(4)), Some(0));
}

#[test]
fn multi_page_reads_and_writes_never_lose_the_tail() {
    let mut board = Board::default();
    let keys = matrix(0x1320).unwrap();
    for &cell in keys.values().take(17) {
        board.live.items.push(opaque(cell, 1));
    }
    let saved = read(&mut board);
    let draft = role(&saved, saved.clone(), 4, SOCD);
    write(&mut board, 0x1320, &saved, &draft).unwrap();
    assert_eq!(board.outputs.len(), 2);
    assert_eq!(board.live.items.len(), 18);
    assert!(board.commands.contains(&[1, 0xd1, 0xda, 0x34, 0, 0, 10, 0]));
    assert_eq!(board.commands.iter().filter(|c| c[3] == 0x35).count(), 1);
    board.truncate = true;
    assert!(Bank::read(&mut board, 0).is_err());
    assert_eq!(read(&mut board).number(function(4)), None);
}

#[test]
fn collisions_and_capacity_fail_before_first_packet() {
    let mut board = Board::default();
    let saved = read(&mut board);
    let pair = role(&saved, saved.clone(), 4, SOCD);
    let conflict = role(&saved, pair, 7, DKS);
    assert_eq!(
        Review::changed(&saved, &conflict).unwrap().overlaps,
        [[4, 7]]
    );
    assert!(write(&mut board, 0x1320, &saved, &conflict).is_err());
    let keys = matrix(0x1320).unwrap();
    board.live.items = keys
        .values()
        .take(CAPACITY)
        .map(|&cell| opaque(cell, 1))
        .collect();
    let saved = read(&mut board);
    let next = role(&saved, saved.clone(), 4, DKS);
    assert_eq!(write(&mut board, 0x1320, &saved, &next), Err(Error::NoRoom));
    assert!(board.outputs.is_empty());
}

#[test]
fn no_commit_to_another_bank_or_linked_profile_and_ignored_writes_are_reported() {
    let mut board = Board::default();
    let saved = read(&mut board);
    let next = role(&saved, saved.clone(), 4, SOCD);
    board.namespace = 1;
    assert_eq!(
        write(&mut board, 0x1320, &saved, &next),
        Err(Error::ChangedMeanwhile)
    );
    assert!(board.outputs.is_empty());
    board.namespace = 0;
    board.swap = true;
    assert_eq!(
        write(&mut board, 0x1320, &saved, &next),
        Err(Error::ChangedMeanwhile)
    );
    assert!(!board.commands.iter().any(|c| c[3] == 0x35));
    board.active = 0;
    board.swap = false;
    board.ignore = true;
    assert_eq!(
        write(&mut board, 0x1320, &saved, &next),
        Err(Error::NotConfirmed)
    );
}

#[test]
fn custom_partner_change_covers_both_ends_and_empty_table_is_explicit() {
    let mut board = Board::default();
    let saved = read(&mut board);
    let pair = role(&saved, saved.clone(), 4, SOCD);
    write(&mut board, 0x1320, &saved, &pair).unwrap();
    let saved = read(&mut board);
    let moved = change(
        &saved,
        saved.clone(),
        field(4, Magnetic::SocdPartner),
        Value::Number(26),
    );
    assert_eq!(
        Review::changed(&saved, &moved).unwrap().keys,
        BTreeSet::from([4, 7, 26])
    );
    write(&mut board, 0x1320, &saved, &moved).unwrap();
    let live = read(&mut board);
    let cleared = role(&live, live.clone(), 4, NONE);
    write(&mut board, 0x1320, &live, &cleared).unwrap();
    assert_eq!(&board.outputs.last().unwrap()[5..7], &[0, 0]);
    assert!(board.live.items.is_empty());
}

#[test]
fn empty_actions_and_unreachable_second_threshold_stay_in_the_editor() {
    let saved = read(&mut Board::default());
    let mut next = role(&saved, saved.clone(), 4, DKS);
    for (field_, value) in [
        (Magnetic::Dks(1, Stroke::Key), 0),
        (Magnetic::Actuation, 395),
    ] {
        let invalid = change(&saved, next.clone(), field(4, field_), Value::Number(value));
        let review = Review::changed(&saved, &invalid).unwrap();
        assert!(review.blocked());
        assert_eq!(review.invalid_dks, [4]);
    }
    next = change(
        &saved,
        next,
        field(4, Magnetic::Actuation),
        Value::Number(380),
    );
    assert_eq!(next.number(field(4, Magnetic::DksFull)), Some(385));
    assert!(!Review::changed(&saved, &next).unwrap().blocked());
}

#[test]
fn firmware_controls_the_available_features_and_secondary_depth_format() {
    for (version, dks, depth, pair) in [
        ([2, 4, 9], false, false, false),
        ([2, 5, 0], true, false, false),
        ([2, 9, 0], true, true, false),
        ([2, 9, 1], true, true, true),
        ([2, 12, 1], true, true, true),
        ([2, 13, 0], true, true, true),
    ] {
        let mut board = Board {
            version: Some(version),
            ..Default::default()
        };
        let saved = read(&mut board);
        assert_eq!(saved.input(function(4)).is_some(), dks);
        assert_eq!(
            saved.clone().set(function(4), Value::Number(SOCD.into())),
            pair
        );
        assert_eq!(board.commands.iter().any(|r| r[3] == 0x34), dks);
        if !dks {
            continue;
        }
        let draft = role(&saved, saved.clone(), 4, DKS);
        assert_eq!(draft.number(field(4, Magnetic::DksFull)).is_some(), depth);
        write(&mut board, 0x1320, &saved, &draft).unwrap();
        let body = board.live.items[0].child(1).unwrap().unwrap();
        let expected = if version >= [2, 13, 0] { 31129 } else { 230 };
        assert_eq!(body.number(3), Ok(depth.then_some(expected)));
        read(&mut board).confirm(&saved, &draft).unwrap();
    }
}

fn preset(address: u32, keys: [u8; 4]) -> Message {
    let mut body = Message::default();
    body.set_octets(1, &keys);
    // DOWN/UP, HOLD/DOWN, HOLD/UP and UP/UP. Idle outputs use UP.
    body.set_octets(2, &[0xa9, 0xa4, 0xa8, 0xaa]);
    body.add(3, 30017);
    body.add(11, 51);
    let mut item = Message::default();
    item.append(1, &body);
    item.add(8, address);
    item.add(9, 0);
    item.add(12, 711);
    item
}

#[test]
fn rebinding_preserves_unknown_entries_and_extensions_and_exact_raw_depth_and_motion() {
    let mut board = Board::default();
    let opaque = preset(0x63, [244, 100, 255, 255]);
    board.live.items = vec![preset(0x61, [1, 100, 255, 255]), opaque.clone()];
    let saved = read(&mut board);
    assert!(saved.input(function(7)).is_none());
    assert_eq!(
        saved.number(field(4, Magnetic::Dks(2, Stroke::Moment))),
        Some(0x1c)
    );
    let draft = change(
        &saved,
        saved.clone(),
        field(4, Magnetic::Dks(1, Stroke::Key)),
        Value::Number(26),
    );
    write(&mut board, 0x1320, &saved, &draft).unwrap();
    assert_eq!(
        board.live.items,
        [preset(0x61, [23, 100, 255, 255]), opaque]
    );
    read(&mut board).confirm(&saved, &draft).unwrap();
    let saved = read(&mut board);
    let mut next = saved.clone();
    assert!(next.set(Setting::ActuationPoint, Value::Number(390)));
    let count = board.outputs.len();
    assert_eq!(
        write(&mut board, 0x1320, &saved, &next),
        Err(Error::Unavailable)
    );
    assert_eq!(board.outputs.len(), count);
}

#[test]
fn both_directions_and_release_orders_of_custom_pair() {
    use ngine_core::device::switches::custom_sequence;
    for reverse in [false, true] {
        let (first, last) = if reverse { (44, 26) } else { (26, 44) };
        let expected = [vec![first, last], vec![], vec![26], vec![44], vec![last]];
        for (mode, pressed) in expected.into_iter().enumerate() {
            for release_last in [false, true] {
                let states = custom_sequence([26, 44], mode as u32, reverse, release_last).unwrap();
                assert_eq!(states[0], [first]);
                assert_eq!(states[1], pressed);
                assert_eq!(states[2], [if release_last { first } else { last }]);
                assert!(states[3].is_empty());
            }
        }
    }
}
