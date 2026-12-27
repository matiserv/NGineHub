//! Govee LAN API. Pytania idą na port 4003, a każda odpowiedź wraca na port
//! 4002 tego komputera, niezależnie od tego, skąd wyszło pytanie.

use std::{
    io::{self, ErrorKind},
    net::{IpAddr, Ipv4Addr, SocketAddr, UdpSocket},
    sync::Mutex,
    thread,
    time::{Duration, Instant},
};

use base64::{Engine, prelude::BASE64_STANDARD};
use ngine_core::{config::Rgb, device::Error};
use serde::Deserialize;
use serde_json::{Value, json};

use crate::{
    config::{Kind, Light},
    failed,
    grid::Grid,
    live::{Before, Driver, Rhythm},
    net,
};

const GROUP: Ipv4Addr = Ipv4Addr::new(239, 255, 255, 250);
const SCAN: u16 = 4001;
const REPLIES: u16 = 4002;
const COMMANDS: u16 = 4003;
const SEARCH: Duration = Duration::from_millis(2500);
const ANSWER: Duration = Duration::from_millis(600);
/// Lampa gubi czasem polecenia, które przychodzą jedno za drugim.
const SETTLE: Duration = Duration::from_millis(100);
const MOST_PACKETS: usize = 256;

/// Producent nie podaje limitu. Zwykłe polecenie koloru wysyłamy 10 razy na
/// sekundę, a klatki z odcinkami dwa razy częściej.
pub const fn rhythm(segments: u8) -> Rhythm {
    if segments > 1 {
        Rhythm::new(50, 1000)
    } else {
        // Lampa pamięta kolor, więc powtarzanie przydaje się tylko po zaniku
        // zasilania.
        Rhythm::new(100, 10_000)
    }
}

#[derive(Deserialize)]
struct Message {
    msg: Reply,
}

#[derive(Deserialize)]
#[serde(tag = "cmd", content = "data")]
enum Reply {
    #[serde(rename = "scan")]
    Scan { device: String, sku: String },
    #[serde(rename = "devStatus")]
    Status(State),
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Deserialize)]
struct Colour {
    r: u8,
    g: u8,
    b: u8,
}

/// Stan sprzed przejęcia. Sceny z aplikacji lampa tu nie podaje.
#[derive(Clone, Debug, PartialEq, Eq, Deserialize)]
struct State {
    #[serde(rename = "onOff")]
    on: u8,
    color: Colour,
    #[serde(rename = "colorTemInKelvin")]
    kelvin: u16,
}

fn scan() -> Value {
    json!({ "msg": { "cmd": "scan", "data": { "account_topic": "reserve" } } })
}

fn command(name: &str, data: Value) -> Value {
    json!({ "msg": { "cmd": name, "data": data } })
}

fn read(packet: &[u8]) -> Option<Reply> {
    Some(serde_json::from_slice::<Message>(packet).ok()?.msg)
}

/// Adres bierzemy od nadawcy, a nie z treści, którą może wpisać każdy.
fn light(reply: Reply, address: IpAddr) -> Option<Light> {
    let Reply::Scan { device, sku } = reply else {
        return None;
    };
    let id: String = device.to_lowercase().split(':').collect();
    let is_id = (12..=16).contains(&id.len()) && id.bytes().all(|c| c.is_ascii_hexdigit());
    let is_model = (1..=16).contains(&sku.len()) && sku.bytes().all(|c| c.is_ascii_alphanumeric());
    (is_id && is_model).then(|| Light {
        id: format!("govee:{id}"),
        name: format!("Govee {sku}"),
        kind: Kind::Govee {
            address,
            model: sku,
            segments: 1,
        },
    })
}

/// Port odpowiedzi jest jeden na komputer.
static PORT: Mutex<()> = Mutex::new(());

pub fn discover() -> io::Result<Vec<Light>> {
    let _guard = PORT.lock().unwrap_or_else(|poisoned| poisoned.into_inner());
    let sockets: Vec<_> = net::own_addresses()
        .into_iter()
        .filter(|card| net::is_local((*card).into()))
        .map(|card| net::multicast(card, REPLIES))
        .collect::<io::Result<_>>()?;
    let mut sent = false;
    let question = scan().to_string();
    let mut found: Vec<Light> = Vec::new();
    let (started, mut asked, mut packets) = (Instant::now(), 0, 0);
    let mut buffer = [0; 2048];
    for socket in &sockets {
        socket.set_nonblocking(true)?;
    }
    while started.elapsed() < SEARCH && packets < MOST_PACKETS && !sockets.is_empty() {
        // Pierwsze pytanie mogło zginąć.
        if asked < 2 && started.elapsed() >= SEARCH / 3 * asked {
            asked += 1;
            for socket in &sockets {
                sent |= socket.send_to(question.as_bytes(), (GROUP, SCAN)).is_ok();
            }
        }
        for socket in &sockets {
            while packets < MOST_PACKETS
                && let Ok((size, sender)) = socket.recv_from(&mut buffer)
            {
                packets += 1;
                let reply = read(&buffer[..size]).filter(|_| net::is_local(sender.ip()));
                if let Some(light) = reply.and_then(|reply| light(reply, sender.ip()))
                    && found.iter().all(|known| known.id != light.id)
                {
                    found.push(light);
                }
            }
        }
        thread::sleep(Duration::from_millis(20));
    }
    if sent {
        Ok(found)
    } else {
        Err(ErrorKind::NetworkUnreachable.into())
    }
}

/// Lampa o znanym adresie, np. w innej podsieci.
pub fn identify(address: IpAddr) -> io::Result<Light> {
    let socket = replies()?;
    let target = SocketAddr::new(address, SCAN);
    ask(&socket.1, target, &scan(), |reply| light(reply, address))
}

type Replies = (std::sync::MutexGuard<'static, ()>, UdpSocket);

fn replies() -> io::Result<Replies> {
    let guard = PORT.lock().unwrap_or_else(|poisoned| poisoned.into_inner());
    let socket = UdpSocket::bind((Ipv4Addr::UNSPECIFIED, REPLIES))?;
    Ok((guard, socket))
}

/// Pyta dwa razy, bo UDP gubi pakiety, i pomija odpowiedzi innych lamp.
fn ask<T>(
    socket: &UdpSocket,
    target: SocketAddr,
    question: &Value,
    accept: impl Fn(Reply) -> Option<T>,
) -> io::Result<T> {
    let mut buffer = [0; 2048];
    for _ in 0..2 {
        socket.send_to(question.to_string().as_bytes(), target)?;
        let until = Instant::now() + ANSWER;
        while let Some(left) = until
            .checked_duration_since(Instant::now())
            .filter(|left| !left.is_zero())
        {
            socket.set_read_timeout(Some(left))?;
            let Ok((size, sender)) = socket.recv_from(&mut buffer) else {
                continue;
            };
            if sender.ip() == target.ip()
                && let Some(answer) = read(&buffer[..size]).and_then(&accept)
            {
                return Ok(answer);
            }
        }
    }
    Err(ErrorKind::NotConnected.into())
}

fn status(address: IpAddr) -> io::Result<State> {
    let socket = replies()?;
    let target = SocketAddr::new(address, COMMANDS);
    ask(
        &socket.1,
        target,
        &command("devStatus", json!({})),
        |reply| match reply {
            Reply::Status(state) => Some(state),
            Reply::Scan { .. } => None,
        },
    )
}

/// Inny program na tym komputerze trzyma port odpowiedzi.
pub fn is_port_taken(error: &io::Error) -> bool {
    matches!(
        error.kind(),
        ErrorKind::AddrInUse | ErrorKind::PermissionDenied
    )
}

/// Stan lampy albo nic, gdy nie da się go odczytać przez zajęty port.
fn known_status(address: IpAddr) -> Result<Option<State>, Error> {
    match status(address) {
        Ok(state) => Ok(Some(state)),
        Err(error) if is_port_taken(&error) => Ok(None),
        Err(error) => Err(failed(error)),
    }
}

static BEFORE: Before<State> = Before::new();

pub struct Govee {
    id: String,
    address: IpAddr,
    segments: u8,
    socket: UdpSocket,
}

impl Govee {
    pub fn connect(id: &str, address: IpAddr, segments: u8) -> Result<Self, Error> {
        let state = known_status(address)?;
        if BEFORE.get(id).is_none()
            && let Some(state) = &state
        {
            BEFORE.set(id, state.clone());
        }
        let target = SocketAddr::new(address, COMMANDS);
        let govee = Self {
            id: id.to_owned(),
            address,
            segments,
            socket: net::sender(target).map_err(failed)?,
        };
        if state.is_some_and(|state| state.on == 0) {
            govee.tell(&command("turn", json!({ "value": 1 })))?;
            thread::sleep(SETTLE);
        }
        if govee.has_segments() {
            govee.tell(&streaming(true))?;
            thread::sleep(SETTLE);
        }
        Ok(govee)
    }

    fn has_segments(&self) -> bool {
        self.segments > 1
    }

    fn tell(&self, message: &Value) -> Result<(), Error> {
        net::stream(&self.socket, message.to_string().as_bytes()).map_err(failed)
    }
}

impl Driver for Govee {
    fn send(&mut self, zones: &[Rgb]) -> Result<(), Error> {
        let leds = Grid::new(self.segments.into(), None).expand(zones);
        if self.has_segments() {
            self.tell(&segments(&leds))
        } else {
            let Rgb(r, g, b) = leds[0];
            self.tell(&colour(Colour { r, g, b }, 0))
        }
    }

    /// Po zaniku zasilania lampa zapomina o trybie odcinków, a powtarzanie go
    /// w trakcie potrafi ją przygasić. Dlatego tylko pytamy, czy odpowiada.
    fn check(&mut self) -> Result<(), Error> {
        if self.has_segments() {
            known_status(self.address)?;
        }
        Ok(())
    }

    fn release(&mut self) -> Result<(), Error> {
        let before = BEFORE.get(&self.id);
        for message in farewell(self.has_segments(), before.as_ref()) {
            self.tell(&message)?;
            thread::sleep(SETTLE);
        }
        BEFORE.forget(&self.id);
        Ok(())
    }
}

/// Po wyjściu z trybu odcinków lampa sama wraca do swojej sceny.
fn farewell(has_segments: bool, before: Option<&State>) -> Vec<Value> {
    let mut messages = Vec::new();
    if has_segments {
        messages.push(streaming(false));
    } else if let Some(state) = before {
        messages.push(colour(state.color, state.kelvin));
    }
    if before.is_some_and(|state| state.on == 0) {
        messages.push(command("turn", json!({ "value": 0 })));
    }
    messages
}

fn colour(Colour { r, g, b }: Colour, kelvin: u16) -> Value {
    let data = json!({ "color": { "r": r, "g": g, "b": b }, "colorTemInKelvin": kelvin });
    command("colorwc", data)
}

fn streaming(on: bool) -> Value {
    wrapped(0xb1, &[on.into()])
}

/// Kolor każdego odcinka. Pierwszy bajt wyłącza przejścia między nimi.
fn segments(leds: &[Rgb]) -> Value {
    let mut data = vec![0, leds.len() as u8];
    data.extend(leds.iter().flat_map(|Rgb(r, g, b)| [*r, *g, *b]));
    wrapped(0xb0, &data)
}

fn wrapped(code: u8, data: &[u8]) -> Value {
    let mut packet = vec![0xbb];
    packet.extend((data.len() as u16).to_be_bytes());
    packet.push(code);
    packet.extend(data);
    packet.push(packet.iter().fold(0, |sum, byte| sum ^ byte));
    command("razer", json!({ "pt": BASE64_STANDARD.encode(packet) }))
}

#[cfg(test)]
mod tests {
    use super::*;

    const HOME: IpAddr = IpAddr::V4(Ipv4Addr::LOCALHOST);

    fn state(text: &str) -> Option<State> {
        match read(text.as_bytes())? {
            Reply::Status(state) => Some(state),
            Reply::Scan { .. } => None,
        }
    }

    const STATUS: &str = r#"{"msg":{"cmd":"devStatus","data":{"onOff":1,"brightness":100,"color":{"r":255,"g":128,"b":0},"colorTemInKelvin":7200}}}"#;

    #[test]
    fn commands_match_the_guide() {
        let same = |message: Value, text: &str| {
            assert_eq!(message, serde_json::from_str::<Value>(text).unwrap());
        };
        same(
            scan(),
            r#"{"msg":{"cmd":"scan","data":{"account_topic":"reserve"}}}"#,
        );
        same(
            colour(
                Colour {
                    r: 0,
                    g: 50,
                    b: 255,
                },
                0,
            ),
            r#"{"msg":{"cmd":"colorwc","data":{"color":{"r":0,"g":50,"b":255},"colorTemInKelvin":0}}}"#,
        );
        // Te same teksty wysyłają LedFx i OpenRGB.
        same(
            streaming(true),
            r#"{"msg":{"cmd":"razer","data":{"pt":"uwABsQEK"}}}"#,
        );
        same(
            streaming(false),
            r#"{"msg":{"cmd":"razer","data":{"pt":"uwABsQAL"}}}"#,
        );
    }

    #[test]
    fn a_frame_carries_every_segment_and_a_checksum() {
        let message = segments(&[Rgb(1, 2, 3), Rgb(4, 5, 6)]);
        let text = message["msg"]["data"]["pt"].as_str().unwrap();
        let packet = BASE64_STANDARD.decode(text).unwrap();
        // Ostatni bajt to XOR wszystkich poprzednich.
        assert_eq!(packet, [0xbb, 0, 8, 0xb0, 0, 2, 1, 2, 3, 4, 5, 6, 6]);
    }

    #[test]
    fn a_found_lamp_is_known_by_its_number_and_the_sender_address() {
        let text = r#"{"msg":{"cmd":"scan","data":{"ip":"8.8.8.8","device":"1F:80:C5:32:32:36:72:4E","sku":"H618A","bleVersionHard":"3.01.01"}}}"#;
        let found = light(read(text.as_bytes()).unwrap(), HOME).unwrap();
        assert_eq!(found.id, "govee:1f80c5323236724e");
        assert_eq!(found.name, "Govee H618A");
        assert!(matches!(
            found.kind,
            Kind::Govee {
                address: HOME,
                segments: 1,
                ..
            }
        ));
    }

    #[test]
    fn malformed_replies_are_ignored() {
        for text in [
            "",
            "{",
            r#"{"msg":{}}"#,
            r#"{"msg":{"cmd":"scan","data":{}}}"#,
            r#"{"msg":{"cmd":"other","data":{}}}"#,
            r#"{"msg":{"cmd":"devStatus","data":{"onOff":1,"color":{"r":300,"g":0,"b":0},"colorTemInKelvin":0}}}"#,
        ] {
            assert!(read(text.as_bytes()).is_none(), "{text}");
        }
        for (device, sku) in [("", "H1"), ("../..", "H1"), ("1F:80:C5:32:32:36", "<b>")] {
            let reply = Reply::Scan {
                device: device.into(),
                sku: sku.into(),
            };
            assert!(light(reply, HOME).is_none());
        }
        assert!(light(read(STATUS.as_bytes()).unwrap(), HOME).is_none());
    }

    #[test]
    fn the_lamp_goes_back_to_its_colour_and_stays_off_if_it_was_off() {
        let mut before = state(STATUS).unwrap();
        let restored = colour(before.color, 7200);
        assert_eq!(
            farewell(false, Some(&before)),
            std::slice::from_ref(&restored)
        );
        assert_eq!(farewell(true, Some(&before)), [streaming(false)]);
        assert!(farewell(false, None).is_empty());
        before.on = 0;
        let off = command("turn", json!({ "value": 0 }));
        assert_eq!(farewell(false, Some(&before)), [restored, off]);
    }

    #[test]
    fn a_question_skips_unrelated_replies() {
        let lamp = UdpSocket::bind((HOME, 0)).unwrap();
        let ours = UdpSocket::bind((HOME, 0)).unwrap();
        let (target, back) = (lamp.local_addr().unwrap(), ours.local_addr().unwrap());
        lamp.set_read_timeout(Some(Duration::from_secs(5))).unwrap();
        let answering = thread::spawn(move || {
            let mut buffer = [0; 200];
            let size = lamp.recv(&mut buffer).unwrap();
            for text in ["nie json", r#"{"msg":{"cmd":"x"}}"#, STATUS] {
                lamp.send_to(text.as_bytes(), back).unwrap();
            }
            String::from_utf8(buffer[..size].to_vec()).unwrap()
        });
        let question = command("devStatus", json!({}));
        let answer = ask(&ours, target, &question, |reply| match reply {
            Reply::Status(state) => Some(state.kelvin),
            Reply::Scan { .. } => None,
        });
        assert_eq!(answer.unwrap(), 7200);
        assert_eq!(answering.join().unwrap(), question.to_string());
    }
}
