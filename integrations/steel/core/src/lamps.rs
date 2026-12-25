//! Podkładki QcK Prism i światła słuchawek.
//!
//! Układ pakietów według dokumentacji społeczności (OpenRGB).

use crate::config::{Lighting, Rgb};
use crate::moment::Moment;
use crate::packet::Packet;
use ngine_core::layout::Element;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Kind {
    Pad,
    Siberia,
    Arctis5,
    Nova3,
}

#[derive(Clone, Copy, Debug)]
pub struct Model {
    pub pid: u16,
    pub name: &'static str,
    pub interface: i32,
    pub zones: usize,
    kind: Kind,
}

const fn pad(pid: u16, name: &'static str) -> Model {
    Model {
        pid,
        name,
        interface: 0,
        zones: 2,
        kind: Kind::Pad,
    }
}

const fn ears(pid: u16, name: &'static str, interface: i32, zones: usize, kind: Kind) -> Model {
    Model {
        pid,
        name,
        interface,
        zones,
        kind,
    }
}

pub const MODELS: [Model; 13] = [
    pad(0x150a, "QcK Prism Cloth M"),
    pad(0x150d, "QcK Prism Cloth XL"),
    pad(0x1514, "QcK Prism Cloth XL Neon Rider"),
    pad(0x1516, "QcK Prism Cloth 3XL"),
    pad(0x1518, "QcK Prism Cloth 4XL"),
    pad(0x151a, "QcK Prism Cloth 5XL"),
    pad(0x151c, "QcK Prism Cloth XL Neo Noir"),
    pad(0x151e, "QcK Prism Cloth XL Destiny"),
    pad(0x1520, "QcK Prism Cloth XL Destiny 2 Lightfall"),
    ears(0x1229, "Siberia 350", 3, 1, Kind::Siberia),
    ears(0x1250, "Arctis 5", 5, 2, Kind::Arctis5),
    ears(0x12aa, "Arctis 5 (2018)", 5, 2, Kind::Arctis5),
    ears(0x12ec, "Arctis Nova 3", 4, 2, Kind::Nova3),
];

pub fn find(pid: u16) -> Option<&'static Model> {
    MODELS.iter().find(|m| m.pid == pid)
}

/// Wpisuje bajty w podane miejsca pakietu o stałej długości.
fn sparse(length: usize, fields: &[(usize, &[u8])]) -> Vec<u8> {
    let mut bytes = vec![0; length];
    for (at, value) in fields {
        bytes[*at..at + value.len()].copy_from_slice(value);
    }
    bytes
}

impl Model {
    /// Czy to światła słuchawek, a nie podkładka.
    pub fn is_headset(&self) -> bool {
        self.kind != Kind::Pad
    }

    /// Podgląd musi mieć te same strefy i ograniczenia co fizyczne urządzenie.
    pub fn sample(&self, light: &Lighting, now: &Moment) -> Option<Vec<Rgb>> {
        let element = if self.is_headset() {
            if crate::effects::animated(light) {
                return None;
            }
            Element::Headset
        } else {
            Element::Mousepad
        };
        let spots: Vec<_> = (0..self.zones)
            .map(|i| (i as f32 + 0.5) / self.zones as f32)
            .collect();
        crate::effects::zones_for(element, light, now, &spots)
    }

    pub fn colors(&self, colors: &[Rgb]) -> Vec<Packet> {
        let of = |n: usize| colors.get(n).map_or([0; 3], |Rgb(r, g, b)| [*r, *g, *b]);
        match self.kind {
            Kind::Pad => {
                let zone = |n| {
                    let [r, g, b] = of(n);
                    [r, g, b, 0xff, 0x32, 0xc8]
                };
                let main = sparse(
                    524,
                    &[
                        (0, &[0x0e, 0, 0x02]),
                        (4, &zone(0)),
                        (0x0d, &[1]),
                        (0x10, &zone(1)),
                        (0x18, &[1, 1, 0, 1]),
                    ],
                );
                vec![
                    Packet::feature(0, main),
                    Packet::write(0, [0x0d]).padded(64),
                ]
            }
            Kind::Siberia => {
                let command = |code: u8, payload: &[u8]| {
                    let mut bytes = vec![0, code, payload.len() as u8];
                    bytes.extend(payload);
                    Packet::write(1, bytes).padded(15)
                };
                vec![
                    command(0x95, &[0x80, 0xbf]),
                    command(0x80, &[0x52, 0x20]),
                    command(0x83, &of(0)),
                    command(0x93, &[0x03, 0x80]),
                ]
            }
            Kind::Arctis5 => (0..self.zones)
                .flat_map(|n| {
                    let [r, g, b] = of(n);
                    let zone = n as u8;
                    [
                        vec![0x81, 0x43, 0x01, 0x22],
                        vec![0x81, 0x43, 0x01, 0x23],
                        vec![
                            0x8a, 0x42, 0, 0x20, 0x41, 0, r, g, b, 0xff, 0x32, 0xc8, 0xc8,
                        ],
                        vec![0x8a, 0x42, 0, 0x20, 0x41, 0x08, zone, 0x01],
                        vec![0x8a, 0x42, 0, 0x20, 0x60, zone],
                        vec![0x8a, 0x42, 0, 0x20, 0x05],
                    ]
                })
                .map(|bytes| Packet::write(6, bytes).padded(36))
                .collect(),
            Kind::Nova3 => (0..self.zones)
                .flat_map(|n| {
                    let [r, g, b] = of(n);
                    let first = n == 0;
                    let effect = sparse(
                        520,
                        &[
                            (0, &[0xaa, first as u8]),
                            (0x0c, &[0x98, 0x3a]),
                            (0x14, &[0x55]),
                            (0x16, &[0x96]),
                            (0x1c, &[1]),
                            (0x24, &[2]),
                            (0x2c, &[r, g, b, 0xff]),
                        ],
                    );
                    let select = [0xa5, 1 + first as u8, 0x0a];
                    [
                        Packet::write(6, effect),
                        Packet::write(6, select).padded(63),
                        Packet::write(6, [if first { 0x09 } else { 0xa3 }]).padded(63),
                    ]
                })
                .collect(),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const TWO: [Rgb; 2] = [Rgb(1, 2, 3), Rgb(4, 5, 6)];

    #[test]
    fn pad_packet_has_the_documented_layout() {
        let packets = find(0x150a).unwrap().colors(&TWO);
        let raw = packets[0].raw();
        assert!(packets[0].feature && raw.len() == 525);
        assert_eq!(raw[..11], [0, 0x0e, 0, 2, 0, 1, 2, 3, 0xff, 0x32, 0xc8]);
        assert_eq!(raw[0x0e], 1);
        assert_eq!(raw[0x11..0x17], [4, 5, 6, 0xff, 0x32, 0xc8]);
        assert_eq!(raw[0x19..0x1d], [1, 1, 0, 1]);
        assert_eq!((packets[1].raw()[1], packets[1].raw().len()), (0x0d, 65));
    }

    #[test]
    fn headset_packets_have_the_documented_layout() {
        let siberia = find(0x1229).unwrap().colors(&TWO);
        assert_eq!(siberia[2].raw()[..7], [1, 0, 0x83, 3, 1, 2, 3]);
        assert!(siberia.iter().all(|p| p.raw().len() == 16));

        let arctis = find(0x1250).unwrap().colors(&TWO);
        assert_eq!((arctis.len(), arctis[8].raw().len()), (12, 37));
        assert_eq!(
            arctis[8].raw()[..11],
            [6, 0x8a, 0x42, 0, 0x20, 0x41, 0, 4, 5, 6, 0xff]
        );
        assert_eq!(arctis[9].raw()[5..9], [0x41, 8, 1, 1]);

        let nova = find(0x12ec).unwrap().colors(&TWO);
        assert_eq!((nova.len(), nova[0].raw().len()), (6, 521));
        assert_eq!(nova[0].raw()[..3], [6, 0xaa, 1]);
        assert_eq!(nova[0].raw()[0x2d..0x31], [1, 2, 3, 0xff]);
        assert_eq!(nova[1].raw()[..4], [6, 0xa5, 2, 0x0a]);
        assert_eq!((nova[2].raw()[1], nova[5].raw()[1]), (0x09, 0xa3));
    }

    #[test]
    fn missing_colors_are_black() {
        for model in &MODELS {
            assert_eq!(model.colors(&[]), model.colors(&[Rgb::default(); 2]));
        }
    }
}
