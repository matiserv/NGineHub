//! Podkładki QcK Prism i światła słuchawek.
//!
//! Układ pakietów według dokumentacji społeczności (OpenRGB, steelmc).

use crate::config::Rgb;
use crate::controls::{self, percent};
use crate::family::{COMMON, Family};
use crate::moment::Moment;
use crate::packet::Packet;
use crate::settings::{Adjustable, Port};
use ngine_core::device::Setting;
use ngine_core::layout::Element;
use ngine_core::lights::{self, Look, Shape};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Kind {
    Pad,
    /// Twarda podkładka z dwunastoma diodami.
    HardPad,
    Siberia,
    /// Siberia v2 Frost Blue i słuchawki Diablo III.
    SiberiaV2,
    Arctis5,
    Nova3,
}

#[derive(Clone, Copy, Debug)]
pub struct Model {
    pub pid: u16,
    pub name: &'static str,
    pub interface: i32,
    pub page: u16,
    pub zones: usize,
    kind: Kind,
}

const fn pad(pid: u16, name: &'static str) -> Model {
    Model {
        pid,
        name,
        interface: 0,
        page: 0xffc0,
        zones: 2,
        kind: Kind::Pad,
    }
}

const fn ears(pid: u16, name: &'static str, interface: i32, zones: usize, kind: Kind) -> Model {
    // Starsze słuchawki przyjmują kolory kolekcją klawiszy multimedialnych.
    let page = match kind {
        Kind::Siberia | Kind::SiberiaV2 => 0x000c,
        _ => 0xffc0,
    };
    Model {
        pid,
        name,
        interface,
        page,
        zones,
        kind,
    }
}

pub const MODELS: [Model; 22] = [
    Model {
        zones: 12,
        kind: Kind::HardPad,
        ..pad(0x1507, "QcK Prism")
    },
    pad(0x150a, "QcK Prism Cloth M"),
    pad(0x150d, "QcK Prism Cloth XL"),
    pad(0x1512, "QcK Prism Cloth Dota 2"),
    pad(0x1514, "QcK Prism Cloth XL Neon Rider"),
    pad(0x1516, "QcK Prism Cloth 3XL"),
    pad(0x1518, "QcK Prism Cloth 4XL"),
    pad(0x151a, "QcK Prism Cloth 5XL"),
    pad(0x151c, "QcK Prism Cloth XL Neo Noir"),
    pad(0x151e, "QcK Prism Cloth XL Destiny"),
    pad(0x1520, "QcK Prism Cloth XL Destiny 2 Lightfall"),
    ears(0x1228, "Siberia 150", 3, 1, Kind::Siberia),
    ears(0x1229, "Siberia 350", 3, 1, Kind::Siberia),
    ears(0x1226, "Siberia v3 Prism", 3, 1, Kind::Siberia),
    ears(0x1224, "Siberia [RAW] Prism", 3, 1, Kind::Siberia),
    ears(0x1222, "The Sims 4", 3, 1, Kind::Siberia),
    ears(0x122a, "Dell Performance AE2", 3, 1, Kind::Siberia),
    ears(0x1210, "Diablo III", 3, 1, Kind::SiberiaV2),
    ears(0x1211, "Siberia v2 Frost Blue", 3, 1, Kind::SiberiaV2),
    ears(0x1250, "Arctis 5", 5, 2, Kind::Arctis5),
    ears(0x12aa, "Arctis 5 (2018)", 5, 2, Kind::Arctis5),
    ears(0x12ec, "Arctis Nova 3", 4, 2, Kind::Nova3),
];

pub fn find(pid: u16) -> Option<&'static Model> {
    MODELS.iter().find(|m| m.pid == pid)
}

/// Żadna podkładka nie ma opisanego zapisu poza twardą QcK Prism.
static PAD: Family = Family {
    port: Port {
        interface: 0,
        page: 0xffc0,
    },
    controls: &[percent(Setting::Brightness, &[0x0c, 0]).shaped(controls::Shape::WholeByte)],
    save: None,
    ..COMMON
};

static HARD_PAD: Family = Family {
    save: Some(&[0x09]),
    ..PAD
};

pub fn adjustable(pid: u16) -> Option<(Port, &'static dyn Adjustable)> {
    let family = match find(pid)?.kind {
        Kind::Pad => &PAD,
        Kind::HardPad => &HARD_PAD,
        _ => return None,
    };
    Some((family.port, family))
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
        !matches!(self.kind, Kind::Pad | Kind::HardPad)
    }

    pub fn element(&self) -> Element {
        if self.is_headset() {
            Element::Headset
        } else {
            Element::Mousepad
        }
    }

    pub fn shape(&self) -> Shape {
        Shape::line(self.element(), self.zones)
    }

    /// Kolory, które nie zmieniają się w czasie. `None` oznacza efekt
    /// urządzenia albo ruch, którego słuchawkom nie wolno wysyłać.
    pub fn still(&self, look: &Look) -> Option<Vec<Rgb>> {
        if crate::effects::animated(&look.lighting) {
            return None;
        }
        let moment = Moment::default();
        let frame = lights::paint(&moment, self.element(), &self.shape(), look)?;
        Some(frame.zones)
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
            Kind::HardPad => {
                let mut bytes = vec![0x0c, 0, self.zones as u8, 0];
                for index in 0..self.zones {
                    bytes.push(index as u8);
                    bytes.extend(of(index));
                }
                vec![Packet::feature(0, bytes).padded(524)]
            }
            Kind::SiberiaV2 => {
                let [r, g, b] = of(0);
                [(0x89, r), (0x8a, g), (0x8b, b), (0x54, 0x93)]
                    .map(|(code, value)| Packet::write(4, [0x40, 1, 0x11, code, value]).padded(36))
                    .to_vec()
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
    use crate::config::Effect;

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
    fn hard_pad_sets_each_of_its_lights() {
        let colors: Vec<_> = (0..12).map(|n| Rgb(n, 20, 30)).collect();
        let packets = find(0x1507).unwrap().colors(&colors);
        let raw = packets[0].raw();
        assert!(packets[0].feature && raw.len() == 525);
        assert_eq!(raw[..9], [0, 0x0c, 0, 0x0c, 0, 0, 0, 20, 30]);
        assert_eq!(raw[5 + 11 * 4..5 + 12 * 4], [11, 11, 20, 30]);
    }

    #[test]
    fn old_headsets_get_each_channel_and_one_ending() {
        let packets = find(0x1210).unwrap().colors(&TWO);
        let codes: Vec<_> = packets.iter().map(|p| p.raw()[4..6].to_vec()).collect();
        assert_eq!(codes, [[0x89, 1], [0x8a, 2], [0x8b, 3], [0x54, 0x93]]);
        assert!(packets.iter().all(|p| p.id == 4 && p.raw().len() == 37));
    }

    #[test]
    fn headsets_get_only_colours_that_stand_still() {
        let color = Rgb(100, 50, 25);
        for model in MODELS.iter().filter(|model| model.is_headset()) {
            let mut look = Look::default();
            look.lighting.color = color;
            look.lighting.brightness = 1.0;
            look.lighting.effect = Effect::Solid;
            assert_eq!(model.still(&look), Some(vec![color; model.zones]));
            for effect in [Effect::Device, Effect::Wave, Effect::Desk] {
                look.lighting.effect = effect;
                assert_eq!(model.still(&look), None);
            }
        }
    }

    #[test]
    fn only_pads_offer_brightness() {
        for model in &MODELS {
            assert_eq!(adjustable(model.pid).is_some(), !model.is_headset());
        }
    }

    #[test]
    fn missing_colors_are_black() {
        for model in &MODELS {
            assert_eq!(model.colors(&[]), model.colors(&[Rgb::default(); 12]));
        }
    }
}
