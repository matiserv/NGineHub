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
    let again = (0..50).any(|_| {
        thread::sleep(Duration::from_millis(20));
        Server::start(Programs::default(), port, handler.clone(), Box::new(|| ())).is_ok()
    });
    assert!(again);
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
