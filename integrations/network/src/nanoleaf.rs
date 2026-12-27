//! Nanoleaf Open API: opis paneli przez HTTP na porcie 16021, a kolory przez
//! UDP w trybie zewnętrznego sterowania.

use std::{
    collections::HashSet,
    io,
    net::{IpAddr, SocketAddr, UdpSocket},
};

use ngine_core::{config::Rgb, device::Error};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};

use crate::{
    config::{Kind, Light, tidy_name},
    failed,
    live::{Before, Driver, Rhythm},
    net::{self, Method},
    secret::Secret,
};

pub const SERVICE: &str = "_nanoleafapi._tcp.local";
/// Szybciej niż co 50 ms panele gubią klatki, a przejście między kolorami
/// trwa co najmniej 100 ms.
pub const RHYTHM: Rhythm = Rhythm::new(100, 1000);
const HTTP: u16 = 16021;
const STREAM: u16 = 60222;
const MOST_PANELS: usize = 500;
/// Starsze trójkątne panele znają tylko pierwszą wersję protokołu.
const FIRST_MODEL: &str = "NL22";
/// Części bez światła: moduł dźwięku, sterownik, złącza i zaślepki.
const DARK_PARTS: [u16; 5] = [1, 12, 16, 19, 20];
const STREAMING: &str = "*ExtControl*";

#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
struct Panel {
    id: u16,
    x: i32,
    y: i32,
}

/// Ułożenie paneli na ścianie, już obrócone tak jak w aplikacji.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Layout {
    /// Pierwsza wersja protokołu.
    old: bool,
    panels: Vec<Panel>,
}

impl Layout {
    pub fn is_valid(&self) -> bool {
        let ids: HashSet<_> = self.panels.iter().map(|panel| panel.id).collect();
        let fits = |panel: &Panel| !self.old || panel.id <= u8::MAX.into();
        (1..=if self.old { 255 } else { MOST_PANELS }).contains(&self.panels.len())
            && ids.len() == self.panels.len()
            && self.panels.iter().all(fits)
    }

    pub fn len(&self) -> usize {
        self.panels.len()
    }

    /// Środki paneli od 0 do 1. Nanoleaf liczy wysokość od dołu.
    pub fn spots(&self) -> Vec<(f32, f32)> {
        let place = |axis: fn(&Panel) -> i32| {
            let all = self.panels.iter().map(axis);
            let (low, high) = all.fold((i32::MAX, i32::MIN), |(low, high), at| {
                (low.min(at), high.max(at))
            });
            move |panel: &Panel| match high.saturating_sub(low) {
                0 => 0.5,
                size => axis(panel).saturating_sub(low) as f32 / size as f32,
            }
        };
        let (x, y) = (place(|panel| panel.x), place(|panel| panel.y));
        self.panels
            .iter()
            .map(|panel| (x(panel), 1. - y(panel)))
            .collect()
    }
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct Info {
    name: String,
    serial_no: String,
    model: String,
    state: State,
    effects: Effects,
    panel_layout: Option<PanelLayout>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct State {
    on: Number<bool>,
    hue: Option<Number<u16>>,
    sat: Option<Number<u16>>,
    ct: Option<Number<u16>>,
    color_mode: Option<String>,
}

#[derive(Deserialize)]
struct Number<T> {
    value: T,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct Effects {
    select: String,
    #[serde(default)]
    effects_list: Vec<String>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct PanelLayout {
    global_orientation: Option<Number<i32>>,
    layout: Positions,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct Positions {
    position_data: Vec<Position>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct Position {
    panel_id: u16,
    x: i32,
    y: i32,
    shape_type: Option<u16>,
}

impl Info {
    fn layout(&self) -> Option<Layout> {
        let found = self.panel_layout.as_ref()?;
        let turn = found.global_orientation.as_ref().map_or(0, |at| at.value);
        let (sin, cos) = (-(turn as f64)).to_radians().sin_cos();
        let panels = found.layout.position_data.iter();
        let layout = Layout {
            old: self.model == FIRST_MODEL,
            panels: panels
                .filter(|panel| {
                    panel
                        .shape_type
                        .is_none_or(|kind| !DARK_PARTS.contains(&kind))
                })
                .map(|panel| {
                    let (x, y) = (f64::from(panel.x), f64::from(panel.y));
                    Panel {
                        id: panel.panel_id,
                        x: (x * cos - y * sin).round() as i32,
                        y: (x * sin + y * cos).round() as i32,
                    }
                })
                .collect(),
        };
        layout.is_valid().then_some(layout)
    }

    /// Co świeciło przed przejęciem. Efektów tymczasowych nie da się wybrać
    /// ponownie, więc zamiast nich wraca pierwszy z listy.
    fn before(&self) -> Previous {
        let listed = |name: &&String| self.effects.effects_list.contains(name);
        let number = |of: &Option<Number<u16>>| of.as_ref().map(|number| number.value);
        let state = &self.state;
        let look = if let Some(name) = Some(&self.effects.select).filter(listed) {
            Some(json!({ "select": name }))
        } else {
            match (
                state.color_mode.as_deref(),
                number(&state.hue),
                number(&state.sat),
            ) {
                (Some("hs"), Some(hue), Some(sat)) => {
                    Some(json!({ "hue": { "value": hue }, "sat": { "value": sat } }))
                }
                (Some("ct"), ..) => {
                    number(&state.ct).map(|kelvin| json!({ "ct": { "value": kelvin } }))
                }
                _ => None,
            }
        };
        let first = || self.effects.effects_list.first();
        Previous {
            on: state.on.value,
            look: look.or_else(|| first().map(|name| json!({ "select": name }))),
        }
    }
}

/// Polecenie, które przywraca wygląd, i to, czy panele świeciły.
#[derive(Clone, Debug, PartialEq)]
struct Previous {
    on: bool,
    look: Option<Value>,
}

static BEFORE: Before<Previous> = Before::new();

/// Panele z kluczem. Klucz jest częścią ścieżki, więc nie trafia do błędów.
struct Api {
    host: SocketAddr,
    token: String,
}

impl Api {
    fn ask(&self, method: Method, path: &str, body: Option<&Value>) -> io::Result<net::Answer> {
        let path = format!("/api/v1/{}{path}", self.token);
        net::http(method, self.host, &path, body)?.accepted()
    }

    fn info(&self) -> io::Result<Info> {
        self.ask(Method::Get, "/", None)?.json()
    }

    fn put(&self, path: &str, body: &Value) -> io::Result<net::Answer> {
        self.ask(Method::Put, path, Some(body))
    }
}

pub fn host(address: IpAddr) -> SocketAddr {
    SocketAddr::new(address, HTTP)
}

/// Prosi o klucz. `PermissionDenied` oznacza, że nikt nie przytrzymał jeszcze
/// przycisku zasilania.
pub fn pair(host: SocketAddr) -> io::Result<Light> {
    #[derive(Deserialize)]
    struct Token {
        auth_token: String,
    }
    let answer = net::http(Method::Post, host, "/api/v1/new", None)?.accepted()?;
    let Token { auth_token } = answer.json()?;
    // Klucz stanie się częścią ścieżki, więc nie może jej zmienić.
    let is_plain = !auth_token.is_empty()
        && auth_token.len() <= 128
        && auth_token.bytes().all(|c| c.is_ascii_alphanumeric());
    if !is_plain {
        return Err(io::ErrorKind::InvalidData.into());
    }
    identify(host, &Secret::seal(&auth_token)?)
}

pub fn identify(host: SocketAddr, token: &Secret) -> io::Result<Light> {
    let api = Api {
        host,
        token: token.open()?,
    };
    light(host, token, &api.info()?).ok_or_else(|| io::ErrorKind::InvalidData.into())
}

fn light(host: SocketAddr, token: &Secret, info: &Info) -> Option<Light> {
    let serial: String = info
        .serial_no
        .chars()
        .filter(char::is_ascii_alphanumeric)
        .take(32)
        .collect();
    let name = tidy_name(&info.name, "Nanoleaf");
    (!serial.is_empty()).then_some(())?;
    Some(Light {
        id: format!("nanoleaf:{}", serial.to_lowercase()),
        kind: Kind::Nanoleaf {
            address: host,
            label: name.clone(),
            token: token.clone(),
            layout: info.layout()?,
        },
        name,
    })
}

pub struct Nanoleaf {
    id: String,
    api: Api,
    layout: Layout,
    socket: UdpSocket,
}

impl Nanoleaf {
    pub fn connect(
        id: &str,
        host: SocketAddr,
        token: &Secret,
        layout: &Layout,
    ) -> Result<Self, Error> {
        // Klucz z innego konta Windows nie da się odczytać i trzeba nowego.
        let token = token.open().map_err(|_| Error::NotPaired)?;
        Self::start(id, Api { host, token }, layout).map_err(failed)
    }

    fn start(id: &str, api: Api, layout: &Layout) -> io::Result<Self> {
        let info = api.info()?;
        // Po ponownym otwarciu panele nadal są w naszym trybie.
        if info.effects.select != STREAMING || BEFORE.get(id).is_none() {
            BEFORE.set(id, info.before());
        }
        let version = if layout.old { "v1" } else { "v2" };
        let write = json!({ "write": {
            "command": "display", "animType": "extControl", "extControlVersion": version,
        } });
        let answer = api.put("/effects", &write)?;
        let port = if layout.old {
            #[derive(Deserialize)]
            #[serde(rename_all = "camelCase")]
            struct Stream {
                stream_control_port: u16,
            }
            // Adres z odpowiedzi pomijamy: kolory idą tam, skąd przyszła.
            answer.json::<Stream>()?.stream_control_port
        } else {
            STREAM
        };
        if !info.state.on.value {
            api.put("/state", &json!({ "on": { "value": true } }))?;
        }
        Ok(Self {
            id: id.to_owned(),
            socket: net::sender(SocketAddr::new(api.host.ip(), port))?,
            api,
            layout: layout.clone(),
        })
    }

    fn restore(&self) -> io::Result<()> {
        let Some(before) = BEFORE.get(&self.id) else {
            return Ok(());
        };
        if let Some(look) = &before.look {
            let is_effect = look.get("select").is_some();
            self.api
                .put(if is_effect { "/effects" } else { "/state" }, look)?;
        }
        if !before.on {
            let off = json!({ "on": { "value": false } });
            self.api.put("/state", &off)?;
        }
        BEFORE.forget(&self.id);
        Ok(())
    }
}

impl Driver for Nanoleaf {
    fn send(&mut self, zones: &[Rgb]) -> Result<(), Error> {
        net::stream(&self.socket, &packet(&self.layout, zones)).map_err(failed)
    }

    /// Inny efekt niż nasz oznacza, że ktoś wybrał go w aplikacji.
    fn check(&mut self) -> Result<(), Error> {
        let answer = self.api.ask(Method::Get, "/effects/select", None);
        match answer.and_then(|answer| answer.json::<String>()) {
            Ok(effect) if effect == STREAMING => Ok(()),
            Ok(_) => {
                BEFORE.forget(&self.id);
                Err(Error::ChangedMeanwhile)
            }
            Err(error) => Err(failed(error)),
        }
    }

    fn release(&mut self) -> Result<(), Error> {
        match self.check() {
            Ok(()) => self.restore().map_err(failed),
            Err(Error::ChangedMeanwhile) => Ok(()),
            Err(error) => Err(error),
        }
    }
}

/// Kolor każdego panelu z najkrótszym przejściem, czyli 100 ms.
fn packet(layout: &Layout, zones: &[Rgb]) -> Vec<u8> {
    let dark = std::iter::repeat(&Rgb(0, 0, 0));
    let panels = layout.panels.iter().zip(zones.iter().chain(dark));
    if layout.old {
        let mut packet = vec![layout.panels.len() as u8];
        for (panel, Rgb(r, g, b)) in panels {
            // Numer, liczba klatek, kolor z pustą bielą i czas przejścia.
            packet.extend([panel.id as u8, 1, *r, *g, *b, 0, 1]);
        }
        return packet;
    }
    let mut packet = (layout.panels.len() as u16).to_be_bytes().to_vec();
    for (panel, Rgb(r, g, b)) in panels {
        packet.extend(panel.id.to_be_bytes());
        packet.extend([*r, *g, *b, 0, 0, 1]);
    }
    packet
}

#[cfg(test)]
pub mod tests {
    use super::*;
    use crate::net::fake;

    pub fn layout() -> Layout {
        info("Snow Flakes", 0).layout().unwrap()
    }

    fn describe(effect: &str, turn: i32) -> String {
        json!({
            "name": "Shapes 1A2B", "serialNo": "S20-1234", "model": "NL42",
            "state": {
                "on": { "value": true }, "colorMode": "effect",
                "hue": { "value": 120 }, "sat": { "value": 80 }, "ct": { "value": 4000 },
            },
            "effects": { "select": effect, "effectsList": ["Color Burst", "Snow Flakes"] },
            "panelLayout": {
                "globalOrientation": { "value": turn },
                "layout": { "numPanels": 4, "positionData": [
                    { "panelId": 0x0102, "x": 0, "y": 0, "o": 0, "shapeType": 7 },
                    { "panelId": 3, "x": 100, "y": 0, "o": 0, "shapeType": 7 },
                    { "panelId": 4, "x": 0, "y": 200, "o": 0, "shapeType": 7 },
                    { "panelId": 0, "x": -50, "y": 0, "o": 0, "shapeType": 12 },
                ] },
            },
        })
        .to_string()
    }

    fn info(effect: &str, turn: i32) -> Info {
        serde_json::from_str(&describe(effect, turn)).unwrap()
    }

    #[test]
    fn panels_keep_their_places_and_the_controller_does_not_shine() {
        // Panel wyżej na ścianie ma na rysunku mniejsze `y`.
        assert_eq!(layout().spots(), [(0., 1.), (1., 1.), (0., 0.)]);
        // Układ obrócony o ćwierć obrotu.
        let turned = info("", 90).layout().unwrap();
        assert_eq!(turned.spots(), [(0., 0.), (0., 1.), (1., 0.)]);
    }

    #[test]
    fn frames_have_the_layout_of_both_protocols() {
        let colours = [Rgb(255, 0, 9), Rgb(1, 2, 3)];
        assert_eq!(
            packet(&layout(), &colours),
            [
                0, 3, // liczba paneli
                1, 2, 255, 0, 9, 0, 0, 1, //
                0, 3, 1, 2, 3, 0, 0, 1, //
                0, 4, 0, 0, 0, 0, 0, 1,
            ]
        );
        let old = Layout {
            old: true,
            panels: vec![Panel { id: 77, x: 0, y: 0 }],
        };
        assert_eq!(packet(&old, &colours), [1, 77, 1, 255, 0, 9, 0, 1]);
    }

    #[test]
    fn unusable_layouts_are_refused() {
        let panel = |id| Panel { id, x: 0, y: 0 };
        let valid = |old, ids: &[u16]| {
            let panels = ids.iter().map(|id| panel(*id)).collect();
            Layout { old, panels }.is_valid()
        };
        assert!(valid(false, &[1, 300]));
        assert!(!valid(false, &[]));
        assert!(!valid(false, &[1, 1]));
        assert!(!valid(true, &[1, 300]));
        for text in ["", "{}", "[]", r#"{"name":"a"}"#] {
            assert!(serde_json::from_str::<Info>(text).is_err());
        }
        let extreme = Layout {
            old: false,
            panels: vec![
                Panel {
                    id: 1,
                    x: i32::MIN,
                    y: 0,
                },
                Panel {
                    id: 2,
                    x: i32::MAX,
                    y: 0,
                },
            ],
        };
        assert!(
            extreme
                .spots()
                .iter()
                .all(|(x, y)| x.is_finite() && *y == 0.5)
        );
    }

    #[test]
    fn the_previous_look_is_a_command_that_restores_it() {
        let look = |effect: &str, mode: &str| {
            let mut info = info(effect, 0);
            info.state.color_mode = Some(mode.into());
            info.before().look.unwrap()
        };
        assert_eq!(
            look("Snow Flakes", "effect"),
            json!({ "select": "Snow Flakes" })
        );
        assert_eq!(
            look("*Solid*", "hs"),
            json!({ "hue": { "value": 120 }, "sat": { "value": 80 } })
        );
        assert_eq!(look("*Solid*", "ct"), json!({ "ct": { "value": 4000 } }));
        assert_eq!(
            look("*Dynamic*", "effect"),
            json!({ "select": "Color Burst" })
        );
    }

    #[test]
    fn pairing_waits_for_the_button_and_hides_the_key() {
        let (host, server) = fake::server(vec![
            (403, String::new()),
            (200, r#"{"auth_token":"Klucz123"}"#.into()),
            (200, describe("Snow Flakes", 0)),
            (200, r#"{"auth_token":"../x"}"#.into()),
        ]);
        let waiting = pair(host).unwrap_err();
        assert_eq!(waiting.kind(), io::ErrorKind::PermissionDenied);
        let light = pair(host).unwrap();
        assert_eq!(light.id, "nanoleaf:s201234");
        assert!(!format!("{light:?}").contains("Klucz123"));
        assert!(pair(host).is_err());
        let requests = server.join().unwrap();
        assert_eq!(requests[2], "GET /api/v1/Klucz123/");
    }

    #[test]
    fn the_effect_comes_back_even_after_a_reconnection() {
        let ok = || (204, String::new());
        let (host, server) = fake::server(vec![
            (200, describe("Snow Flakes", 0)),
            ok(),
            // Drugie połączenie widzi już nasz tryb.
            (200, describe(STREAMING, 0)),
            ok(),
            (200, json!(STREAMING).to_string()),
            (200, json!(STREAMING).to_string()),
            ok(),
        ]);
        let api = || Api {
            host,
            token: "t".into(),
        };
        drop(Nanoleaf::start("test:efekt", api(), &layout()).unwrap());
        let mut panels = Nanoleaf::start("test:efekt", api(), &layout()).unwrap();
        panels.check().unwrap();
        panels.release().unwrap();
        let requests = server.join().unwrap();
        assert!(requests[1].starts_with("PUT /api/v1/t/effects "));
        assert!(requests[1].contains(r#""extControlVersion":"v2""#));
        assert_eq!(
            requests[6],
            r#"PUT /api/v1/t/effects {"select":"Snow Flakes"}"#
        );
    }

    #[test]
    fn immediate_release_does_not_replace_an_effect_selected_elsewhere() {
        let (host, server) = fake::server(vec![
            (200, describe("Snow Flakes", 0)),
            (204, String::new()),
            (200, json!("Color Burst").to_string()),
        ]);
        let api = Api {
            host,
            token: "t".into(),
        };
        let mut panels = Nanoleaf::start("test:release", api, &layout()).unwrap();
        panels.release().unwrap();
        let requests = server.join().unwrap();
        assert_eq!(requests[2], "GET /api/v1/t/effects/select");
    }

    #[test]
    fn an_effect_chosen_in_the_app_wins() {
        let (host, server) = fake::server(vec![
            (200, describe("Snow Flakes", 0)),
            (204, String::new()),
            (200, json!("Color Burst").to_string()),
        ]);
        let api = Api {
            host,
            token: "t".into(),
        };
        let mut panels = Nanoleaf::start("test:wybór", api, &layout()).unwrap();
        assert_eq!(panels.check(), Err(Error::ChangedMeanwhile));
        server.join().unwrap();
    }
}
