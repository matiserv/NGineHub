use super::*;
use rustls::{
    ClientConfig, ClientConnection, RootCertStore,
    pki_types::{CertificateDer, ServerName, pem::PemObject},
};
use std::io::{BufRead, BufReader};
use tungstenite::client;

fn client_config(pem: &[u8]) -> Arc<ClientConfig> {
    trusting((!pem.is_empty()).then(|| CertificateDer::from_pem_slice(pem).unwrap()))
}

fn trusting(root: Option<CertificateDer<'static>>) -> Arc<ClientConfig> {
    let mut roots = RootCertStore::empty();
    if let Some(root) = root {
        roots.add(root).unwrap();
    }
    Arc::new(
        ClientConfig::builder_with_provider(
            Arc::new(rustls::crypto::aws_lc_rs::default_provider()),
        )
        .with_safe_default_protocol_versions()
        .unwrap()
        .with_root_certificates(roots)
        .with_no_client_auth(),
    )
}

type Client = StreamOwned<ClientConnection, TcpStream>;
fn connect(port: u16, config: &Arc<ClientConfig>, name: &'static str) -> io::Result<Client> {
    // All connections, including name mismatch tests, use an ephemeral loopback socket.
    let mut socket = TcpStream::connect(("127.0.0.1", port))?;
    socket.set_read_timeout(Some(TIMEOUT_IO))?;
    socket.set_write_timeout(Some(TIMEOUT_IO))?;
    let mut conn =
        ClientConnection::new(config.clone(), ServerName::try_from(name).unwrap()).unwrap();
    while conn.is_handshaking() {
        conn.complete_io(&mut socket)?;
    }
    Ok(Client::new(conn, socket))
}

fn read(client: &mut BufReader<Client>) -> (u16, Value) {
    let mut line = String::new();
    client.read_line(&mut line).unwrap();
    let status = line.split_whitespace().nth(1).unwrap().parse().unwrap();
    let mut len = None;
    loop {
        line.clear();
        assert_ne!(client.read_line(&mut line).unwrap(), 0);
        if line == "\r\n" {
            break;
        }
        if let Some(size) = line.strip_prefix("Content-Length: ") {
            len = Some(size.trim().parse().unwrap());
        }
    }
    let mut bytes = vec![0; len.unwrap()];
    client.read_exact(&mut bytes).unwrap();
    (status, serde_json::from_slice(&bytes).unwrap())
}

fn send(client: &mut BufReader<Client>, port: u16, method: &str, path: &str, data: Value) -> Value {
    send_to(client, "localhost", port, method, path, data)
}

fn send_to(
    client: &mut BufReader<Client>,
    host: &str,
    port: u16,
    method: &str,
    path: &str,
    data: Value,
) -> Value {
    let data = data.to_string();
    write!(client.get_mut(),"{method} {path} HTTP/1.1\r\nHost: {host}:{port}\r\nContent-Length: {}\r\nContent-Type: application/json\r\n\r\n{data}",data.len()).unwrap();
    client.get_mut().flush().unwrap();
    let (status, reply) = read(client);
    assert_eq!(status, 200, "{reply:?}");
    reply
}

fn start(cfg: &Arc<ServerConfig>, games: &Arc<Mutex<GameSense>>, rest: bool) -> Listener {
    Listener::start(
        0,
        Worker {
            config: cfg.clone(),
            games: games.clone(),
            changed: Arc::new(|| {}),
            origin: Some("http://localhost:3000".into()),
            rest: rest.then(|| Arc::new(Mutex::new(Chroma::default()))),
        },
    )
    .unwrap()
}

#[test]
fn own_leaf_is_stable_user_protected_and_valid_only_for_local_clients() {
    let root = tempfile::tempdir().unwrap();
    let dir = root.path();
    let first = identity::open(dir).unwrap();
    let pem = fs::read(dir.join(identity::PUBLIC)).unwrap();
    assert!(pem.starts_with(b"-----BEGIN CERTIFICATE-----"));
    assert!(!String::from_utf8_lossy(&pem).contains("PRIVATE KEY"));
    let sealed = fs::read(dir.join("identity.dpapi")).unwrap();
    assert!(!String::from_utf8_lossy(&sealed).contains("PRIVATE KEY"));
    let cfg = identity::open(dir).unwrap();
    assert_eq!(pem, fs::read(dir.join(identity::PUBLIC)).unwrap());
    let games = Arc::default();
    let a = start(&first, &games, true);
    let b = start(&cfg, &games, false);
    let trusted = client_config(&pem);
    for port in [a.port, b.port] {
        assert!(connect(port, &trusted, "localhost").is_ok());
        assert!(connect(port, &trusted, "127.0.0.1").is_ok());
        assert!(connect(port, &trusted, "chromasdk.io").is_err());
        assert!(connect(port, &client_config(&[]), "localhost").is_err());
    }
    fs::write(dir.join("identity.dpapi"), b"damaged").unwrap();
    assert!(identity::open(dir).is_err());
    assert_eq!(pem, fs::read(dir.join(identity::PUBLIC)).unwrap());
}

#[test]
fn windows_accepts_the_chroma_leaf_for_its_own_name_and_nothing_else() {
    use rcgen::{CertificateParams, Issuer, KeyPair};
    let root = tempfile::tempdir().unwrap();
    let dir = root.path();
    identity::open(dir).unwrap();
    let leaf = fs::read(dir.join(trust::PUBLIC)).unwrap();
    let sealed = fs::read(dir.join(trust::PRIVATE)).unwrap();
    assert!(!String::from_utf8_lossy(&sealed).contains("PRIVATE KEY"));
    assert!(trust::usable(&leaf));
    let accepts = |leaf: &[u8], host, root| trust::accepted_with_root(leaf, host, root).unwrap();
    assert!(accepts(&leaf, trust::HOST, Some(&leaf)));
    assert!(!accepts(&leaf, trust::HOST, None));
    for host in ["localhost", "razer.com", "www.chromasdk.io", "127.0.0.1"] {
        assert!(!accepts(&leaf, host, Some(&leaf)), "{host}");
    }

    // Even with the private key this is not an authority for other sites.
    let pem = ngine_core::dpapi::unprotect(&sealed).unwrap();
    let pem = String::from_utf8(pem).unwrap();
    let key = KeyPair::from_pem(&pem[pem.find("-----BEGIN PRIVATE KEY").unwrap()..]).unwrap();
    let mut params = CertificateParams::new(Vec::<String>::new()).unwrap();
    params.distinguished_name = rcgen::DistinguishedName::new();
    params
        .distinguished_name
        .push(rcgen::DnType::CommonName, trust::NAME);
    let issuer = Issuer::new(params, key);
    let other = KeyPair::generate().unwrap();
    let forged = CertificateParams::new(vec!["example.com".to_owned()])
        .unwrap()
        .signed_by(&other, &issuer)
        .unwrap();
    assert!(!accepts(forged.der(), "example.com", Some(&leaf)));

    // Only this shape may ever be offered to the user's store.
    assert!(trust::inspect(forged.der()).is_err());
    let local = CertificateDer::from_pem_slice(&fs::read(dir.join(identity::PUBLIC)).unwrap());
    assert!(trust::inspect(&local.unwrap()).is_err());
    let wide = CertificateParams::new(vec![trust::HOST.to_owned(), "example.com".to_owned()]);
    let wide = wide.unwrap().self_signed(&other).unwrap();
    assert!(trust::inspect(wide.der()).is_err());
}

#[test]
fn each_name_gets_its_own_leaf_and_a_damaged_chroma_key_is_replaced() {
    let root = tempfile::tempdir().unwrap();
    let dir = root.path();
    let first = identity::open(dir).unwrap();
    let local = fs::read(dir.join(identity::PUBLIC)).unwrap();
    let leaf = || CertificateDer::from(fs::read(dir.join(trust::PUBLIC)).unwrap());
    let before = leaf();
    let games = Arc::default();
    let server = start(&first, &games, true);
    let chroma = trusting(Some(before.clone()));
    assert!(connect(server.port, &chroma, trust::HOST).is_ok());
    assert!(connect(server.port, &chroma, "ChromaSDK.io").is_ok());
    for name in ["localhost", "127.0.0.1", "example.com"] {
        assert!(connect(server.port, &chroma, name).is_err(), "{name}");
    }

    identity::open(dir).unwrap();
    assert_eq!(before, leaf());
    fs::write(dir.join(trust::PRIVATE), b"damaged").unwrap();
    let second = identity::open(dir).unwrap();
    assert_ne!(before, leaf());
    assert_eq!(local, fs::read(dir.join(identity::PUBLIC)).unwrap());
    let server = start(&second, &games, true);
    assert!(connect(server.port, &chroma, trust::HOST).is_err());
    assert!(connect(server.port, &trusting(Some(leaf())), trust::HOST).is_ok());
}

#[test]
fn a_client_fixed_to_chromasdk_io_can_draw_over_https_and_wss() {
    let root = tempfile::tempdir().unwrap();
    let cfg = identity::open(root.path()).unwrap();
    let leaf = fs::read(root.path().join(trust::PUBLIC)).unwrap();
    let trusted = trusting(Some(leaf.into()));
    let games = Arc::default();
    let rest = start(&cfg, &games, true);
    let wss = start(&cfg, &games, false);
    let color = || {
        games
            .lock()
            .unwrap()
            .router
            .lighting(Instant::now())
            .map(|(_, f)| f.pixel(0, 0))
    };
    let app = json!({"title":"Game","category":"game","device_supported":["keyboard"]});
    let port = rest.port;
    let mut http = BufReader::new(connect(port, &trusted, trust::HOST).unwrap());
    let session = send_to(&mut http, trust::HOST, port, "POST", ROOT, app.clone());
    let path = format!("/chromasdk/{}", session["sessionid"]);
    assert_eq!(session["uri"], format!("https://chromasdk.io:{port}{path}"));
    super::super::tests::subscribe(&games);
    let tag = json!({"match_id":"aa1","topic":"player.assist","id":11});
    let red = json!({"effect":"CHROMA_STATIC","param":{"color":255},"ngine":tag});
    let surface = format!("{path}/keyboard");
    send_to(&mut http, trust::HOST, port, "PUT", &surface, red);
    assert_eq!(color(), Some(Rgb(255, 0, 0)));
    send_to(&mut http, trust::HOST, port, "DELETE", &path, Value::Null);

    let url = format!("wss://chromasdk.io:{}{ROOT}", wss.port);
    let (mut socket, _) = client(&url, connect(wss.port, &trusted, trust::HOST).unwrap()).unwrap();
    let blue = json!({"endpoint":"keyboard","effect":"CHROMA_STATIC","param":{"color":16711680},"ngine":tag});
    let mut second = blue.clone();
    second["ngine"]["id"] = json!(12);
    for body in [app, blue, second] {
        socket.send(Message::text(body.to_string())).unwrap();
        let reply: Value = serde_json::from_str(socket.read().unwrap().to_text().unwrap()).unwrap();
        assert_eq!(reply["result"], 0);
    }
    assert_eq!(color(), Some(Rgb(0, 0, 255)));

    {
        let state = games.lock().unwrap();
        let markers = &state.moments.feed.items;
        assert_eq!(markers.len(), 2);
        assert!(
            markers
                .iter()
                .all(|m| m.kind == ngine_core::moments::Kind::Assist)
        );
        assert_eq!(
            markers.iter().map(|m| m.event_id).collect::<Vec<_>>(),
            [1, 2]
        );
    }

    // The name does not open the server to web pages.
    let mut web = BufReader::new(connect(port, &trusted, trust::HOST).unwrap());
    write!(
        web.get_mut(),
        "POST {ROOT} HTTP/1.1\r\nHost: chromasdk.io:{port}\r\nOrigin: https://chromasdk.io\r\n\r\n"
    )
    .unwrap();
    web.get_mut().flush().unwrap();
    assert_eq!(read(&mut web).0, 400);
}

/// Real DNS, Schannel and host name check. Trust applies to this process only.
#[test]
#[ignore = "requires curl.exe and public DNS"]
fn windows_curl_reaches_the_server_by_its_public_name() {
    let dir = tempfile::tempdir().unwrap();
    let cfg = identity::open(dir.path()).unwrap();
    let leaf = fs::read(dir.path().join(trust::PUBLIC)).unwrap();
    let root = dir.path().join("root.pem");
    fs::write(&root, pem::encode(&pem::Pem::new("CERTIFICATE", leaf))).unwrap();
    let games = Arc::default();
    let rest = start(&cfg, &games, true);
    let url = format!("https://chromasdk.io:{}{ROOT}", rest.port);
    let curl = Path::new(&std::env::var_os("SystemRoot").unwrap()).join("System32/curl.exe");
    let run = |trusted: bool| {
        let mut command = std::process::Command::new(&curl);
        command.args([
            "-sS",
            "--noproxy",
            "*",
            "--max-time",
            "10",
            "--ssl-no-revoke",
        ]);
        if trusted {
            command.arg("--cacert").arg(&root);
        }
        command.arg(&url).output().unwrap()
    };
    let output = run(true);
    assert!(
        output.status.success(),
        "{}",
        String::from_utf8_lossy(&output.stderr)
    );
    let reply: Value = serde_json::from_slice(&output.stdout).unwrap();
    assert_eq!(reply["implementation"], "NGineHub");
    assert!(!run(false).status.success());
}

#[test]
fn https_and_wss_share_one_picture_without_inventing_actions() {
    let root = tempfile::tempdir().unwrap();
    let cfg = identity::open(root.path()).unwrap();
    let trusted = client_config(&fs::read(root.path().join(identity::PUBLIC)).unwrap());
    let games = Arc::default();
    let rest = start(&cfg, &games, true);
    let wss = start(&cfg, &games, false);
    let port = rest.port;
    let open = || BufReader::new(connect(port, &trusted, "localhost").unwrap());
    let mut http = open();
    let color = || {
        games
            .lock()
            .unwrap()
            .router
            .lighting(Instant::now())
            .map(|(_, f)| f.pixel(0, 0))
    };
    let version = send(&mut http, port, "GET", ROOT, Value::Null);
    assert_eq!(version["implementation"], "NGineHub");
    let session = send(
        &mut http,
        port,
        "POST",
        ROOT,
        json!({"title":"Red","category":"game","device_supported":["keyboard"]}),
    );
    let uri = format!("/chromasdk/{}", session["sessionid"]);
    assert_eq!(session["uri"], format!("https://localhost:{port}{uri}"));
    let frame = json!({"effect":"CHROMA_STATIC","param":{"color":255}});
    assert_eq!(
        send(&mut http, port, "PUT", &format!("{uri}/keyboard"), frame)["result"],
        0
    );
    assert_eq!(color(), Some(Rgb(255, 0, 0)));
    drop(http);
    let mut http = open();
    send(
        &mut http,
        port,
        "PUT",
        &format!("{uri}/heartbeat"),
        Value::Null,
    );
    let url = format!("wss://localhost:{}{ROOT}", wss.port);
    let (mut socket, _) = client(&url, connect(wss.port, &trusted, "localhost").unwrap()).unwrap();
    for (body, expected) in [
        (
            json!({"title":"Blue","category":"game","device_supported":["keyboard"]}),
            0,
        ),
        (json!({"endpoint":"unsupported"}), 87),
        (
            json!({"endpoint":"keyboard","effect":"CHROMA_STATIC","param":{"color":16711680}}),
            0,
        ),
    ] {
        socket.send(Message::text(body.to_string())).unwrap();
        let reply = socket.read().unwrap();
        assert_eq!(
            serde_json::from_str::<Value>(reply.to_text().unwrap()).unwrap()["result"],
            expected
        );
    }
    assert_eq!(color(), Some(Rgb(255, 0, 0)));
    send(&mut http, port, "DELETE", &uri, Value::Null);
    assert_eq!(color(), Some(Rgb(0, 0, 255)));
    socket.send(Message::Ping(vec![1, 2].into())).unwrap();
    assert_eq!(socket.read().unwrap(), Message::Pong(vec![1, 2].into()));
    drop(socket);
    let limit = Instant::now() + Duration::from_secs(2);
    while color().is_some() && Instant::now() < limit {
        thread::sleep(Duration::from_millis(10));
    }
    assert_eq!(color(), None);
    assert_eq!(games.lock().unwrap().router.events_after(0).count(), 0);
}

#[test]
fn origin_foreign_host_and_ambiguous_framing_are_rejected_and_idle_connections_stop() {
    use tungstenite::client::IntoClientRequest;
    let root = tempfile::tempdir().unwrap();
    let cfg = identity::open(root.path()).unwrap();
    let trusted = client_config(&fs::read(root.path().join(identity::PUBLIC)).unwrap());
    let games = Arc::default();
    let rest = start(&cfg, &games, true);
    let wss = start(&cfg, &games, false);
    let port = rest.port;
    for headers in [
        "Host: other.invalid".to_owned(),
        format!("Host: localhost:{port}\r\nOrigin: https://other.invalid"),
        format!("Host: localhost:{port}\r\nTransfer-Encoding: chunked"),
        format!("Host: localhost:{port}\r\nContent-Length: 1\r\nContent-Length: 2"),
        format!("Host: localhost:{port}\r\nContent-Length: 1048577"),
    ] {
        let mut http = BufReader::new(connect(port, &trusted, "localhost").unwrap());
        write!(http.get_mut(), "POST {ROOT} HTTP/1.1\r\n{headers}\r\n\r\n").unwrap();
        http.get_mut().flush().unwrap();
        assert_eq!(read(&mut http).0, 400);
    }
    let mut req = format!("wss://localhost:{}{ROOT}", wss.port)
        .into_client_request()
        .unwrap();
    req.headers_mut()
        .insert("origin", "https://other.invalid".parse().unwrap());
    assert!(client(req, connect(wss.port, &trusted, "localhost").unwrap()).is_err());
    let mut req = format!("wss://localhost:{}{ROOT}", wss.port)
        .into_client_request()
        .unwrap();
    req.headers_mut()
        .insert("origin", "http://localhost:3000".parse().unwrap());
    let (mut client_ws, _) =
        client(req, connect(wss.port, &trusted, "localhost").unwrap()).unwrap();
    client_ws.close(None).unwrap();
    let mut web = BufReader::new(connect(port, &trusted, "localhost").unwrap());
    write!(web.get_mut(),"OPTIONS {ROOT} HTTP/1.1\r\nHost: localhost:{port}\r\nOrigin: http://localhost:3000\r\nAccess-Control-Request-Method: POST\r\nAccess-Control-Request-Headers: content-type\r\nConnection: close\r\n\r\n").unwrap();
    web.get_mut().flush().unwrap();
    let mut reply = String::new();
    web.read_to_string(&mut reply).unwrap();
    assert!(reply.contains("Access-Control-Allow-Origin: http://localhost:3000\r\n"));
    let _idle = TcpStream::connect(("127.0.0.1", port)).unwrap();
    let _client = connect(wss.port, &trusted, "localhost").unwrap();
    let at = Instant::now();
    drop((wss, rest));
    assert!(at.elapsed() < Duration::from_secs(3));
}

#[test]
#[ignore = "requires Python 3 with ssl"]
fn python_client_verifies_the_exported_leaf_and_uses_the_returned_https_uri() {
    let dir = tempfile::tempdir().unwrap();
    let cfg = identity::open(dir.path()).unwrap();
    let games = Arc::default();
    let rest = start(&cfg, &games, true);
    let output = std::process::Command::new("python").args(["-I","-B","-c", r#"
from http.client import HTTPSConnection
from urllib.parse import urlsplit
import json, ssl, sys
port = int(sys.argv[1])
ctx = ssl.create_default_context(cafile=sys.argv[2])
def send(method, path, body=None):
    c = HTTPSConnection('127.0.0.1', port, context=ctx, timeout=5)
    try:
        c.request(method,path, json.dumps(body) if body is not None else None, {'Content-Type':'application/json'})
        r = c.getresponse()
        assert r.status == 200, r.status
        return json.load(r)
    finally:
        c.close()
reg = send('POST','/razer/chromasdk',{'title':'Tests','category':'game','device_supported':['keyboard']})
url = urlsplit(reg['uri'])
assert (url.scheme, url.hostname, url.port) == ('https','127.0.0.1',port)
assert send('PUT',url.path+'/keyboard',{'effect':'CHROMA_STATIC','param':{'color':255}})['result'] == 0
assert send('DELETE',url.path)['result'] == 0
"#]).arg(rest.port.to_string()).arg(dir.path().join(identity::PUBLIC)).output().unwrap();
    assert!(
        output.status.success(),
        "{}",
        String::from_utf8_lossy(&output.stderr)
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
