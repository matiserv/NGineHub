//! E1.31 (sACN): kolory jako kanały DMX. Sterownik nie odpowiada, więc układ
//! podaje użytkownik.

use std::{
    io,
    net::{IpAddr, Ipv4Addr, SocketAddr, UdpSocket},
};

use ngine_core::{config::Rgb, device::Error};
use serde::{Deserialize, Serialize};

use crate::{
    failed,
    grid::Grid,
    live::{Driver, Rhythm},
    net,
};

/// Norma każe powtarzać nieruchomą klatkę co 800–1000 ms.
pub const RHYTHM: Rhythm = Rhythm::new(33, 800);
const PORT: u16 = 5568;
const SLOTS: u16 = 512;
const LAST_UNIVERSE: u16 = 63_999;
pub const HIGHEST_PRIORITY: u8 = 200;
pub const MOST_LEDS: u32 = 4096;
/// Tyle razy norma każe powiedzieć, że nadawca kończy.
const GOODBYES: usize = 3;

/// Kolejność kolorów w kanałach.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "UPPERCASE")]
pub enum Order {
    #[default]
    Rgb,
    Rbg,
    Grb,
    Gbr,
    Brg,
    Bgr,
}

impl Order {
    pub const ALL: [(Self, &'static str); 6] = [
        (Self::Rgb, "RGB"),
        (Self::Rbg, "RBG"),
        (Self::Grb, "GRB"),
        (Self::Gbr, "GBR"),
        (Self::Brg, "BRG"),
        (Self::Bgr, "BGR"),
    ];

    fn arrange(self, Rgb(r, g, b): Rgb) -> [u8; 3] {
        match self {
            Self::Rgb => [r, g, b],
            Self::Rbg => [r, b, g],
            Self::Grb => [g, r, b],
            Self::Gbr => [g, b, r],
            Self::Brg => [b, r, g],
            Self::Bgr => [b, g, r],
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Setup {
    /// Bez adresu pakiety idą do grup, po jednej na wszechświat.
    pub address: Option<IpAddr>,
    pub universe: u16,
    /// Pierwszy kanał, liczony od 1. Następne wszechświaty zaczynają się od 1.
    pub channel: u16,
    pub leds: u32,
    pub order: Order,
    pub priority: u8,
}

/// Które pole formularza trzeba poprawić.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Wrong {
    Universe,
    Channel,
    Leds,
    Priority,
}

impl Setup {
    pub fn check(&self) -> Result<(), Wrong> {
        if !(1..=LAST_UNIVERSE).contains(&self.universe) {
            return Err(Wrong::Universe);
        }
        // Dioda nie dzieli się między wszechświaty.
        if !(1..=SLOTS - 2).contains(&self.channel) {
            return Err(Wrong::Channel);
        }
        if !(1..=MOST_LEDS).contains(&self.leds) {
            return Err(Wrong::Leds);
        }
        if self.priority > HIGHEST_PRIORITY {
            return Err(Wrong::Priority);
        }
        let last = usize::from(self.universe) + self.parts().len() - 1;
        if last > LAST_UNIVERSE.into() {
            return Err(Wrong::Universe);
        }
        Ok(())
    }

    /// Dwie lampy nie mogą nadawać na te same kanały, więc to one są kluczem.
    pub fn id(&self) -> String {
        let place = self
            .address
            .map_or("multicast".into(), |address| address.to_string());
        format!("e131:{place}:{}:{}", self.universe, self.channel)
    }

    /// Ile diod trafia do kolejnych wszechświatów.
    fn parts(&self) -> Vec<usize> {
        let mut left = self.leds as usize;
        let mut room = usize::from((SLOTS + 1).saturating_sub(self.channel)) / 3;
        let mut parts = Vec::new();
        while left > 0 && room > 0 {
            parts.push(left.min(room));
            left -= left.min(room);
            room = usize::from(SLOTS) / 3;
        }
        parts
    }
}

pub struct Sacn {
    setup: Setup,
    sender: [u8; 16],
    /// Przy nadawaniu do grup po jednym gnieździe na kartę sieciową.
    sockets: Vec<UdpSocket>,
    port: u16,
    sequence: u8,
    slots: Vec<[u8; SLOTS as usize]>,
}

impl Sacn {
    pub fn connect(setup: &Setup, sender: [u8; 16]) -> Result<Self, Error> {
        let sockets = match setup.address {
            Some(address) => vec![net::sender(SocketAddr::new(address, PORT)).map_err(failed)?],
            None => net::own_addresses()
                .into_iter()
                .filter(|card| net::is_local((*card).into()))
                .filter_map(|card| {
                    let socket = net::multicast(card, 0).ok()?;
                    socket.set_nonblocking(true).ok()?;
                    Some(socket)
                })
                .collect(),
        };
        Self::over(setup, sender, sockets, PORT)
    }

    fn over(
        setup: &Setup,
        sender: [u8; 16],
        sockets: Vec<UdpSocket>,
        port: u16,
    ) -> Result<Self, Error> {
        if sockets.is_empty() || setup.check().is_err() {
            return Err(Error::Unavailable);
        }
        Ok(Self {
            slots: vec![[0; SLOTS as usize]; setup.parts().len()],
            setup: setup.clone(),
            sender,
            sockets,
            port,
            sequence: 0,
        })
    }

    fn transmit(&mut self, is_last: bool) -> Result<(), Error> {
        // Każdy wszechświat ma własną numerację. Wszystkie rosną razem.
        self.sequence = self.sequence.wrapping_add(1);
        let mut result = Err(Error::Unavailable);
        for (n, slots) in self.slots.iter().enumerate() {
            let universe = self.setup.universe + n as u16;
            let packet = packet(
                &Header {
                    sender: self.sender,
                    universe,
                    priority: self.setup.priority,
                    sequence: self.sequence,
                    is_last,
                },
                slots,
            );
            for socket in &self.sockets {
                let sent = if self.setup.address.is_some() {
                    net::stream(socket, &packet)
                } else {
                    socket
                        .send_to(&packet, (group(universe), self.port))
                        .map(drop)
                };
                // Wystarczy jedna karta, bo pozostałe bywają odłączone.
                result = result.or(sent.map_err(failed));
            }
        }
        result
    }
}

impl Driver for Sacn {
    fn send(&mut self, zones: &[Rgb]) -> Result<(), Error> {
        let leds = Grid::new(self.setup.leds, None).expand(zones);
        let mut leds = leds.into_iter();
        let mut first = usize::from(self.setup.channel) - 1;
        for (slots, count) in self.slots.iter_mut().zip(self.setup.parts()) {
            for (place, led) in slots[first..]
                .as_chunks_mut::<3>()
                .0
                .iter_mut()
                .zip(leds.by_ref().take(count))
            {
                *place = self.setup.order.arrange(led);
            }
            first = 0;
        }
        self.transmit(false)
    }

    fn release(&mut self) -> Result<(), Error> {
        (0..GOODBYES).try_for_each(|_| self.transmit(true))
    }
}

struct Header {
    sender: [u8; 16],
    universe: u16,
    priority: u8,
    sequence: u8,
    /// Znacznik końca nadawania.
    is_last: bool,
}

fn group(universe: u16) -> Ipv4Addr {
    let [high, low] = universe.to_be_bytes();
    Ipv4Addr::new(239, 255, high, low)
}

fn packet(header: &Header, slots: &[u8; SLOTS as usize]) -> Vec<u8> {
    // Długość każdej warstwy liczy się od jej początku do końca pakietu.
    let length = |start: u16| (0x7000 | (126 + SLOTS - start)).to_be_bytes();
    let mut packet = Vec::with_capacity(126 + slots.len());
    packet.extend([0x00, 0x10, 0x00, 0x00]);
    packet.extend(b"ASC-E1.17\0\0\0");
    packet.extend(length(16));
    packet.extend(4u32.to_be_bytes());
    packet.extend(header.sender);
    packet.extend(length(38));
    packet.extend(2u32.to_be_bytes());
    let mut name = [0; 64];
    name[..8].copy_from_slice(b"NGineHub");
    packet.extend(name);
    packet.extend([header.priority, 0, 0, header.sequence]);
    packet.push(if header.is_last { 0x40 } else { 0 });
    packet.extend(header.universe.to_be_bytes());
    packet.extend(length(115));
    packet.extend([0x02, 0xa1, 0x00, 0x00, 0x00, 0x01]);
    packet.extend((SLOTS + 1).to_be_bytes());
    packet.push(0);
    packet.extend(slots);
    packet
}

/// Nowy numer nadawcy, zapisywany przy pierwszej lampie E1.31.
pub fn new_sender() -> io::Result<String> {
    let id = windows::core::GUID::new()?;
    Ok(format!("{:032x}", id.to_u128()))
}

pub fn read_sender(text: &str) -> Option<[u8; 16]> {
    let id = u128::from_str_radix(text, 16).ok()?;
    (text.len() == 32).then(|| id.to_be_bytes())
}

#[cfg(test)]
pub mod tests {
    use super::*;
    use std::time::Duration;

    pub fn setup() -> Setup {
        Setup {
            address: Some("127.0.0.1".parse().unwrap()),
            universe: 1,
            channel: 1,
            leds: 2,
            order: Order::Rgb,
            priority: 100,
        }
    }

    #[test]
    fn a_full_packet_matches_the_standard() {
        let mut slots = [0; 512];
        slots[..3].copy_from_slice(&[7, 8, 9]);
        let header = Header {
            sender: [0xab; 16],
            universe: 0x0102,
            priority: 100,
            sequence: 5,
            is_last: false,
        };
        let packet = packet(&header, &slots);
        assert_eq!(packet.len(), 638);
        let mut expected = vec![0x00, 0x10, 0x00, 0x00];
        expected.extend([
            0x41, 0x53, 0x43, 0x2d, 0x45, 0x31, 0x2e, 0x31, 0x37, 0, 0, 0,
        ]);
        expected.extend([0x72, 0x6e, 0, 0, 0, 4]);
        expected.extend([0xab; 16]);
        expected.extend([0x72, 0x58, 0, 0, 0, 2]);
        expected.extend(b"NGineHub");
        expected.extend([0; 56]);
        expected.extend([100, 0, 0, 5, 0, 1, 2]);
        expected.extend([0x72, 0x0b, 0x02, 0xa1, 0, 0, 0, 1, 0x02, 0x01, 0]);
        expected.extend([7, 8, 9]);
        assert_eq!(packet[..129], expected);
        // Kolejne pola tam, gdzie szukają ich odbiorniki.
        assert_eq!((packet[108], packet[111], packet[112]), (100, 5, 0));
    }

    #[test]
    fn a_universe_has_its_own_group() {
        assert_eq!(group(1), Ipv4Addr::new(239, 255, 0, 1));
        assert_eq!(group(63_999), Ipv4Addr::new(239, 255, 249, 255));
    }

    #[test]
    fn a_long_strip_continues_in_the_next_universes() {
        let parts = |channel, leds| {
            Setup {
                channel,
                leds,
                ..setup()
            }
            .parts()
        };
        assert_eq!(parts(1, 170), [170]);
        assert_eq!(parts(1, 400), [170, 170, 60]);
        assert_eq!(parts(4, 170), [169, 1]);
        assert_eq!(parts(510, 2), [1, 1]);
    }

    #[test]
    fn wrong_numbers_name_the_field_to_fix() {
        let check = |change: fn(&mut Setup)| {
            let mut setup = setup();
            change(&mut setup);
            setup.check()
        };
        assert_eq!(check(|_| ()), Ok(()));
        assert_eq!(check(|s| s.universe = 0), Err(Wrong::Universe));
        assert_eq!(check(|s| s.universe = 64_000), Err(Wrong::Universe));
        assert_eq!(check(|s| s.channel = 0), Err(Wrong::Channel));
        assert_eq!(check(|s| s.channel = 511), Err(Wrong::Channel));
        assert_eq!(check(|s| s.leds = 0), Err(Wrong::Leds));
        assert_eq!(check(|s| s.leds = 5000), Err(Wrong::Leds));
        assert_eq!(check(|s| s.priority = 201), Err(Wrong::Priority));
        let past_the_end = check(|s| (s.universe, s.leds) = (63_999, 171));
        assert_eq!(past_the_end, Err(Wrong::Universe));
    }

    #[test]
    fn colours_follow_the_order_of_the_strip() {
        let all = Order::ALL.map(|(order, name)| {
            let text: String = order
                .arrange(Rgb(b'R', b'G', b'B'))
                .map(char::from)
                .iter()
                .collect();
            (text, name)
        });
        assert!(all.iter().all(|(text, name)| text == name));
    }

    #[test]
    fn frames_are_numbered_and_the_end_is_announced_three_times() {
        let receiver = UdpSocket::bind("127.0.0.1:0").unwrap();
        receiver
            .set_read_timeout(Some(Duration::from_secs(5)))
            .unwrap();
        let socket = net::sender(receiver.local_addr().unwrap()).unwrap();
        let setup = Setup {
            channel: 510,
            order: Order::Grb,
            ..setup()
        };
        let mut sacn = Sacn::over(&setup, [1; 16], vec![socket], PORT).unwrap();
        sacn.sequence = 254;
        sacn.send(&[Rgb(1, 2, 3), Rgb(4, 5, 6)]).unwrap();
        sacn.release().unwrap();
        let mut seen = Vec::new();
        for n in 0..8 {
            let mut packet = [0; 700];
            assert_eq!(receiver.recv(&mut packet).unwrap(), 638);
            seen.push((packet[114], packet[111], packet[112]));
            if n == 0 {
                assert_eq!(packet[126 + 509..638], [2, 1, 3]);
            } else if n == 1 {
                assert_eq!(packet[126..130], [5, 4, 6, 0]);
            }
        }
        assert_eq!(
            seen,
            [
                (1, 255, 0),
                (2, 255, 0),
                (1, 0, 0x40),
                (2, 0, 0x40),
                (1, 1, 0x40),
                (2, 1, 0x40),
                (1, 2, 0x40),
                (2, 2, 0x40),
            ]
        );
    }

    #[test]
    fn the_sender_number_is_stable_and_checked() {
        let text = new_sender().unwrap();
        assert!(read_sender(&text).is_some());
        assert_ne!(text, new_sender().unwrap());
        for bad in ["", "12", "zz112233445566778899aabbccddeeff"] {
            assert!(read_sender(bad).is_none());
        }
    }
}
