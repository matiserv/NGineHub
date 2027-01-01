//! Testy bez uruchamiania usługi, rejestracji Windows i wysyłania wejścia.
use super::*;
use crate::bindings::{Binding, Chord, Macro, Playback, Profile, Step, WHEEL_UP};

const TARGET: Focus = Some((11, 1200));

fn key(vk: u16) -> Action {
    Action::Key(Chord {
        key: vk,
        ..Default::default()
    })
}

fn bind(source: u16, action: Action) -> Binding {
    Binding {
        source,
        shifted: false,
        action,
    }
}

fn deck(bindings: Vec<Binding>) -> Deck {
    Deck {
        enabled: true,
        replace: false,
        selected: 0,
        profiles: vec![Profile {
            name: "Base".into(),
            bindings,
            ..Default::default()
        }],
    }
}

fn router(decks: Vec<Deck>, capacity: usize) -> (Router, Receiver<Event>) {
    let (tx, rx) = sync_channel(capacity);
    let mut targets = Vec::new();
    for (index, deck) in decks.into_iter().enumerate() {
        let device = Device {
            provider: "test".into(),
            instance: format!("mouse-{index}"),
            mouse: true,
        };
        targets.push((device, deck));
    }
    let router = Router::new(Arc::new(targets), tx);
    router.focus(TARGET, "", &rx);
    (router, rx)
}

fn drain(router: &Router, rx: &Receiver<Event>, player: &mut Player) -> Vec<(u16, bool)> {
    for event in rx.try_iter() {
        play(event, &router.targets, player, 0);
    }
    player.events().collect()
}

#[test]
fn osd_uses_live_profile_selection_per_device() {
    let mut first = deck(vec![bind(4, Action::NextProfile)]);
    first.profiles.push(Profile {
        app: "orbit.exe".into(),
        name: "Aim".into(),
        ..Default::default()
    });
    let (router, rx) = router(vec![first.clone(), first], 8);
    let names = || worker::profiles(&router);
    assert_eq!(names()[0], ("test #1".into(), "Base".into()));
    assert!(router.dispatch(1, 4, true, TARGET));
    assert_eq!(names()[0].1, "Base");
    assert_eq!(names()[1], ("test #2".into(), "Aim".into()));
    router.focus(TARGET, "Orbit.exe", &rx);
    assert!(names().iter().all(|(_, name)| name == "Aim"));
    router.focus(TARGET, "another.exe", &rx);
    assert!(names().iter().all(|(_, name)| name == "Base"));
}

#[test]
fn layer_release_does_not_change_an_already_held_action() {
    let deck = deck(vec![
        bind(4, Action::Layer),
        bind(5, key(0x41)),
        Binding {
            source: 5,
            shifted: true,
            action: key(0x42),
        },
        bind(6, key(0x43)),
    ]);
    let mut slot = Slot::new(0);
    assert_eq!(slot.input(&deck, 5, false), None);
    assert_eq!(slot.input(&deck, 4, true), Some(Action::Layer));
    assert_eq!(slot.input(&deck, 5, true), Some(key(0x42)));
    assert_eq!(slot.input(&deck, 6, true), Some(key(0x43)));
    assert_eq!(slot.input(&deck, 4, false), Some(Action::Layer));
    assert_eq!(slot.input(&deck, 5, false), Some(key(0x42)));
    assert_eq!(slot.input(&deck, 5, true), Some(key(0x41)));
    assert_eq!(slot.input(&deck, 6, false), Some(key(0x43)));
}

#[test]
fn keyboard_reports_from_a_mouse_require_matching_usb_even_in_replace_mode() {
    let f13 = 0x7c;
    let mut profile = deck(vec![bind(5, key(65))]);
    let (ordinary, _) = router(vec![profile.clone()], 3);
    assert!(!ordinary.needs_raw(false));
    profile.profiles[0].bindings.push(bind(f13, key(66)));
    let (local, _) = router(vec![profile.clone(), profile.clone()], 3);
    assert!(local.needs_raw(false) && local.needs_raw(true));
    assert!(!local.needs_hook(false) && !local.needs_hook(true));
    assert_eq!(local.target(Some("mouse-1"), f13), Some(1));
    assert_eq!(local.target(Some("keyboard"), f13), None);
    profile.replace = true;
    let (global, _) = router(vec![profile.clone()], 3);
    assert!(validate(&global.targets).is_ok());
    assert!(global.needs_raw(false) && !global.needs_raw(true));
    assert!(global.needs_hook(true) && !global.needs_hook(false));
    assert_eq!(global.target(None, 5), Some(0));
    assert_eq!(global.target(None, f13), None);
    assert_eq!(global.target(Some("keyboard"), f13), None);
    assert_eq!(global.target(Some("mouse-0"), f13), Some(0));
    profile.profiles[0].bindings[1].action = Action::Disabled;
    assert!(profile.validate(true).is_err());
}

#[test]
fn global_keyboard_binding_has_priority_over_a_mapped_mouse_key() {
    let mut keys = deck(vec![bind(0x7c, key(66))]);
    let (r, _) = router(vec![keys.clone()], 1);
    let mut targets = (*r.targets).clone();
    keys.replace = true;
    let keyboard = Device {
        instance: "board".into(),
        mouse: false,
        provider: "test".into(),
    };
    targets.push((keyboard, keys));
    let (tx, _) = sync_channel(1);
    let r = Router::new(Arc::new(targets), tx);
    assert_eq!(r.target(Some("mouse-0"), 0x7c), None);
    assert_eq!(r.target(None, 0x7c), Some(1));
    assert!(r.needs_hook(false) && !r.needs_hook(true));
}

#[test]
fn dispatch_passes_unassigned_buttons_and_suppresses_only_mapped_repeats() {
    let (router, rx) = router(vec![deck(vec![bind(5, key(0x41))])], 8);
    assert!(!router.dispatch(0, 6, true, TARGET));
    assert!(!router.dispatch(0, 6, false, TARGET));
    assert!(!router.dispatch(0, 5, false, TARGET));
    assert!(router.dispatch(0, 5, true, TARGET));
    assert!(router.dispatch(0, 5, true, TARGET));
    assert!(router.dispatch(0, 5, false, TARGET));
    assert!(!router.dispatch(0, 5, false, TARGET));
    let events = rx.try_iter().collect::<Vec<_>>();
    assert_eq!(events.len(), 2);
    for (event, expected_down) in events.into_iter().zip([true, false]) {
        let Event::Input(source, profile, action, down) = event else {
            panic!("expected input")
        };
        assert_eq!(source, Source { device: 0, key: 5 });
        assert_eq!((profile, action, down), (0, key(0x41), expected_down));
    }
}

#[test]
fn cycling_resets_only_the_selected_mouse_and_waits_for_a_fresh_press() {
    let mut first = deck(vec![bind(4, Action::PreviousProfile), bind(5, key(0x41))]);
    first.profiles.push(Profile {
        name: "Other".into(),
        bindings: vec![bind(4, Action::NextProfile), bind(5, key(0x42))],
        ..Default::default()
    });
    let second = deck(vec![bind(5, key(0x43))]);
    let (router, rx) = router(vec![first, second], 16);
    let mut player = Player::default();
    assert!(router.dispatch(0, 5, true, TARGET));
    assert!(router.dispatch(1, 5, true, TARGET));
    assert_eq!(
        drain(&router, &rx, &mut player),
        [(0x41, true), (0x43, true)]
    );
    assert!(router.dispatch(0, 4, true, TARGET));
    assert_eq!(router.state.lock().unwrap().slots[0].selected, 1);
    assert_eq!(drain(&router, &rx, &mut player), [(0x41, false)]);
    for vk in [4, 5] {
        assert!(router.dispatch(0, vk, true, TARGET));
        assert!(router.dispatch(0, vk, false, TARGET));
    }
    assert!(drain(&router, &rx, &mut player).is_empty());
    assert!(router.dispatch(0, 5, true, TARGET));
    assert!(router.dispatch(1, 5, false, TARGET));
    assert_eq!(
        drain(&router, &rx, &mut player),
        [(0x42, true), (0x43, false)]
    );
    assert!(router.dispatch(0, 4, true, TARGET));
    assert_eq!(router.state.lock().unwrap().slots[0].selected, 0);
    assert_eq!(drain(&router, &rx, &mut player), [(0x42, false)]);
}

#[test]
fn queue_overflow_on_release_requests_emergency_cleanup() {
    let (router, rx) = router(vec![deck(vec![bind(5, key(0x41))])], 1);
    assert!(router.dispatch(0, 5, true, TARGET));
    assert!(!router.dispatch(0, 5, false, TARGET));
    assert!(router.failed.load(Ordering::Acquire));
    assert!(router.stopped.load(Ordering::Acquire));
    assert_eq!(rx.try_iter().count(), 1);
}

#[test]
fn macro_uses_its_source_profile_and_stop_preserves_an_unrelated_held_shortcut() {
    let mut mapping = deck(vec![bind(5, Action::Macro(7))]);
    let sequence = |vk| Macro {
        id: 7,
        name: "Hold".into(),
        playback: Playback::WhileHeld,
        steps: vec![Step::Down(vk), Step::Delay(5000), Step::Up(vk)],
    };
    mapping.profiles[0].macros.push(sequence(0x41));
    mapping.profiles.push(Profile {
        name: "Game".into(),
        bindings: vec![
            bind(5, Action::Macro(7)),
            bind(6, key(0x43)),
            bind(WHEEL_UP, Action::Stop),
        ],
        macros: vec![sequence(0x42)],
        ..Default::default()
    });
    mapping.selected = 1;
    let (router, rx) = router(vec![mapping], 8);
    let mut player = Player::default();
    assert!(router.dispatch(0, 6, true, TARGET));
    assert!(router.dispatch(0, 5, true, TARGET));
    assert_eq!(
        drain(&router, &rx, &mut player),
        [(0x43, true), (0x42, true)]
    );
    assert_eq!(player.deadline(), Some(5000));
    assert!(router.dispatch(0, WHEEL_UP, true, TARGET));
    assert!(router.dispatch(0, WHEEL_UP, false, TARGET));
    assert_eq!(drain(&router, &rx, &mut player), [(0x42, false)]);
    assert_eq!(player.deadline(), None);
    assert!(router.dispatch(0, 5, false, TARGET));
    assert!(router.dispatch(0, 6, false, TARGET));
    assert_eq!(drain(&router, &rx, &mut player), [(0x43, false)]);
}

#[test]
fn explicit_disable_blocks_the_original_without_generating_output() {
    let mut mapping = deck(vec![bind(5, Action::Disabled)]);
    mapping.replace = true;
    let (router, rx) = router(vec![mapping], 4);
    assert!(router.dispatch(0, 5, true, TARGET));
    assert!(router.dispatch(0, 5, false, TARGET));
    assert!(drain(&router, &rx, &mut Player::default()).is_empty());
}

#[test]
fn same_usb_and_class_cannot_be_claimed_twice_or_mixed_with_global_capture() {
    let a = deck(vec![bind(5, key(0x41))]);
    let (router, _) = router(vec![a.clone(), a], 1);
    let mut targets = (*router.targets).clone();
    assert!(validate(&targets).is_ok());
    assert!(!Service::conflicts(&targets, true));
    targets[1].1.replace = true;
    assert!(Service::conflicts(&targets, true));
    assert!(!Service::conflicts(&targets, false));
    assert_eq!(
        validate(&targets).unwrap_err().kind(),
        io::ErrorKind::AlreadyExists
    );
    targets[1].1.replace = false;
    targets[1].0.provider = "different".into();
    targets[1].0.instance = targets[0].0.instance.clone();
    assert!(Service::conflicts(&targets, true));
    assert_eq!(
        validate(&targets).unwrap_err().kind(),
        io::ErrorKind::AlreadyExists
    );
    targets[1].0.mouse = false;
    targets[1].1 = deck(vec![bind(0x41, key(0x42))]);
    assert!(validate(&targets).is_ok());
    assert!(!Service::conflicts(&targets, true));
    assert!(!Service::conflicts(&targets, false));
}

#[test]
fn global_policy_is_scoped_to_its_own_enabled_device_class() {
    let first = deck(vec![bind(5, key(0x41))]);
    let (router, _) = router(vec![first.clone(), first], 1);
    let mut targets = (*router.targets).clone();
    targets[0].1.replace = true;
    assert!(!Service::conflicts(&targets[..1], true));
    assert!(Service::conflicts(&targets, true));
    targets[1].1.enabled = false;
    assert!(!Service::conflicts(&targets, true));
    targets[1].1.enabled = true;
    for (device, _) in &mut targets {
        device.mouse = false;
    }
    assert!(Service::conflicts(&targets, false));
    assert!(!Service::conflicts(&targets, true));
}

#[test]
fn a_newly_connected_device_also_reports_service_wide_pause_and_failure() {
    let (router, _rx) = router(vec![deck(vec![bind(5, key(0x41))])], 2);
    let first = &router.targets[0].0;
    let second = Device {
        instance: "new".into(),
        ..first.clone()
    };
    assert_eq!(router.status(first), Some(Status::Active(0)));
    assert_eq!(router.status(&second), None);
    router.pause();
    assert_eq!(router.status(first), Some(Status::Paused));
    assert_eq!(router.status(&second), Some(Status::Paused));
    router.fail();
    assert_eq!(router.status(&second), Some(Status::Unavailable));
}

#[test]
fn foreground_change_clears_the_queue_and_accepts_releases_in_the_editor() {
    let (router, rx) = router(vec![deck(vec![bind(5, key(0x41))])], 8);
    assert!(router.dispatch(0, 5, true, TARGET));
    assert!(!router.dispatch(0, 5, false, None));
    assert!(router.stale.load(Ordering::Acquire));
    router.focus(None, "", &rx);
    assert!(rx.try_recv().is_err());
    assert!(!router.dispatch(0, 5, true, None));
    assert!(!router.dispatch(0, 5, false, None));
    router.focus(TARGET, "game.exe", &rx);
    assert!(router.dispatch(0, 5, true, TARGET));
    assert_eq!(drain(&router, &rx, &mut Player::default()), [(0x41, true)]);
    // Także gdy nowy proces dostał ten sam uchwyt okna, jego profil wymaga weryfikacji.
    assert!(!router.dispatch(0, 5, false, Some((11, 2222))));
    assert!(router.stale.load(Ordering::Acquire));
}

#[test]
fn automatic_profile_is_per_device_and_does_not_restart_keys_held_across_focus() {
    let mut manual = deck(vec![bind(5, key(0x41)), bind(6, Action::NextProfile)]);
    manual.profiles.push(Profile {
        name: "Second".into(),
        bindings: vec![bind(5, key(0x42))],
        ..Default::default()
    });
    let mut automatic = manual.clone();
    automatic.profiles[1].app = "GAME.exe".into();
    let (router, rx) = router(vec![manual, automatic], 12);
    assert!(router.dispatch(0, 6, true, TARGET));
    assert!(router.dispatch(0, 6, false, TARGET));
    assert!(router.dispatch(1, 5, true, TARGET));
    let game = Some((18, 2201));
    router.focus(game, "game.exe", &rx);
    assert!(router.dispatch(1, 5, true, game));
    assert!(rx.try_recv().is_err());
    assert!(router.dispatch(1, 5, false, game));
    assert!(router.dispatch(1, 5, true, game));
    assert_eq!(drain(&router, &rx, &mut Player::default()), [(0x42, true)]);
    router.focus(None, "", &rx);
    for (device, _) in router.targets.iter() {
        assert_eq!(router.status(device), Some(Status::Active(1)));
    }
    assert!(!router.dispatch(1, 5, false, None));
    assert!(rx.try_recv().is_err());
    router.focus(TARGET, "other.exe", &rx);
    let state = router.state.lock().unwrap();
    assert_eq!(state.slots[0].selected, 1);
    assert_eq!(state.slots[1].selected, 0);
}

#[test]
fn stop_rejects_all_later_commands_and_cancels_pending_key_down() {
    use worker::{Delivered, Interrupted};
    let (router, rx) = router(vec![deck(vec![bind(5, key(0x41))])], 8);
    assert!(router.dispatch(0, 5, true, TARGET));
    let mut player = Player::default();
    play(rx.try_recv().unwrap(), &router.targets, &mut player, 0);
    // F12 jest obsługiwany przed odczytem aktywnego okna.
    assert!(!router.route(None, PAUSE_KEY, true));
    assert!(!router.dispatch(0, 5, false, TARGET));
    assert!(!router.dispatch(0, 5, true, TARGET));
    let mut sent = Delivered::default();
    let result = sent.flush(
        player.events(),
        || !router.stopped.load(Ordering::Acquire),
        |_, _| panic!(),
    );
    assert_eq!(result, Err(Interrupted::Stale));
    assert!(sent.release(|_, _| panic!()));
}

#[test]
fn interrupted_output_undoes_only_keys_already_sent_in_reverse_order() {
    use worker::{Delivered, Interrupted};
    for stale in [false, true] {
        let mut sent = Delivered::default();
        let mut writes = Vec::new();
        let mut valid = 0;
        let result = sent.flush(
            [
                (WHEEL_UP, true),
                (0xa2, true),
                (0xa0, true),
                (0x41, true),
                (0x42, true),
            ]
            .into_iter(),
            || {
                valid += 1;
                !stale || valid < 4
            },
            |vk, down| {
                if vk == 0x41 {
                    return false;
                }
                writes.push((vk, down));
                true
            },
        );
        assert_eq!(
            result,
            Err(if stale {
                Interrupted::Stale
            } else {
                Interrupted::Failed
            })
        );
        assert!(sent.release(|vk, down| {
            writes.push((vk, down));
            true
        }));
        assert_eq!(
            writes,
            [
                (WHEEL_UP, true),
                (0xa2, true),
                (0xa0, true),
                (0xa0, false),
                (0xa2, false)
            ]
        );
        assert!(sent.release(|_, _| panic!()));
    }
}

#[test]
fn latched_layer_ignores_repeat_and_resets_on_game_exit_device_loss_and_switch() {
    let mut d = deck(vec![
        bind(4, Action::ToggleLayer),
        bind(5, key(65)),
        Binding {
            shifted: true,
            ..bind(5, key(66))
        },
        bind(6, Action::NextProfile),
    ]);
    d.profiles.push(Profile {
        name: "Two".into(),
        ..Default::default()
    });
    let (r, rx) = router(vec![d.clone(), d], 32);
    let tap = |i, k| {
        assert!(r.dispatch(i, k, true, TARGET));
        assert!(r.dispatch(i, k, true, TARGET));
        assert!(r.dispatch(i, k, false, TARGET));
    };
    let latched = |i: usize| r.state.lock().unwrap().slots[i].latched;
    tap(0, 4);
    tap(0, 5);
    tap(1, 5);
    assert_eq!(
        drain(&r, &rx, &mut Player::default()),
        [(66, true), (66, false), (65, true), (65, false)]
    );
    tap(0, 4);
    assert!(!latched(0));
    tap(0, 4);
    tap(1, 4);
    r.raw("mouse-0", windows::Event::Removed);
    assert!(!latched(0) && latched(1));
    tap(1, 6);
    assert!(!latched(1));
    tap(0, 4);
    r.focus(None, "", &rx);
    assert!(!latched(0));
}

#[test]
fn gesture_uses_its_own_mouse_and_releases_a_single_chord_or_cancels() {
    let mut g = crate::bindings::Gesture::default();
    g.outputs[1] = Some(Chord {
        key: 0x41,
        ctrl: true,
        ..Default::default()
    });
    let d = deck(vec![bind(5, Action::Gesture(g))]);
    let (r, rx) = router(vec![d.clone(), d], 32);
    let mut player = Player::default();
    assert!(r.dispatch(0, 5, true, TARGET));
    r.raw("mouse-1", windows::Event::Motion(-800, 0));
    for _ in 0..130 {
        r.raw("mouse-0", windows::Event::Motion(1, 0));
    }
    assert!(rx.try_recv().is_err());
    assert!(r.dispatch(0, 5, false, TARGET));
    assert_eq!(
        drain(&r, &rx, &mut player),
        [(0xa2, true), (0x41, true), (0x41, false), (0xa2, false)]
    );
    assert!(r.dispatch(0, 5, true, TARGET));
    r.raw("mouse-0", windows::Event::Motion(300, 0));
    r.raw("mouse-0", windows::Event::Motion(-260, 0));
    assert!(r.dispatch(0, 5, false, TARGET));
    assert!(drain(&r, &rx, &mut player).is_empty());
    assert!(r.dispatch(0, 5, true, TARGET));
    r.raw("mouse-0", windows::Event::Motion(300, 0));
    r.focus(Some((20, 12)), "other.exe", &rx);
    r.dispatch(0, 5, false, Some((20, 12)));
    assert!(drain(&r, &rx, &mut player).is_empty());
}

#[test]
fn dpi_tokens_release_on_key_up_game_exit_profile_change_pause_and_removal() {
    use std::cell::Cell;
    struct Hold<'a>(&'a Cell<u32>);
    impl Drop for Hold<'_> {
        fn drop(&mut self) {
            self.0.set(self.0.get() + 1);
        }
    }
    let released = Cell::new(0);
    let mut d = deck(vec![
        bind(5, Action::DpiShift(400)),
        bind(6, Action::NextProfile),
    ]);
    d.profiles.push(Profile {
        name: "Next".into(),
        ..Default::default()
    });
    let (r, rx) = router(vec![d.clone(), d], 32);
    let mut held = Vec::new();
    let mut process = || {
        for event in rx.try_iter() {
            worker::shift(&mut held, &r, event, |dev, dpi| {
                assert!(matches!(dev.instance.as_str(), "mouse-0" | "mouse-1"));
                assert_eq!(dpi, 400);
                Some(Hold(&released))
            });
        }
    };
    assert!(r.dispatch(0, 5, true, TARGET));
    assert!(r.dispatch(1, 5, true, TARGET));
    process();
    assert!(r.dispatch(0, 5, false, TARGET));
    process();
    assert_eq!(released.get(), 1);
    r.raw("mouse-1", windows::Event::Removed);
    process();
    assert_eq!(released.get(), 2);
    assert!(r.dispatch(0, 5, true, TARGET));
    process();
    assert!(r.dispatch(0, 6, true, TARGET));
    process();
    assert_eq!(released.get(), 3);
    assert!(r.dispatch(1, 5, true, TARGET));
    process();
    r.enqueue(Event::FocusChanged);
    process();
    assert_eq!(released.get(), 4);
    r.focus(TARGET, "", &rx);
    r.dispatch(1, 5, false, TARGET);
    assert!(r.dispatch(1, 5, true, TARGET));
    process();
    r.pause();
    process();
    assert_eq!(released.get(), 5);
}

#[test]
fn already_released_dpi_press_never_starts_a_delayed_write() {
    let (r, rx) = router(vec![deck(vec![bind(5, Action::DpiShift(400))])], 4);
    assert!(r.dispatch(0, 5, true, TARGET));
    assert!(r.dispatch(0, 5, false, TARGET));
    let mut held: Vec<(Source, ())> = vec![];
    for event in rx.try_iter() {
        worker::shift(&mut held, &r, event, |_, _| panic!("stale press"));
    }
    assert!(held.is_empty());
}
