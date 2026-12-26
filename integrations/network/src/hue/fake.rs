//! Udawany mostek na tym komputerze: HTTPS z własnym certyfikatem i jedna
//! strefa. Zapisuje, co program kazał zrobić.

use std::io::{Read, Write};
use std::net::{SocketAddr, TcpListener};
use std::sync::{Arc, Mutex};
use std::thread;
use std::time::Duration;

use rustls::crypto::aws_lc_rs;
use rustls::pki_types::PrivateKeyDer;
use rustls::{ServerConfig, ServerConnection};
use serde_json::{Value, json};

use super::Credentials;
use super::bridge::Bridge;
use super::https::fingerprint;
use super::stream::tests::KEY as PSK;

pub const AREA: &str = "1a8d99cc-967b-44f2-9202-43f976c0fa6b";
pub const APPLICATION: &str = "a4b1c0de-0000-4000-8000-000000000001";
pub const KEY: &str = "test-application-key";
pub const SECRET: &str = "07070707070707070707070707070707";

#[derive(Default)]
struct State {
    pressed: bool,
    failing: bool,
    streamer: Option<String>,
    actions: Vec<String>,
    requests: usize,
}

pub struct Fake {
    pub address: SocketAddr,
    pub certificate: String,
    state: Arc<Mutex<State>>,
}

pub fn configuration(status: &str, streamer: Option<&str>) -> Value {
    json!({
        "id": AREA,
        "type": "entertainment_configuration",
        "metadata": { "name": "Biurko" },
        "configuration_type": "monitor",
        "status": status,
        "active_streamer": streamer.map(|rid| json!({ "rid": rid, "rtype": "auth_v1" })),
        "channels": [
            { "channel_id": 0, "position": { "x": -1.0, "y": 0.8, "z": 0.0 }, "members": [] },
            { "channel_id": 3, "position": { "x": 0.5, "y": -1.0, "z": 0.1 }, "members": [] },
        ],
    })
}

impl Fake {
    pub fn start() -> Self {
        assert_eq!(SECRET, format!("{:032x}", u128::from_be_bytes(PSK)));
        // Prawdziwy certyfikat też nosi numer mostka zamiast adresu.
        let names = vec!["001788fffe123456".to_owned()];
        let made = rcgen::generate_simple_self_signed(names).unwrap();
        let certificate = made.cert.der().clone();
        let print = fingerprint(&certificate);
        let key = PrivateKeyDer::Pkcs8(made.signing_key.serialize_der().into());
        let tls = ServerConfig::builder_with_provider(Arc::new(aws_lc_rs::default_provider()))
            .with_protocol_versions(&[&rustls::version::TLS12])
            .unwrap()
            .with_no_client_auth()
            .with_single_cert(vec![certificate], key)
            .unwrap();
        let tls = Arc::new(tls);
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let address = listener.local_addr().unwrap();
        let state = Arc::<Mutex<State>>::default();
        let ours = state.clone();
        thread::spawn(move || {
            while let Ok((mut socket, _)) = listener.accept() {
                let patience = Some(Duration::from_secs(5));
                socket.set_read_timeout(patience).unwrap();
                let mut tls = ServerConnection::new(tls.clone()).unwrap();
                let mut stream = rustls::Stream::new(&mut tls, &mut socket);
                // Klient, któremu nie pasuje certyfikat, rozłącza się tutaj.
                if let Some((head, body)) = request(&mut stream) {
                    let reply = ours.lock().unwrap().answer(&head, &body);
                    let _ = stream.write_all(reply.as_bytes());
                    tls.send_close_notify();
                    let _ = tls.write_tls(&mut socket);
                }
            }
        });
        Self {
            address,
            certificate: print,
            state,
        }
    }

    pub fn credentials(&self) -> Credentials {
        Credentials {
            bridge: "001788fffe123456".into(),
            address: self.address.ip(),
            key: KEY.into(),
            secret: SECRET.into(),
            certificate: self.certificate.clone(),
        }
    }

    pub fn bridge(&self, stream: SocketAddr) -> Bridge {
        Bridge::at(self.address, stream, &self.credentials()).unwrap()
    }

    pub fn press(&self) {
        self.state.lock().unwrap().pressed = true;
    }

    pub fn fail(&self) {
        self.state.lock().unwrap().failing = true;
    }

    pub fn taken_by(&self, application: Option<&str>) {
        self.state.lock().unwrap().streamer = application.map(str::to_owned);
    }

    pub fn actions(&self) -> Vec<String> {
        self.state.lock().unwrap().actions.clone()
    }

    pub fn requests(&self) -> usize {
        self.state.lock().unwrap().requests
    }
}

fn request(stream: &mut impl Read) -> Option<(String, Value)> {
    let mut head = Vec::new();
    let mut byte = [0];
    while !head.ends_with(b"\r\n\r\n") {
        stream.read_exact(&mut byte).ok()?;
        head.push(byte[0]);
    }
    let head = String::from_utf8(head).ok()?;
    let length = head
        .lines()
        .find_map(|line| line.strip_prefix("Content-Length: "));
    let mut body = vec![0; length.map_or(0, |text| text.parse().unwrap())];
    stream.read_exact(&mut body).ok()?;
    let body = serde_json::from_slice(&body).unwrap_or_default();
    Some((head, body))
}

impl State {
    fn answer(&mut self, head: &str, body: &Value) -> String {
        self.requests += 1;
        let area = format!("/clip/v2/resource/entertainment_configuration/{AREA}");
        let list = area.trim_end_matches(AREA).trim_end_matches('/');
        let mut words = head.split(' ');
        let (method, path) = (words.next().unwrap(), words.next().unwrap());
        let known = head.contains(&format!("\r\nhue-application-key: {KEY}\r\n"));
        let status = if self.streamer.is_some() {
            "active"
        } else {
            "inactive"
        };
        let current = json!({
            "errors": [],
            "data": [configuration(status, self.streamer.as_deref())],
        });
        let (code, body) = match (method, path) {
            _ if self.failing => (503, json!({})),
            ("POST", "/api") if body["generateclientkey"] != true => (400, json!({})),
            ("POST", "/api") if !self.pressed => {
                (200, json!([{ "error": { "type": 101, "address": "" } }]))
            }
            ("POST", "/api") => (
                200,
                json!([{ "success": { "username": KEY, "clientkey": SECRET } }]),
            ),
            _ if !known => (403, json!({})),
            ("GET", "/auth/v1") => (200, json!({})),
            ("GET", path) if path == area || path == list => (200, current),
            ("PUT", path) if path == area => {
                let action = body["action"].as_str().unwrap().to_owned();
                self.streamer = (action == "start").then(|| APPLICATION.to_owned());
                self.actions.push(action);
                (200, json!({ "errors": [], "data": [{ "rid": AREA }] }))
            }
            _ => (404, json!({})),
        };
        let body = body.to_string();
        format!(
            "HTTP/1.1 {code} X\r\nhue-application-id: {APPLICATION}\r\nTransfer-Encoding: chunked\r\n\r\n{:x}\r\n{body}\r\n0\r\n\r\n",
            body.len()
        )
    }
}
