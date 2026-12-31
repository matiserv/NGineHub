use super::*;
use ngine_core::game::{Action, Report, Rules, Trigger, View};
use serde_json::{Value, json};

fn base() -> Value {
    json!({
        "activePlayer":{
            "riotId":"local#one","riotIdGameName":"local",
            "championStats":{"currentHealth":0,"maxHealth":250}
        },
        "allPlayers":[
            {"riotId":"local#one","riotIdGameName":"local",
             "scores":{"kills":1,"deaths":0,"assists":0}},
            {"riotId":"other#two","riotIdGameName":"other",
             "scores":{"kills":0,"deaths":1,"assists":0}}
        ],
        "events":{"Events":[
            {"EventID":0,"EventName":"GameStart","EventTime":0.0},
            {"EventID":1,"EventName":"ChampionKill","EventTime":11.0,
             "KillerName":"local","VictimName":"other"}
        ]},
        "gameData":{"gameTime":14.0}
    })
}

fn append(v: &mut Value, id: u64, time: f64, killer: &str, victim: &str, assists: &[&str]) {
    v["events"]["Events"].as_array_mut().unwrap().push(json!({
        "EventID":id,"EventName":"ChampionKill","EventTime":time,
        "VictimName":victim,"KillerName":killer,"Assisters":assists,
    }));
    v["gameData"]["gameTime"] = json!(time);
}

fn sample(v: &Value) -> Snapshot {
    serde_json::from_value(v.clone()).unwrap()
}

fn consume(tracker: &mut Tracker, v: &Value) -> Vec<Action> {
    tracker.consume(sample(v))
}

#[test]
fn joins_in_progress_and_preserves_distinct_fast_kills_without_echoes() {
    let mut v = base();
    let mut t = Tracker::default();
    assert_eq!(sample(&v).level(), Some(0.));
    assert!(consume(&mut t, &v).is_empty());
    append(&mut v, 2, 14.001, "local", "other", &[]);
    append(&mut v, 3, 14.036, "local#one", "another", &[]);
    v["allPlayers"][0]["scores"]["kills"] = json!(3);
    v["events"]["Events"].as_array_mut().unwrap().push(json!({
        "EventID":4,"EventName":"Multikill","EventTime":14.036,"KillerName":"local"
    }));
    let events = consume(&mut t, &v);
    assert_eq!(events.iter().map(|a| a.id).collect::<Vec<_>>(), [2, 3]);
    assert!(events.iter().all(|a| a.topic == "player.kill"));
    assert!(consume(&mut t, &v).is_empty());
    assert!(consume(&mut Tracker::default(), &v).is_empty());
    let mut reset = base();
    reset["events"]["Events"]
        .as_array_mut()
        .unwrap()
        .truncate(1);
    reset["gameData"]["gameTime"] = json!(0.1);
    reset["allPlayers"][0]["scores"]["kills"] = json!(0);
    assert!(consume(&mut t, &reset).is_empty());
    append(&mut reset, 2, 0.2, "local", "other", &[]);
    reset["allPlayers"][0]["scores"]["kills"] = json!(1);
    let next = consume(&mut t, &reset);
    assert_eq!(next[0].id, events[0].id);
    assert_ne!(next[0].match_id, events[0].match_id);
}

#[test]
fn assists_deaths_and_other_players_never_become_local_kills() {
    let mut v = base();
    let mut t = Tracker::default();
    consume(&mut t, &v);
    append(&mut v, 5, 14.1, "other", "another", &[]);
    append(&mut v, 6, 14.2, "other", "another", &["local"]);
    append(&mut v, 7, 14.3, "other", "local#one", &[]);
    v["allPlayers"][0]["scores"] = json!({"kills":1,"deaths":1,"assists":1});
    let actions = consume(&mut t, &v);
    assert_eq!(actions.len(), 2);
    assert_eq!(
        (actions[0].id, actions[0].topic.as_str()),
        (6, "player.assist")
    );
    assert_eq!(
        (actions[1].id, actions[1].topic.as_str()),
        (7, "player.death")
    );
}

#[test]
fn ambiguous_alias_wrong_score_and_unidentified_player_cannot_emit_actions() {
    let mut v = base();
    let mut t = Tracker::default();
    consume(&mut t, &v);
    append(&mut v, 2, 14.2, "local", "other", &[]);
    assert!(consume(&mut t, &v).is_empty());
    v["allPlayers"][1]["riotIdGameName"] = json!("local");
    v["allPlayers"][0]["scores"]["kills"] = json!(2);
    append(&mut v, 3, 14.5, "local", "another", &[]);
    assert!(consume(&mut t, &v).is_empty());
    v["activePlayer"]["riotId"] = json!("absent");
    append(&mut v, 4, 14.6, "local#one", "another", &[]);
    v["allPlayers"][0]["scores"]["kills"] = json!(3);
    assert!(consume(&mut t, &v).is_empty());
    v["activePlayer"]["riotId"] = json!("local#one");
    assert!(consume(&mut t, &v).is_empty());
}

#[test]
fn detach_restores_the_prior_stream_and_reconnect_starts_from_the_new_snapshot() {
    let mut v = base();
    let mut session = Session::default();
    let games = Mutex::new(GameSense::default());
    let game = "@a.b/league of legends";
    let now = Instant::now();
    games
        .lock()
        .unwrap()
        .router
        .ingest(
            Input {
                game: game.into(),
                source: Source::GameSense,
                stream: 9,
                payload: Payload::Update {
                    level: Some(0.25),
                    frame: None,
                },
            },
            now,
            TTL,
        )
        .unwrap();
    session.apply(&games, game.into(), sample(&v), now);
    assert_eq!(games.lock().unwrap().router.level(now).unwrap().0, 0.);
    assert!(session.detach(&games, now));
    assert_eq!(games.lock().unwrap().router.level(now).unwrap().0, 0.25);
    append(&mut v, 2, 14.2, "local", "other", &[]);
    v["allPlayers"][0]["scores"]["kills"] = json!(2);
    session.apply(&games, game.into(), sample(&v), now);
    assert_eq!(games.lock().unwrap().router.events_after(0).count(), 0);
}

#[test]
fn a_verified_game_focus_change_precedes_the_next_engine_tick() {
    let mut v = base();
    let mut session = Session::default();
    let games = Mutex::new(GameSense::default());
    let now = Instant::now();
    let game = "@a.b/league of legends";
    session.apply(&games, game.into(), sample(&v), now);
    {
        let r = &mut games.lock().unwrap().router;
        r.ingest(
            Input {
                game: "other".into(),
                source: Source::Chroma,
                stream: 0,
                payload: Payload::Update {
                    level: None,
                    frame: None,
                },
            },
            now,
            TTL,
        )
        .unwrap();
        r.foreground(Some("other.exe"), now);
        assert_eq!(r.selected(now), Some("other"));
    }
    append(&mut v, 2, 14.2, "local", "other", &[]);
    v["allPlayers"][0]["scores"]["kills"] = json!(2);
    session.apply(&games, game.into(), sample(&v), now);
    assert_eq!(games.lock().unwrap().router.events_after(0).count(), 1);
}

#[test]
fn selected_api_owns_a_kill_even_when_an_sdk_arrives_first() {
    let mut v = base();
    let mut session = Session::default();
    let games = Mutex::new(GameSense::default());
    let game = "@a.b/league of legends";
    games
        .lock()
        .unwrap()
        .moments
        .request(Some(ngine_core::moments::feed::Target {
            game_key: game.into(),
            hwnd: 1,
        }));
    let now = Instant::now();
    let mut rules = Rules::default();
    rules.add(
        "league of legends".into(),
        View::Action,
        Trigger::Kill,
        Source::Auto,
    );
    games.lock().unwrap().router.configure(rules, now);
    session.apply(&games, game.into(), sample(&v), now);
    let send = |source| {
        games
            .lock()
            .unwrap()
            .router
            .reports(
                game,
                source,
                vec![Report::Pulse {
                    topic: "player.kill".into(),
                }],
                now,
            )
            .unwrap();
    };
    send(Source::GameSense);
    send(Source::Ngine);
    assert_eq!(games.lock().unwrap().router.events_after(0).count(), 0);
    append(&mut v, 2, 14.2, "local", "other", &[]);
    v["allPlayers"][0]["scores"]["kills"] = json!(2);
    session.apply(&games, game.into(), sample(&v), now);
    send(Source::Chroma);
    send(Source::Lightsync);
    send(Source::GameSense);
    session.apply(&games, game.into(), sample(&v), now);
    let state = games.lock().unwrap();
    let events = state.router.events_after(0).collect::<Vec<_>>();
    assert_eq!(events.len(), 1);
    assert_eq!(events[0].topic, "player.kill");
    let feed = &state.moments.feed;
    assert_eq!(feed.items.len(), 1);
    assert_eq!(feed.items[0].event_id, events[0].event_id);
    assert_eq!(feed.game_key, game);
    assert_eq!(feed.router_session, state.router.session());
    assert_eq!(feed.items[0].kind, ngine_core::moments::Kind::Kill);
}
