//! GameSense compatibility through the real request decoder and the local
//! projections. No discovery file, global shared memory, or device is needed.
#[test]
fn every_game_uses_one_action_vocabulary_and_requires_verified_transport() {
    use ngine_core::moments::{Kind, feed::Target};
    for key in [
        "@1.2/arena",
        "@3.4/league of legends",
        "@5.6/previously unseen",
    ] {
        let mut gs = GameSense::default();
        let now = Instant::now();
        let mut rules = game::Rules::default();
        rules.record(key);
        gs.router.configure(rules, now);
        gs.moments.request(Some(Target {
            game_key: key.into(),
            hwnd: 3,
        }));
        let send = |gs: &mut GameSense, action: Value, bound| {
            let body =
                json!({"game":key, "event":"LEVEL","data":{"value":15,"frame":{"ngine":action}}});
            gs.handle_from("/game_event", &body, now, bound).unwrap();
        };
        send(&mut gs, json!({"topic":"kill"}), true);
        send(
            &mut gs,
            json!({"topic":"player.assist","match_id":"r","id":9}),
            false,
        );
        send(
            &mut gs,
            json!({"topic":"test","match_id":"r","id":11}),
            true,
        );
        assert!(gs.moments.feed.items.is_empty());
        for topic in ["PLAYER_KILL", "death", "player.assist", "player.goal"] {
            for _ in 0..2 {
                send(&mut gs, json!({"topic":topic,"match_id":"r","id":12}), true);
            }
        }
        let markers = &gs.moments.feed.items;
        assert_eq!(
            markers.iter().map(|m| m.kind).collect::<Vec<_>>(),
            [Kind::Kill, Kind::Death, Kind::Assist, Kind::Other]
        );
        for m in markers {
            let event = gs.router.events_after(m.event_id - 1).next().unwrap();
            assert_eq!(Some(event.topic.as_str()), m.topic());
            assert_eq!(m.router_session, event.session_id);
            assert_eq!(m.event_id, event.event_id);
        }
    }
}

#[test]
fn any_approved_executable_can_use_player_counters_without_an_rgb_profile() {
    use ngine_core::moments::{Kind, feed::Target};
    let now = Instant::now();
    let key = "@129.98/new game 2027";
    let mut gs = GameSense::default();
    let mut rules = game::Rules::default();
    rules.record(key);
    assert_eq!(rules.sources(), 0);
    gs.router.configure(rules, now);
    let body = |n| {
        let events = ["PLAYER_KILLS", "PLAYER_DEATHS", "PLAYER_ASSISTS"]
            .map(|name| json!({"event":name,"data":{"value":n}}));
        json!({"game":key, "events":events})
    };
    let send = |gs: &mut GameSense, n, bound| {
        gs.handle_from("/multiple_game_events", &body(n), now, bound)
            .unwrap();
    };
    send(&mut gs, 0, true);
    send(&mut gs, 1, true);
    assert!(gs.moments.feed.items.is_empty());
    let target = Target {
        game_key: key.into(),
        hwnd: 99,
    };
    gs.moments.request(Some(target.clone()));
    send(&mut gs, 2, false);
    send(&mut gs, 3, true); // new authorization requires a fresh baseline
    send(&mut gs, 6, true); // ambiguous jump
    send(&mut gs, 0, true);
    assert!(gs.moments.feed.items.is_empty());
    send(&mut gs, 1, true);
    send(&mut gs, 1, true);
    assert_eq!(
        gs.moments
            .feed
            .items
            .iter()
            .map(|m| m.kind)
            .collect::<Vec<_>>(),
        [Kind::Kill, Kind::Death, Kind::Assist]
    );
    gs.moments.request(None);
    send(&mut gs, 2, true);
    gs.moments.request(Some(target));
    send(&mut gs, 3, true);
    assert!(gs.moments.feed.items.is_empty());
}

use super::*;
use ngine_core::desk::SyncProfile;
use steelngine_core::oled::KEYBOARD;

fn bind(gs: &mut GameSense, game: &str, topic: &str, handlers: Value, now: Instant) {
    gs.handle(
        "/bind_game_event",
        &json!({"game":game,"event":topic,"min_value":0,"max_value":200,"handlers":handlers}),
        now,
    )
    .unwrap();
}

fn text_on_screen(gs: &GameSense, now: Instant) -> Option<String> {
    let Overlay::Lines(lines) = gs.screen(KEYBOARD, now)? else {
        return None;
    };
    match lines.first()? {
        Line::Text { text, .. } => Some(text.clone()),
        _ => None,
    }
}

#[test]
fn legacy_level_coexists_with_python_keyboard_and_mouse_frames() {
    let old: SyncProfile = serde_json::from_str(r#"{"enabled":true,"mode":"game"}"#).unwrap();
    assert_eq!(old.game_source, Source::GameSense);
    assert_eq!(old.game_view, game::View::Level);
    let mut rules = game::Rules::default();
    rules.add(
        old.game_title,
        old.game_view,
        old.game_trigger,
        old.game_source,
    );
    let now = Instant::now();
    let mut gs = GameSense::default();
    gs.router.configure(rules, now);
    // Wire format of sdk/game-rgb/game_rgb.py. The optional local lights
    // and shared scalar are carried by the exact same event.
    let mut handlers = vec![json!({"device-type":"rgb-per-key-zones","mode":"bitmap"})];
    let mut frame = json!({"bitmap":vec![[9,8,7];132]});
    for (i, zone) in [
        "one", "two", "three", "four", "five", "six", "seven", "eight", "nine", "ten",
    ]
    .into_iter()
    .enumerate()
    {
        handlers.push(json!({"device-type":"mouse","zone":zone,"mode":"context-color","context-frame-key":zone}));
        frame[zone] = json!({"red":i,"green":22,"blue":33});
    }
    bind(&mut gs, "RACE", "LEVEL", json!(handlers), now);
    for (value, expected) in [(Some(50), Some(0.25)), (Some(0), Some(0.)), (None, None)] {
        let mut data = json!({"frame":frame});
        if let Some(value) = value {
            data["value"] = json!(value);
        }
        gs.handle(
            "/game_event",
            &json!({"game":"race.exe","event":"LEVEL","data":data}),
            now,
        )
        .unwrap();
        assert_eq!(gs.level(now).map(|p| p.0), expected);
        let lights = gs.lights(now).unwrap();
        assert_eq!(lights.keys.get(&4), Some(&Rgb(9, 8, 7)));
        for (i, color) in lights.zones.into_iter().enumerate() {
            assert_eq!(color, Some(Rgb(i as u8, 22, 33)));
        }
    }
    assert_eq!(gs.games.len(), 1);
    assert_eq!(gs.titles(now), ["RACE"]);
    assert!(gs.router.events_after(0).next().is_none());
    assert!(gs.router.event_stats(now).is_none());
    gs.handle("/remove_game", &json!({"game":"Race.EXE"}), now)
        .unwrap();
    assert!(gs.games.is_empty());
    assert!(gs.lights(now).is_none());
}

#[test]
fn zero_draws_an_empty_oled_bar_and_missing_data_releases_it() {
    let mut gs = GameSense::default();
    let now = Instant::now();
    bind(
        &mut gs,
        "TEST",
        "LEVEL",
        json!([{"device-type":"screened","mode":"screen","datas":[{"has-progress-bar":true}]}]),
        now,
    );
    gs.handle(
        "/game_event",
        &json!({"game":"TEST","event":"LEVEL","data":{"value":0}}),
        now,
    )
    .unwrap();
    assert_eq!(gs.level(now).unwrap().0, 0.);
    assert!(
        matches!(gs.screen(KEYBOARD,now),Some(Overlay::Lines(lines)) if matches!(lines.as_slice(), [Line::Bar(0.)]))
    );
    gs.handle(
        "/game_event",
        &json!({"game":"TEST","event":"LEVEL","data":{}}),
        now,
    )
    .unwrap();
    assert!(gs.level(now).is_none());
    assert!(gs.screen(KEYBOARD, now).is_none());
}

#[test]
fn foreground_and_stop_switch_levels_keyboard_mouse_and_oled_together() {
    let mut gs = GameSense::default();
    let now = Instant::now();
    for (game, value) in [("A", 50), ("B", 150)] {
        let color = json!({"red":value,"green":0,"blue":0});
        bind(
            &mut gs,
            game,
            "HEALTH",
            json!([
                {"device-type":"keyboard","zone":"a","mode":"color","color":color},
                {"device-type":"mouse","zone":"logo","mode":"color","color":color},
                {"device-type":"screened","mode":"screen","datas":[{"prefix":game}]}
            ]),
            now,
        );
        gs.handle(
            "/game_event",
            &json!({"game":game,"event":"HEALTH","data":{"value":value}}),
            now,
        )
        .unwrap();
    }
    let next = now + Duration::from_secs(1);
    let check = |gs: &GameSense, label, value| {
        assert_eq!(gs.level(next).unwrap().0, f32::from(value) / 200.);
        let expected = Rgb(value, 0, 0);
        let lights = gs.lights(next).unwrap();
        assert_eq!(lights.keys.get(&4), Some(&expected));
        assert_eq!(lights.zones[ZONES - 1], Some(expected));
        assert_eq!(gs.router.lighting(next).unwrap().1.pixel(2, 3), expected);
        assert_eq!(text_on_screen(gs, next).as_deref(), Some(label));
    };
    gs.handle("/game_heartbeat", &json!({"game":"B"}), next)
        .unwrap();
    check(&gs, "A50", 50);
    gs.router.foreground(Some("B.exe"), next);
    check(&gs, "B150", 150);
    gs.shared_only = true;
    assert!(gs.lights(next).is_none() && gs.screen(KEYBOARD, next).is_none());
    assert_eq!(gs.level(next).unwrap().0, 0.75);
    gs.shared_only = false;
    gs.handle("/stop_game", &json!({"game":"B"}), next).unwrap();
    check(&gs, "A50", 50);
    assert!(gs.screen(KEYBOARD, now + TIMEOUT).is_none());
    assert!(gs.lights(now + TIMEOUT).is_none());
    assert!(gs.level(now + TIMEOUT).is_none());
}

#[test]
fn one_batch_preserves_occurrences_before_merging_named_lights_and_oled() {
    let now = Instant::now();
    let mut gs = GameSense::default();
    for topic in ["BADGE", "SCORE"] {
        bind(
            &mut gs,
            "RACE",
            topic,
            json!([
                {"device-type":"keyboard","zone":"a","mode":"context-color","context-frame-key":"lamp"},
                {"device-type":"screened","mode":"screen","datas":[{"prefix":topic}]}
            ]),
            now,
        );
    }
    let item = |topic, value, id| {
        json!({"event":topic,"data":{"value":value,"frame":{
            "ngine":{"topic":"kill","match_id":"race","id":id},
            "lamp":{"red":value,"green":0,"blue":0}
        }}})
    };
    let packet =
        json!({"game":"RACE","events":[item("BADGE",1,41),item("BADGE",2,42),item("SCORE",3,42)]});
    gs.handle("/multiple_game_events", &packet, now).unwrap();
    gs.handle("/multiple_game_events", &packet, now).unwrap();
    assert_eq!(
        gs.router
            .events_after(0)
            .map(|e| e.event_id)
            .collect::<Vec<_>>(),
        [1, 2]
    );
    assert_eq!(text_on_screen(&gs, now).as_deref(), Some("SCORE3"));
    assert_eq!(gs.lights(now).unwrap().keys.get(&4), Some(&Rgb(3, 0, 0)));
    assert_eq!(gs.router.lighting(now).unwrap().1.pixel(2, 3), Rgb(3, 0, 0));
    assert!(gs.level(now).is_none());
    let stats = gs.router.event_stats(now).unwrap();
    assert_eq!(stats.received, 6);
    assert_eq!(stats.accepted, 2);
    assert_eq!(stats.duplicates, 4);
    assert_eq!(stats.standby, 0);
    assert_eq!(stats.samples, 2);
    assert!(stats.p50_us <= stats.p95_us);
}

#[test]
fn local_only_gamesense_cannot_issue_shared_actions_for_a_chroma_profile() {
    let now = Instant::now();
    let mut gs = GameSense::default();
    let mut rules = game::Rules::default();
    rules.add(
        game::Title::default(),
        game::View::Lighting,
        game::Trigger::Any,
        Source::Chroma,
    );
    gs.router.configure(rules, now);
    gs.router
        .ingest(
            Input {
                game: "arena".into(),
                source: Source::Chroma,
                stream: 1,
                payload: Payload::Frame(Frame::new(1, 1, vec![Rgb(1, 2, 3)]).unwrap()),
            },
            now,
            TIMEOUT,
        )
        .unwrap();
    bind(
        &mut gs,
        "ARENA",
        "KILL",
        json!([
            {"device-type":"keyboard","zone":"a","mode":"color","color":{"red":1,"green":0,"blue":0},"rate":{"frequency":2}},
            {"device-type":"screened","mode":"screen","datas":[{"prefix":"Kill "}]}
        ]),
        now,
    );
    gs.handle(
        "/game_event",
        &json!({"game":"ARENA","event":"KILL","data":{"value":1}}),
        now,
    )
    .unwrap();
    assert_eq!(text_on_screen(&gs, now).as_deref(), Some("Kill 1"));
    assert!(!gs.has_animated_lighting(now));
    assert_eq!(gs.lights(now).unwrap().keys.get(&4), Some(&Rgb(1, 0, 0)));
    assert_eq!(gs.router.lighting(now).unwrap().0, Source::Chroma);
    assert!(gs.router.events_after(0).next().is_none());
    assert!(gs.router.event_stats(now).is_none());
}
