use super::view::{Target, elements};
use ngine_core::{
    device::{LightZone, MouseButton, Setting},
    layout::Element,
};

use crate::stage::{Side, zone_place};

#[test]
fn mice_and_pads_keep_response_next_to_what_it_changes() {
    use super::{DeviceKind, Range, Topic};
    for range in [Range::All, Range::WithoutEqualiser] {
        assert_eq!(
            range.tab_topic(DeviceKind::Mouse, Topic::Response),
            Topic::Sensitivity
        );
        assert_eq!(
            range.tab_topic(DeviceKind::Mouse, Topic::Sensitivity),
            Topic::Sensitivity
        );
        assert_eq!(
            range.tab_topic(DeviceKind::Mouse, Topic::Buttons),
            Topic::Buttons
        );
        assert_eq!(
            range.tab_topic(DeviceKind::Gamepad, Topic::Response),
            Topic::Sticks
        );
        assert_eq!(
            range.tab_topic(DeviceKind::Keyboard, Topic::Response),
            Topic::Response
        );
    }
    let response = Range::Only(Topic::Response);
    assert_eq!(
        response.tab_topic(DeviceKind::Mouse, Topic::Response),
        Topic::Response
    );
}

#[test]
fn a_button_and_its_modifiers_share_one_place_on_the_drawing() {
    let button = MouseButton::Back;
    let own = Target::of(Element::Mouse, Setting::Button(button));
    assert_eq!(own, Some(Target::Button(button)));
    assert_eq!(
        own,
        Target::of(Element::Mouse, Setting::ButtonModifiers(button))
    );
    // Poza myszą nie wiemy, gdzie jest przycisk, więc trafia na zwykłą listę.
    assert_eq!(Target::of(Element::Wheel, Setting::Button(button)), None);
}

#[test]
fn every_named_zone_lies_on_every_drawing() {
    for element in elements() {
        for zone in [
            LightZone::Logo,
            LightZone::Wheel,
            LightZone::Top,
            LightZone::Middle,
            LightZone::Bottom,
            LightZone::Left,
            LightZone::Right,
        ] {
            let place = zone_place(element, zone, 0);
            assert!((0. ..=1.).contains(&place.x) && (0. ..=1.).contains(&place.y));
            assert_ne!(place.side, Side::Inside);
        }
    }
}

#[test]
fn the_journal_names_old_and_new_values_of_a_save() {
    use super::{Origin, Settings, Value, changes};
    use ngine_core::device::{Input, Storage};
    let keys = |code: u32| {
        let new = Settings::new(Storage::Device, Origin::Device);
        (1..=20).fold(
            new.with(Setting::GameMode, Input::Toggle(false)),
            |all, n| {
                all.with(
                    Setting::Colour(n),
                    Input::Colour(ngine_core::config::Rgb(code as u8, 0, 0)),
                )
            },
        )
    };
    let before = keys(1);
    let mut after = before.clone();
    assert_eq!(changes(&before, &after), "");
    after.set(Setting::GameMode, Value::Toggle(true));
    assert_eq!(
        changes(&before, &after),
        "GameMode Toggle(false) -> Toggle(true)"
    );
    assert!(changes(&before, &keys(2)).ends_with(", 8 more"));
    // Dziennik nie zdradza, co użytkownik przypisał do klawiszy.
    let key = |code| {
        let new = Settings::new(Storage::Device, Origin::Device);
        new.with(
            Setting::Key(4),
            Input::range(code, 0..=255, 1, ngine_core::device::Unit::Level),
        )
    };
    assert_eq!(changes(&key(65), &key(66)), "Key(4) hidden -> hidden");
}

#[test]
fn the_journal_tells_a_restore_from_a_save() {
    use super::{Error, Task};
    use std::time::Duration;
    let took = Duration::from_millis(30);
    Task::Restore.note("restore-test", None, took);
    Task::Restore.note("restore-test", Some(Error::NotConfirmed), took);
    let events = ngine_core::trace::snapshot("test").events;
    let own = events.iter().filter(|e| e.text.contains("restore-test"));
    let own: Vec<_> = own.map(|e| (e.text.as_str(), e.is_error)).collect();
    assert_eq!(
        own,
        [
            ("restore-test restore ok in 30 ms", false),
            (
                "restore-test restore failed in 30 ms with NotConfirmed",
                true
            ),
        ]
    );
}

#[test]
fn an_unsaved_draft_blocks_recovery_in_session_and_after_reconnect() {
    use super::{Draft, Origin, Rescue, Settings};
    use ngine_core::device::{Input, Storage, Value};
    let before = Settings::new(Storage::Device, Origin::Device)
        .with(Setting::GameMode, Input::Toggle(false))
        .with(Setting::MotionSync, Input::Toggle(false));
    let mut after = before.clone();
    assert!(after.set(Setting::GameMode, Value::Toggle(true)));
    let rescue = Rescue::new("Test", &before, &after, None).unwrap();
    let mut draft = Draft {
        stored: std::rc::Rc::new(before.clone()),
        edited: std::rc::Rc::new(before),
        outcome: None,
        restored: None,
        guessed: false,
    };
    assert!(draft.accepts_restore("Test", &rescue));
    assert!(std::rc::Rc::make_mut(&mut draft.edited).set(Setting::MotionSync, Value::Toggle(true)));
    assert!(!draft.accepts_restore("Test", &rescue));
    assert!(!draft.accepts_restore("Test", &rescue.returned()));
    assert_eq!(draft.edited.is_on(Setting::MotionSync), Some(true));
}

#[test]
fn an_unfinished_save_waits_for_the_device_to_come_back() {
    use super::{Origin, Place, Rescue, Settings, absent};
    use ngine_core::device::{Input, Storage};
    let settings = |on| {
        let new = Settings::new(Storage::Device, Origin::Device);
        new.with(Setting::GameMode, Input::Toggle(on))
    };
    let rescue = Rescue::new("Test", &settings(false), &settings(true), None);
    assert!(rescue.is_some());
    let place = |key: &str, rescue| Place {
        key: key.into(),
        tab: None,
        picked: None,
        rescue,
    };
    let places = vec![place("mouse", rescue.clone()), place("headset", None)];
    let keyboard = ["keyboard".to_owned()];
    let away = absent(places, &keyboard);
    let kept: Vec<_> = away.iter().map(|p| (p.key.as_str(), &p.rescue)).collect();
    assert_eq!(kept, [("mouse", &rescue)]);
    // Po podłączeniu ofertę przejmuje strona urządzenia.
    assert!(absent(away, &["mouse".to_owned()]).is_empty());
}
