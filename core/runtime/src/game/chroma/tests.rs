use super::*;

fn register(chroma: &mut Chroma, now: Instant) -> String {
    let body = json!({
        "title": "Sample Game",
        "category": "game",
        "device_supported": ["keyboard", "mouse", "chromalink"]
    });
    let (reply, input) = chroma
        .request("POST", "/razer/chromasdk", &body, now, 9000)
        .unwrap();
    assert!(input.is_none());
    let id = reply["sessionid"].as_u64().unwrap();
    let path = format!("/chromasdk/{id}");
    assert_eq!(reply["uri"], format!("http://127.0.0.1:9000{path}"));
    path
}

fn frame(input: Option<Input>) -> Frame {
    let input = input.unwrap();
    assert_eq!(input.source, Source::Chroma);
    assert_eq!(input.game, "Sample Game");
    let Payload::Frame(frame) = input.payload else {
        panic!("expected Chroma colors")
    };
    frame
}

#[test]
fn legacy_unity_can_discover_preload_play_and_remove_an_animation() {
    let mut c = Chroma::default();
    let now = Instant::now();
    let root = "/razer/chromasdk";
    let (version, input) = c.request("GET", root, &Value::Null, now, 54235).unwrap();
    assert!(input.is_none());
    // ChromaConnectionManager refuses to initialize unless it sees a triplet.
    let parts: Vec<_> = version["version"]
        .as_str()
        .unwrap()
        .split('.')
        .map(|s| s.parse::<u32>().unwrap())
        .collect();
    assert_eq!(parts.len(), 3);
    assert!(parts[0] >= 2);

    let info = json!({
        "title":"Sample Game", "description":"Lighting",
        "author":{"name":"Studio","contact":"support@example.test"},
        "device_supported":["keyboard","mouse","headset","mousepad","keypad","chromalink"],
        "category":"application"
    });
    let (reply, input) = c.request("POST", root, &info, now, 54235).unwrap();
    assert!(input.is_none());
    let uri = reply["uri"]
        .as_str()
        .unwrap()
        .strip_prefix("http://127.0.0.1:54235")
        .unwrap();
    let mut send = |method, path: &str, body: &Value| {
        c.request(method, &format!("{uri}/{path}"), body, now, 54235)
    };
    let (tick, input) = send("PUT", "heartbeat", &Value::Null).unwrap();
    assert_eq!(tick["tick"], 1);
    assert!(input.is_none());
    let mut keys = vec![vec![0; 22]; 6];
    keys[3][4] = 0x112233;
    let (cached, input) = send("POST", "keyboard/custom", &json!(keys)).unwrap();
    assert!(input.is_none());
    let id = json!({"id":cached["id"], "ids":null});
    let (_, input) = send("PUT", "effect", &id).unwrap();
    assert_eq!(frame(input).pixel(4, 3), Rgb(0x33, 0x22, 0x11));
    let (_, input) = send("PUT", "effect/remove", &id).unwrap();
    assert!(matches!(input.unwrap().payload, Payload::Heartbeat));
    assert!(send("PUT", "effect", &id).is_err());
    let (_, input) = send("DELETE", "", &Value::Null).unwrap();
    assert!(matches!(input.unwrap().payload, Payload::Stop));
}

#[test]
fn legacy_short_paths_accept_raw_values_and_validate_the_surface() {
    for (path, body, w, h) in [
        ("mousepad/custom", json!(vec![255; 15]), 15, 1),
        ("headset/custom", json!(vec![255; 5]), 5, 1),
        ("chromalink/custom", json!(vec![255; 5]), 5, 1),
        ("keypad/custom", json!(vec![vec![255; 5]; 4]), 5, 4),
        ("mouse/custom2", json!(vec![vec![255; 7]; 9]), 7, 9),
        ("keyboard/static", json!(255), 1, 1),
    ] {
        assert_eq!(
            Surface::decode(path, &body).unwrap().frame,
            Frame::new(w, h, vec![Rgb(255, 0, 0); w * h]).unwrap()
        );
    }
    let black = Surface::decode("keyboard/none", &Value::Null).unwrap();
    assert_eq!(black.frame.pixel(0, 0), Rgb::default());
    for (path, body) in [
        ("keyboard/none", json!(255)),
        ("keyboard/static", json!(-1)),
        ("keyboard/static/none", json!(0)),
        ("mousepad/custom", json!(vec![1; 14])),
        ("mouse/custom", json!(vec![vec![0; 7]; 9])),
        ("mouse/custom2", json!(vec![vec![0; 9]; 7])),
    ] {
        assert!(Surface::decode(path, &body).is_err());
    }
}

#[test]
fn localized_game_titles_are_limited_by_characters_in_rest_and_websocket() {
    let now = Instant::now();
    let info = |end: &str| {
        json!({
            "title":format!("{}{end}", "星".repeat(63)),
            "device_supported":["keyboard"]
        })
    };
    let mut c = Chroma::default();
    let mut ws = WebSocket::default();
    for bad in [info("AB"), info("\n")] {
        assert!(
            c.request("POST", "/razer/chromasdk", &bad, now, 9000)
                .is_err()
        );
        assert!(ws.request(&bad, now).is_err());
    }
    let (reply, _) = c
        .request("POST", "/razer/chromasdk", &info("A"), now, 9000)
        .unwrap();
    let path = format!("/chromasdk/{}/keyboard", reply["sessionid"]);
    ws.request(&info("A"), now).unwrap();
    let color = json!({"endpoint":"keyboard","effect":"CHROMA_STATIC","param":{"color":255}});
    let (_, rest) = c.request("PUT", &path, &color, now, 9000).unwrap();
    let (_, socket) = ws.request(&color, now).unwrap();
    let key = rest.unwrap().game;
    assert!(crate::game::valid_name(&key));
    assert_eq!(key, socket.unwrap().game);
    assert_ne!(key, Session::new(&info("B"), now).unwrap().game);
}

#[test]
fn registration_binds_frames_heartbeat_and_stop_to_just_that_process() {
    let mut c = Chroma::default();
    let now = Instant::now();
    let a = register(&mut c, now);
    let b = register(&mut c, now);
    let id = a.rsplit('/').next().unwrap().parse().unwrap();
    let peer = crate::game::identity::Process {
        pid: 13,
        started: 100,
        exe: "Arena.exe".into(),
    };
    c.bind_process(id, &peer);
    let off = json!({"effect":"CHROMA_NONE"});
    let (_, other) = c
        .request("PUT", &format!("{b}/mouse"), &off, now, 9000)
        .unwrap();
    assert_eq!(other.unwrap().game, "Sample Game");
    for (method, path, body) in [
        ("PUT", format!("{a}/keyboard"), off),
        ("PUT", format!("{a}/heartbeat"), Value::Null),
        ("DELETE", a, Value::Null),
    ] {
        let (_, input) = c.request(method, &path, &body, now, 9000).unwrap();
        let event = input.unwrap();
        assert_eq!(event.game, peer.game_key());
        assert_eq!(event.stream, id);
    }
    c.bind_process(id, &peer);
    assert_eq!(c.sessions.len(), 1);
}

#[test]
fn device_guids_accept_bounded_strips_or_grids_and_desktop_is_reduced() {
    let device = "devid=2ea1bb63-ca28-428d-9f06-196b88330bbb";
    let custom = |param: Value| json!({"effect":"CHROMA_CUSTOM", "param":param});
    for grid in [json!([1, 2, 3]), json!([[1, 2, 3], [4, 5, 6]])] {
        let effect = Surface::decode(device, &custom(grid)).unwrap();
        assert_eq!(effect.frame.pixel(2, 0), Rgb(3, 0, 0));
    }
    let mut desktop = vec![vec![0; 37]; 19];
    desktop[0][0] = 0x00ff00;
    desktop[18][36] = 0xff0000;
    let path = format!("devid={}", DESKTOP.to_lowercase());
    let image = Surface::decode(&path, &custom(json!(desktop)))
        .unwrap()
        .frame;
    // Six source cells contribute to the first bin, two to the last.
    assert_eq!(image.pixel(0, 0), Rgb(0, 43, 0));
    assert_eq!(image.pixel(23, 8), Rgb(0, 0, 128));
    for (path, pixels) in [
        ("devid=unknown", json!([1])),
        ("devid=2ea1bb63-ca28-428d-9f06-196b88330bbz", json!([1])),
        (device, json!([])),
        (device, json!([[1], [1, 2]])),
        (device, json!(vec![0; 25])),
        (device, json!(vec![vec![0]; 10])),
        (&path, json!(vec![vec![0; 37]; 18])),
    ] {
        assert!(Surface::decode(path, &custom(pixels)).is_err());
    }
}

#[test]
fn session_is_silent_until_activation_and_delete_releases_only_that_stream() {
    let mut c = Chroma::default();
    let now = Instant::now();
    let a = register(&mut c, now);
    let b = register(&mut c, now);
    assert_ne!(a, b);
    let static_red = json!({"effect":"CHROMA_STATIC", "param":{"color":255}});
    let (reply, input) = c
        .request("POST", &format!("{a}/mouse"), &static_red, now, 9000)
        .unwrap();
    assert!(input.is_none());
    let id = json!({"id": reply["id"]});
    assert!(
        c.request("PUT", &format!("{b}/effect"), &id, now, 9000)
            .is_err()
    );
    let (_, silent) = c
        .request("PUT", &format!("{b}/heartbeat"), &Value::Null, now, 9000)
        .unwrap();
    assert!(silent.is_none());
    for _ in 0..2 {
        let (_, input) = c
            .request("PUT", &format!("{a}/effect"), &id, now, 9000)
            .unwrap();
        assert_eq!(frame(input).pixel(0, 0), Rgb(255, 0, 0));
    }
    let (reply, active) = c
        .request("PUT", &format!("{a}/heartbeat"), &Value::Null, now, 9000)
        .unwrap();
    assert_eq!(reply["tick"], 1);
    let active = active.unwrap();
    assert!(matches!(active.payload, Payload::Heartbeat));
    let (_, deleted) = c
        .request("DELETE", &format!("{a}/effect"), &id, now, 9000)
        .unwrap();
    assert!(matches!(deleted.unwrap().payload, Payload::Heartbeat));
    assert!(
        c.request("PUT", &format!("{a}/effect"), &id, now, 9000)
            .is_err()
    );
    let (_, stopped) = c.request("DELETE", &a, &Value::Null, now, 9000).unwrap();
    let stopped = stopped.unwrap();
    assert!(matches!(stopped.payload, Payload::Stop));
    assert_eq!(stopped.stream, active.stream);
    assert!(c.request("DELETE", &a, &Value::Null, now, 9000).is_err());
    let (_, input) = c
        .request("PUT", &format!("{b}/mouse"), &static_red, now, 9000)
        .unwrap();
    assert_ne!(input.unwrap().stream, active.stream);
}

#[test]
fn heartbeat_renews_a_live_frame_without_replaying_it() {
    let mut c = Chroma::default();
    let start = Instant::now();
    let session = register(&mut c, start);
    let heartbeat = format!("{session}/heartbeat");
    let (_, active) = c
        .request(
            "PUT",
            &format!("{session}/chromalink"),
            &json!({"effect":"CHROMA_CUSTOM","param":[0,1,2,3,4]}),
            start,
            9000,
        )
        .unwrap();
    assert_eq!(frame(active).pixel(4, 0), Rgb(4, 0, 0));
    for tick in 1..=2 {
        let now = start + Duration::from_secs(14 * tick);
        let (response, input) = c
            .request("PUT", &heartbeat, &Value::Null, now, 9000)
            .unwrap();
        assert_eq!(response["tick"], tick);
        assert!(matches!(input.unwrap().payload, Payload::Heartbeat));
    }
    let expired = start + Duration::from_secs(28) + TIMEOUT;
    assert!(
        c.request("PUT", &heartbeat, &Value::Null, expired, 9000)
            .is_err()
    );
}

#[test]
fn grouped_definitions_and_ids_are_atomic_and_activation_favors_keyboard() {
    let mut c = Chroma::default();
    let now = Instant::now();
    let session = register(&mut c, now);
    let keyboard = format!("{session}/keyboard");
    let mouse = format!("{session}/mouse");
    let effect = format!("{session}/effect");
    let off = json!({"effect":"CHROMA_NONE"});
    let bad = json!({"effects":[off, {"effect":"CHROMA_CUSTOM", "param":[0]}]});
    assert!(c.request("POST", &keyboard, &bad, now, 9000).is_err());
    assert!(c.sessions.values().next().unwrap().effects.is_empty());
    let group = json!({"effects":[off, {"effect":"CHROMA_STATIC", "param":{"color":0xff0000}}]});
    let (reply, input) = c.request("POST", &keyboard, &group, now, 9000).unwrap();
    assert!(input.is_none());
    let keyboard_ids = &reply["results"];
    let (reply, _) = c.request("POST", &mouse, &off, now, 9000).unwrap();
    let ids = json!({"ids":[keyboard_ids[0]["id"], keyboard_ids[1]["id"], reply["id"]]});
    let invalid = json!({"ids":[reply["id"], "unknown"]});
    assert!(c.request("DELETE", &effect, &invalid, now, 9000).is_err());
    let (reply, input) = c.request("PUT", &effect, &ids, now, 9000).unwrap();
    assert_eq!(reply["results"].as_array().unwrap().len(), 3);
    assert_eq!(frame(input).pixel(0, 0), Rgb(0, 0, 255));
    let (_, other) = c.request("PUT", &mouse, &off, now, 9000).unwrap();
    assert!(matches!(other.unwrap().payload, Payload::Heartbeat));
    let (_, black) = c.request("PUT", &keyboard, &off, now, 9000).unwrap();
    assert_eq!(frame(black).pixel(0, 0), Rgb(0, 0, 0));
    c.request("DELETE", &effect, &ids, now, 9000).unwrap();
    assert!(c.request("PUT", &effect, &ids, now, 9000).is_err());
}

#[test]
fn grids_keep_orientation_and_only_masked_keys_override_the_base() {
    let mut keys = vec![vec![0u64; 22]; 6];
    keys[0][0] = KEY_MASK;
    keys[5][21] = KEY_MASK | 0x0055aa;
    keys[0][1] = 0xff0000;
    for (kind, border) in [("CHROMA_CUSTOM_KEY", 0), ("CHROMA_CUSTOM2", 1)] {
        let base = vec![vec![0x112233; 22 + 2 * border]; 6 + 2 * border];
        let body = json!({"effect":kind, "param":{"color":base, "key":keys}});
        let frame = Surface::Keyboard.effect(&body).unwrap().frame;
        assert_eq!(frame.pixel(border, border), Rgb::default());
        assert_eq!(frame.pixel(border + 1, border), Rgb(0x33, 0x22, 0x11));
        assert_eq!(frame.pixel(border + 21, border + 5), Rgb(0xaa, 0x55, 0));
    }
    let base = json!({"effect":"CHROMA_CUSTOM","param":vec![vec![1;22];6]});
    assert_eq!(
        Surface::Keyboard.effect(&base).unwrap().frame,
        Frame::new(22, 6, vec![Rgb(1, 0, 0); 132]).unwrap()
    );
    let mut mouse = vec![vec![0; 7]; 9];
    mouse[8][6] = 65280;
    let body = json!({"effect":"CHROMA_CUSTOM2","param":mouse});
    assert_eq!(
        Surface::Mouse.effect(&body).unwrap().frame.pixel(6, 8),
        Rgb(0, 255, 0)
    );
    for (surface, param, w, h) in [
        (Surface::Mousepad, json!(vec![0; 20]), 20, 1),
        (Surface::Headset, json!(vec![0; 5]), 5, 1),
        (Surface::Keypad, json!(vec![vec![0; 5]; 4]), 5, 4),
    ] {
        let body = json!({"effect":"CHROMA_CUSTOM","param":param});
        assert_eq!(
            surface.effect(&body).unwrap().frame,
            Frame::new(w, h, vec![Rgb::default(); w * h]).unwrap()
        );
    }
}

#[test]
fn bad_commands_do_not_extend_sessions_and_expiry_reclaims_capacity() {
    let mut c = Chroma::default();
    let now = Instant::now();
    for title in ["", "  ", ".exe", "bad\nname", &"x".repeat(65)] {
        assert!(
            c.request(
                "POST",
                "/razer/chromasdk",
                &json!({"title":title}),
                now,
                9000
            )
            .is_err()
        );
    }
    let session = register(&mut c, now);
    for _ in 1..MAX_SESSIONS {
        register(&mut c, now);
    }
    assert!(
        c.request(
            "POST",
            "/razer/chromasdk",
            &json!({"title":"extra"}),
            now,
            9000
        )
        .is_err()
    );
    let path = format!("{session}/keyboard");
    for bad in [
        json!({"effect":"CHROMA_STATIC", "param":{"color":-1}}),
        json!({"effect":"CHROMA_STATIC", "param":{"color":KEY_MASK}}),
        json!({"effect":"CHROMA_CUSTOM", "param":vec![vec![0;21];6]}),
        json!({"effect":"CHROMA_CUSTOM2", "param":{"color":vec![vec![0;24];8], "key":[]}}),
        json!({"effects":[]}),
        json!({"effects":vec![json!({"effect":"CHROMA_NONE"});MAX_BATCH + 1]}),
    ] {
        assert!(
            c.request("POST", &path, &bad, now + Duration::from_secs(14), 9000)
                .is_err()
        );
    }
    assert!(
        c.request(
            "PUT",
            &path,
            &json!({"effect":"CHROMA_NONE"}),
            now + TIMEOUT,
            9000
        )
        .is_err()
    );
    assert!(c.sessions.is_empty());
    register(&mut c, now + TIMEOUT);
}
