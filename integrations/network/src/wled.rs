//! WLED: opis paska przez HTTP, a kolory przez DDP na porcie 4048.

use std::{
    io,
    net::{IpAddr, SocketAddr, UdpSocket},
};

use ngine_core::{config::Rgb, device::Error, pacing};
use serde::Deserialize;
use serde_json::json;

use crate::{
    config::{Kind, Light, MOST_LEDS, tidy_name},
    failed,
    grid::Grid,
    live::{Driver, Rhythm},
    net::{self, Method},
};

pub const SERVICE: &str = "_wled._tcp.local";
/// Dioda WS281x przyjmuje 24 bity po 1,25 µs, a całe wyjście odświeża się po
/// kolei.
const LED_NANOS: u64 = 30_000;
const HTTP: u16 = 80;
const DDP: u16 = 4048;
/// Tyle bajtów mieści jeden pakiet, czyli 480 diod RGB.
const MOST_DATA: usize = 1440;

#[derive(Deserialize)]
struct Info {
    name: String,
    mac: String,
    leds: Leds,
}

#[derive(Deserialize)]
struct Leds {
    count: u32,
    matrix: Option<Matrix>,
}

#[derive(Deserialize)]
struct Matrix {
    w: u16,
    h: u16,
}

/// WLED sam rysuje domyślnie 42 razy na sekundę, więc częściej wysyłamy tylko
/// na życzenie. Przy długim pasku nie nadążą same diody. Liczby wyjść nie
/// znamy, dlatego nie schodzimy poniżej 30 klatek. Program bez klatek przez
/// 2,5 sekundy traci światła.
pub fn rhythm(leds: u32) -> Rhythm {
    let refresh = u64::from(leds) * LED_NANOS / 1_000_000;
    Rhythm::new(refresh.clamp(24, 33), 800).up_to(pacing::FASTEST)
}

pub fn identify(address: IpAddr) -> io::Result<Light> {
    describe(address, HTTP)
}

fn describe(address: IpAddr, port: u16) -> io::Result<Light> {
    let host = SocketAddr::new(address, port);
    let answer = net::http(Method::Get, host, "/json/info", None)?.accepted()?;
    light(address, answer.json()?).ok_or_else(|| io::ErrorKind::InvalidData.into())
}

fn light(address: IpAddr, info: Info) -> Option<Light> {
    let mac = info.mac.to_lowercase();
    let is_mac = mac.len() == 12 && mac.bytes().all(|c| c.is_ascii_hexdigit());
    if !is_mac || !(1..=MOST_LEDS).contains(&info.leds.count) {
        return None;
    }
    let leds = info.leds.count;
    let matrix = info.leds.matrix.map(|matrix| (matrix.w, matrix.h));
    Some(Light {
        id: format!("wled:{mac}"),
        name: tidy_name(&info.name, "WLED"),
        kind: Kind::Wled {
            address,
            leds,
            matrix: Grid::new(leds, matrix).matrix,
        },
    })
}

pub struct Wled {
    http: SocketAddr,
    socket: UdpSocket,
    grid: Grid,
    frame: u8,
}

impl Wled {
    pub fn connect(address: IpAddr, grid: Grid) -> Result<Self, Error> {
        Self::at(
            SocketAddr::new(address, HTTP),
            SocketAddr::new(address, DDP),
            grid,
        )
    }

    fn at(http: SocketAddr, ddp: SocketAddr, grid: Grid) -> Result<Self, Error> {
        // UDP nie powie, że paska nie ma w sieci.
        net::http(Method::Get, http, "/json/info", None)
            .and_then(net::Answer::accepted)
            .map_err(failed)?;
        Ok(Self {
            http,
            socket: net::sender(ddp).map_err(failed)?,
            grid,
            frame: 0,
        })
    }
}

impl Driver for Wled {
    fn send(&mut self, zones: &[Rgb]) -> Result<(), Error> {
        self.frame = self.frame % 15 + 1;
        for packet in packets(&self.grid.expand(zones), self.frame) {
            net::stream(&self.socket, &packet).map_err(failed)?;
        }
        Ok(())
    }

    fn release(&mut self) -> Result<(), Error> {
        let body = json!({ "live": false });
        net::http(Method::Post, self.http, "/json/state", Some(&body))
            .and_then(net::Answer::accepted)
            .map(drop)
            .map_err(failed)
    }
}

/// Pakiety jednej klatki. Ostatni ma znacznik „pokaż teraz”. Wszystkie mają
/// ten sam numer, bo WLED odrzuca klatki z numerami dalszymi niż o 10.
///
/// Diody RGBW też dostają RGB. Biel liczy WLED według ustawienia paska, a
/// gotowa wartość od nas zmieniłaby odcień.
fn packets(leds: &[Rgb], frame: u8) -> Vec<Vec<u8>> {
    let bytes: Vec<u8> = leds.iter().flat_map(|Rgb(r, g, b)| [*r, *g, *b]).collect();
    let last = bytes.len().div_ceil(MOST_DATA).saturating_sub(1);
    bytes
        .chunks(MOST_DATA)
        .enumerate()
        .map(|(n, data)| {
            let flags = 0x40 | u8::from(n == last);
            let mut packet = vec![flags, frame, 0x0b, 1];
            packet.extend(((n * MOST_DATA) as u32).to_be_bytes());
            packet.extend((data.len() as u16).to_be_bytes());
            packet.extend(data);
            packet
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::net::fake;
    use std::time::Duration;

    const HOME: IpAddr = IpAddr::V4(std::net::Ipv4Addr::LOCALHOST);

    fn parse(text: &str) -> Option<Light> {
        light(HOME, serde_json::from_str(text).ok()?)
    }

    #[test]
    fn a_long_strip_gets_fewer_frames_and_faster_ones_are_only_a_choice() {
        let usual = |leds| rhythm(leds).frame.as_millis();
        assert_eq!([1, 800, 1000, 16_384].map(usual), [24, 24, 30, 33]);
        assert_eq!(rhythm(1).shortest, pacing::FASTEST);
    }

    #[test]
    fn a_short_strip_fits_one_packet() {
        let packets = packets(&[Rgb(255, 0, 1), Rgb(2, 3, 4)], 1);
        let expected = [
            0x41, 1, 0x0b, 1, 0, 0, 0, 0, 0, 6, // nagłówek
            255, 0, 1, 2, 3, 4,
        ];
        assert_eq!(packets, [expected]);
    }

    #[test]
    fn a_long_strip_shows_only_after_the_last_packet() {
        let packets = packets(&vec![Rgb(1, 2, 3); 1000], 15);
        let heads: Vec<_> = packets.iter().map(|packet| &packet[..10]).collect();
        assert_eq!(
            heads,
            [
                [0x40, 15, 0x0b, 1, 0, 0, 0, 0, 0x05, 0xa0],
                [0x40, 15, 0x0b, 1, 0, 0, 0x05, 0xa0, 0x05, 0xa0],
                [0x41, 15, 0x0b, 1, 0, 0, 0x0b, 0x40, 0x00, 0x78],
            ]
        );
        assert_eq!(packets[2].len(), 10 + 40 * 3);
    }

    #[test]
    fn the_description_gives_the_identity_and_the_layout() {
        let strip = parse(
            r#"{"ver":"0.15.0","leds":{"count":600,"rgbw":true},"name":"Pasek","mac":"AABBCCDDEEFF"}"#,
        )
        .unwrap();
        assert_eq!((&*strip.id, &*strip.name), ("wled:aabbccddeeff", "Pasek"));
        let matrix = parse(
            r#"{"leds":{"count":256,"matrix":{"w":16,"h":16}},"name":"","mac":"aabbccddeeff"}"#,
        )
        .unwrap();
        assert_eq!(matrix.name, "WLED");
        assert!(matches!(
            matrix.kind,
            Kind::Wled {
                matrix: Some((16, 16)),
                leds: 256,
                ..
            }
        ));
    }

    #[test]
    fn other_devices_are_not_wled() {
        for text in [
            "",
            "[]",
            "{}",
            r#"{"leds":{"count":0},"name":"a","mac":"aabbccddeeff"}"#,
            r#"{"leds":{"count":99999999},"name":"a","mac":"aabbccddeeff"}"#,
            r#"{"leds":{"count":5},"name":"a","mac":"../../../../x"}"#,
            r#"{"leds":{"count":-1},"name":"a","mac":"aabbccddeeff"}"#,
        ] {
            assert!(parse(text).is_none(), "{text}");
        }
    }

    #[test]
    fn the_strip_gets_frames_and_then_its_own_effect_back() {
        let (http, server) = fake::server(vec![(200, "{}".into()), (200, "{}".into())]);
        let strip = UdpSocket::bind("127.0.0.1:0").unwrap();
        strip
            .set_read_timeout(Some(Duration::from_secs(5)))
            .unwrap();
        let grid = Grid::new(2, None);
        let mut wled = Wled::at(http, strip.local_addr().unwrap(), grid).unwrap();
        let mut buffer = [0; 64];
        for number in [1, 2] {
            wled.send(&[Rgb(9, 8, 7), Rgb(0, 0, 0)]).unwrap();
            let size = strip.recv(&mut buffer).unwrap();
            assert_eq!((size, buffer[1]), (16, number));
        }
        wled.release().unwrap();
        let requests = server.join().unwrap();
        assert_eq!(
            requests,
            ["GET /json/info", r#"POST /json/state {"live":false}"#]
        );
    }
}
