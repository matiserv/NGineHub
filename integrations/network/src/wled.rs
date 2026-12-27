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
    id: String,
    socket: UdpSocket,
    grid: Grid,
    frame: u8,
}

impl Wled {
    pub fn connect(id: &str, address: IpAddr, grid: Grid) -> Result<Self, Error> {
        Self::at(
            id,
            SocketAddr::new(address, HTTP),
            SocketAddr::new(address, DDP),
            grid,
        )
    }

    fn verify(id: &str, http: SocketAddr, grid: Grid) -> Result<(), Error> {
        let current = describe(http.ip(), http.port()).map_err(failed)?;
        if id != current.id {
            return Err(Error::OtherModel);
        }
        match current.kind {
            Kind::Wled { leds, matrix, .. } if Grid::new(leds, matrix) == grid => Ok(()),
            _ => Err(Error::UnexpectedReply),
        }
    }

    fn at(id: &str, http: SocketAddr, ddp: SocketAddr, grid: Grid) -> Result<Self, Error> {
        Self::verify(id, http, grid)?;
        Ok(Self {
            id: id.to_owned(),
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
        transmit(self.grid.colors(zones), self.frame, |packet| {
            net::stream(&self.socket, packet).map_err(failed)
        })
    }

    fn check(&mut self) -> Result<(), Error> {
        Self::verify(&self.id, self.http, self.grid)
    }

    fn release(&mut self) -> Result<(), Error> {
        self.check()?;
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
fn transmit(
    leds: impl Iterator<Item = Rgb>,
    frame: u8,
    mut send: impl FnMut(&[u8]) -> Result<(), Error>,
) -> Result<(), Error> {
    let mut buffer = [0u8; 10 + MOST_DATA];
    buffer[1] = frame;
    buffer[2] = 0x0b;
    buffer[3] = 1; // DDP display
    let mut offset = 0u32;
    let mut leds = leds.peekable();
    while leds.peek().is_some() {
        let mut bytes = 0;
        for Rgb(r, g, b) in leds.by_ref().take(MOST_DATA / 3) {
            buffer[10 + bytes..13 + bytes].copy_from_slice(&[r, g, b]);
            bytes += 3;
        }
        buffer[0] = 0x40 | u8::from(leds.peek().is_none());
        buffer[4..8].copy_from_slice(&offset.to_be_bytes());
        buffer[8..10].copy_from_slice(&(bytes as u16).to_be_bytes());
        send(&buffer[..10 + bytes])?;
        offset += bytes as u32;
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::net::fake;
    use std::time::Duration;

    const HOME: IpAddr = IpAddr::V4(std::net::Ipv4Addr::LOCALHOST);

    const ID: &str = "wled:aabbccddeeff";
    const INFO: &str = r#"{"leds":{"count":2},"name":"WLED","mac":"AABBCCDDEEFF"}"#;

    fn packets(leds: &[Rgb], frame: u8) -> Vec<Vec<u8>> {
        let mut result = Vec::new();
        transmit(leds.iter().copied(), frame, |packet| {
            result.push(packet.to_vec());
            Ok(())
        })
        .unwrap();
        result
    }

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
    fn large_wled_frames_do_not_allocate_per_packet() {
        let grid = Grid::new(MOST_LEDS, None);
        let zones = vec![Rgb(1, 2, 3); grid.shape().spots().len()];
        let mut packets = 0;
        let mut bytes = 0;
        let cost = crate::memory::measure(|| {
            for sequence in 1..=15 {
                transmit(grid.colors(&zones), sequence, |packet| {
                    std::hint::black_box(packet);
                    bytes += packet.len() - 10;
                    packets += 1;
                    Ok(())
                })
                .unwrap();
            }
        });
        assert_eq!(cost, (0, 0));
        assert_eq!(packets, 15 * 35);
        assert_eq!(bytes, 15 * 3 * MOST_LEDS as usize);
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
    fn a_reused_address_never_receives_the_previous_strips_commands() {
        let other = INFO.replace("AABBCCDDEEFF", "112233445566");
        let (http, server) =
            fake::server(vec![(200, other.clone()), (200, INFO.into()), (200, other)]);
        let strip = UdpSocket::bind("127.0.0.1:0").unwrap();
        strip.set_nonblocking(true).unwrap();
        let open = || Wled::at(ID, http, strip.local_addr().unwrap(), Grid::new(2, None));
        assert_eq!(open().err(), Some(Error::OtherModel));
        let mut wled = open().unwrap();
        assert_eq!(wled.release(), Err(Error::OtherModel));
        assert_eq!(
            strip.recv(&mut [0; 16]).unwrap_err().kind(),
            io::ErrorKind::WouldBlock
        );
        assert_eq!(server.join().unwrap(), ["GET /json/info"; 3]);
    }

    #[test]
    fn the_strip_gets_frames_and_then_its_own_effect_back() {
        let (http, server) = fake::server(vec![
            (200, INFO.into()),
            (200, INFO.into()),
            (200, "{}".into()),
        ]);
        let strip = UdpSocket::bind("127.0.0.1:0").unwrap();
        strip
            .set_read_timeout(Some(Duration::from_secs(5)))
            .unwrap();
        let grid = Grid::new(2, None);
        let mut wled = Wled::at(ID, http, strip.local_addr().unwrap(), grid).unwrap();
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
            [
                "GET /json/info",
                "GET /json/info",
                r#"POST /json/state {"live":false}"#
            ]
        );
    }
}
