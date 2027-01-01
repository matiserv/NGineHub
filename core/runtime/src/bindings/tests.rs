use super::playback::{Player, Source};
use super::*;

const X1: Source = Source { device: 0, key: 5 };
const X2: Source = Source { device: 0, key: 6 };

fn sequence(playback: Playback) -> Macro {
    Macro {
        name: "Burst".into(),
        id: 1,
        playback,
        steps: vec![Step::Down(65), Step::Delay(35), Step::Up(65)],
    }
}

fn binding(source: u16, action: Action) -> Binding {
    Binding {
        source,
        action,
        shifted: false,
    }
}

#[test]
fn emergency_stop_is_never_mapped_and_left_click_only_on_a_mouse() {
    for k in [0, 1, 3, 7, PAUSE_KEY, 0xffff] {
        assert!(!valid_source(k));
    }
    assert!(valid_output(1) && !valid_output(PAUSE_KEY));
    for key in [5, 6, WHEEL_UP, WHEEL_DOWN, 0x70, 0xb3] {
        assert!(valid_source(key));
    }
    assert!(device_source(true, 1) && !device_source(false, 1));
    assert!(!device_source(true, PAUSE_KEY));
}

#[test]
fn something_always_stays_the_left_click() {
    let click = Action::Key(Chord {
        key: 1,
        ..Default::default()
    });
    let right = Action::Key(Chord {
        key: 2,
        ..Default::default()
    });
    let mut profile = Deck::default().profiles.remove(0);
    profile.bindings.push(binding(1, right));
    assert_eq!(profile.validate(true, true), Err(Invalid::LeftClick));
    // Obok przypisanej akcji przycisk nadal klika.
    assert!(profile.validate(true, false).is_ok());
    assert_eq!(profile.validate(false, false), Err(Invalid::Assignment));
    profile.bindings.push(binding(2, click));
    assert!(profile.validate(true, true).is_ok());
    // Druga warstwa działa tylko z przytrzymanym przyciskiem.
    profile.bindings[1].shifted = true;
    profile.bindings.push(binding(6, Action::Layer));
    assert_eq!(profile.validate(true, true), Err(Invalid::LeftClick));
    profile.bindings[0].shifted = true;
    assert!(profile.validate(true, true).is_ok());
}

#[test]
fn every_macro_has_balanced_keys_and_bounded_steps() {
    for steps in [
        vec![],
        vec![Step::Delay(0)],
        vec![Step::Tap(65), Step::Delay(60001)],
        vec![Step::Tap(PAUSE_KEY)],
        vec![Step::Tap(65); 129],
        vec![Step::Down(65)],
        vec![Step::Up(65)],
        vec![Step::Down(WHEEL_DOWN), Step::Up(WHEEL_DOWN)],
        vec![Step::Down(65), Step::Down(65), Step::Up(65)],
    ] {
        assert!(
            !Macro {
                steps,
                ..sequence(Playback::Once)
            }
            .valid()
        );
    }
    for n in [0, 101] {
        assert!(!sequence(Playback::Repeat(n)).valid());
    }
    assert!(sequence(Playback::WhileHeld).valid());
}

#[test]
fn duplicate_sources_wrong_class_dangling_macros_and_unreachable_layers_are_rejected() {
    let mut profile = Deck::default().profiles.remove(0);
    profile.bindings.push(binding(5, Action::Macro(1)));
    assert_eq!(profile.validate(true, false), Err(Invalid::Assignment));
    profile.macros.push(sequence(Playback::WhileHeld));
    assert!(profile.validate(true, false).is_ok());
    assert!(profile.validate(false, false).is_err());
    profile.bindings.push(binding(5, Action::Layer));
    assert!(profile.validate(true, false).is_err());
    profile.bindings.pop();
    profile.bindings[0].shifted = true;
    assert_eq!(profile.validate(true, false), Err(Invalid::Layer));
    profile.bindings.push(binding(6, Action::Layer));
    assert!(profile.validate(true, false).is_ok());
    profile.bindings[0].source = WHEEL_UP;
    assert!(profile.validate(true, false).is_err());
    profile.bindings[0].action = Action::Disabled;
    assert_eq!(profile.validate(true, false), Err(Invalid::Block));
    assert!(profile.validate(true, true).is_ok());
}

#[test]
fn app_profiles_use_the_executable_and_fall_back_to_the_selected_profile() {
    let mut deck = Deck::default();
    let name = deck.unique_name(&deck.profiles[0].name);
    deck.profiles.push(Profile {
        name,
        app: "Match.exe".into(),
        ..Default::default()
    });
    assert_eq!(deck.automatic("MATCH.EXE"), 1);
    assert_eq!(deck.automatic("rematch.exe"), 0);
    assert_eq!(deck.automatic(""), 0);
    assert!(deck.validate(false).is_ok());
    deck.profiles[0].app = "match.exe".into();
    assert_eq!(deck.validate(false), Err(Invalid::App));
    deck.profiles[0].app = "../match.exe".into();
    assert_eq!(deck.validate(false), Err(Invalid::App));
}

#[test]
fn two_shortcuts_share_modifiers_and_release_in_reverse_order() {
    let mut p = Player::default();
    let chord = |key| {
        Action::Key(Chord {
            ctrl: true,
            key,
            ..Default::default()
        })
    };
    p.key(X1, chord(65), true);
    p.key(X2, chord(66), true);
    p.key(X1, chord(65), false);
    p.reset(0);
    assert_eq!(
        p.events().collect::<Vec<_>>(),
        [
            (0xa2, true),
            (65, true),
            (66, true),
            (65, false),
            (66, false),
            (0xa2, false)
        ]
    );
}

#[test]
fn release_cancels_only_while_held_and_cleans_up_held_keys() {
    let mut p = Player::default();
    p.start(X1, &sequence(Playback::WhileHeld), 100);
    p.key(X1, Action::Macro(1), false);
    assert_eq!(p.deadline(), None);
    assert_eq!(p.events().collect::<Vec<_>>(), [(65, true), (65, false)]);
    p.start(X1, &sequence(Playback::Once), 105);
    p.key(X1, Action::Macro(1), false);
    assert_eq!(p.deadline(), Some(140));
    p.reset(0);
    assert_eq!(p.events().collect::<Vec<_>>(), [(65, true), (65, false)]);
}

#[test]
fn toggling_twice_stops_immediately_and_repeats_are_exact() {
    let mut p = Player::default();
    let toggle = sequence(Playback::Toggle);
    p.start(X1, &toggle, 0);
    p.start(X1, &toggle, 1);
    assert_eq!(p.deadline(), None);
    assert_eq!(p.events().collect::<Vec<_>>(), [(65, true), (65, false)]);
    p.start(X2, &sequence(Playback::Repeat(2)), 10);
    for now in [44, 45, 46, 61, 95, 96, 200] {
        p.advance(now);
    }
    assert_eq!(p.deadline(), None);
    assert_eq!(
        p.events().collect::<Vec<_>>(),
        [(65, true), (65, false), (65, true), (65, false)]
    );
}

#[test]
fn held_and_toggle_keys_can_coexist_but_a_toggle_always_has_a_way_back() {
    let mut p = Deck::default().profiles.remove(0);
    p.bindings = vec![
        binding(4, Action::Layer),
        binding(5, Action::ToggleLayer),
        Binding {
            shifted: true,
            ..binding(6, Action::Stop)
        },
    ];
    assert!(p.validate(true, true).is_ok());
    p.bindings[2].source = 5;
    assert_eq!(p.validate(true, true), Err(Invalid::Layer));
    p.bindings[2].source = 1;
    assert_eq!(p.validate(true, true), Err(Invalid::LeftClick));
    assert!(p.validate(true, false).is_ok());
    p.bindings[2].source = 6;
    p.bindings[1].source = WHEEL_UP;
    assert_eq!(p.validate(true, false), Err(Invalid::Layer));
}

#[test]
fn gesture_resolves_only_one_unambiguous_direction_above_threshold() {
    let mut g = Gesture::default();
    for (dx, dy, vk) in [
        (0, -120, 0x26),
        (120, 10, 0x27),
        (-1, 120, 0x28),
        (-120, 0, 0x25),
    ] {
        assert_eq!(g.resolve(dx, dy).unwrap().key, vk);
    }
    assert!(g.resolve(119, 0).is_none());
    assert!(g.resolve(200, 200).is_none());
    assert!(g.resolve(i32::MIN, i32::MAX).is_none());
    g.outputs[3] = None;
    assert!(g.resolve(-1000, 0).is_none());
    assert_eq!(g.resolve(0, i32::MIN).unwrap().key, 0x26);
}

#[test]
fn gesture_and_dpi_need_a_holdable_source_on_an_identified_mouse() {
    for action in [Action::Gesture(Gesture::default()), Action::DpiShift(800)] {
        let mut p = Deck::default().profiles.remove(0);
        p.bindings.push(binding(5, action));
        assert!(p.validate(true, false).is_ok());
        assert_eq!(p.validate(true, true), Err(Invalid::PhysicalMouse));
        assert!(p.validate_portable(true).is_ok());
        p.bindings[0].source = WHEEL_DOWN;
        assert_eq!(p.validate(true, false), Err(Invalid::PhysicalMouse));
        p.bindings[0].source = 0x7c; // F13 on the mouse side panel.
        assert_eq!(p.validate(false, false), Err(Invalid::PhysicalMouse));
        assert!(p.validate(true, true).is_ok());
    }
}

#[test]
fn reject_invalid_dpi_and_gesture_presets_and_keep_v1_layer_names() {
    let mut p = Deck::default().profiles.remove(0);
    let mut reserved = Gesture::default();
    reserved.outputs[0].as_mut().unwrap().key = PAUSE_KEY;
    for action in [
        Action::DpiShift(0),
        Action::Gesture(reserved),
        Action::Gesture(Gesture {
            distance: 0,
            ..Default::default()
        }),
        Action::Gesture(Gesture {
            outputs: [None; 4],
            ..Default::default()
        }),
    ] {
        p.bindings = vec![binding(5, action)];
        assert_eq!(p.validate(true, false), Err(Invalid::Assignment));
    }
    assert_eq!(serde_json::to_string(&Action::Layer).unwrap(), r#""layer""#);
    p.bindings = vec![
        binding(4, Action::ToggleLayer),
        binding(5, Action::Gesture(Gesture::default())),
        binding(6, Action::DpiShift(800)),
    ];
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("profile.json");
    let device = Device {
        mouse: true,
        instance: "test".into(),
        provider: "test".into(),
    };
    device.export(&path, &p).unwrap();
    assert_eq!(device.import(&path).unwrap(), p);
}
