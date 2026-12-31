use super::*;
use serde_json::{Value, json};
use std::{
    io::{BufRead, BufReader, Read, Write},
    net::{Ipv4Addr, TcpListener, TcpStream},
    ptr::{null, null_mut},
    thread::{self, JoinHandle},
    time::Duration,
};

/// One HTTP/1.1 connection per registration. Both requests and responses are
/// real socket traffic, but nothing listens on the public Chroma port.
fn peer(script: Vec<(&'static str, u16, Value)>) -> (u16, JoinHandle<Vec<Value>>) {
    let server = TcpListener::bind((Ipv4Addr::LOCALHOST, 0)).unwrap();
    let port = server.local_addr().unwrap().port();
    let handle = thread::spawn(move || {
        let mut reader: Option<BufReader<TcpStream>> = None;
        let mut bodies = Vec::new();
        for (expected, status, reply) in script {
            let socket = reader.get_or_insert_with(|| {
                let stream = server.accept().unwrap().0;
                stream
                    .set_read_timeout(Some(Duration::from_secs(2)))
                    .unwrap();
                BufReader::new(stream)
            });
            let mut line = String::new();
            socket.read_line(&mut line).unwrap();
            assert_eq!(line, format!("{expected} HTTP/1.1\r\n"));
            let mut length = None;
            loop {
                line.clear();
                assert_ne!(socket.read_line(&mut line).unwrap(), 0);
                if line == "\r\n" {
                    break;
                }
                if let Some(size) = line.strip_prefix("Content-Length: ") {
                    length = Some(size.trim().parse::<usize>().unwrap());
                }
                if line.starts_with("Host: ") {
                    assert_eq!(line, format!("Host: 127.0.0.1:{port}\r\n"));
                }
            }
            let mut body = vec![0; length.unwrap()];
            socket.read_exact(&mut body).unwrap();
            bodies.push(if body.is_empty() {
                Value::Null
            } else {
                serde_json::from_slice(&body).unwrap()
            });
            let data = reply.to_string();
            write!(
                socket.get_mut(),
                "HTTP/1.1 {status} reply\r\nContent-Length: {}\r\n\r\n{data}",
                data.len()
            )
            .unwrap();
            if status != 200 {
                reader = None;
            }
        }
        bodies
    });
    (port, handle)
}

fn get() -> (&'static str, u16, Value) {
    (
        "GET /razer/chromasdk",
        200,
        json!({"implementation":"NGineHub"}),
    )
}

fn register(id: u32) -> (&'static str, u16, Value) {
    (
        "POST /razer/chromasdk",
        200,
        json!({"sessionid":id,"uri":"https://example.invalid:8000/wrong"}),
    )
}

#[test]
fn cached_id_is_local_and_survives_expiry_without_following_the_returned_uri() {
    let (port, mock) = peer(vec![
        get(),
        register(7),
        ("PUT /chromasdk/7/keyboard", 200, json!({"result":0})),
        (
            "PUT /chromasdk/7/keyboard",
            400,
            json!({"error":"unknown Chroma session"}),
        ),
        get(),
        register(42),
        ("PUT /chromasdk/42/keyboard", 200, json!({"result":0})),
        ("PUT /chromasdk/42/headset", 200, json!({"result":0})),
        ("DELETE /chromasdk/42", 200, json!({"result":0})),
    ]);
    let mut id = Guid(0, 0, 0, [0; 8]);
    assert_eq!(SetEffect(id), INVALID_STATE);
    init(port, "Sample game").unwrap();
    assert_eq!(init(port, "Duplicate"), Err(ALREADY_INITIALIZED));
    let mut color = 0x00332211_u32;
    let create = |value: &u32, out| unsafe {
        CreateKeyboardEffect(4, std::ptr::from_ref(value).cast(), out)
    };
    assert_eq!(create(&color, &mut id), 0);
    color = 0x0000ff;
    assert_eq!(create(&color, null_mut()), 0);
    assert_eq!(SetEffect(id), 0);
    assert_eq!(DeleteEffect(id), 0);
    assert_eq!(SetEffect(id), NOT_FOUND);
    assert_eq!(DeleteEffect(id), NOT_FOUND);
    assert_eq!(unsafe { CreateHeadsetEffect(0, null(), null_mut()) }, 0);
    assert_eq!(UnInit(), 0);
    assert_eq!(UnInit(), INVALID_STATE);
    let data = mock.join().unwrap();
    assert_eq!(data[1], json!({"title":"Sample game","category":"game"}));
    assert_eq!(
        data[2],
        json!({"effect":"CHROMA_STATIC","param":{"color":255}})
    );
    assert_eq!(data[3]["param"]["color"], 0x332211);
    assert_eq!(data[6], data[3]);
    assert_eq!(data[7], json!({"effect":"CHROMA_NONE"}));
}

#[test]
fn malformed_session_or_unexpected_service_never_receives_an_effect() {
    for script in [
        vec![("GET /razer/chromasdk", 302, json!({}))],
        vec![("GET /razer/chromasdk", 200, json!({"version":"4.1"}))],
        vec![get(), register(0)],
        vec![get(), register(u32::MAX)],
        vec![
            get(),
            (
                "POST /razer/chromasdk",
                200,
                json!({"sessionid":"3/keyboard"}),
            ),
        ],
    ] {
        let (port, worker) = peer(script);
        assert!(Connection::new(port, "Demo").is_err());
        worker.join().unwrap();
    }
}

#[test]
fn guid_and_app_layout_match_the_unicode_windows_abi() {
    assert_eq!(size_of::<Guid>(), 16);
    assert_eq!(align_of::<Guid>(), 4);
    assert_eq!(size_of::<AppInfo>(), 3592);
    assert_eq!(std::mem::offset_of!(AppInfo, supported), 3584);
    assert_eq!(check::<Guid>(null(), 1, true), Err(BAD_PARAM));
    let word = 42u32;
    let unaligned = std::ptr::from_ref(&word).wrapping_byte_add(1);
    assert_eq!(check(unaligned, 1, false), Err(BAD_PARAM));
    let mut app = AppInfo {
        title: [1; 256],
        description: [0; 1024],
        author: [0; 256],
        contact: [0; 256],
        supported: 0,
        category: 0,
    };
    assert_eq!(unsafe { InitSDK(&app) }, BAD_PARAM);
    app.title[0] = 0xd800;
    app.title[1] = 0;
    assert_eq!(unsafe { InitSDK(&app) }, BAD_PARAM);
}

#[test]
fn layouts_have_device_specific_enums_and_exact_pixel_counts() {
    use Surface::*;
    let mut data = [1u32; 703];
    data[8 * 24] = 0x010000ff;
    let ptr = data.as_ptr().cast();
    let extended = unsafe { Keyboard.decode(9, ptr) }.unwrap();
    let body: Value = serde_json::from_slice(&extended.body).unwrap();
    assert_eq!(body["effect"], "CHROMA_CUSTOM2");
    let base = body["param"]["color"].as_array().unwrap();
    assert_eq!((base.len(), base[0].as_array().unwrap().len()), (8, 24));
    let keys = body["param"]["key"].as_array().unwrap();
    assert_eq!((keys.len(), keys[0].as_array().unwrap().len()), (6, 22));
    assert_eq!(keys[0][0], 0x010000ff);
    data[8 * 24] = 0;
    for (surface, kind, rows, columns) in [
        (Keyboard, 2, 6, 22),
        (Mouse, 8, 9, 7),
        (Keypad, 2, 4, 5),
        (Desktop, 7, 19, 37),
        (Headset, 4, 5, 0),
        (Link, 1, 5, 0),
        (Mousepad, 2, 15, 0),
        (Mousepad, 6, 20, 0),
    ] {
        let effect = unsafe { surface.decode(kind, data.as_ptr().cast()) }.unwrap();
        let body: Value = serde_json::from_slice(&effect.body).unwrap();
        let pixels = body["param"].as_array().unwrap();
        assert_eq!(pixels.len(), rows);
        assert_eq!(pixels[0].as_array().map_or(0, Vec::len), columns);
    }
    data[0] = u32::MAX;
    assert!(matches!(
        unsafe { Mouse.decode(9, data.as_ptr().cast()) },
        Err(BAD_PARAM)
    ));
    assert!(matches!(
        unsafe { Keyboard.decode(-1, null()) },
        Err(UNSUPPORTED)
    ));
}
