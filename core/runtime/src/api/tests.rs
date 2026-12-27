use std::io::{BufRead, BufReader, Read, Write};

use super::*;

fn server(lan: bool) -> Server {
    let programs = Programs {
        enabled: true,
        lan,
        list: Vec::new(),
    };
    let handler = |call: Call| match call {
        Call::Devices => Ok(json!({"devices": []})),
        Call::UseScene { id: 7, seconds } => Ok(json!({"seconds": seconds})),
        Call::UseScene { .. } => Err(Refusal::NotFound),
        Call::ChangeRgb(change) => Ok(json!({"brightness": change.brightness})),
        Call::Event { program, event } => Ok(json!({"program": program, "event": event.event})),
        _ => Err(Refusal::Busy),
    };
    Server::start(programs, 0, Box::new(handler), Box::new(|| ())).unwrap()
}

fn raw(server: &Server, text: &str) -> (u16, Value) {
    let mut stream = TcpStream::connect((Ipv4Addr::LOCALHOST, server.port())).unwrap();
    stream.write_all(text.as_bytes()).unwrap();
    let mut reply = String::new();
    stream.read_to_string(&mut reply).unwrap();
    let status = reply[9..12].parse().unwrap();
    let body = reply.split_once("\r\n\r\n").unwrap().1;
    (status, serde_json::from_str(body).unwrap())
}

fn ask(server: &Server, line: &str, key: &str, body: &str) -> (u16, Value) {
    let length = body.len();
    raw(
        server,
        &format!(
            "{line} HTTP/1.1\r\nHost: 127.0.0.1:1\r\nAuthorization: Bearer {key}\r\n\
             Content-Length: {length}\r\n\r\n{body}"
        ),
    )
}

#[test]
fn a_program_gets_a_key_only_after_the_user_agrees_and_only_once() {
    let server = server(false);
    assert_eq!(ask(&server, "GET /v1", "", "").0, 200);
    assert_eq!(ask(&server, "GET /v1/devices", "", "").0, 401);
    let body = r#"{"name":"Stream Deck","access":"control"}"#;
    let (_, asked) = ask(&server, "POST /v1/pair", "", body);
    let id = asked["id"].as_str().unwrap();
    let poll = format!("GET /v1/pair/{id}");
    assert_eq!(ask(&server, &poll, "", "").1["state"], "waiting");
    let waiting = server.waiting();
    assert_eq!(waiting[0].name, "Stream Deck");
    assert_eq!(waiting[0].code, asked["code"]);
    let saved = server.decide(id, true).unwrap();
    assert!(server.decide(id, true).is_none());
    let (_, allowed) = ask(&server, &poll, "", "");
    let key = allowed["key"].as_str().unwrap();
    assert_eq!(ask(&server, &poll, "", "").0, 404);
    assert!(!serde_json::to_string(&saved).unwrap().contains(key));
    assert_eq!(ask(&server, "GET /v1/devices", key, "").0, 200);
    server.remove(saved.list[0].id);
    assert_eq!(ask(&server, "GET /v1/devices", key, "").0, 401);
}

#[test]
fn a_refused_program_learns_it_and_a_flood_of_requests_stops() {
    let server = server(false);
    let ask_pair = |name: &str| {
        ask(
            &server,
            "POST /v1/pair",
            "",
            &json!({ "name": name }).to_string(),
        )
    };
    let (_, first) = ask_pair("A");
    let id = first["id"].as_str().unwrap();
    server.decide(id, false).unwrap();
    let poll = format!("GET /v1/pair/{id}");
    assert_eq!(ask(&server, &poll, "", "").1["state"], "denied");
    for name in ["", "a\nb", "a\u{202e}b", &"x".repeat(61)] {
        assert_eq!(ask_pair(name).0, 429);
    }
    for _ in 0..3 {
        assert_eq!(ask_pair("B").0, 200);
    }
    assert_eq!(ask_pair("C").0, 429);
}

#[test]
fn reading_does_not_allow_control() {
    let server = server(false);
    let (reader, _) = server.add("Czytnik", Access::Read).unwrap();
    let (writer, _) = server.add("Pilot", Access::Control).unwrap();
    let scene = |key: &str, id: u32| {
        let line = format!("POST /v1/scenes/{id}");
        ask(&server, &line, key, r#"{"seconds":5}"#)
    };
    assert_eq!(scene(&reader, 7).0, 403);
    assert_eq!(scene(&writer, 7), (200, json!({"seconds": 5})));
    assert_eq!(scene(&writer, 8).0, 404);
    let change = |body: &str| ask(&server, "PATCH /v1/rgb", &writer, body);
    assert_eq!(change(r#"{"brightness":0.5}"#).1["brightness"], 0.5);
    assert_eq!(change(r#"{"colour":[300,0,0]}"#).0, 400);
    assert_eq!(change(r#"{"color":[1,2,3]}"#).0, 400);
    let event = ask(
        &server,
        "POST /v1/events",
        &writer,
        r#"{"event":"render_done"}"#,
    );
    assert_eq!(event.1["program"], "Pilot");
    assert_eq!(ask(&server, "GET /v1/effects", &writer, "").0, 503);
}

#[test]
fn websites_and_malformed_requests_are_refused() {
    let server = server(false);
    let head = |lines: &str| raw(&server, &format!("GET /v1 HTTP/1.1\r\n{lines}\r\n\r\n")).0;
    assert_eq!(head("Host: localhost"), 200);
    assert_eq!(head("Host: evil.example"), 403);
    assert_eq!(head("Host: localhost\r\nOrigin: https://a.example"), 403);
    assert_eq!(head("Host: localhost\r\nOrigin: null"), 403);
    assert_eq!(head("Host: localhost\r\nSec-Fetch-Site: cross-site"), 403);
    assert_eq!(head("Host: localhost\r\nContent-Length: 99999"), 413);
    assert_eq!(head("Host: localhost\r\nContent-Length: -1"), 400);
    assert_eq!(head("no colon"), 400);
    assert_eq!(raw(&server, "GET /v1\r\n\r\n").0, 400);
    let long = format!("X: {}", "a".repeat(9000));
    let mut stream = TcpStream::connect((Ipv4Addr::LOCALHOST, server.port())).unwrap();
    let _ = write!(stream, "GET /v1 HTTP/1.1\r\n{long}\r\n\r\n");
    let mut reply = [0; 12];
    if stream.read_exact(&mut reply).is_ok() {
        assert_eq!(&reply[9..], b"400");
    }
}

#[test]
fn only_the_home_network_is_near_and_only_with_consent() {
    let near = |address: &str, lan| is_near(address.parse().unwrap(), lan);
    assert!(near("127.0.0.1", false));
    assert!(!near("192.168.1.5", false));
    assert!(near("192.168.1.5", true));
    assert!(!near("8.8.8.8", true));
}

#[test]
fn a_listener_hears_events_until_its_key_is_removed() {
    let server = server(false);
    let (key, saved) = server.add("Panel", Access::Read).unwrap();
    let mut stream = TcpStream::connect((Ipv4Addr::LOCALHOST, server.port())).unwrap();
    write!(
        stream,
        "GET /v1/stream HTTP/1.1\r\nHost: localhost\r\nAuthorization: Bearer {key}\r\n\r\n"
    )
    .unwrap();
    let mut lines = BufReader::new(stream).lines().map(Result::unwrap);
    assert!(lines.any(|line| line == ":"));
    while lock(&server.shared.streams).is_empty() {
        thread::sleep(Duration::from_millis(5));
    }
    server.publish("battery", &json!({"percent": 9}));
    assert!(lines.any(|line| line == "event: battery"));
    assert_eq!(lines.next().unwrap(), r#"data: {"percent":9}"#);
    server.remove(saved.list[0].id);
    assert_eq!(lines.filter(|line| !line.is_empty()).count(), 0);
}

#[test]
fn a_program_in_a_loop_is_slowed_down() {
    let server = server(false);
    let (key, _) = server.add("Pętla", Access::Read).unwrap();
    let refused = (0..200).any(|_| ask(&server, "GET /v1/devices", &key, "").0 == 429);
    assert!(refused);
}

#[test]
fn the_port_is_free_again_after_switching_off() {
    let first = server(false);
    let port = first.port();
    drop(first);
    let handler = Box::new(|_: Call| Err(Refusal::Busy));
    assert!(Server::start(Programs::default(), port, handler, Box::new(|| ())).is_ok());
}

#[test]
fn event_streams_leave_room_for_other_programs() {
    let hub = server(false);
    let (a, _) = hub.add("Panel", Access::Read).unwrap();
    let (b, _) = hub.add("Keyboard", Access::Read).unwrap();
    let open = |key: &str, expected: &str| {
        let mut socket = TcpStream::connect((Ipv4Addr::LOCALHOST, hub.port())).unwrap();
        socket
            .set_read_timeout(Some(Duration::from_secs(3)))
            .unwrap();
        write!(
            socket,
            "GET /v1/stream HTTP/1.1\r\nHost: localhost\r\nAuthorization: Bearer {key}\r\n\r\n"
        )
        .unwrap();
        let mut reader = BufReader::new(socket);
        let mut line = String::new();
        reader.read_line(&mut line).unwrap();
        assert!(line.starts_with(expected), "{line:?}");
        reader
    };
    let _full: Vec<_> = (0..3).map(|_| open(&a, "HTTP/1.1 200")).collect();
    let _refused = open(&a, "HTTP/1.1 429");
    let _other = open(&b, "HTTP/1.1 200");
}

#[test]
fn scopes_and_program_names_survive_upgrade_without_broadening_permissions() {
    let folder = tempfile::tempdir().unwrap();
    let path = folder.path().join("api.json");
    let future = json!({"name":"Future","access":"future","hash":"opaque","id":9});
    std::fs::write(&path, json!({"list":[&future]}).to_string()).unwrap();
    let mut programs = Programs::read(&path).unwrap();
    assert!(programs.list.is_empty());
    for bad in ["\u{3164}", "\u{feff}", " \u{200e}", "OK\u{202e}X"] {
        assert!(programs.add(bad, Access::Read, "bad").is_none());
    }
    programs.add("Legacy", Access::Control, "legacy").unwrap();
    programs.add("Display", Access::Screens, "display").unwrap();
    programs.write(&path).unwrap();
    let stored: Value = serde_json::from_slice(&std::fs::read(&path).unwrap()).unwrap();
    assert_eq!(stored["list"].as_array().unwrap().len(), 1);
    assert_eq!(stored["list"][0]["access"], "control");
    assert_eq!(stored["sdk"][0], future);
    assert_eq!(Programs::read(&path).unwrap(), programs);
}

#[test]
fn the_list_of_programs_survives_a_restart() {
    let folder = tempfile::tempdir().unwrap();
    let path = folder.path().join("api.json");
    let mut programs = Programs::read(&path).unwrap();
    assert!(!programs.enabled && !programs.lan);
    let token = access::new_token().unwrap();
    programs.add("Panel", Access::Read, &token).unwrap();
    programs.write(&path).unwrap();
    let read = Programs::read(&path).unwrap();
    assert_eq!(read, programs);
    assert_eq!(read.find(&token).unwrap().name, "Panel");
    assert!(read.find("ngine_").is_none());
}

struct SdkClient(BufReader<TcpStream>);
impl SdkClient {
    fn connect(server: &Server, key: &str) -> Self {
        let mut socket = TcpStream::connect((Ipv4Addr::LOCALHOST, server.port())).unwrap();
        socket
            .set_read_timeout(Some(Duration::from_secs(3)))
            .unwrap();
        write!(socket,"POST /v1/sdk HTTP/1.1\r\nHost: localhost\r\nAuthorization: Bearer {key}\r\nConnection: Upgrade\r\nUpgrade: ngine-sdk/1\r\nContent-Length: 0\r\n\r\n").unwrap();
        let mut reader = BufReader::new(socket);
        let mut header = String::new();
        reader.read_line(&mut header).unwrap();
        assert!(header.starts_with("HTTP/1.1 101"));
        while header != "\r\n" {
            header.clear();
            assert!(reader.read_line(&mut header).unwrap() > 0);
        }
        Self(reader)
    }
    fn turn(&mut self, line: &str) -> Value {
        if writeln!(self.0.get_mut(), "{line}").is_err() {
            return Value::Null;
        }
        let mut answer = String::new();
        if let Err(e) = self.0.read_line(&mut answer) {
            assert!(matches!(
                e.kind(),
                io::ErrorKind::ConnectionReset
                    | io::ErrorKind::ConnectionAborted
                    | io::ErrorKind::BrokenPipe
            ));
        }
        serde_json::from_str::<Value>(&answer).unwrap_or_default()
    }
    fn ping(&mut self) -> Value {
        self.turn(r#"{"op":"ping"}"#)
    }
}
#[test]
fn scoped_handshake_cannot_use_another_feature_or_keep_a_revoked_session() {
    let hub = server(false);
    let (key, list) = hub.add("Local display", Access::Screens).unwrap();
    assert_eq!(ask(&hub, "POST /v1/rgb", &key, "{}").0, 403);
    let mut old = SdkClient::connect(&hub, &key);
    assert_eq!(
        old.turn(r#"{"versions":[0,999]}"#)["error"],
        "incompatible_version"
    );
    let mut client = SdkClient::connect(&hub, &key);
    let reply = client.turn(r#"{"versions":[2,1],"future":true}"#);
    assert_eq!(reply["version"], 1);
    assert_eq!(reply["capabilities"], json!(["screens"]));
    assert_eq!(client.turn(r#"{"op":"center"}"#)["error"], "forbidden");
    assert_eq!(client.turn("{bad")["error"], "invalid_command");
    assert_eq!(client.ping(), Value::Null);
    let mut client = SdkClient::connect(&hub, &key);
    assert_eq!(client.turn(r#"{"versions":[1]}"#)["version"], 1);
    hub.remove(list.list[0].id);
    assert_eq!(client.ping(), Value::Null);
}
#[test]
fn malformed_handshake_is_not_a_version_mismatch() {
    let hub = server(false);
    let (key, _) = hub.add("SDK", Access::Screens).unwrap();
    assert_eq!(
        SdkClient::connect(&hub, &key).turn("{")["error"],
        "invalid_hello"
    );
}
#[test]
fn oversized_input_closes_the_session_and_restart_requires_a_new_handshake() {
    let hub = server(false);
    let (key, list) = hub.add("Local display", Access::Screens).unwrap();
    let mut client = SdkClient::connect(&hub, &key);
    assert_eq!(client.turn(r#"{"versions":[1]}"#)["version"], 1);
    let bad = client.turn(&"x".repeat(32769));
    assert!(bad.is_null() || bad["error"] == "invalid_frame");
    assert_eq!(client.ping(), Value::Null);
    let mut live = SdkClient::connect(&hub, &key);
    assert_eq!(live.turn(r#"{"versions":[1]}"#)["version"], 1);
    drop(hub);
    let new = Server::start(list, 0, Box::new(|_| Err(Refusal::Busy)), Box::new(|| ())).unwrap();
    assert_eq!(live.ping(), Value::Null);
    let mut other = SdkClient::connect(&new, &key);
    assert_eq!(other.turn(r#"{"versions":[1]}"#)["version"], 1);
    assert_eq!(other.ping(), json!({"ok":{}}));
}
#[test]
fn one_clients_rate_limit_never_consumes_another_clients_budget() {
    let hub = server(false);
    let (key, list) = hub.add("Heavy", Access::Screens).unwrap();
    let (light, _) = hub.add("Other", Access::Screens).unwrap();
    let mut client = SdkClient::connect(&hub, &key);
    assert_eq!(client.turn(r#"{"versions":[1]}"#)["version"], 1);
    let id = list.list[0].id;
    for _ in 1..MAX_CALLS {
        assert!(has_time(&hub.shared, id));
    }
    assert_eq!(client.ping()["error"], "rate_limited");
    let mut fresh = SdkClient::connect(&hub, &light);
    assert_eq!(fresh.turn(r#"{"versions":[1]}"#)["version"], 1);
    assert_eq!(fresh.ping(), json!({"ok":{}}));
}

#[test]
fn idle_session_releases_its_ticket_without_waiting_for_a_heartbeat() {
    let hub = server(false);
    let (key, list) = hub.add("Idle", Access::Screens).unwrap();
    let mut client = SdkClient::connect(&hub, &key);
    assert_eq!(client.turn(r#"{"versions":[1]}"#)["version"], 1);
    hub.remove(list.list[0].id);
    let deadline = Instant::now() + Duration::from_secs(3);
    while !lock(&hub.shared.sdk).is_empty() && Instant::now() < deadline {
        thread::sleep(Duration::from_millis(10));
    }
    assert!(lock(&hub.shared.sdk).is_empty());
}

#[test]
fn stale_stream_registration_after_revocation_is_rejected() {
    let hub = server(false);
    let (_, list) = hub.add("Reader", Access::Read).unwrap();
    let grant = list.list[0].clone();
    hub.remove(grant.id);
    let listener = TcpListener::bind((Ipv4Addr::LOCALHOST, 0)).unwrap();
    let _client = TcpStream::connect(listener.local_addr().unwrap()).unwrap();
    let (server, _) = listener.accept().unwrap();
    follow(&server, &hub.shared, grant).unwrap();
    assert!(lock(&hub.shared.streams).is_empty());
}

#[cfg(windows)]
#[test]
fn exclusive_listener_covers_loopback_too() {
    let listener = bind_listener(Ipv4Addr::UNSPECIFIED, 0).unwrap();
    let port = listener.local_addr().unwrap().port();
    assert!(TcpListener::bind((Ipv4Addr::LOCALHOST, port)).is_err());
}

#[test]
fn revocation_in_flight_cancels_the_prepared_operation_and_buffered_successor() {
    let hub = server(false);
    let (key, list) = hub.add("Revoked in flight", Access::Screens).unwrap();
    let mut client = SdkClient::connect(&hub, &key);
    assert_eq!(client.turn(r#"{"versions":[1]}"#)["version"], 1);
    let (entered, seen) = sync_channel(1);
    let (resume, gate) = sync_channel(1);
    *lock(&hub.shared.sdk_test.gate) = Some((entered, gate));
    let frame = b"{\"op\":\"show\",\"screen\":\"test\",\"widgets\":[]}\n";
    client.0.get_mut().write_all(frame).unwrap();
    seen.recv_timeout(Duration::from_secs(3)).unwrap();
    client.0.get_mut().write_all(frame).unwrap();
    hub.remove(list.list[0].id);
    resume.send(()).unwrap();
    let deadline = Instant::now() + Duration::from_secs(3);
    while !lock(&hub.shared.sdk).is_empty() && Instant::now() < deadline {
        thread::yield_now();
    }
    assert!(lock(&hub.shared.sdk).is_empty());
    assert_eq!(hub.shared.sdk_test.applied.load(Ordering::SeqCst), 0);
    let (key, _) = hub.add("Next", Access::Screens).unwrap();
    let mut next = SdkClient::connect(&hub, &key);
    assert_eq!(next.turn(r#"{"versions":[1]}"#)["version"], 1);
    assert_eq!(next.ping(), json!({"ok":{}}));
}

/// Exercise the real session, including acquisition, queue handoff, the
/// ownership check used by the UI and the cleanup handler after revocation.
#[test]
fn removing_a_key_while_rgb_is_acquired_cancels_both_writes_and_returns_the_lease() {
    let _serial = lock(&sdk::TEST_LIGHTING);
    let (entered, seen) = sync_channel(1);
    let (resume, gate) = sync_channel(1);
    let gate = Mutex::new(Some(gate));
    let calls = Arc::new(AtomicUsize::new(0));
    let writes = Arc::new(AtomicUsize::new(0));
    let releases = Arc::new(AtomicUsize::new(0));
    let handler = {
        let calls = calls.clone();
        let writes = writes.clone();
        let releases = releases.clone();
        move |call| {
            let Call::SessionLighting { owner, change } = call else {
                return Err(Refusal::Busy);
            };
            if change.is_none() {
                releases.fetch_add(1, Ordering::SeqCst);
                return Ok(json!({}));
            }
            calls.fetch_add(1, Ordering::SeqCst);
            if let Some(wait) = lock(&gate).take() {
                entered.send(owner).unwrap();
                wait.recv_timeout(Duration::from_secs(5)).unwrap();
            }
            if !owns_lighting(owner) {
                return Err(Refusal::Busy);
            }
            writes.fetch_add(1, Ordering::SeqCst);
            Ok(json!({"applied":true}))
        }
    };
    let hub = Server::start(
        Programs {
            enabled: true,
            lan: false,
            list: vec![],
        },
        0,
        Box::new(handler),
        Box::new(|| ()),
    )
    .unwrap();
    let (key, list) = hub.add("Lighting", Access::Lighting).unwrap();
    let mut client = SdkClient::connect(&hub, &key);
    assert_eq!(client.turn(r#"{"versions":[1]}"#)["version"], 1);
    // Pipeline both commands. The second can already be in the server's reader.
    let command = r#"{"op":"set_lighting","brightness":0.25}"#;
    writeln!(client.0.get_mut(), "{command}\n{command}").unwrap();
    let owner = seen.recv_timeout(Duration::from_secs(3)).unwrap();
    assert!(owns_lighting(owner));
    hub.remove(list.list[0].id);
    assert!(!owns_lighting(owner));
    resume.send(()).unwrap();
    let deadline = Instant::now() + Duration::from_secs(3);
    while !lock(&hub.shared.sdk).is_empty() && Instant::now() < deadline {
        thread::yield_now();
    }
    assert!(lock(&hub.shared.sdk).is_empty());
    assert_eq!(calls.load(Ordering::SeqCst), 1);
    assert_eq!(writes.load(Ordering::SeqCst), 0);
    assert_eq!(releases.load(Ordering::SeqCst), 1);
    let (key, _) = hub.add("Successor", Access::Lighting).unwrap();
    let mut next = SdkClient::connect(&hub, &key);
    assert_eq!(next.turn(r#"{"versions":[1]}"#)["version"], 1);
    assert_eq!(next.turn(command)["ok"]["applied"], true);
    assert_eq!(next.turn(r#"{"op":"release_lighting"}"#)["ok"], json!({}));
    assert_eq!(writes.load(Ordering::SeqCst), 1);
    assert_eq!(releases.load(Ordering::SeqCst), 2);
}
