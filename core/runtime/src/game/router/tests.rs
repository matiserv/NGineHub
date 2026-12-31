use super::*;
use crate::config::Rgb;
use Source::{Chroma, GameSense, Lightsync, Ngine};

#[test]
#[cfg(windows)]
fn automatic_picker_is_discovered_from_traffic_and_never_gates_session_selection() {
    use crate::game::{Title, View, identity::Process};
    let mut r = Router::default();
    let now = Instant::now();
    let mut rules = Rules::default();
    rules.add(Title::default(), View::Lighting, Trigger::Any, Source::Auto);
    r.configure(rules, now);
    r.foreground(Some("Text Editor.exe"), now);
    assert!(r.titles(now).next().is_none());
    // Detecting a game with optional telemetry does not start its reader.
    r.foreground(Some("League of Legends.exe"), now);
    r.foreground(Some("NgineHub.exe"), now);
    assert!(!r.rules.league());
    assert_eq!(r.titles(now).collect::<Vec<_>>(), ["league of legends"]);
    assert_eq!(r.selected(now), None);

    let other = "@fee.42/unknown original";
    r.ingest(
        input(other, Chroma, 1, Payload::Frame(frame(1))),
        now,
        LEASE,
    )
    .unwrap();
    let game = Process {
        pid: 99,
        started: 1,
        exe: format!("{} Beta.EXE", "星".repeat(60)),
    };
    let key = game.game_key();
    r.foreground(Some(&game.exe), now);
    for (i, source) in [Lightsync, GameSense, Chroma].into_iter().enumerate() {
        r.ingest(input(&key, source, 2, Payload::Frame(frame(2))), now, LEASE)
            .unwrap();
        assert_eq!(r.selected(now), Some(key.as_str()));
        assert_eq!(
            r.reports(
                &key,
                source,
                vec![Report::Pulse {
                    topic: "kill".into()
                }],
                now
            )
            .unwrap(),
            [1]
        );
        assert_eq!(ids(&r, 0), [1], "after sender {i}");
    }
    for source in [Lightsync, GameSense, Chroma] {
        r.ingest(input(&key, source, 2, Payload::Stop), now, LEASE)
            .unwrap();
    }
    assert_eq!(r.selected(now), Some(other));
    assert!(r.titles(now).any(|s| s == executable(&key)));
    r.remove(Chroma, now);
    // More titles than fit in the picker are still accepted by the router.
    for i in 0..32 {
        let name = format!("unknown-{i}");
        r.ingest(
            input(&name, Chroma, 3, Payload::Frame(frame(3))),
            now,
            LEASE,
        )
        .unwrap();
        assert_eq!(r.selected(now), Some(name.as_str()));
        r.remove(Chroma, now);
    }
    assert_eq!(r.titles(now).count(), 16);
    assert_eq!(r.selected(now), None);
    r.configure(Rules::default(), now);
    assert!(r.titles(now).next().is_none());
}

#[test]
fn retry_of_a_standby_report_does_not_repeat_the_action_after_failover() {
    let mut r = Router::default();
    let t = Instant::now();
    r.ingest(input("arena", GameSense, 1, level(0.5)), t, LEASE)
        .unwrap();
    let kill = || Report::Pulse {
        topic: "kill".into(),
    };
    assert_eq!(r.reports("arena", GameSense, vec![kill()], t).unwrap(), [1]);
    assert_eq!(
        submit(&mut r, "arena", Chroma, vec![action("kill", 7)], t).unwrap(),
        [1]
    );
    assert_eq!(r.reports("arena", GameSense, vec![kill()], t).unwrap(), [2]);
    r.remove(GameSense, t);
    assert_eq!(
        submit(&mut r, "arena", Chroma, vec![action("kill", 7)], t).unwrap(),
        [1]
    );
    assert!(r.flash(t).is_none());
    assert_eq!(
        submit(&mut r, "arena", Chroma, vec![action("kill", 8)], t).unwrap(),
        [3]
    );
    assert_eq!(ids(&r, 0), [1, 2, 3]);
}

#[test]
fn crashed_writer_and_lost_ack_do_not_replay_a_keyed_action() {
    use serde_json::json;
    use std::{env, process};
    const FILE: &str = "NGINE_TEST_RECEIPT_PATH";
    let now = Instant::now();
    let mut r = Router::default();
    let event = json!({"game":"arena","match_id":"round","topic":"kill","id":9});
    if let Some(path) = env::var_os(FILE) {
        r.enable_recovery(path.into());
        let accepted = r.request("/v1/event", event, now).unwrap();
        assert_eq!(accepted["event_id"], 1);
        assert_eq!(ids(&r, 0), [1]);
        // Simulate process loss after commit, before replying or running destructors.
        process::exit(19);
    }
    let temp = tempfile::tempdir().unwrap();
    let path = temp.path().join("receipts");
    let output = process::Command::new(env::current_exe().unwrap())
        .args([
            "--exact",
            "game::router::tests::crashed_writer_and_lost_ack_do_not_replay_a_keyed_action",
        ])
        .env(FILE, &path)
        .output()
        .unwrap();
    assert_eq!(output.status.code(), Some(19), "{output:?}");
    r.enable_recovery(path);
    assert_eq!(r.request("/v1/event", event, now).unwrap()["event_id"], 1);
    assert!(r.flash(now).is_none());
    assert!(ids(&r, 0).is_empty());
    assert_eq!(
        submit(
            &mut r,
            "arena",
            Chroma,
            vec![Action {
                match_id: "round".into(),
                ..action("player_kill", 9)
            }],
            now
        )
        .unwrap(),
        [1]
    );
    assert_eq!(
        submit(&mut r, "arena", Ngine, vec![action("kill", 10)], now).unwrap(),
        [2]
    );
    let page = r
        .request(
            "/v1/events",
            json!({"session":r.session() ^ 1,"after":999}),
            now,
        )
        .unwrap();
    assert_eq!(page["gap"], true);
    assert_eq!(page["events"][0]["event_id"], 2);
    assert_eq!(page["events"].as_array().unwrap().len(), 1);
}

#[test]
fn corrupt_checkpoint_blocks_keyed_replays_but_preserves_frames() {
    let temp = tempfile::tempdir().unwrap();
    let path = temp.path().join("receipts");
    std::fs::write(&path, b"broken").unwrap();
    let mut r = Router::default();
    r.enable_recovery(path.clone());
    let t = Instant::now();
    assert!(submit(&mut r, "arena", Ngine, vec![action("kill", 1)], t).is_err());
    assert_eq!(std::fs::read(path).unwrap(), b"broken");
    assert!(ids(&r, 0).is_empty());
    r.ingest(
        input("arena", Chroma, 1, Payload::Frame(frame(5))),
        t,
        LEASE,
    )
    .unwrap();
    assert_eq!(r.lighting(t).unwrap().1, &frame(5));
}

#[test]
fn title_and_topic_preference_win_before_the_first_report_across_groups() {
    use crate::game::View;
    let t = Instant::now();
    let mut rules = Rules::default();
    rules.add("Arena.exe".into(), View::Action, Trigger::Death, GameSense);
    rules.add("arena".into(), View::Action, Trigger::Death, Chroma);
    rules.add("arena".into(), View::Action, Trigger::Assist, Ngine);
    let mut r = Router::default();
    r.configure(rules, t);
    r.foreground(Some("other.exe"), t);
    r.ingest(
        input("other", Chroma, 2, Payload::Frame(frame(255))),
        t,
        LEASE,
    )
    .unwrap();
    assert_eq!(r.selected(t), None);
    let game = "@1.2/arena";
    for source in [Chroma, Lightsync, Ngine, GameSense] {
        r.ingest(input(game, source, 3, level(0.7)), t, LEASE)
            .unwrap();
        r.reports(
            game,
            source,
            vec![Report::Pulse {
                topic: "player-death".into(),
            }],
            t,
        )
        .unwrap();
    }
    assert_eq!(ids(&r, 0), [1]);
    assert_eq!(r.events_after(0).next().unwrap().source, GameSense);
    assert_eq!(r.events_after(0).next().unwrap().game_id, "arena");
    assert_eq!(r.events_after(0).next().unwrap().session_id, r.session());
    r.reports(
        game,
        Ngine,
        vec![Report::Pulse {
            topic: "ASSIST".into(),
        }],
        t,
    )
    .unwrap();
    assert_eq!(r.pulse(Trigger::Death, t).unwrap().2, 1);
    assert_eq!(r.pulse(Trigger::Assist, t).unwrap().2, 2);
    assert!(r.pulse(Trigger::Kill, t).is_none());
    assert_eq!(r.flash(t).unwrap().2, 2);
}

#[test]
fn scoped_ids_belong_to_a_player_and_only_share_the_elected_namespace() {
    let mut r = Router::default();
    let t = Instant::now();
    for (source, player, namespace, expected) in [
        (Ngine, "p1", "game", 1),
        (GameSense, "p1", "game", 1),
        (Lightsync, "p1", "unknown", 1),
        (Chroma, "p2", "game", 2),
        (Ngine, "p2", "game", 2),
    ] {
        r.ingest(input("arena", source, 1, level(1.)), t, LEASE)
            .unwrap();
        let report =
            serde_json::from_value(serde_json::json!({"match_id":"m","topic":"kill","id":5,
            "player":player,"namespace":namespace}))
            .unwrap();
        assert_eq!(
            r.reports("arena", source, vec![report], t).unwrap(),
            [expected]
        );
    }
    assert_eq!(ids(&r, 0), [1, 2]);
}

const LEASE: Duration = Duration::from_secs(15);

fn input(game: &str, source: Source, stream: u64, payload: Payload) -> Input {
    Input {
        game: game.to_owned(),
        source,
        stream,
        payload,
    }
}

fn level(value: f32) -> Payload {
    Payload::Update {
        level: Some(value),
        frame: None,
    }
}

fn frame(red: u8) -> Frame {
    Frame::new(1, 1, vec![Rgb(red, 0, 0)]).unwrap()
}

fn action(topic: &str, id: u64) -> Action {
    Action {
        match_id: "match-1".into(),
        topic: topic.into(),
        id,
    }
}

fn submit(
    r: &mut Router,
    game: &str,
    source: Source,
    actions: Vec<Action>,
    now: Instant,
) -> Result<Vec<u64>> {
    let update = Payload::Update {
        level: None,
        frame: None,
    };
    r.ingest(input(game, source, 1, update), now, LEASE)?;
    r.actions(game, source, actions, now)
}

fn ids(r: &Router, after: u64) -> Vec<u64> {
    r.events_after(after).map(|event| event.event_id).collect()
}

#[test]
fn metrics_count_committed_occurrences_and_distinguish_retries_from_standby() {
    let mut r = Router::default();
    let t = Instant::now();
    let game = "@a.12/arena";
    r.ingest(input(game, Chroma, 3, Payload::Frame(frame(5))), t, LEASE)
        .unwrap();
    assert!(r.event_stats(t).is_none());
    assert_eq!(
        submit(
            &mut r,
            game,
            GameSense,
            vec![action("kill", 42), action("kill", 42)],
            t
        )
        .unwrap(),
        [1, 1]
    );
    assert_eq!(
        submit(&mut r, game, Chroma, vec![action("player_kill", 42)], t).unwrap(),
        [1]
    );
    let backup = || Report::Pulse {
        topic: "kill".into(),
    };
    assert_eq!(r.reports(game, Lightsync, vec![backup()], t).unwrap(), [1]);
    let stats = r.event_stats(t).unwrap().clone();
    assert_eq!(
        (
            stats.received,
            stats.accepted,
            stats.duplicates,
            stats.standby,
            stats.errors
        ),
        (4, 1, 2, 1, 0)
    );
    assert_eq!(stats.samples, 3);
    assert_eq!(stats.recent[0].outcome, Outcome::Standby);
    assert_eq!(stats.recent[1].source, Chroma);
    assert_eq!(stats.recent[1].outcome, Outcome::Duplicate);
    assert!(
        stats
            .recent
            .iter()
            .all(|e| e.event_id == 1 && e.trigger == Trigger::Kill)
    );
    assert_eq!(ids(&r, 0), [1]);
    r.ingest(input(game, Chroma, 3, Payload::Heartbeat), t, LEASE)
        .unwrap();
    r.ingest(input(game, GameSense, 1, level(0.0)), t, LEASE)
        .unwrap();
    assert_eq!(r.event_stats(t), Some(&stats));

    r.ingest(
        input("@b.13/other", Lightsync, 1, Payload::Frame(frame(6))),
        t,
        LEASE,
    )
    .unwrap();
    r.foreground(Some("other.exe"), t);
    assert!(r.event_stats(t).is_none());
    r.foreground(Some("arena.exe"), t);
    assert_eq!(r.event_stats(t), Some(&stats));
    assert_eq!(r.event_stats(t + LEASE), Some(&stats));
    assert!(r.event_stats(t + Duration::from_secs(600)).is_none());
}

#[test]
fn rejected_batch_does_not_count_staged_ids_or_change_the_queue() {
    let mut r = Router::default();
    let t = Instant::now();
    let tmp = tempfile::tempdir().unwrap();
    let file = tmp.path().join("receipts");
    std::fs::write(&file, b"broken").unwrap();
    r.enable_recovery(file);
    let packet = vec![action("kill", 11), action("kill", 11), action("assist", 12)];
    assert!(submit(&mut r, "arena", Ngine, packet, t).is_err());
    let d = r.event_stats(t).unwrap();
    assert_eq!(
        (d.received, d.errors, d.accepted, d.duplicates, d.samples),
        (3, 3, 0, 0, 1)
    );
    assert!(
        d.recent
            .iter()
            .all(|item| item.event_id == 0 && item.outcome == Outcome::Error)
    );
    assert!(ids(&r, 0).is_empty());
    assert!(r.flash(t).is_none());
    assert_eq!(
        r.reports(
            "arena",
            Ngine,
            vec![Report::Pulse {
                topic: "kill".into()
            }],
            t
        )
        .unwrap(),
        [1]
    );
    assert_eq!(r.event_stats(t).unwrap().received, 4);
}

#[test]
fn local_gamesense_remains_independent_of_per_game_source_choices() {
    use crate::game::View;
    let now = Instant::now();
    let mut r = Router::default();
    let mut rules = Rules::default();
    rules.add("arena".into(), View::Lighting, Trigger::Any, Chroma);
    rules.add("other".into(), View::Level, Trigger::Any, GameSense);
    r.configure(rules, now);
    r.foreground(Some("arena.exe"), now);
    r.ingest(
        input("arena", GameSense, 1, Payload::Frame(frame(7))),
        now,
        LEASE,
    )
    .unwrap();
    r.ingest(input("arena", GameSense, 1, level(0.0)), now, LEASE)
        .unwrap();
    assert!(!r.accepts("ARENA.EXE", GameSense));
    assert_eq!(r.local_gamesense(now), Some("arena"));
    assert!(r.selected(now).is_none());
    r.ingest(input("other", GameSense, 2, level(0.5)), now, LEASE)
        .unwrap();
    assert_eq!(r.selected(now), Some("other"));
    assert_eq!(r.level(now), Some((0.5, LEASE)));
    r.ingest(
        input("arena", Chroma, 3, Payload::Frame(frame(9))),
        now,
        LEASE,
    )
    .unwrap();
    assert_eq!(r.selected(now), Some("arena"));
    assert_eq!(r.lighting(now), Some((Chroma, &frame(9))));
    assert!(r.level(now).is_none());
    assert!(r.reading(GameSense, now).is_none());
    r.configure(Rules::default(), now);
    assert_eq!(r.level(now), Some((0.0, LEASE)));
}

// Visit each distinct order, including inputs with repeated deliveries.
fn permutations(order: &mut [u8; 6], at: usize, visit: &mut impl FnMut(&[u8; 6])) {
    if at == order.len() {
        visit(order);
        return;
    }
    for i in at..order.len() {
        if order[at..i].contains(&order[i]) {
            continue;
        }
        order.swap(i, at);
        permutations(order, at + 1, visit);
        order.swap(i, at);
    }
}

#[test]
fn all_orders_of_two_occurrences_from_three_adapters_preserve_both_ids() {
    // Synthetic, explicitly identified occurrences after adapter normalization.
    // Raw color packets never take this path.
    let senders = [
        (Ngine, "Arena.exe", "kill"),
        (GameSense, "ARENA", "PLAYER_KILL"),
        (Chroma, " arena.EXE ", "Player.Kill"),
    ];
    let mut cases = 0;
    permutations(&mut [0, 1, 2, 3, 4, 5], 0, &mut |order| {
        let mut r = Router::default();
        let now = Instant::now();
        let mut outcomes = [None; 2];
        for &packet in order {
            let (source, game, topic) = senders[usize::from(packet / 2)];
            let occurrence = usize::from(packet % 2);
            let batch = vec![action(topic, occurrence as u64)];
            let reply = submit(&mut r, game, source, batch, now).unwrap();
            assert_eq!(reply.len(), 1);
            assert_eq!(*outcomes[occurrence].get_or_insert(reply[0]), reply[0]);
        }
        assert_ne!(outcomes[0], outcomes[1], "{order:?}");
        assert_eq!(ids(&r, 0), [1, 2], "{order:?}");
        assert!(r.events_after(0).all(|event| event.topic == "player.kill"));
        cases += 1;
    });
    assert_eq!(cases, 720);
}

#[test]
fn interleaved_images_and_zero_level_cannot_invent_or_replace_actions() {
    let mut cases = 0;
    permutations(&mut [0, 0, 1, 2, 3, 4], 0, &mut |order| {
        let mut r = Router::default();
        let now = Instant::now();
        for &packet in order {
            let (source, payload) = match packet {
                0 | 1 => {
                    let batch = vec![action("kill", 81 + u64::from(packet))];
                    submit(&mut r, "arena", Ngine, batch, now).unwrap();
                    continue;
                }
                2 => (GameSense, level(0.0)),
                3 => (Chroma, Payload::Frame(frame(255))),
                _ => (Lightsync, Payload::Frame(frame(0))),
            };
            r.ingest(input("arena", source, 1, payload), now, LEASE)
                .unwrap();
        }
        assert_eq!(ids(&r, 0), [1, 2]);
        assert_eq!(r.level(now), Some((0.0, LEASE)));
        assert_eq!(r.reading(Chroma, now).unwrap().0.frame, Some(frame(255)));
        assert_eq!(r.reading(Lightsync, now).unwrap().0.frame, Some(frame(0)));
        assert_eq!(r.flash(now).unwrap().0, Ngine);
        cases += 1;
    });
    assert_eq!(cases, 360);
}

#[test]
fn fast_actions_survive_and_late_replays_do_not_restart_the_flash() {
    let mut r = Router::default();
    let start = Instant::now();
    let at = |ms| start + Duration::from_millis(ms);
    for (delay, source, occurrence, expected) in [
        (0, Ngine, 81, 1),
        (7, GameSense, 81, 1),
        (18, Lightsync, 81, 1),
        (35, GameSense, 82, 2),
        (44, Ngine, 82, 2),
        (55, Lightsync, 82, 2),
        (320, Ngine, 81, 1),
        (355, Lightsync, 82, 2),
    ] {
        let batch = vec![action("kill", occurrence)];
        assert_eq!(
            submit(&mut r, "arena", source, batch, at(delay)).unwrap(),
            [expected]
        );
    }
    assert_eq!(
        r.flash(at(355)),
        Some((GameSense, Duration::from_millis(30), 2))
    );
    assert_eq!(r.flash(at(385)), None);
    let times: Vec<_> = r.events_after(0).map(|e| e.elapsed_ms).collect();
    assert_eq!(times.len(), 2);
    assert_eq!(times[1] - times[0], 35);
}

#[test]
fn concurrent_producers_agree_on_ids_at_the_single_router_lock() {
    use std::sync::{Arc, Barrier, Mutex};
    let owner = Arc::new(Mutex::new(Router::default()));
    let start = Arc::new(Barrier::new(4));
    let workers = [Ngine, GameSense, Chroma, Lightsync].map(|source| {
        let owner = Arc::clone(&owner);
        let start = Arc::clone(&start);
        std::thread::spawn(move || {
            start.wait();
            (0..32)
                .map(|i| {
                    let mut r = owner.lock().unwrap();
                    submit(
                        &mut r,
                        "arena",
                        source,
                        vec![action("kill", i)],
                        Instant::now(),
                    )
                    .unwrap()[0]
                })
                .collect::<Vec<_>>()
        })
    });
    let expected: Vec<u64> = (1..=32).collect();
    for worker in workers {
        assert_eq!(worker.join().unwrap(), expected);
    }
    assert_eq!(ids(&owner.lock().unwrap(), 0), expected);
}

#[test]
fn occurrences_are_scoped_by_game_match_and_topic_not_sender() {
    let mut r = Router::default();
    let now = Instant::now();
    let kill = action("KILL", 0);
    let rematch = Action {
        match_id: "match-2".into(),
        ..kill.clone()
    };
    let batch = vec![
        kill.clone(),
        action("player.kill", 0),
        action("round.win", 0),
        rematch,
    ];
    assert_eq!(
        submit(&mut r, "Arena.exe", Ngine, batch, now).unwrap(),
        [1, 1, 2, 3]
    );
    assert!(submit(&mut r, "other", GameSense, vec![kill.clone()], now).is_err());
    assert_eq!(ids(&r, 0), [1, 2, 3]);
    assert_eq!(r.flash(now).unwrap().2, 3);
    r.foreground(Some("OTHER.EXE"), now);
    assert!(r.flash(now).is_none());
    assert_eq!(
        submit(&mut r, "other", GameSense, vec![kill.clone()], now).unwrap(),
        [4]
    );
    r.foreground(Some("arena"), now);
    assert_eq!(
        submit(&mut r, "ARENA", GameSense, vec![kill], now).unwrap(),
        [1]
    );
    assert!(r.flash(now).is_none());
    assert_eq!(ids(&r, 0), [1, 2, 3, 4]);
}

#[test]
fn stopping_an_origin_clears_its_flash_but_reconnecting_keeps_the_ledger() {
    let mut r = Router::default();
    let now = Instant::now();
    let before = r.session();
    let batch = vec![action("kill", 500)];
    r.ingest(input("arena", GameSense, 1, level(0.5)), now, LEASE)
        .unwrap();
    submit(&mut r, "arena", Ngine, batch.clone(), now).unwrap();
    r.ingest(input("arena", Ngine, 1, Payload::Stop), now, LEASE)
        .unwrap();
    assert!(r.flash(now).is_none());
    assert_eq!(r.level(now), Some((0.5, LEASE)));
    r.remove(GameSense, now);
    assert_eq!(r.selected(now), None);
    let later = now + Duration::from_secs(45);
    assert_eq!(
        submit(&mut r, "arena", Lightsync, batch, later).unwrap(),
        [1]
    );
    assert_eq!(r.session(), before);
    assert_eq!(ids(&r, 0), [1]);
    assert_eq!(r.flash(later), None);
}

#[test]
fn heartbeats_neither_create_nor_resurrect_streams_and_focus_owns_all_outputs() {
    let mut r = Router::default();
    let now = Instant::now();
    let second = Duration::from_secs(1);
    let b = |payload| input("beta", Chroma, 7, payload);
    r.ingest(b(Payload::Heartbeat), now, LEASE).unwrap();
    assert!(r.selected(now).is_none());
    r.ingest(input("alpha", GameSense, 7, level(1.0)), now, second)
        .unwrap();
    r.ingest(b(Payload::Frame(frame(20))), now, second).unwrap();
    r.ingest(b(Payload::Heartbeat), now, LEASE).unwrap();
    assert_eq!(r.selected(now), Some("alpha"));
    assert!(r.reading(Chroma, now).is_none());
    r.foreground(Some("Beta.exe"), now);
    assert!(r.level(now).is_none());
    assert_eq!(r.reading(Chroma, now).unwrap().1, LEASE);
    r.foreground(None, now);
    assert_eq!(r.selected(now), Some("beta"));
    r.foreground(Some("alpha"), now);
    assert_eq!(r.selected(now + second), Some("beta"));
    r.ingest(
        input("alpha", GameSense, 7, Payload::Heartbeat),
        now + second,
        LEASE,
    )
    .unwrap();
    assert!(r.level(now + second).is_none());
    assert_eq!(r.selected(now + LEASE), None);
}

#[test]
fn partial_updates_keep_other_channels_and_invalid_levels_do_not_renew_a_lease() {
    let mut r = Router::default();
    let now = Instant::now();
    let packet = |payload| input("arena", Ngine, 3, payload);
    r.ingest(input("arena", GameSense, 3, level(0.75)), now, LEASE)
        .unwrap();
    r.ingest(packet(level(0.0)), now, LEASE).unwrap();
    r.ingest(packet(Payload::Frame(frame(1))), now, LEASE)
        .unwrap();
    assert_eq!(r.level(now), Some((0.0, LEASE)));
    r.ingest(packet(level(0.25)), now, LEASE).unwrap();
    let later = now + Duration::from_secs(1);
    for value in [f32::NAN, f32::INFINITY, -0.01, 1.01] {
        let bad = Payload::Update {
            level: Some(value),
            frame: Some(frame(2)),
        };
        assert!(r.ingest(packet(bad), later, LEASE).is_err());
    }
    let (reading, ttl) = r.reading(Ngine, later).unwrap();
    assert_eq!(reading.level, Some(0.25));
    assert_eq!(reading.frame, Some(frame(1)));
    assert_eq!(ttl, Duration::from_secs(14));
    r.remove(Ngine, later);
    assert_eq!(r.level(later), Some((0.75, ttl)));
}

#[test]
fn same_source_sessions_are_independent_and_stale_stop_is_harmless() {
    let mut r = Router::default();
    let now = Instant::now();
    for (stream, value) in [(1, 0.1), (2, 0.2)] {
        r.ingest(input("arena", Ngine, stream, level(value)), now, LEASE)
            .unwrap();
    }
    for _ in 0..2 {
        r.ingest(input("arena", Ngine, 1, Payload::Stop), now, LEASE)
            .unwrap();
        assert_eq!(r.level(now), Some((0.2, LEASE)));
    }
    r.remove(Ngine, now);
    assert!(r.level(now).is_none());
}

#[test]
fn full_stream_table_allows_renewals_and_releases_slots_at_the_deadline() {
    let mut r = Router::default();
    let now = Instant::now();
    let slot = |stream| input("arena", Ngine, stream, level(0.5));
    for i in 0..96 {
        r.ingest(slot(i), now, LEASE).unwrap();
    }
    assert!(r.ingest(slot(96), now, LEASE).is_err());
    r.ingest(slot(0), now, Duration::from_secs(120)).unwrap();
    assert_eq!(r.level(now + LEASE), Some((0.5, Duration::from_secs(45))));
    r.ingest(slot(96), now + LEASE, LEASE).unwrap();
    assert_eq!(r.selected(now + Duration::from_secs(60)), None);
}

#[test]
fn inactive_game_histories_free_capacity_without_resetting_the_event_sequence() {
    let mut r = Router::default();
    let now = Instant::now();
    let batch = || vec![action("kill", 42)];
    for i in 0..16 {
        let game = format!("arena-{i}");
        assert_eq!(submit(&mut r, &game, Ngine, batch(), now).unwrap(), [i + 1]);
        r.ingest(input(&game, Ngine, 1, Payload::Stop), now, LEASE)
            .unwrap();
    }
    let before = now + Duration::from_secs(599);
    assert!(submit(&mut r, "next", Ngine, batch(), before).is_err());
    let after = now + Duration::from_secs(600);
    assert_eq!(submit(&mut r, "next", Ngine, batch(), after).unwrap(), [17]);
    assert_eq!(ids(&r, 16), [17]);
}

#[test]
fn malformed_batch_is_rejected_as_a_unit_without_burning_ids() {
    let mut r = Router::default();
    let now = Instant::now();
    for bad in [
        action("", 2),
        action("player kill", 2),
        action(&"x".repeat(65), 2),
        Action {
            match_id: String::new(),
            ..action("kill", 2)
        },
    ] {
        let batch = vec![action("kill", 1), bad];
        assert!(submit(&mut r, "arena", Ngine, batch, now).is_err());
        assert_eq!(r.events_after(0).count(), 0);
        assert!(r.flash(now).is_none());
    }
    assert_eq!(
        submit(&mut r, "arena", Ngine, vec![action("kill", 1)], now).unwrap(),
        [1]
    );
}

#[test]
fn queue_loss_is_reported_per_cursor_and_eviction_cannot_replay_an_event() {
    let mut r = Router::default();
    let now = Instant::now();
    for start in (0..256).step_by(16) {
        let batch = (start..start + 16).map(|id| action("kill", id)).collect();
        submit(&mut r, "arena", Ngine, batch, now).unwrap();
    }
    assert!(!r.gap(0));
    submit(
        &mut r,
        "arena",
        Ngine,
        vec![action("kill", 256), action("kill", 257)],
        now,
    )
    .unwrap();
    assert!(r.gap(0));
    assert!(r.gap(1));
    assert!(!r.gap(2));
    assert!(!r.gap(u64::MAX));
    assert_eq!(ids(&r, 0), (3..=258).collect::<Vec<_>>());
    assert_eq!(ids(&r, 256), [257, 258]);
    assert_eq!(
        submit(&mut r, "arena", GameSense, vec![action("kill", 0)], now).unwrap(),
        [1]
    );
    assert_eq!(r.events_after(258).count(), 0);
    assert_eq!(r.events_after(0).next().unwrap().event_id, 3);
}

#[test]
fn history_capacity_counts_distinct_ids_and_never_partially_commits() {
    let mut r = Router::default();
    let now = Instant::now();
    for start in (0..8191).step_by(32) {
        let batch = (start..(start + 32).min(8191))
            .map(|id| action("kill", id))
            .collect();
        submit(&mut r, "arena", Ngine, batch, now).unwrap();
    }
    let overflow = vec![action("kill", 8191), action("kill", 8192)];
    assert!(submit(&mut r, "arena", Ngine, overflow, now).is_err());
    assert_eq!(r.events_after(8191).count(), 0);
    let fits = vec![
        action("kill", 8192),
        action("KILL", 8192),
        action("kill", 0),
    ];
    assert_eq!(
        submit(&mut r, "arena", Ngine, fits, now).unwrap(),
        [8192, 8192, 1]
    );
    assert_eq!(
        submit(&mut r, "arena", GameSense, vec![action("kill", 0)], now).unwrap(),
        [1]
    );
    assert_eq!(ids(&r, 8191), [8192]);
}

#[test]
fn returning_after_history_expiry_does_not_inherit_the_old_match() {
    let mut r = Router::default();
    let now = Instant::now();
    for (elapsed, expected) in [(0, 1), (40, 1), (650, 2)] {
        let then = now + Duration::from_secs(elapsed);
        assert_eq!(
            submit(&mut r, "arena", Ngine, vec![action("kill", 1)], then).unwrap(),
            [expected]
        );
    }
}

#[test]
fn first_picture_is_sticky_until_detach_or_expiry_and_stop_is_scoped() {
    let now = Instant::now();
    let mut router = Router::default();
    let lease = Duration::from_secs(1);
    for (source, id, duration) in [
        (Lightsync, 1u64 << 63, lease),
        (Chroma, 3, LEASE),
        (Ngine, 4, LEASE),
    ] {
        router
            .ingest(
                input("game", source, id, Payload::Frame(frame(source.mask()))),
                now,
                duration,
            )
            .unwrap();
    }
    router.remove_bridge(now);
    assert_eq!(
        router.lighting(now),
        Some((Lightsync, &frame(Lightsync.mask())))
    );
    assert_eq!(
        router.lighting(now + lease),
        Some((Chroma, &frame(Chroma.mask())))
    );
    router.remove(Chroma, now + lease);
    assert_eq!(
        router.lighting(now + lease),
        Some((Ngine, &frame(Ngine.mask())))
    );
    assert_eq!(router.events_after(0).count(), 0);
}

#[test]
fn three_unkeyed_sources_reporting_two_pulses_each_produce_two_events_in_all_orders() {
    // At the normalized input boundary, without any shared IDs or clock.
    // Stock Chroma and LGS frames never claim to be semantic reports.
    let senders = [
        (GameSense, "PLAYER-KILL"),
        (Chroma, "kill"),
        (Lightsync, "player.kill"),
    ];
    let mut cases = 0;
    permutations(&mut [0, 0, 1, 1, 2, 2], 0, &mut |order| {
        let mut router = Router::default();
        let start = Instant::now();
        for (index, &packet) in order.iter().enumerate() {
            let at = start + Duration::from_millis(index as u64 * 7);
            let (source, topic) = senders[packet as usize];
            router
                .ingest(input("arena", source, 1, level(0.5)), at, LEASE)
                .unwrap();
            router
                .reports(
                    "arena",
                    source,
                    vec![Report::Pulse {
                        topic: topic.into(),
                    }],
                    at,
                )
                .unwrap();
        }
        assert_eq!(ids(&router, 0), [1, 2], "{order:?}");
        assert_eq!(
            router.flash(start + Duration::from_millis(35)).unwrap().0,
            senders[order[0] as usize].0
        );
        cases += 1;
    });
    assert_eq!(cases, 90);
}

#[test]
fn automatic_topics_keep_one_authority_even_if_backup_is_late() {
    let mut r = Router::default();
    let now = Instant::now();
    let pulse = |r: &mut Router, source, topic: &str, at| {
        r.ingest(input("arena", source, 1, level(0.5)), at, LEASE)
            .unwrap();
        r.reports(
            "arena",
            source,
            vec![Report::Pulse {
                topic: topic.into(),
            }],
            at,
        )
        .unwrap()[0]
    };
    for (source, ms, expected) in [
        (GameSense, 0, 1),
        (Chroma, 8, 1),
        (GameSense, 35, 2),
        (Lightsync, 50, 2),
        (Ngine, 750, 2),
    ] {
        assert_eq!(
            pulse(&mut r, source, "KILL", now + Duration::from_millis(ms)),
            expected
        );
    }
    let later = now + Duration::from_secs(1);
    assert!(r.flash(later).is_none());
    assert_eq!(ids(&r, 0), [1, 2]);
    assert_eq!(pulse(&mut r, Ngine, "reload", later), 3);
    r.remove(GameSense, later);
    assert_eq!(pulse(&mut r, Ngine, "player_kill", later), 4);
    assert_eq!(pulse(&mut r, GameSense, "player.kill", later), 4);
    assert_eq!(ids(&r, 0), [1, 2, 3, 4]);
}

#[test]
fn native_topic_only_requires_no_match_id_but_rejects_half_a_key() {
    use serde_json::json;
    let mut r = Router::default();
    let now = Instant::now();
    for invalid in [
        json!({"game":"game","topic":"pulse","id":13}),
        json!({"game":"game","topic":"pulse","match_id":"x"}),
    ] {
        assert!(r.request("/v1/event", invalid, now).is_err());
    }
    for id in 1..=2 {
        let reply = r
            .request("/v1/event", json!({"game":"game","topic":"pulse"}), now)
            .unwrap();
        assert_eq!(reply["event_id"], id);
    }
}

#[test]
fn process_birthday_isolates_a_reused_pid_and_focus_uses_the_executable() {
    let p = crate::game::identity::Process {
        pid: 1234,
        started: 1000,
        exe: "Arena.exe".into(),
    };
    let old = p.game_key();
    let new = crate::game::identity::Process { started: 2000, ..p }.game_key();
    let now = Instant::now();
    let mut r = Router::default();
    r.ingest(input("other", Chroma, 1, level(0.8)), now, LEASE)
        .unwrap();
    r.foreground(Some("ARENA.EXE"), now);
    assert_eq!(
        submit(&mut r, &old, Ngine, vec![action("kill", 1)], now).unwrap(),
        [1]
    );
    r.ingest(input(&old, Ngine, 1, Payload::Stop), now, LEASE)
        .unwrap();
    assert_eq!(
        submit(&mut r, &new, Ngine, vec![action("kill", 1)], now).unwrap(),
        [2]
    );
    assert_ne!(old, new);
}
