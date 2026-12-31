//! Use a real rustls client/server, loopback and an isolated DPAPI store.
use super::*;
use rustls::{ClientConfig, ClientConnection, RootCertStore, StreamOwned, pki_types::ServerName};
use serde_json::{Value, json};
use std::io::{Read, Write};

const OP: &str = "9b8a0888-b47d-4c57-aaa0-81875fcbce32";

/// Android/JVM interoperability runner. The only reachable objects here are
/// synthetic fixtures. A fresh temp profile is discarded when the test ends.
#[test]
#[ignore = "set NGINEAPP_INTEROP_DIR to a fresh directory, then run the NgineApp client test"]
fn android_interop() {
    let output = std::path::PathBuf::from(std::env::var_os("NGINEAPP_INTEROP_DIR").unwrap());
    let dir = tempfile::tempdir().unwrap();
    let (sender, rx) = async_channel::bounded(4);
    let server = Server::open(
        SocketAddrV4::new(Ipv4Addr::LOCALHOST, PORT),
        sender,
        dir.path(),
    )
    .unwrap();
    let invite = server.invite().unwrap();
    let put = |name: &str, data: &str| {
        File::create_new(output.join(name))
            .unwrap()
            .write_all(data.as_bytes())
            .unwrap()
    };
    put("qr.json", &invite.qr);
    eprintln!("NgineApp fixture ready");
    let start = std::time::Instant::now();
    let mut seen = [false; 3];
    let mut revision = 6;
    while !output.join("done.txt").exists() {
        assert!(
            start.elapsed() < Duration::from_secs(90),
            "Android client timeout"
        );
        if let Some(p) = server.pending() {
            put("code.txt", &p.code);
            server.confirm(&p.ticket, Access::full()).unwrap();
        }
        if let Ok(request) = rx.try_recv() {
            match &request.call {
                Call::State => {
                    seen[0] = true;
                    revision += 1;
                    request.snapshot(revision, Vec::new());
                }
                Call::Render(a)
                    if a.target == "rgb-live"
                        && a.action == "frame"
                        && a.version == "1"
                        && a.changes.is_empty() =>
                {
                    request.respond(200,json!({"frames":["iVBORw0KGgoAAAANSUhEUgAAAAEAAAABCAQAAAC1HAwCAAAAC0lEQVR42mNk+A8AAQUBAScY42YAAAAASUVORK5CYII="],"ms":140}));
                }
                Call::Action(a)
                    if a.target == "profile-1"
                        && a.action == "import"
                        && a.version == "1"
                        && a.changes.is_empty()
                        && request.upload().is_some_and(|(path, ext)| {
                            ext == "json" && std::fs::read(path).is_ok_and(|bytes| bytes == b"{}")
                        }) =>
                {
                    request.respond(200, json!({"status":"applied"}));
                }
                Call::Action(a)
                    if a.id == OP
                        && a.target == "rgb"
                        && a.version == "1"
                        && a.action == "apply"
                        && a.changes["brightness"] == 90 =>
                {
                    seen[1] = true;
                    request.respond(200, json!({"result":"applied"}));
                }
                Call::Media(id) if id == "012af" => {
                    seen[2] = true;
                    let mut file = tempfile::tempfile().unwrap();
                    file.write_all(b"0123456789").unwrap();
                    request.media(file);
                }
                _ => request.respond(400, json!({"error":"invalid"})),
            }
        }
        thread::sleep(Duration::from_millis(10));
    }
    assert_eq!(seen, [true; 3]);
}

#[derive(Clone)]
struct Client {
    address: SocketAddrV4,
    tls: Arc<ClientConfig>,
    token: String,
}

impl Client {
    fn connect(server: &Server, dir: &Path) -> Self {
        let mut ca = RootCertStore::empty();
        let identity = identity::Identity::open(dir).unwrap();
        assert_eq!(server.fingerprint(), identity.fingerprint);
        ca.add(identity.cert).unwrap();
        let provider = rustls::crypto::aws_lc_rs::default_provider();
        let tls = ClientConfig::builder_with_provider(Arc::new(provider))
            .with_safe_default_protocol_versions()
            .unwrap()
            .with_root_certificates(ca)
            .with_no_client_auth();
        Self {
            address: server.address(),
            tls: Arc::new(tls),
            token: String::new(),
        }
    }

    fn send(
        &self,
        path: &str,
        data: Option<&Value>,
        extra: &str,
    ) -> io::Result<(u16, String, Vec<u8>)> {
        let socket = TcpStream::connect_timeout(&self.address.into(), Duration::from_secs(3))?;
        socket.set_read_timeout(Some(Duration::from_secs(4)))?;
        let conn = ClientConnection::new(
            self.tls.clone(),
            ServerName::try_from("nginehub.local").unwrap(),
        )
        .unwrap();
        let mut stream = StreamOwned::new(conn, socket);
        let method = if data.is_some() { "POST" } else { "GET" };
        let auth = if self.token.is_empty() {
            String::new()
        } else {
            format!("Authorization: Bearer {}\r\n", self.token)
        };
        let body = data
            .map(|v| serde_json::to_string(v).unwrap())
            .unwrap_or_default();
        let raw = format!(
            "{method} {path} HTTP/1.1\r\nHost: {}\r\n{auth}{extra}Content-Type: application/json\r\nContent-Length: {}\r\n\r\n{body}",
            self.address,
            body.len()
        );
        stream.write_all(raw.as_bytes())?;
        stream.flush()?;
        let mut output = Vec::new();
        stream.read_to_end(&mut output)?;
        let end = output
            .windows(4)
            .position(|w| w == b"\r\n\r\n")
            .ok_or_else(invalid)?
            + 4;
        let head = String::from_utf8_lossy(&output[..end]).into_owned();
        let status = head.split_whitespace().nth(1).unwrap().parse().unwrap();
        let body = output[end..].to_vec();
        assert!(head.contains(&format!("Content-Length: {}\r\n", body.len())));
        assert!(head.contains("Cache-Control: no-store\r\n"));
        Ok((status, head, body))
    }

    fn call(&self, path: &str, data: Option<Value>, status: u16) -> Value {
        let (http, _, body) = self
            .send(&format!("/mobile/v1/{path}"), data.as_ref(), "")
            .unwrap();
        assert_eq!(http, status);
        serde_json::from_slice(&body).unwrap()
    }
    fn pair(&self, server: &Server, access: Access, manual: bool) -> (Self, Phone) {
        let invite = server.invite().unwrap();
        let data: Value = serde_json::from_str(&invite.qr).unwrap();
        let matrix = qr(&invite.qr).unwrap();
        assert_eq!(matrix.width(), matrix.height());
        assert_eq!(matrix[(3, 4)][0], 255);
        assert_eq!(matrix[(4, 4)][0], 0);
        assert_eq!(data["fingerprint"], server.fingerprint());
        assert_eq!(data["address"], server.address().to_string());
        assert_eq!(data["v"], 1);
        let code = if manual {
            &invite.manual
        } else {
            data["invite"].as_str().unwrap()
        };
        let payload = json!({"name":"Telefon","invite":code});
        let response = self.call("pair", Some(payload.clone()), 200);
        let pending = server.pending().unwrap();
        assert_eq!(response["code"], pending.code);
        assert_eq!(pending.code.len(), 6);
        assert!(server.invitation().is_none());
        self.call("pair", Some(payload), 403);
        let mut client = self.clone();
        client.token = response["ticket"].as_str().unwrap().to_owned();
        client.call("claim", Some(json!({})), 202);
        client.call("state", None, 401);
        assert!(server.confirm("wrong", access.clone()).is_err());
        let phone = server.confirm(&pending.ticket, access.clone()).unwrap();
        let granted = client.call("claim", Some(json!({})), 200);
        assert_eq!(granted["id"], phone.id);
        assert_eq!(granted["access"], json!(access));
        client.call("claim", Some(json!({})), 403);
        client.token = granted["token"].as_str().unwrap().to_owned();
        assert_eq!(client.token.len(), 64);
        assert!(!invite.qr.contains(&client.token));
        (client, phone)
    }
}

fn open(dir: &Path) -> (Server, Client, async_channel::Receiver<Request>) {
    let (tx, rx) = async_channel::bounded(4);
    let server = Server::open(SocketAddrV4::new(Ipv4Addr::LOCALHOST, 0), tx, dir).unwrap();
    let client = Client::connect(&server, dir);
    (server, client, rx)
}

fn receive(rx: &async_channel::Receiver<Request>) -> Request {
    let start = std::time::Instant::now();
    loop {
        if let Ok(request) = rx.try_recv() {
            return request;
        }
        assert!(start.elapsed() < Duration::from_secs(3));
        thread::sleep(Duration::from_millis(5));
    }
}

#[test]
fn no_wildcards_or_implicit_access() {
    assert!(!allowed(Ipv4Addr::UNSPECIFIED));
    assert!(!allowed(Ipv4Addr::BROADCAST));
    assert!(!allowed(Ipv4Addr::new(1, 2, 3, 4)));
    assert!(allowed(Ipv4Addr::new(172, 16, 5, 4)));
    let mut access = Access::default();
    assert!(
        !access.control
            && !access.clips
            && !access.profiles
            && !access.hardware
            && !access.reports
            && !access.hub
    );
    assert!(access.permits("one"));
    access.devices.push("one".into());
    assert!(access.permits("one"));
    assert!(!access.permits("two"));
}

#[test]
fn manual_entry_single_use_deny_and_invalid_frames() {
    let dir = tempfile::tempdir().unwrap();
    let (server, c, _rx) = open(dir.path());
    c.call("state", None, 401);
    let invite = server.invite().unwrap();
    let mut ticket = c.clone();
    let payload = json!({"invite":invite.manual,"name":"Desktop"});
    for extra in [
        "Origin: https://example.com\r\n",
        "Transfer-Encoding: chunked\r\n",
        "Content-Length: 4\r\n",
        "Host: example.com\r\n",
    ] {
        assert_eq!(
            c.send("/mobile/v1/pair", Some(&payload), extra).unwrap().0,
            400
        );
    }
    for path in ["/v1/sdk", "/mobile/v2/pair", "/mobile/v1/pair?invite=1234"] {
        assert_ne!(c.send(path, Some(&payload), "").unwrap().0, 200);
    }
    for _ in 0..8 {
        c.call("pair", Some(json!({"invite":"bad","name":"wrong"})), 403);
    }
    c.call("pair", Some(payload), 403);
    let payload = json!({"invite":server.invite().unwrap().manual,"name":"Telefon"});
    let pending = c.call("pair", Some(payload), 200);
    ticket.token = pending["ticket"].as_str().unwrap().to_owned();
    server.cancel();
    ticket.call("claim", Some(json!({})), 403);
    assert!(server.phones().is_empty());
}

#[test]
fn two_grants_revoke_restart_and_changed_pin() {
    let dir = tempfile::tempdir().unwrap();
    let (server, c, rx) = open(dir.path());
    let (read, _reader) = c.pair(&server, Access::default(), true);
    let (write, author) = c.pair(&server, Access::full(), false);
    assert_eq!(server.phones().len(), 2);
    read.call("media/abc", None, 403);
    write.call("media/../../a", None, 400);
    let grant = fs::read(dir.path().join("phones.dpapi")).unwrap();
    let clear = crate::dpapi::unprotect(&grant).unwrap();
    for token in [&read.token, &write.token] {
        assert!(!String::from_utf8_lossy(&clear).contains(token));
    }
    let copy = write.clone();
    let t = thread::spawn(move || copy.send("/mobile/v1/state", None, ""));
    let pending = receive(&rx);
    assert!(pending.active() && pending.access.clips);
    server.set_access(&author.id, Access::default()).unwrap();
    assert!(!pending.active());
    assert!(t.join().unwrap().is_err());
    write.call("media/abc", None, 403);
    let copy = write.clone();
    let t = thread::spawn(move || copy.send("/mobile/v1/state", None, ""));
    let pending = receive(&rx);
    assert!(pending.active() && !pending.access.hub);
    server.revoke(&author.id).unwrap();
    assert!(!pending.active());
    assert!(t.join().unwrap().is_err());
    let fingerprint = server.fingerprint().to_owned();
    drop(server);
    let (restarted, _client, rx) = open(dir.path());
    assert_eq!(fingerprint, restarted.fingerprint());
    assert_eq!(restarted.phones().len(), 1);
    let mut write = write;
    write.address = restarted.address();
    write.call("state", None, 401);
    let mut read = read;
    read.address = restarted.address();
    let copy = read.clone();
    let t = thread::spawn(move || copy.call("state", None, 200));
    let state = receive(&rx);
    assert_eq!(state.access, Access::default());
    state.respond(200, json!({"revision":5}));
    assert_eq!(t.join().unwrap()["revision"], 5);
    let other = tempfile::tempdir().unwrap();
    let (new_hub, _, _rx) = open(other.path());
    read.address = new_hub.address();
    assert!(read.send("/mobile/v1/state", None, "").is_err());
}

#[test]
fn per_phone_actions_deduplicated_in_flight_and_after_reply() {
    let dir = tempfile::tempdir().unwrap();
    let (server, c, rx) = open(dir.path());
    let (writer, grant) = c.pair(&server, Access::full(), true);
    let (reader, _) = c.pair(&server, Access::default(), false);
    let payload =
        json!({"id":OP,"target":"rgb","version":"1","action":"apply","changes":{"brightness":90}});
    let client = writer.clone();
    let action = payload.clone();
    let sent = thread::spawn(move || client.call("action", Some(action), 200));
    let request = receive(&rx);
    assert!(request.active());
    assert!(matches!(&request.call,Call::Action(a) if a.id==OP));
    writer.call("action", Some(payload.clone()), 202);
    let path = format!("result/{OP}");
    writer.call(&path, None, 202);
    reader.call(&path, None, 404);
    request.respond(200, json!({"result":"applied"}));
    let original = sent.join().unwrap();
    assert_eq!(writer.call(&path, None, 200), original);
    assert_eq!(writer.call("action", Some(payload.clone()), 200), original);
    let mut changed = payload;
    changed["version"] = json!("2");
    writer.call("action", Some(changed), 409);
    server.set_access(&grant.id, Access::default()).unwrap();
    writer.call(&path, None, 404);
    assert!(rx.try_recv().is_err());
}

#[test]
fn media_is_scoped_to_the_hubs_open_file_and_supports_seek() {
    let dir = tempfile::tempdir().unwrap();
    let (server, c, rx) = open(dir.path());
    let (client, _) = c.pair(&server, Access::full(), true);
    for (range, status, bytes) in [
        ("", 200, "0123456789"),
        ("Range: bytes=3-5\r\n", 206, "345"),
        ("Range: bytes=13-\r\n", 416, ""),
    ] {
        let copy = client.clone();
        let result =
            thread::spawn(move || copy.send("/mobile/v1/media/012af", None, range).unwrap());
        let request = receive(&rx);
        assert!(matches!(&request.call, Call::Media(id) if id=="012af"));
        let mut file = tempfile::tempfile().unwrap();
        file.write_all(b"0123456789").unwrap();
        request.media(file);
        let (code, headers, body) = result.join().unwrap();
        assert_eq!(code, status);
        assert!(headers.contains("Content-Type: video/mp4"));
        assert_eq!(body, bytes.as_bytes());
    }
}

#[test]
fn uploads_and_live_diagnostics_follow_the_grant_not_the_socket() {
    let dir = tempfile::tempdir().unwrap();
    let (server, c, rx) = open(dir.path());
    let (writer, grant) = c.pair(&server, Access::full(), true);
    let (guest, _) = c.pair(&server, Access::default(), false);
    let data = |offset, last| json!({"id":OP,"ext":"json","offset":offset,"data":encode(b"{}"),"last":last});
    guest.call("upload", Some(data(0, true)), 403);
    assert_eq!(
        writer.call("upload", Some(data(0, false)), 200)["offset"],
        2
    );
    writer.call("upload", Some(data(1, true)), 409);
    assert_eq!(writer.call("upload", Some(data(2, true)), 200)["offset"], 4);
    let action = json!({"id":OP,"target":"profile-1","action":"import","version":"1","changes":{"__file":OP}});
    guest.call("action", Some(action.clone()), 409);
    let client = writer.clone();
    let sent = thread::spawn(move || client.call("action", Some(action), 200));
    let req = receive(&rx);
    let active = req.session_active();
    let preview = req.preview_active();
    assert!(matches!(&req.call,Call::Action(a) if a.changes.is_empty()));
    let (path, ext) = req.upload().unwrap();
    let file = path.to_owned();
    assert_eq!(ext, "json");
    assert_eq!(std::fs::read(path).unwrap(), b"{}{}");
    req.respond(200, json!({"status":"applied"}));
    sent.join().unwrap();
    assert!(!file.exists() && active() && preview());
    *server.service.lock().grants[&grant.id].lock().unwrap() =
        std::time::Instant::now() - Duration::from_secs(6);
    assert!(!preview() && active());
    let phone = writer.clone();
    let sent = thread::spawn(move || phone.call("state", None, 200));
    receive(&rx).snapshot(5, vec![]);
    sent.join().unwrap();
    assert!(preview());
    writer.call("upload", Some(data(0, true)), 200);
    server.set_access(&grant.id, Access::default()).unwrap();
    assert!(!active() && !preview());
    assert!(server.service.lock().uploads.take(&grant.id, OP).is_none());
}
#[test]
fn render_is_read_only_and_invalid_delta_bases_receive_a_full_snapshot() {
    let dir = tempfile::tempdir().unwrap();
    let (server, c, rx) = open(dir.path());
    let (client, _) = c.pair(&server, Access::full(), true);
    for (revision, path, delta) in [
        (7, "state", false),
        (8, "state/7", true),
        (9, "state/1", false),
    ] {
        let phone = client.clone();
        let sent = thread::spawn(move || phone.call(path, None, 200));
        let req = receive(&rx);
        assert!(matches!(req.call, Call::State));
        req.snapshot(revision, vec![model::Item::new("one", "device", "", "")]);
        let result = sent.join().unwrap();
        assert_eq!(result.get("base").is_some(), delta);
        assert_eq!(
            result["items"].as_array().unwrap().len(),
            usize::from(!delta)
        );
    }
    let phone = client.clone();
    let sent = thread::spawn(move || {
        phone.call(
            "render",
            Some(json!({"id":OP,"action":"tile","target":"rgb-live","version":"x","changes":{}})),
            200,
        )
    });
    let req = receive(&rx);
    assert!(matches!(&req.call,Call::Render(a) if a.action=="tile"));
    req.respond(200, json!({"frames":[]}));
    sent.join().unwrap();
    client.call(&format!("result/{OP}"), None, 404);
}
