use super::super::buttons::{Layout, Shortcut};
use super::*;

const KEY: u32 = 0x100;

fn button(button: MouseButton, action: u32) -> (Setting, Value) {
    (Setting::Button(button), Value::Number(action))
}

fn held(button: MouseButton, mask: u32) -> (Setting, Value) {
    (Setting::ButtonModifiers(button), Value::Number(mask))
}

/// Wszystkie przyciski, które panel pokazuje dla modelu.
fn offered(settings: &Settings) -> Vec<MouseButton> {
    let topics = settings.topics();
    let controls = topics.iter().flat_map(|(_, controls)| controls);
    controls
        .filter_map(|(setting, _)| match setting {
            Setting::Button(button) => Some(*button),
            _ => None,
        })
        .collect()
}

#[test]
fn only_documented_slots_are_ever_written() {
    for (pid, count) in [
        (0x00aa, 7),
        (0x00ab, 7),
        (0x00b9, 5),
        (0x00cb, 1),
        (0x00a7, 5),
        (0x00a8, 5),
        (0x00b4, 15),
        (0x00b8, 3),
        (0x00e8, 23),
    ] {
        let mut device = Virtual::for_model(pid);
        let before = open(&mut device, pid);
        let buttons = offered(&before);
        assert_eq!(buttons.len(), count);
        for place in buttons {
            save(&mut device, pid, &before, &[button(place, KEY | 0x73)]).unwrap();
            let sent = body(device.writes.last().unwrap());
            assert!(!matches!(sent[4], 1 | 2 | 0x0e | 0x6a), "{:02X}", sent[4]);
            assert_eq!(sent[5..], [0, 2, 2, 0, 0x73, 0, 0, 0]);
            device.buttons.clear();
        }
    }
    for pid in [0x00e7, 0x0099, 0x0084] {
        assert_eq!(Layout::for_pid(pid), None);
    }
}

#[test]
fn a_key_with_modifiers_is_written_as_one_block() {
    let mut device = Virtual {
        active_profile: 3,
        ..Default::default()
    };
    let before = open(&mut device, 0x00ab);
    let copy = [
        button(MouseButton::Forward, KEY | 0x06),
        held(MouseButton::Forward, 1),
    ];
    let saved = save(&mut device, 0x00ab, &before, &copy).unwrap();
    assert_eq!(device.writes.len(), 1);
    assert_eq!(
        body(&device.writes[0]),
        [10, 2, 12, 3, 5, 0, 2, 2, 1, 6, 0, 0, 0]
    );
    let back = [button(MouseButton::Forward, 2)];
    let restored = save(&mut device, 0x00ab, &saved, &back).unwrap();
    let modifiers = Setting::ButtonModifiers(MouseButton::Forward);
    assert_eq!(restored.number(modifiers), None);
    assert_eq!(restored, before);
}

#[test]
fn unusual_modifiers_from_the_mouse_are_preserved() {
    let mut device = Virtual::default();
    device
        .buttons
        .insert((1, 0x04), [2, 2, 0xc0, 0x73, 0, 0, 0]);
    let before = open(&mut device, 0x00ab);
    assert_eq!(
        before.number(Setting::ButtonModifiers(MouseButton::Back)),
        Some(0xc0)
    );
    let other_key = [button(MouseButton::Back, KEY | 0x68)];
    save(&mut device, 0x00ab, &before, &other_key).unwrap();
    assert_eq!(device.buttons[&(1, 0x04)], [2, 2, 0xc0, 0x68, 0, 0, 0]);
}

#[test]
fn macros_and_unknown_blocks_cannot_be_replaced() {
    for block in [
        [3, 3, 0, 1, 2, 0, 0],
        [2, 2, 1, 0, 0, 0, 0],
        [2, 2, 1, 0xe2, 0, 0, 0],
        [2, 2, 0, 0x74, 0, 0, 0],
        [2, 2, 0, 0x68, 0, 1, 0],
        [0x0d, 2, 1, 0x68, 0, 0, 0],
        [2, 1, 0, 0x1e, 0, 0, 0],
    ] {
        let mut device = Virtual::default();
        device.buttons.insert((1, 0x04), block);
        let before = open(&mut device, 0x00ab);
        let mut draft = before.clone();
        let locked = Setting::Button(MouseButton::Back);
        for action in [0, 1, 2, KEY | 4] {
            assert!(!draft.set(locked, Value::Number(action)));
        }
        let other = [button(MouseButton::Forward, 1)];
        save(&mut device, 0x00ab, &before, &other).unwrap();
        assert_eq!(device.buttons[&(1, 0x04)], block);
    }
}

#[test]
fn factory_functions_can_be_restored_byte_for_byte() {
    for (pid, slot, place, factory) in [
        (
            0x00ab,
            0x0f,
            MouseButton::Sniper,
            [6, 5, 5, 1, 0x90, 1, 0x90],
        ),
        (
            0x00cb,
            0x0f,
            MouseButton::Sniper,
            [6, 1, 5, 1, 0x90, 1, 0x90],
        ),
        (
            0x00ab,
            0x34,
            MouseButton::TiltLeft,
            [14, 3, 0x68, 0, 20, 0, 0],
        ),
        (
            0x00a8,
            0x34,
            MouseButton::TiltLeft,
            [14, 1, 0x68, 0, 20, 0, 0],
        ),
    ] {
        let mut device = Virtual::default();
        device.buttons.insert((1, slot), factory);
        let before = open(&mut device, pid);
        assert_eq!(before.number(Setting::Button(place)), Some(0));
        let key = [button(place, KEY | 0x68)];
        let saved = save(&mut device, pid, &before, &key).unwrap();
        save(&mut device, pid, &saved, &[button(place, 0)]).unwrap();
        assert_eq!(device.buttons[&(1, slot)], factory);
    }
}

#[test]
fn naga_buttons_need_the_first_profile() {
    let mut device = Virtual {
        active_profile: 3,
        ..Default::default()
    };
    assert!(offered(&open(&mut device, 0x00e8)).is_empty());
    device.active_profile = 1;
    assert_eq!(offered(&open(&mut device, 0x00e8)).len(), 23);
}

#[test]
fn every_offered_key_has_a_name() {
    assert_eq!(Shortcut::keys().count(), 104);
    for key in Shortcut::keys() {
        assert_ne!(ngine_core::device::key_name(key), "?", "{key:02X}");
    }
}

#[test]
fn switching_to_an_empty_profile_sends_nothing() {
    let mut device = Virtual::default();
    device.buttons.insert((3, 0x04), [1, 1, 3, 0, 0, 0, 0]);
    let profiles = open(&mut device, 0x00aa).profiles.unwrap();
    assert_eq!((profiles.active, profiles.count), (1, 3));
    for empty in [0, 2, 4, 5, 6] {
        assert_eq!(
            select_profile(&mut device, model(0x00aa), empty),
            Err(Error::EmptyProfile)
        );
    }
    assert!(device.writes.is_empty());
    let third = select_profile(&mut device, model(0x00aa), 3).unwrap();
    assert_eq!(body(&device.writes[0]), [1, 5, 4, 3]);
    assert_eq!(third.profiles.unwrap().active, 3);
    assert_eq!(third.number(Setting::Button(MouseButton::Back)), Some(1));
}

#[test]
fn profile_changed_with_the_mouse_button_blocks_the_save() {
    let mut device = Virtual::default();
    let before = open(&mut device, 0x00aa);
    device.active_profile = 3;
    let change = [button(MouseButton::Back, 1)];
    assert_eq!(
        save(&mut device, 0x00aa, &before, &change),
        Err(Error::ChangedMeanwhile)
    );
    assert!(device.writes.is_empty());
}

#[test]
fn inconsistent_profile_list_is_rejected() {
    for assigned in [vec![1, 1], vec![1, 0], vec![1, 6], vec![3], vec![]] {
        let mut device = Virtual {
            assigned,
            ..Default::default()
        };
        assert_eq!(
            read(&mut device, model(0x00aa)),
            Err(Error::UnexpectedReply)
        );
    }
}
