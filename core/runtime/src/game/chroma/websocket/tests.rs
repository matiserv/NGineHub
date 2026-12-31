use super::*;
use crate::config::Rgb;
use crate::game::{Router, Source, chroma::Chroma};
use std::time::Duration;

const APP: &str = r#"{
    "title":"Arena",
    "description":"Game lighting",
    "author":{"name":"Studio","contact":"support@example.test"},
    "device_supported":["keyboard","mouse","headset","mousepad","keypad","chromalink"],
    "category":"game"
}"#;

fn open(now: Instant) -> WebSocket {
    let mut client = WebSocket::default();
    let (reply, event) = client
        .request(&serde_json::from_str(APP).unwrap(), now)
        .unwrap();
    assert_eq!(reply, json!({"result":0}));
    assert!(event.is_none());
    assert!(client.heartbeat().is_none());
    client
}

#[test]
fn text_messages_activate_only_after_registration_and_close_once() {
    let now = Instant::now();
    let mut client = open(now);
    let red = serde_json::from_str(
        r#"{"endpoint":"keyboard","effect":"CHROMA_STATIC","param":{"color":255}}"#,
    )
    .unwrap();
    // Lifetime follows the socket, including a quiet period beyond REST's TTL.
    let later = now + Duration::from_secs(90);
    let (reply, event) = client.request(&red, later).unwrap();
    assert_eq!(reply, json!({"result":0}));
    let event = event.unwrap();
    assert_eq!(event.game, "Arena");
    assert_eq!(event.source, Source::Chroma);
    assert_eq!(event.stream >> 62, 2);
    let Payload::Frame(frame) = event.payload else {
        panic!("expected RGB")
    };
    assert_eq!(frame.pixel(0, 0), Rgb(255, 0, 0));
    let alive = client.heartbeat().unwrap();
    assert_eq!(alive.stream, event.stream);
    assert!(matches!(alive.payload, Payload::Heartbeat));

    let mouse = json!({"endpoint":"mouse","effect":"CHROMA_NONE"});
    let (_, input) = client.request(&mouse, later).unwrap();
    assert!(matches!(input.unwrap().payload, Payload::Heartbeat));
    let off = json!({"endpoint":"keyboard","effect":"CHROMA_NONE"});
    let (_, input) = client.request(&off, later).unwrap();
    let Payload::Frame(frame) = input.unwrap().payload else {
        panic!("expected RGB")
    };
    assert_eq!(frame.pixel(0, 0), Rgb::default());
    let stop = client.close().unwrap();
    assert_eq!(stop.stream, event.stream);
    assert_eq!(stop.game, event.game);
    assert!(matches!(stop.payload, Payload::Stop));
    assert!(client.close().is_none());
    assert!(client.heartbeat().is_none());
    assert!(client.request(&red, later).is_err());
}

#[test]
fn websocket_and_rest_agree_on_all_surface_geometries() {
    let now = Instant::now();
    let mut keys = vec![vec![0; 22]; 6];
    keys[0][1] = 0x010000ff;
    for (name, effect, param) in [
        ("keyboard", "CHROMA_CUSTOM", json!(vec![vec![1; 22]; 6])),
        (
            "keyboard",
            "CHROMA_CUSTOM_KEY",
            json!({"color":vec![vec![2;22];6],"key":keys}),
        ),
        (
            "keyboard",
            "CHROMA_CUSTOM2",
            json!({"color":vec![vec![3;24];8],"key":keys}),
        ),
        ("mouse", "CHROMA_CUSTOM2", json!(vec![vec![4; 7]; 9])),
        ("mousepad", "CHROMA_CUSTOM", json!(vec![5; 20])),
        ("keypad", "CHROMA_CUSTOM", json!(vec![vec![6; 5]; 4])),
        ("headset", "CHROMA_CUSTOM", json!([7, 0, 1, 2, 3])),
        (
            "chromalink",
            "CHROMA_CUSTOM",
            json!([255, 65280, 16711680, 65535, 16711935]),
        ),
        (
            "2ea1bb63-ca28-428d-9f06-196b88330bbb",
            "CHROMA_CUSTOM",
            json!([[1, 2], [3, 4]]),
        ),
        (
            "devid=EB96AB11-E327-4BC0-B3E3-862BBB963B5D",
            "CHROMA_CUSTOM",
            json!(vec![vec![9; 37]; 19]),
        ),
    ] {
        let target = if name.starts_with("2ea1") {
            format!("devid={name}")
        } else {
            name.into()
        };
        let data = json!({"endpoint":name,"effect":effect,"param":param});
        let mut client = open(now);
        let (_, event) = client.request(&data, now).unwrap();
        let Payload::Frame(frame) = event.unwrap().payload else {
            panic!("missing {name}")
        };
        let rest = Surface::decode(&target, &json!({"effect":effect,"param":param})).unwrap();
        assert_eq!(frame, rest.frame, "{name} {effect}");
    }
}

#[test]
fn independent_connections_do_not_stop_each_other_or_rest() {
    let now = Instant::now();
    let lease = Duration::from_secs(15);
    let mut router = Router::default();
    let mut a = open(now);
    let mut b = open(now);
    let black = json!({"endpoint":"keyboard","effect":"CHROMA_NONE"});
    for client in [&mut a, &mut b] {
        let (_, input) = client.request(&black, now).unwrap();
        router.ingest(input.unwrap(), now, lease).unwrap();
    }
    assert_ne!(a.heartbeat().unwrap().stream, b.heartbeat().unwrap().stream);
    let mut rest = Chroma::default();
    let app = serde_json::from_str(APP).unwrap();
    let (reply, _) = rest
        .request("POST", "/razer/chromasdk", &app, now, 54235)
        .unwrap();
    let path = format!("/chromasdk/{}/keyboard", reply["sessionid"]);
    let red = json!({"effect":"CHROMA_STATIC","param":{"color":255}});
    let (_, input) = rest.request("PUT", &path, &red, now, 54235).unwrap();
    router.ingest(input.unwrap(), now, lease).unwrap();
    router.ingest(a.close().unwrap(), now, lease).unwrap();
    assert_eq!(router.lighting(now).unwrap().1.pixel(0, 0), Rgb::default());
    router.ingest(b.close().unwrap(), now, lease).unwrap();
    assert_eq!(router.lighting(now).unwrap().1.pixel(0, 0), Rgb(255, 0, 0));
    assert_eq!(router.events_after(0).count(), 0);
}

#[test]
fn invalid_messages_do_not_initialize_or_redirect_a_connection() {
    let now = Instant::now();
    let mut client = WebSocket::default();
    let app = serde_json::from_str(APP).unwrap();
    let off = json!({"endpoint":"keyboard","effect":"CHROMA_NONE"});
    for bad in [
        off.clone(),
        json!({"title":"Arena","device_supported":[]}),
        json!({"title":"Arena","device_supported":["unknown"]}),
        json!({"title":"Arena","device_supported":["mouse"],"endpoint":"mouse"}),
        json!({"title":"Arena","device_supported":["mouse"],"description":"x".repeat(257)}),
        json!({"title":"Arena","device_supported":["mouse"],"author":{"name":"x".repeat(65)}}),
    ] {
        assert!(client.request(&bad, now).is_err());
        assert!(client.close().is_none());
    }
    client.request(&app, now).unwrap();
    let id = client.request(&off, now).unwrap().1.unwrap().stream;
    for bad in [
        app,
        json!({"endpoint":"keyboard","effect":"CHROMA_CUSTOM","param":[1]}),
        json!({"endpoint":"keyboard","effect":"CHROMA_STATIC","param":{"color":-1}}),
        json!({"endpoint":"effect","id":"123"}),
        json!({"endpoint":"mouse/none","effect":"CHROMA_NONE"}),
        json!({"endpoint":"devid=abc","effect":"CHROMA_NONE"}),
        json!({"endpoint":"keyboard","effects":[off]}),
        json!({"endpoint":"heartbeat"}),
    ] {
        assert!(client.request(&bad, now).is_err());
        assert_eq!(client.heartbeat().unwrap().stream, id);
    }
    assert_eq!(client.close().unwrap().stream, id);
}
