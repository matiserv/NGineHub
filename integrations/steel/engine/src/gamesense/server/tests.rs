use super::*;
use std::io::{Read, Write};
use std::net::TcpStream;

fn request(server: &Running, method: &str, path: &str, body: Value) -> Value {
    let addr = server.server.server_addr().to_ip().unwrap();
    let mut stream = TcpStream::connect(addr).unwrap();
    stream
        .set_read_timeout(Some(Duration::from_secs(3)))
        .unwrap();
    let data = body.to_string();
    write!(stream, "{method} {path} HTTP/1.1\r\nHost: {addr}\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{data}", data.len()).unwrap();
    let mut reply = String::new();
    stream.read_to_string(&mut reply).unwrap();
    assert!(reply.starts_with("HTTP/1.1 200"), "{reply}");
    serde_json::from_str(reply.split_once("\r\n\r\n").unwrap().1).unwrap()
}

#[test]
fn gamesense_lifecycle_uses_one_receiver_for_both_roles_without_devices() {
    let temp = tempfile::tempdir().unwrap();
    let path = temp.path().join("coreProps.json");
    let state = Arc::new(Mutex::new(GameSense::default()));
    let mut servers = Servers::default();
    let shared = Source::GameSense.mask();
    let configure = |servers: &mut Servers, sources, local| {
        servers
            .update_steel(&state, sources, local, false, &path, || {})
            .unwrap();
    };
    configure(&mut servers, 0, false);
    assert!(!path.exists());
    configure(&mut servers, shared, false);
    let running = servers.steel.as_ref().unwrap();
    let address = fs::read(&path).unwrap();
    let port = running.server.server_addr().to_ip().unwrap();
    assert_eq!(
        serde_json::from_slice::<Value>(&address).unwrap()["address"],
        port.to_string()
    );
    let id = Arc::clone(&running.server);
    let post = |path, data| request(running, "POST", path, data);
    post(
        "/bind_game_event",
        json!({
            "game":"HELIOS", "event":"HP", "handlers":[
              {"device-type":"mouse","zone":"logo","mode":"color",
               "color":{"red":40,"green":10,"blue":90}},
              {"device-type":"screened","zone":"one","mode":"screen",
               "datas":[{"has-text":true,"prefix":"HP "}]}
            ]
        }),
    );
    post(
        "/game_event",
        json!({"game":"HELIOS","event":"HP","data":{"value":75}}),
    );
    let check = |servers: &Servers, local| {
        assert!(Arc::ptr_eq(&id, &servers.steel.as_ref().unwrap().server));
        assert_eq!(fs::read(&path).unwrap(), address);
        let gs = state.lock().unwrap();
        let now = Instant::now();
        assert_eq!(gs.router.level(now).unwrap().0, 0.75);
        assert_eq!(
            gs.router.lighting(now).unwrap().1.pixel(0, 0),
            Rgb(40, 10, 90)
        );
        assert_eq!(gs.lights(now).is_some(), local);
        assert_eq!(
            gs.screen(steelngine_core::oled::KEYBOARD, now).is_some(),
            local
        );
    };
    check(&servers, false);
    for (sources, local) in [(shared, true), (0, true), (shared, false)] {
        configure(&mut servers, sources, local);
        check(&servers, local);
    }
    drop(id);
    configure(&mut servers, 0, false);
    assert!(servers.steel.is_none());
    assert!(!path.exists());
    let gs = state.lock().unwrap();
    assert!(gs.router.level(Instant::now()).is_none());
    assert!(gs.titles(Instant::now()).is_empty());
}

#[test]
fn gamesense_lifecycle_respects_gg_and_does_not_remove_other_sdk_streams() {
    let temp = tempfile::tempdir().unwrap();
    let path = temp.path().join("coreProps.json");
    let original = br#"{"address":"127.0.0.1:42","steelngine":false}"#;
    let replacement = br#"{"address":"127.0.0.1:43","owner":"GG"}"#;
    fs::write(&path, original).unwrap();
    let state = Arc::new(Mutex::new(GameSense::default()));
    let mut servers = Servers::default();
    let mask = Source::GameSense.mask();
    let update = |s: &mut Servers, gg| s.update_steel(&state, mask, false, gg, &path, || {});
    assert!(update(&mut servers, true).is_err());
    assert!(servers.steel.is_none());
    assert_eq!(fs::read(&path).unwrap(), original);
    update(&mut servers, false).unwrap();
    let address = fs::read(&path).unwrap();
    let mut competitor = Servers::default();
    assert!(update(&mut competitor, false).is_err());
    assert_eq!(fs::read(&path).unwrap(), address);
    request(
        servers.steel.as_ref().unwrap(),
        "POST",
        "/game_event",
        json!({"game":"RACE","event":"HP","data":{"value":0}}),
    );
    {
        let mut gs = state.lock().unwrap();
        let now = Instant::now();
        assert_eq!(gs.router.level(now).unwrap().0, 0.);
        let game = gs.router.selected(now).unwrap().to_owned();
        for source in [Source::Chroma, Source::Lightsync] {
            let frame = Frame::new(1, 1, vec![Rgb(1, 2, 3)]).unwrap();
            gs.router
                .ingest(
                    Input {
                        game: game.clone(),
                        source,
                        stream: 7,
                        payload: Payload::Frame(frame),
                    },
                    now,
                    TIMEOUT,
                )
                .unwrap();
        }
    }
    assert!(update(&mut servers, true).is_err());
    assert_eq!(fs::read(&path).unwrap(), original);
    {
        let mut gs = state.lock().unwrap();
        let now = Instant::now();
        assert_eq!(gs.router.level(now), None);
        assert_eq!(gs.router.lighting(now).unwrap().0, Source::Chroma);
        gs.router.remove(Source::Chroma, now);
        assert_eq!(gs.router.lighting(now).unwrap().0, Source::Lightsync);
    }
    update(&mut servers, false).unwrap();
    fs::write(&path, replacement).unwrap();
    for gg in [false, false, true] {
        assert!(update(&mut servers, gg).is_err());
        assert!(servers.steel.is_none());
        assert_eq!(fs::read(&path).unwrap(), replacement);
    }
    update(&mut servers, false).unwrap();
    assert!(servers.steel.is_some());
    drop(servers);
    assert_eq!(fs::read(&path).unwrap(), replacement);
    assert_eq!(fs::read_dir(temp.path()).unwrap().count(), 1);
}

#[test]
fn gamesense_lifecycle_retains_original_across_a_blocked_restore() {
    use std::os::windows::fs::OpenOptionsExt;
    let temp = tempfile::tempdir().unwrap();
    let path = temp.path().join("coreProps.json");
    let backup = temp.path().join("coreProps.przed-steelngine.json");
    let original = br#"{"address":"127.0.0.1:42"}"#;
    fs::write(&path, original).unwrap();
    let current = AddressFile::replace(&path, 31000).unwrap();
    let reader = fs::File::options()
        .read(true)
        .share_mode(3)
        .open(&path)
        .unwrap();
    assert!(current.restore().is_err());
    assert!(current.owns().unwrap());
    assert_eq!(fs::read(&backup).unwrap(), original);
    drop(current);
    drop(reader);
    let recovered = AddressFile::replace(&path, 31001).unwrap();
    recovered.restore().unwrap();
    assert_eq!(fs::read(&path).unwrap(), original);
    assert!(!backup.exists());
}

#[test]
fn gamesense_lifecycle_recovers_after_crash_and_preserves_binary_or_foreign_content() {
    let temp = tempfile::tempdir().unwrap();
    let path = temp.path().join("coreProps.json");
    let backup = temp.path().join("coreProps.przed-steelngine.json");
    for original in [
        b"\xff\xfe\x00\x00".as_slice(),
        br#"{"address":"127.0.0.1:99","steelngine":true,"vendor":"custom"}"#,
    ] {
        fs::write(&path, original).unwrap();
        // A crash releases the OS lease but skips Running::drop.
        drop(AddressFile::replace(&path, 9910).unwrap());
        assert_eq!(fs::read(&backup).unwrap(), original);
        let recovered = AddressFile::replace(&path, 9911).unwrap();
        recovered.restore().unwrap();
        assert_eq!(fs::read(&path).unwrap(), original);
        assert!(!backup.exists());
    }
    let saved = fs::read(&path).unwrap();
    fs::write(&backup, b"unrelated backup").unwrap();
    assert!(AddressFile::replace(&path, 9912).is_err());
    assert_eq!(fs::read(&path).unwrap(), saved);
    assert_eq!(fs::read(&backup).unwrap(), b"unrelated backup");
}

#[test]
fn three_listeners_share_a_single_game_and_occurrence_sequence() {
    // All listeners use OS-assigned ports. No discovery file or hardware.
    let games = Arc::new(Mutex::new(GameSense::default()));
    subscribe(&games);
    let start = |endpoint| listen(games.clone(), endpoint, 0, None, || {}).unwrap();
    let steel = start(Endpoint::Steel);
    let api = start(Endpoint::Api(Source::Auto.mask(), Lightsync::default()));
    let chroma = start(Endpoint::Chroma(Chroma::default()));
    let post = |path, body| request(&api, "POST", path, body);
    let game = "ARENA";
    let action = |id| json!({"match_id":"r2","topic":"KILL","id":id});
    let event = |id| json!({"event":"KILL","data":{"value":1,"frame":{"ngine": action(id)}}});
    let submit = |id| {
        post(
            "/v1/event",
            json!({"game":"arena.exe","match_id":"r2","topic":"player.kill","id":id}),
        )
    };
    let first = submit(81);
    request(
        &steel,
        "POST",
        "/multiple_game_events",
        json!({"game":game,"events":[event(81),event(82),event(81)]}),
    );
    let logi = post("/v1/lightsync/init", json!({"game":game}));
    post(
        "/v1/lightsync/lighting",
        json!({"session":logi["session"],"rgb":[100,0,0],"ngine":action(81)}),
    );
    let razer = request(
        &chroma,
        "POST",
        "/razer/chromasdk",
        json!({"title":"Arena"}),
    );
    let uri = format!("/chromasdk/{}", razer["sessionid"]);
    request(
        &chroma,
        "PUT",
        &format!("{uri}/keyboard"),
        json!({"effect":"CHROMA_STATIC","param":{"color":255},"ngine":action(81)}),
    );
    // Start another occurrence in Chroma. All four adapters see the same key.
    request(
        &chroma,
        "PUT",
        &format!("{uri}/keyboard"),
        json!({"effect":"CHROMA_STATIC","param":{"color":255},"ngine":action(83)}),
    );
    post(
        "/v1/lightsync/lighting",
        json!({"session":logi["session"],"rgb":[0,0,0],"ngine":action(83)}),
    );
    request(
        &steel,
        "POST",
        "/game_event",
        json!({"game":game,"event":"KILL","data":{"frame":{"ngine":action(83)}}}),
    );
    assert_eq!(submit(83)["event_id"], 3);
    post(
        "/v1/lightsync/lighting",
        json!({"session":logi["session"],"rgb":[100,0,0],"ngine":action(84)}),
    );
    assert_eq!(submit(84)["event_id"], 4);
    let again = submit(81);
    assert_eq!(first, again);
    assert_eq!(submit(82)["event_id"], 2);
    post("/v1/update", json!({"game":game,"level":0.0,"rgb":[0,0,0]}));
    assert_eq!(
        games
            .lock()
            .unwrap()
            .router
            .level(Instant::now())
            .unwrap()
            .0,
        0.0
    );
    let events = post("/v1/events", json!({"after":0}));
    assert_eq!(events["session"], first["session"]);
    assert_eq!(events["events"].as_array().unwrap().len(), 4);
    assert_eq!(events["events"][0]["event_id"], 1);
    assert_eq!(events["events"][1]["event_id"], 2);
    {
        let state = games.lock().unwrap();
        let markers = &state.moments.feed.items;
        // IDs 1, 2, 3 and 4 were first seen over NGine, GameSense, Chroma
        // and LIGHTSYNC respectively. Later adapters retried the same IDs.
        assert_eq!(markers.len(), 4);
        for (marker, event) in markers.iter().zip(state.router.events_after(0)) {
            assert_eq!(marker.kind, ngine_core::moments::Kind::Kill);
            assert_eq!(
                (marker.router_session, marker.event_id),
                (event.session_id, event.event_id)
            );
        }
    }
    assert_eq!(post("/v1/events", json!({"after":4}))["events"], json!([]));
    request(&chroma, "DELETE", &uri, json!({}));
    post("/v1/lightsync/stop", json!({"session":logi["session"]}));
    post("/v1/stop", json!({"game":game}));
    request(&steel, "POST", "/stop_game", json!({"game":game}));
    assert!(
        games
            .lock()
            .unwrap()
            .router
            .selected(Instant::now())
            .is_none()
    );
}

#[test]
fn bad_batch_does_not_change_live_state_or_issue_an_action() {
    let mut games = GameSense::default();
    let now = Instant::now();
    games
        .handle(
            "/game_event",
            &json!({"game":"A","event":"HP","data":{"value":25}}),
            now,
        )
        .unwrap();
    let bad = json!({"game":"A","events":[
        {"event":"HP","data":{"value":0,"frame":{"ngine":{"match_id":"match","topic":"kill","id":1}}}},
        {"event":"OTHER","data":"invalid JSON"}
    ]});
    assert!(games.handle("/multiple_game_events", &bad, now).is_err());
    assert_eq!(games.level(now).unwrap().0, 0.25);
    assert_eq!(games.router.events_after(0).count(), 0);
}

#[test]
fn background_heartbeat_cannot_switch_the_active_lights_or_level() {
    let mut games = GameSense::default();
    let now = Instant::now();
    let next = now + Duration::from_secs(1);
    for (name, value) in [("A", 25), ("B", 50)] {
        games
            .handle(
                "/game_event",
                &json!({"game":name,"event":"HP","data":{"value":value}}),
                now,
            )
            .unwrap();
    }
    games
        .handle("/game_heartbeat", &json!({"game":"B"}), next)
        .unwrap();
    assert_eq!(games.level(next).unwrap().0, 0.25);
    assert_eq!(games.active(next).count(), 1);
    games.router.foreground(Some("B.exe"), next);
    assert_eq!(games.level(next).unwrap().0, 0.5);
    assert_eq!(games.active(next).next().unwrap().level(), Some(0.5));
    let mut rules = game::Rules::default();
    rules.add(
        "a".into(),
        game::View::Level,
        game::Trigger::Any,
        Source::Auto,
    );
    games.router.configure(rules, next);
    assert_eq!(games.level(next).unwrap().0, 0.25);
    assert_eq!(games.active(next).next().unwrap().level(), Some(0.5));
}

#[test]
fn terraria_life_remains_independent_from_mana_breath_and_bitmap() {
    // Synthetic GameSense payloads for Terraria's three documented meters,
    // including the process key used by the stock Windows listener.
    for game in ["TERRARIA", "@3a.9c/terraria", "@3a.9e/unknown game"] {
        let mut gs = GameSense::default();
        let now = Instant::now();
        let data = |event, value| json!({"event":event,"data":{"value":value}});
        let batch = |events| json!({"game":game, "events":events});
        let aux = batch(json!([
            data("MANA_PERCENT", 42),
            data("BREATH_PERCENT", 10)
        ]));
        gs.handle("/multiple_game_events", &aux, now).unwrap();
        assert_eq!(gs.level(now), None);
        let frame =
            json!({"event":"DEATH","data":{"value":1, "frame":{"bitmap":vec![[1,2,3];132]}}});
        gs.handle(
            "/multiple_game_events",
            &batch(json!([
                data("LIFE_PERCENT", 26),
                data("MANA_PERCENT", 12),
                frame
            ])),
            now,
        )
        .unwrap();
        let later = now + Duration::from_secs(1);
        gs.handle("/multiple_game_events", &aux, later).unwrap();
        assert_eq!(gs.level(later).unwrap().0, 0.26);
        assert_eq!(
            gs.router.lighting(later).unwrap().1.pixel(21, 5),
            Rgb(1, 2, 3)
        );
        gs.handle(
            "/game_event",
            &json!({"game":game,"event":"LIFE_PERCENT","data":"{\"value\":0}"}),
            later,
        )
        .unwrap();
        assert_eq!(gs.level(later).unwrap().0, 0.);
        gs.handle(
            "/remove_game_event",
            &json!({"game":game,"event":"LIFE_PERCENT"}),
            later,
        )
        .unwrap();
        assert_eq!(gs.level(later), None);
        assert_eq!(gs.router.events_after(0).count(), 0);
    }
}

#[test]
fn game_metadata_recognizes_custom_health_names_and_serialized_handlers() {
    let mut gs = GameSense::default();
    let now = Instant::now();
    for (topic, icon) in [("STATUS_A", 1), ("STATUS_B", 38)] {
        let binding = json!({"game":"TERRARIA","event":topic,"icon_id":icon,"max_value":400,
            "handlers":[json!({"device-type":"mouse","zone":"logo","mode":"color",
                "color":{"red":1,"green":2,"blue":3}}).to_string()]});
        gs.handle("/bind_game_event", &binding, now).unwrap();
        let mut bad = binding.clone();
        bad["icon_id"] = json!(14);
        bad["handlers"] = json!(["{}", "invalid object"]);
        assert!(gs.handle("/bind_game_event", &bad, now).is_err());
        gs.handle(
            "/game_event",
            &json!({"game":"TERRARIA","event":topic,"data":{"value":96}}),
            now,
        )
        .unwrap();
        assert_eq!(gs.level(now).unwrap().0, 0.24);
        assert_eq!(gs.lights(now).unwrap().zones[9], Some(Rgb(1, 2, 3)));
        gs.handle(
            "/remove_game_event",
            &json!({"game":"TERRARIA","event":topic}),
            now,
        )
        .unwrap();
    }
    assert_eq!(gs.router.events_after(0).count(), 0);
}

#[test]
fn independent_kill_death_assist_counters_share_occurrences_with_other_sources() {
    let mut gs = GameSense::default();
    let now = Instant::now();
    let packet = |kills, deaths, assists| {
        json!({"game":"ARENA","events":[
            {"event":"PLAYER_KILLS","data":{"value":kills}},
            {"event":"PLAYER-DEATHS","data":{"value":deaths}},
            {"event":"PLAYER_ASSISTS","data":{"value":assists}},
            {"event":"DEATH","data":{}},
            {"event":"ASSIST","data":{"value":1}}
        ]})
    };
    for batch in [packet(12, 2, 9), packet(13, 3, 10), packet(13, 3, 10)] {
        gs.handle("/multiple_game_events", &batch, now).unwrap();
    }
    assert_eq!(gs.level(now), None);
    for (id, topic) in [
        (1, "player.kill"),
        (2, "player.death"),
        (3, "player.assist"),
    ] {
        let ack = gs
            .router
            .request("/v1/event", json!({"game":"arena","topic":topic}), now)
            .unwrap();
        assert_eq!(ack["event_id"], id);
    }
    // Distinct legitimate events in the same batch survive. Skips and
    // resets in another counter have no effect on a topic's own baseline.
    gs.handle("/multiple_game_events", &packet(0, 4, 14), now)
        .unwrap();
    gs.handle("/multiple_game_events", &packet(1, 4, 15), now)
        .unwrap();
    assert_eq!(
        gs.router
            .events_after(0)
            .map(|event| (event.event_id, event.topic.as_str()))
            .collect::<Vec<_>>(),
        [
            (1, "player.kill"),
            (2, "player.death"),
            (3, "player.assist"),
            (4, "player.death"),
            (5, "player.kill"),
            (6, "player.assist")
        ]
    );
}

#[test]
fn pulse_aliases_are_independent_and_invalid_batches_do_not_consume_counter_steps() {
    let mut gs = GameSense::default();
    let now = Instant::now();
    let batch = |events| json!({"game":"ARENA","events":events});
    let event = |name, value| json!({"event":name,"data":{"value":value}});
    gs.handle(
        "/multiple_game_events",
        &batch(json!([
            event("PLAYER_DEATH",1), event("DEATH",1), event("PLAYER-DEATH",1),
            {"event":"PLAYER-ASSIST","data":{}}, event("PLAYER_ASSIST",0), event("KILLS",40)
        ])),
        now,
    )
    .unwrap();
    assert!(
        gs.handle(
            "/multiple_game_events",
            &batch(json!([
                event("KILLS",41),event("PLAYER_ASSIST",1),{"event":"HP","data":null}
            ])),
            now
        )
        .is_err()
    );
    gs.handle(
        "/multiple_game_events",
        &batch(json!([event("KILLS", 41)])),
        now,
    )
    .unwrap();
    assert_eq!(
        gs.router
            .events_after(0)
            .map(|e| e.topic.as_str())
            .collect::<Vec<_>>(),
        [
            "player.death",
            "player.death",
            "player.assist",
            "player.kill"
        ]
    );
}

#[test]
#[ignore = "requires Python 3 and the game-rgb SDK checkout"]
fn python_sdk_roundtrip() {
    // All clients perform their normal HTTP exchange on ephemeral loopback ports.
    // Avoid touching the live desktop discovery file or any vendor service.
    let games = Arc::new(Mutex::new(GameSense::default()));
    let temp = tempfile::tempdir().unwrap();
    let props = temp
        .path()
        .join("SteelSeries/SteelSeries Engine 3/coreProps.json");
    let (levels, sampled) = std::sync::mpsc::channel();
    let shared = games.clone();
    let steel = start(games.clone(), &props, move || {
        let gs = shared.lock().unwrap();
        let now = Instant::now();
        if let Some((level, _)) = gs.router.level(now)
            && let Some((Source::GameSense, picture)) = gs.router.lighting(now)
        {
            let _ = levels.send((level, picture.pixel(0, 0)));
        }
    })
    .unwrap();
    let api = listen(
        games.clone(),
        Endpoint::Api(Source::Auto.mask(), Lightsync::default()),
        0,
        None,
        || {},
    )
    .unwrap();
    let port = |server: &Running| {
        server
            .server
            .server_addr()
            .to_ip()
            .unwrap()
            .port()
            .to_string()
    };
    let sdk = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../../sdk/game-rgb");
    let result = std::process::Command::new("python").current_dir(sdk)
        .env("ProgramData", temp.path())
        .args(["-B","-c", r#"
from http.client import HTTPConnection
import events, lightsync, game_rgb, sys
assert game_rgb._port() == int(sys.argv[1])
def connect(host, port, **kwargs):
    assert (host, port) == ('127.0.0.1', 49381)
    return HTTPConnection(host, int(sys.argv[2]), **kwargs)
events.HTTPConnection = lightsync.HTTPConnection = connect
with game_rgb.GameRGB('ARENA', keyboard=True, mouse=True) as gs, events.GameEvents('arena.exe') as hub, lightsync.Lightsync('arena') as led:
    gs.send(25,keyboard=[(255,0,0)]*132,mouse=[(0,0,255)]*10)
    led.set_lighting(100,20,0)
    led.save()
    led.set_key(10,4,0,0,0)
    led.restore()
    hub.update(level=0, rgb=(0,0,0))
    first = hub.event('r2','kill',42)
    gs._post('/game_event',event='LEVEL',data={'frame':{'ngine':{'match_id':'r2','topic':'player.kill','id':42}}})
    assert hub.event('r2','player_kill',42) == first
    assert hub.event('r2','kill',43)['event_id'] == 2
    assert [e['event_id'] for e in events.read_events()['events']] == [1,2]
    assert hub.pulse('reload')['event_id'] == 3
    assert hub.pulse('reload')['event_id'] == 4
    own = hub.event('r2','death',15, player='self', namespace='scores')
    assert own['event_id'] == 5
    assert hub.event('r2','PLAYER_DEATH',15, player='self',namespace='scores') == own
    page = events.read_events(100, session=first['session'] ^ 1)
    assert page['gap'] and [e['event_id'] for e in page['events']] == [1,2,3,4,5]
    hub.heartbeat()
    led.heartbeat()
    gs.heartbeat()
"#, &port(&steel), &port(&api)]).output().unwrap();
    assert!(
        result.status.success(),
        "{}",
        String::from_utf8_lossy(&result.stderr)
    );
    let state = games.lock().unwrap();
    assert!(
        sampled
            .try_iter()
            .any(|(level, pixel)| level == 0.25 && pixel == Rgb(255, 0, 0))
    );
    assert_eq!(state.router.events_after(0).count(), 5);
    assert!(state.router.selected(Instant::now()).is_none());
}

#[test]
fn removing_health_restores_the_next_topic_and_does_not_extend_its_lease() {
    let mut gs = GameSense::default();
    let now = Instant::now();
    for (topic, value) in [("HP", 25), ("AMMO", 40)] {
        gs.handle(
            "/game_event",
            &json!({"game":"A","event":topic,"data":{"value":value}}),
            now,
        )
        .unwrap();
    }
    assert_eq!(gs.level(now).unwrap().0, 0.25);
    let next = now + Duration::from_secs(1);
    gs.handle(
        "/remove_game_event",
        &json!({"game":"A","event":"HP"}),
        next,
    )
    .unwrap();
    assert_eq!(gs.level(next), Some((0.4, Duration::from_secs(14))));
    gs.handle(
        "/remove_game_event",
        &json!({"game":"A","event":"AMMO"}),
        next,
    )
    .unwrap();
    assert_eq!(gs.level(next), None);
}

pub(super) fn subscribe(games: &Mutex<GameSense>) {
    let process = game::identity::process(std::process::id()).unwrap();
    games
        .lock()
        .unwrap()
        .moments
        .request(Some(ngine_core::moments::feed::Target {
            game_key: process.game_key(),
            hwnd: 2,
        }));
}

#[test]
#[cfg(windows)]
fn one_process_three_stock_protocols_no_shared_title_or_occurrence_id() {
    // All clients are in this process. No game files, production ports, device
    // service, discovery file or NGine extension are involved.
    let games = Arc::new(Mutex::new(GameSense::default()));
    let mut rules = game::Rules::default();
    rules.add(
        game::Title::default(),
        game::View::Lighting,
        game::Trigger::Any,
        Source::Auto,
    );
    games
        .lock()
        .unwrap()
        .router
        .configure(rules, Instant::now());
    let start = |endpoint| listen(games.clone(), endpoint, 0, None, || {}).unwrap();
    let steel = start(Endpoint::Steel);
    let chroma = start(Endpoint::Chroma(Chroma::default()));
    let api = start(Endpoint::Api(Source::Auto.mask(), Lightsync::default()));
    let path = format!(r"\\.\pipe\NGine-test-game-{}", std::process::id());
    let (tx, rx) = std::sync::mpsc::channel();
    let callback = lgs_callback(games.clone(), move || {
        let _ = tx.send(());
    });
    let _lgs = game::logi_pipe::named(&path, callback).unwrap();
    let mut pipe = std::fs::OpenOptions::new()
        .read(true)
        .write(true)
        .open(&path)
        .unwrap();
    let mut packet = |cmd: u32, body: &[u8]| {
        let mut bytes = (8 + body.len() as u32).to_le_bytes().to_vec();
        bytes.extend(cmd.to_le_bytes());
        bytes.extend(body);
        pipe.write_all(&bytes).unwrap();
    };
    let read = || {
        let gs = games.lock().unwrap();
        let (source, frame) = gs.router.lighting(Instant::now()).unwrap();
        (source, frame.pixel(0, 0))
    };
    let version = request(&chroma, "GET", "/razer/chromasdk", Value::Null);
    assert_eq!(version["version"], "4.0.0");
    let session = request(
        &chroma,
        "POST",
        "/razer/chromasdk",
        json!({"title":"Multiplayer Deluxe","category":"game","device_supported":["keyboard"]}),
    );
    let uri = format!("/chromasdk/{}", session["sessionid"]);
    let put = |value| {
        request(
            &chroma,
            "PUT",
            &format!("{uri}/keyboard"),
            json!({"effect":"CHROMA_STATIC","param":{"color":value}}),
        )
    };
    // Older Unity REST games define effects before activating them by ID.
    let id = request(
        &chroma,
        "POST",
        &format!("{uri}/keyboard/custom"),
        json!(vec![vec![255; 22]; 6]),
    );
    let effect = json!({"id":id["id"], "ids":null});
    assert!(
        games
            .lock()
            .unwrap()
            .router
            .lighting(Instant::now())
            .is_none()
    );
    request(&chroma, "PUT", &format!("{uri}/effect"), effect.clone());
    request(&chroma, "PUT", &format!("{uri}/effect/remove"), effect);
    let executable = r"C:\Games\Demo64.exe"
        .encode_utf16()
        .chain([0])
        .flat_map(u16::to_le_bytes)
        .collect::<Vec<_>>();
    packet(0x801, &executable);
    packet(
        0x802,
        &[0u32, 100, 0]
            .into_iter()
            .flat_map(u32::to_le_bytes)
            .collect::<Vec<_>>(),
    );
    rx.recv_timeout(Duration::from_secs(3)).unwrap();
    assert_eq!(read(), (Source::Chroma, Rgb(255, 0, 0)));
    subscribe(&games);
    let count = |n| json!({"event":"PLAYER-KILLS","data":{"value":n}});
    let batch = |events: Value| {
        request(
            &steel,
            "POST",
            "/multiple_game_events",
            json!({"game":"MP_245","events":events}),
        )
    };
    for method in ["GET", "POST"] {
        request(
            &steel,
            method,
            "/supports_multiple_game_events",
            Value::Null,
        );
    }
    request(
        &steel,
        "POST",
        "/bind_game_event",
        json!({"game":"MP_245","event":"FLIGHT_MODE","handlers":[
            {"device-type":"mouse","zone":"logo","mode":"color",
             "color":{"red":75,"green":22,"blue":91}}
        ]}),
    );
    batch(json!([count(6), count(7), count(7),
        {"event":"FLIGHT_MODE","data":{"value":1}}
    ]));
    assert_eq!(games.lock().unwrap().titles(Instant::now()), ["MP_245"]);
    let page = || request(&api, "POST", "/v1/events", json!({"after":0}));
    let first = page();
    assert_eq!(first["events"].as_array().unwrap().len(), 1);
    assert_eq!(first["events"][0]["event_id"], 1);
    assert_eq!(first["events"][0]["topic"], "player.kill");
    // Neither repeated nor conflicting RGB data may create another kill.
    put(255);
    put(0xff0000);
    assert_eq!(read(), (Source::Chroma, Rgb(0, 0, 255)));
    assert_eq!(page(), first);
    request(&chroma, "DELETE", &uri, json!({}));
    assert_eq!(read(), (Source::Lightsync, Rgb(0, 255, 0)));
    assert_eq!(page(), first);
    batch(json!([count(8), count(9)]));
    assert_eq!(page()["events"].as_array().unwrap().len(), 3);
    {
        let state = games.lock().unwrap();
        assert_eq!(
            state
                .moments
                .feed
                .items
                .iter()
                .map(|m| m.event_id)
                .collect::<Vec<_>>(),
            [1, 2, 3]
        );
    }
    drop(pipe);
    let deadline = Instant::now() + Duration::from_secs(3);
    while read().0 == Source::Lightsync {
        rx.recv_timeout(deadline.saturating_duration_since(Instant::now()))
            .unwrap();
    }
    assert_eq!(read(), (Source::GameSense, Rgb(75, 22, 91)));
    assert_eq!(page()["events"].as_array().unwrap().len(), 3);
    request(&steel, "POST", "/stop_game", json!({"game":"MP_245"}));
    assert_eq!(games.lock().unwrap().router.selected(Instant::now()), None);
}

#[test]
fn counter_baselines_reset_without_replaying_and_fast_pulses_survive() {
    let mut gs = GameSense::default();
    let now = Instant::now();
    let mut count = |at, value, expected| {
        gs.handle(
            "/game_event",
            &json!({"game":"A","event":"KILLS","data":{"value":value}}),
            at,
        )
        .unwrap();
        assert_eq!(gs.router.events_after(0).count(), expected);
    };
    count(now, 17, 0);
    count(now, 17, 0);
    count(now, 18, 1);
    count(now, 20, 1);
    count(now, 0, 1);
    count(now, 1, 2);
    let later = now + TIMEOUT;
    count(later, 2, 2);
    gs.handle("/stop_game", &json!({"game":"A"}), later)
        .unwrap();
    let pulse = json!({"event":"KILL","data":{}});
    gs.handle(
        "/multiple_game_events",
        &json!({"game":"A","events":[pulse,pulse,{"event":"KILL","data":{"value":0}}]}),
        later,
    )
    .unwrap();
    assert_eq!(gs.router.events_after(0).count(), 4);
    gs.handle(
        "/game_event",
        &json!({"game":"A","event":"HP","data":{"value":0}}),
        later,
    )
    .unwrap();
    assert_eq!(gs.router.events_after(0).count(), 4);
}

#[test]
#[cfg(windows)]
#[ignore = "requires Python and the built NGine provider DLL from this workspace"]
fn native_chroma_provider_roundtrip() {
    // Use only our own built artifact, by absolute path in a separate process.
    // The test never opens any production listener, vendor installation or device.
    let games = Arc::new(Mutex::new(GameSense::default()));
    let results = Arc::new(Mutex::new(Vec::new()));
    let changes = results.clone();
    let state = games.clone();
    let receiver = listen(
        games.clone(),
        Endpoint::Chroma(Chroma::default()),
        0,
        None,
        move || {
            let gs = state.lock().unwrap();
            let sample = gs
                .router
                .lighting(Instant::now())
                .map(|(_, f)| f.pixel(0, 0));
            changes.lock().unwrap().push(sample);
        },
    )
    .unwrap();
    let port = receiver.server.server_addr().to_ip().unwrap().port();
    let dll = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../../target/debug/ngine_chroma.dll");
    assert!(dll.is_file(), "Build ngine-chroma first");
    let run = std::process::Command::new("python")
        .args([
            "-I",
            "-B",
            "-c",
            r#"
import ctypes as c, sys
class Guid(c.Structure):
    _fields_ = [('a',c.c_uint32),('b',c.c_uint16),('c',c.c_uint16),('d',c.c_uint8*8)]
sdk = c.CDLL(sys.argv[1])
sdk.CreateKeyboardEffect.argtypes = [c.c_int, c.c_void_p, c.POINTER(Guid)]
sdk.SetEffect.argtypes = sdk.DeleteEffect.argtypes = [Guid]
assert sdk.Init() == 0
try:
    effect = Guid()
    assert sdk.CreateKeyboardEffect(4, c.byref(c.c_uint32(255)), c.byref(effect)) == 0
    assert sdk.CreateKeyboardEffect(4, c.byref(c.c_uint32(0xff0000)), None) == 0
    assert sdk.SetEffect(effect) == 0
    assert sdk.DeleteEffect(effect) == 0
    assert sdk.SetEffect(effect) != 0
finally:
    assert sdk.UnInit() == 0
"#,
        ])
        .arg(dll)
        .env("NGINE_CHROMA_PORT", port.to_string())
        .output()
        .unwrap();
    assert!(
        run.status.success(),
        "{}",
        String::from_utf8_lossy(&run.stderr)
    );
    assert_eq!(
        results.lock().unwrap().as_slice(),
        [Some(Rgb(0, 0, 255)), Some(Rgb(255, 0, 0)), None]
    );
    assert!(
        games
            .lock()
            .unwrap()
            .router
            .selected(Instant::now())
            .is_none()
    );
}

#[test]
fn web_sample_must_have_one_opted_in_local_origin() {
    let games = Arc::new(Mutex::new(GameSense::default()));
    let example = "http://localhost:3000";
    let open = |endpoint, setting| {
        listen_with_origin(games.clone(), endpoint, 0, None, || {}, setting).unwrap()
    };
    let send = |server: &Running, origin: &str, method: &str, path: &str, body: &str| {
        let addr = server.server.server_addr().to_ip().unwrap();
        let mut http = TcpStream::connect(addr).unwrap();
        http.set_read_timeout(Some(Duration::from_secs(3))).unwrap();
        write!(http,"{method} {path} HTTP/1.1\r\nHost: localhost:{}\r\nOrigin: {origin}\r\nConnection: close\r\nContent-Type: application/json\r\nContent-Length: {}\r\n\r\n{body}",addr.port(),body.len()).unwrap();
        let mut result = String::new();
        http.read_to_string(&mut result).unwrap();
        result
    };
    let default = open(Endpoint::Chroma(Chroma::default()), None);
    let api = open(
        Endpoint::Api(Source::Auto.mask(), Lightsync::default()),
        Some(example.into()),
    );
    let enabled = open(Endpoint::Chroma(Chroma::default()), Some(example.into()));
    let root = "/razer/chromasdk";
    for (server, origin) in [
        (&default, example),
        (&api, example),
        (&enabled, "http://localhost:3001"),
        (&enabled, "null"),
        (
            &enabled,
            "http://localhost:3000\r\nOrigin: http://localhost:3000",
        ),
    ] {
        let denied = send(server, origin, "OPTIONS", root, "");
        assert!(denied.starts_with("HTTP/1.1 400"), "{denied}");
        assert!(
            !denied
                .to_ascii_lowercase()
                .contains("access-control-allow-origin")
        );
    }
    let check = |method: &str, path: &str, body: &str| {
        let reply = send(&enabled, example, method, path, body);
        assert!(reply.starts_with("HTTP/1.1 200"), "{reply}");
        assert!(
            reply
                .to_ascii_lowercase()
                .contains("access-control-allow-origin: http://localhost:3000\r\n")
        );
        serde_json::from_str::<Value>(reply.split_once("\r\n\r\n").unwrap().1).unwrap()
    };
    check("OPTIONS", root, "");
    let app = json!({"title":"Color sample","device_supported":["keyboard","mouse","headset","mousepad","keypad","chromalink"],"category":"application"});
    let reg = check("POST", root, &app.to_string());
    let path = format!("/chromasdk/{}/keyboard", reg["sessionid"]);
    check("OPTIONS", &path, "");
    check(
        "PUT",
        &path,
        &json!({"effect":"CHROMA_STATIC","param":{"color":255},"ngine":{"topic":"kill"}})
            .to_string(),
    );
    let gs = games.lock().unwrap();
    assert_eq!(
        gs.router.lighting(Instant::now()).unwrap().1.pixel(0, 0),
        Rgb(255, 0, 0)
    );
    assert_eq!(gs.router.events_after(0).count(), 0);
}
