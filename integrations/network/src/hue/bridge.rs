//! Polecenia mostka: CLIP API 2 oraz parowanie, które nadal jest w wersji 1.

use std::io;
use std::net::SocketAddr;

use ngine_core::lights::{Shape, Spot};
use serde::Deserialize;
use serde_json::{Value, json};

use super::https::{Client, Reply};
use super::{Area, Credentials, PairError};

const AREAS: &str = "/clip/v2/resource/entertainment_configuration";
pub const HTTPS: u16 = 443;
const STREAM: u16 = 2100;
/// Odpowiedź „nie wciśnięto przycisku na mostku”.
const BUTTON: i64 = 101;

#[derive(Clone, Copy, Debug, Default, PartialEq, Deserialize)]
#[serde(default)]
struct Position {
    x: f32,
    y: f32,
    z: f32,
}

#[derive(Debug, Deserialize)]
struct Channel {
    channel_id: u8,
    #[serde(default)]
    position: Position,
}

#[derive(Debug, Deserialize)]
struct Metadata {
    name: String,
}

#[derive(Debug, Deserialize)]
struct Streamer {
    rid: String,
}

#[derive(Debug, Deserialize)]
pub struct Configuration {
    id: String,
    metadata: Metadata,
    status: String,
    #[serde(default)]
    channels: Vec<Channel>,
    active_streamer: Option<Streamer>,
}

/// Kto teraz świeci strefą.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Holder {
    Nobody,
    Us,
    Other,
}

impl Configuration {
    pub fn holder(&self, application: &str) -> Holder {
        match &self.active_streamer {
            _ if self.status != "active" => Holder::Nobody,
            Some(streamer) if streamer.rid == application => Holder::Us,
            _ => Holder::Other,
        }
    }

    pub fn channels(&self) -> Vec<u8> {
        self.channels.iter().map(|one| one.channel_id).collect()
    }

    /// Pokój jest trójwymiarowy, a mapa płaska. Lampy na jednej wysokości
    /// widzimy z góry (przód pokoju na górze), a ustawione jedna nad drugą,
    /// na przykład wokół ekranu, od przodu.
    pub fn shape(&self) -> Shape {
        let spread = |axis: fn(&Position) -> f32| {
            let values = || self.channels.iter().map(|one| axis(&one.position));
            values().fold(f32::MIN, f32::max) - values().fold(f32::MAX, f32::min)
        };
        let from_front = spread(|at| at.z) > spread(|at| at.y);
        let place = |value: f32| (value.clamp(-1., 1.) + 1.) / 2.;
        Shape::zones(self.channels.iter().map(|one| {
            let up = if from_front {
                one.position.z
            } else {
                one.position.y
            };
            Spot::new(place(one.position.x), place(-up))
        }))
    }
}

impl From<Configuration> for Area {
    fn from(from: Configuration) -> Self {
        Self {
            channels: from.channels.len(),
            name: from.metadata.name,
            id: from.id,
        }
    }
}

#[derive(Deserialize)]
struct Resources {
    data: Vec<Configuration>,
}

#[derive(Clone, Copy)]
pub enum Action {
    Start,
    Stop,
}

pub struct Bridge {
    client: Client,
    key: String,
    /// Klucz strumienia.
    pub secret: [u8; 16],
    pub stream: SocketAddr,
}

impl Bridge {
    pub fn new(credentials: &Credentials) -> io::Result<Self> {
        let at = |port| SocketAddr::new(credentials.address, port);
        Self::at(at(HTTPS), at(STREAM), credentials)
    }

    pub fn at(api: SocketAddr, stream: SocketAddr, credentials: &Credentials) -> io::Result<Self> {
        Ok(Self {
            client: Client::new(api, Some(credentials.certificate.clone()))?,
            key: credentials.key.clone(),
            secret: secret(&credentials.secret).ok_or(io::ErrorKind::InvalidData)?,
            stream,
        })
    }

    fn call(&self, method: &str, path: &str, body: Option<&Value>) -> io::Result<Reply> {
        let reply = self.client.request(method, path, Some(&self.key), body)?;
        match reply.status {
            200..=299 => Ok(reply),
            401 | 403 => Err(io::ErrorKind::PermissionDenied.into()),
            404 => Err(io::ErrorKind::NotFound.into()),
            status => Err(io::Error::other(format!("HTTP {status}"))),
        }
    }

    /// Numer programu. Mostek podaje go tylko w nagłówku, a potem używa jako
    /// nazwy klucza strumienia i właściciela strefy.
    pub fn application(&self) -> io::Result<String> {
        let reply = self.call("GET", "/auth/v1", None)?;
        let id = reply.header("hue-application-id").unwrap_or_default();
        if id.is_empty() {
            return Err(io::ErrorKind::InvalidData.into());
        }
        Ok(id.to_owned())
    }

    pub fn configurations(&self) -> io::Result<Vec<Configuration>> {
        let list: Resources = self.call("GET", AREAS, None)?.json()?;
        Ok(list.data)
    }

    pub fn configuration(&self, area: &str) -> io::Result<Configuration> {
        let reply = self.call("GET", &path(area)?, None)?;
        let list: Resources = reply.json()?;
        let mut found = list.data.into_iter().filter(|one| one.id == area);
        found.next().ok_or_else(|| io::ErrorKind::NotFound.into())
    }

    pub fn switch(&self, area: &str, action: Action) -> io::Result<()> {
        let action = match action {
            Action::Start => "start",
            Action::Stop => "stop",
        };
        let body = json!({ "action": action });
        self.call("PUT", &path(area)?, Some(&body)).map(drop)
    }
}

/// Numer trafia do adresu i do każdej ramki, gdzie ma stałe 36 znaków.
fn path(area: &str) -> io::Result<String> {
    let is_id = area.len() == 36
        && area.bytes().enumerate().all(|(n, byte)| match n {
            8 | 13 | 18 | 23 => byte == b'-',
            _ => byte.is_ascii_hexdigit(),
        });
    if is_id {
        Ok(format!("{AREAS}/{area}"))
    } else {
        Err(io::ErrorKind::InvalidInput.into())
    }
}

fn secret(hex: &str) -> Option<[u8; 16]> {
    if hex.len() != 32 || !hex.bytes().all(|byte| byte.is_ascii_hexdigit()) {
        return None;
    }
    Some(u128::from_str_radix(hex, 16).ok()?.to_be_bytes())
}

/// Zwraca klucz programu, klucz strumienia i odcisk certyfikatu. Wszystkie
/// pochodzą z tego samego połączenia.
pub fn pair(address: SocketAddr) -> Result<(String, String, String), PairError> {
    let unreachable = |_| PairError::Unreachable;
    let client = Client::new(address, None).map_err(unreachable)?;
    let body = json!({ "devicetype": "nginehub#windows", "generateclientkey": true });
    let reply = client
        .request("POST", "/api", None, Some(&body))
        .map_err(unreachable)?;
    let (key, secret) = keys(&reply.json().map_err(|_| PairError::Refused)?)?;
    let certificate = client.certificate().ok_or(PairError::Refused)?;
    Ok((key, secret, certificate))
}

fn keys(reply: &Value) -> Result<(String, String), PairError> {
    let reply = &reply[0];
    if reply["error"]["type"].as_i64() == Some(BUTTON) {
        return Err(PairError::PressButton);
    }
    let text = |name: &str| reply["success"][name].as_str().map(str::to_owned);
    match (text("username"), text("clientkey")) {
        (Some(key), Some(hex)) if !key.is_empty() && secret(&hex).is_some() => Ok((key, hex)),
        _ => Err(PairError::Refused),
    }
}

#[cfg(test)]
mod tests {
    use super::super::fake::{AREA, configuration};
    use super::*;

    fn parsed(value: Value) -> Configuration {
        serde_json::from_value(value).unwrap()
    }

    #[test]
    fn an_area_seen_from_above_has_the_front_of_the_room_at_the_top() {
        let area = parsed(configuration("inactive", None));
        assert_eq!(area.channels(), [0, 3]);
        let shape = area.shape();
        let at: Vec<_> = shape.spots().iter().map(|spot| (spot.x, spot.y)).collect();
        assert_eq!(at.len(), 2);
        assert!((at[0].0, at[1]) == (0., (0.75, 1.)) && (at[0].1 - 0.1).abs() < 1e-6);
        let Area { id, name, channels } = area.into();
        assert_eq!((&*id, &*name, channels), (AREA, "Biurko", 2));
    }

    #[test]
    fn lights_one_above_another_are_seen_from_the_front() {
        let mut value = configuration("inactive", None);
        value["channels"][0]["position"] = json!({ "x": 0, "y": 1, "z": 1 });
        value["channels"][1]["position"] = json!({ "x": 0, "y": 1, "z": -9 });
        let shape = parsed(value).shape();
        let at: Vec<_> = shape.spots().iter().map(|spot| (spot.x, spot.y)).collect();
        assert_eq!(at, [(0.5, 0.), (0.5, 1.)]);
    }

    #[test]
    fn the_holder_is_told_apart_by_the_application_number() {
        let holder = |status, streamer| parsed(configuration(status, streamer)).holder("me");
        assert_eq!(holder("inactive", None), Holder::Nobody);
        assert_eq!(holder("active", Some("me")), Holder::Us);
        assert_eq!(holder("active", Some("sync")), Holder::Other);
        assert_eq!(holder("active", None), Holder::Other);
    }

    #[test]
    fn pairing_replies_are_told_apart() {
        let hex = "0123456789ABCDEF0123456789abcdef";
        let good = json!([{ "success": { "username": "abc", "clientkey": hex } }]);
        assert_eq!(keys(&good).unwrap(), ("abc".into(), hex.into()));
        let button = json!([{ "error": { "type": 101, "description": "link button" } }]);
        assert_eq!(keys(&button).unwrap_err(), PairError::PressButton);
        for bad in [
            json!([]),
            json!({}),
            json!([{ "error": { "type": 7 } }]),
            json!([{ "success": { "username": "abc" } }]),
            json!([{ "success": { "username": "abc", "clientkey": "+123456789abcdef0123456789abcdef" } }]),
        ] {
            assert_eq!(keys(&bad).unwrap_err(), PairError::Refused);
        }
        assert_eq!(secret(hex).unwrap()[..3], [0x01, 0x23, 0x45]);
    }

    #[test]
    fn only_an_area_number_enters_the_address() {
        assert!(path(AREA).is_ok());
        for bad in ["", "1", "../../../../../../../../../../api/conf"] {
            assert!(path(bad).is_err());
        }
    }
}
