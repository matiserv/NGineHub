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
