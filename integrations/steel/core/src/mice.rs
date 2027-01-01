//! Myszy SteelSeries: co potrafi każdy model i jakie pakiety to ustawiają.
//!
//! Opisy modeli w `data/mice.json` powstały z danych projektu rivalcfg
//! (licencja WTFPL). Dla 1038:1720 rodzaje i długości raportów pochodzą
//! z nagrania inicjalizacji Rival 310 opisanego w docs/usb-logitech-steel-asus.md.

mod onboard;

pub use onboard::adjustable;
pub(crate) use onboard::is_dpi;

use std::sync::OnceLock;

use ngine_core::device::LightZone;
use ngine_core::lights::Spot;
use serde::Deserialize;

use crate::config::{Mouse, MouseButton, Rgb};
use crate::effects::SPOTS;
use crate::packet::Packet;

pub const RIVAL_5: u16 = 0x183c;

#[derive(Debug, Deserialize)]
struct Data {
    /// Pary list: wartość i jej kod.
    tables: Vec<(Vec<u16>, Vec<u16>)>,
    profiles: Vec<Profile>,
}

#[derive(Debug, Deserialize)]
pub struct Profile {
    pub interface: i32,
    pub models: Vec<(u16, String)>,
    dpi: Dpi,
    rate: Rate,
    pub zones: Vec<Zone>,
    /// Bajty maski, gdy wszystkie strefy mieszczą się w jednym pakiecie.
    packed: Option<usize>,
    #[serde(default)]
    steady: Vec<Route>,
    pub buttons: Option<Buttons>,
    pub sleep: Option<Span>,
    pub dim: Option<Span>,
    save: Route,
    battery: Option<Battery>,
}

#[derive(Debug, Deserialize)]
struct Route {
    command: Vec<u8>,
    #[serde(default)]
    suffix: Vec<u8>,
    #[serde(default)]
    feature: bool,
    #[serde(default)]
    length: usize,
    #[serde(default)]
    reply: bool,
}

#[derive(Debug, Deserialize)]
struct Dpi {
    route: Route,
    /// Starsze myszy ustawiają drugi poziom osobnym poleceniem.
    second: Option<Route>,
    table: usize,
    max: usize,
    width: usize,
    first: u8,
    /// Liczba poziomów zapisana jako kolejne bity.
    #[serde(default)]
    flags: bool,
    axes: Option<Axes>,
}

#[derive(Clone, Copy, Debug, PartialEq, Deserialize)]
#[serde(rename_all = "lowercase")]
enum Axes {
    Xyxy,
    Xxyy,
}

#[derive(Debug, Deserialize)]
struct Rate {
    route: Route,
    table: usize,
}

#[derive(Debug, Deserialize)]
pub struct Zone {
    pub name: String,
    kind: ZoneKind,
    route: Route,
    #[serde(default)]
    led: u8,
    /// Położenie pól nagłówka, zależne od rodzaju strefy.
    #[serde(default)]
    header: Vec<usize>,
}

#[derive(Clone, Copy, Debug, PartialEq, Deserialize)]
enum ZoneKind {
    #[serde(rename = "rgbcolor")]
    Rgb,
    #[serde(rename = "rgbgradient")]
    Gradient,
    #[serde(rename = "rgbgradientv2")]
    Ramp,
    /// Jedna barwa, cztery stopnie jasności.
    #[serde(rename = "level")]
    Level,
}

#[derive(Debug, Deserialize)]
pub struct Buttons {
    route: Route,
    field: usize,
    key: u8,
    media: u8,
    /// Czy przyciskowi wolno przypisać kółko.
    pub wheel: bool,
    /// Nazwa i fabryczna funkcja. Kółko, jeśli jest, zajmuje dwa ostatnie.
    list: Vec<(String, u8, u8)>,
}

#[derive(Debug, Deserialize)]
pub struct Span {
    route: Route,
    pub min: u32,
    pub max: u32,
    unit: u32,
    base: i64,
    width: usize,
}

#[derive(Debug, Deserialize)]
struct Battery {
    route: Route,
    /// Poziom co 5% z bitem ładowania zamiast zwykłych procentów.
    steps: bool,
}

fn data() -> &'static Data {
    static DATA: OnceLock<Data> = OnceLock::new();
    DATA.get_or_init(|| {
        serde_json::from_str(include_str!("../data/mice.json")).expect("wbudowany opis myszy")
    })
}

pub fn profiles() -> &'static [Profile] {
    &data().profiles
}

pub fn find(pid: u16) -> Option<&'static Profile> {
    profiles()
        .iter()
        .find(|p| p.models.iter().any(|(id, _)| *id == pid))
}

pub fn name(pid: u16) -> Option<&'static str> {
    let models = profiles().iter().flat_map(|p| &p.models);
    models
        .into_iter()
        .find(|(id, _)| *id == pid)
        .map(|(_, name)| name.as_str())
}

/// Ta sama mysz na kablu i przez radio ma dwa numery, a jedne ustawienia.
pub fn family(pid: u16) -> u16 {
    let base = |name: &str| name.split(" (").next().unwrap_or(name).to_owned();
    let Some(own) = name(pid).filter(|n| n.contains(" (na kablu)") || n.contains(" (bez")) else {
        return pid;
    };
    let models = profiles().iter().flat_map(|p| &p.models);
    models
        .into_iter()
        .filter(|(_, other)| base(other) == base(own) && other.contains(" ("))
        .map(|(id, _)| *id)
        .min()
        .unwrap_or(pid)
}

impl Route {
    fn packet(&self, value: impl IntoIterator<Item = u8>) -> Packet {
        let mut bytes = self.command.clone();
        bytes.extend(value);
        bytes.extend(&self.suffix);
        if bytes.len() < self.length {
            bytes.resize(self.length, 0);
        }
        Packet {
            feature: self.feature,
            reply: self.reply,
            ..Packet::write(0, bytes)
        }
    }
}

/// Kod wartości najbliższej podanej.
fn code(table: usize, value: u16) -> u16 {
    let (at, codes) = &data().tables[table];
    let nearest = (0..at.len()).min_by_key(|n| at[*n].abs_diff(value));
    nearest.map_or(0, |n| codes[n])
}

fn little(value: u32, width: usize) -> impl Iterator<Item = u8> {
    value.to_le_bytes().into_iter().take(width)
}

impl Span {
    fn packet(&self, value: u32) -> Packet {
        let raw = value.clamp(self.min, self.max) as i64 * self.unit as i64 + self.base;
        self.route.packet(little(raw as u32, self.width))
    }
}

impl Zone {
    fn packet(&self, Rgb(r, g, b): Rgb) -> Packet {
        let value = match self.kind {
            ZoneKind::Rgb => vec![r, g, b],
            ZoneKind::Level => vec![1 + ((r.max(g).max(b) as u16 + 42) / 85) as u8],
            ZoneKind::Gradient => {
                let [length, duration, repeat, count, leds @ ..] = &self.header[..] else {
                    return self.route.packet([]);
                };
                let mut value = vec![0; *length];
                value[*duration..duration + 2].copy_from_slice(&1000u16.to_le_bytes());
                value[*repeat] = 1;
                value[*count] = 1;
                leds.iter().for_each(|at| value[*at] = self.led);
                value.extend([r, g, b, r, g, b, 0]);
                value
            }
            ZoneKind::Ramp => {
                let mut value = vec![self.led, 29, 1, 2, 49, 81, 255, 200, 0];
                value.resize(self.header.first().copied().unwrap_or(0).max(9), 0);
                // Każda barwa jest rozbita na połówki bajtu.
                value.extend([r, g, b].iter().flat_map(|c| [c << 4, c >> 4]));
                value.extend([255, 0]);
                value.extend(1500u16.to_le_bytes());
                value.extend(650u16.to_le_bytes());
                value.extend([0, 0, 0, 0, 1, 0, 0, 0]);
                value.extend(1000u16.to_le_bytes());
                value
            }
        };
        self.route.packet(value)
    }
}

impl Buttons {
    /// Przyciski bez kółka, z ich fabryczną funkcją.
    pub fn defaults(&self) -> Vec<MouseButton> {
        let own = |(_, function, code): &(String, u8, u8)| match *function {
            0 => MouseButton::Disabled,
            0x30 => MouseButton::Dpi,
            f if f == self.key => MouseButton::Key(*code),
            f => MouseButton::Button(f),
        };
        self.list
            .iter()
            .filter(|b| !b.0.starts_with("Scroll"))
            .map(own)
            .collect()
    }

    fn packet(&self, buttons: &[MouseButton]) -> Packet {
        let own = self.defaults();
        let mut value = vec![0; self.list.len() * self.field];
        for (n, slot) in value.chunks_exact_mut(self.field).enumerate() {
            let (_, function, code) = self.list[n];
            let factory = (function, code);
            let (function, code) = match buttons.get(n).filter(|_| n < own.len()) {
                None => factory,
                Some(MouseButton::Disabled) => (0, 0),
                Some(MouseButton::Button(n)) => (*n, 0),
                Some(MouseButton::Dpi) => (0x30, 0),
                Some(MouseButton::ScrollUp | MouseButton::ScrollDown) if !self.wheel => factory,
                Some(MouseButton::ScrollUp) => (0x31, 0),
                Some(MouseButton::ScrollDown) => (0x32, 0),
                Some(MouseButton::Key(code)) => (self.key, *code),
                Some(MouseButton::Media(code)) => (self.media, *code),
            };
            slot[0] = function;
            slot[1] = code;
        }
        self.route.packet(value)
    }
}

impl Profile {
    /// Ustawienia, od których zaczyna mysz podłączona pierwszy raz.
    pub fn defaults(&self, model: u16) -> Mouse {
        Mouse {
            model,
            dpi: vec![self.nearest_dpi(800), self.nearest_dpi(1600)],
            buttons: self
                .buttons
                .as_ref()
                .map(Buttons::defaults)
                .unwrap_or_default(),
            ..Default::default()
        }
    }

    /// Najbliższa czułość, którą zna ta mysz.
    fn nearest_dpi(&self, dpi: u16) -> u16 {
        let known = data().tables[self.dpi.table].0.iter();
        known
            .copied()
            .min_by_key(|own| own.abs_diff(dpi))
            .unwrap_or(dpi)
    }

    fn dpi_range(&self) -> (u16, u16) {
        let at = &data().tables[self.dpi.table].0;
        (
            at.first().copied().unwrap_or(0),
            at.last().copied().unwrap_or(0),
        )
    }

    /// Only wired models with a single volatile table command. The mouse
    /// doesn't report the active stage, so the engine must also have sent a
    /// one-level table successfully during the current USB session.
    pub fn shift_range(&self) -> Option<std::ops::RangeInclusive<u16>> {
        let (low, high) = self.dpi_range();
        (!self.has_battery() && self.dpi.second.is_none() && low > 0 && low < high)
            .then_some(low..=high)
    }

    pub fn levels(&self) -> usize {
        self.dpi.max
    }

    pub fn rates(&self) -> &'static [u16] {
        &data().tables[self.rate.table].0
    }

    /// Miejsca stref na myszy widzianej z góry, w kolejności wysyłania.
    pub fn spots(&self) -> Vec<Spot> {
        let named = |zone: &Zone, count| match zone.name.as_str() {
            "Kółko" => Some(LightZone::Wheel),
            "Logo" => Some(LightZone::Logo),
            name => {
                let number: u8 = name.strip_prefix("Strefa ")?.parse().ok()?;
                Some(match (count, number) {
                    (3, 1) => LightZone::Top,
                    (3, 2) => LightZone::Middle,
                    (3, 3) => LightZone::Bottom,
                    _ => LightZone::Extra(number),
                })
            }
        };
        let plain = |zone: &&Zone| zone.name.starts_with("Strefa");
        let count = self.zones.iter().filter(plain).count();
        let (low, high) = if count < self.zones.len() {
            (0.2, 0.8)
        } else {
            (0.0, 1.0)
        };
        // Strefy 2–9 Rival 5 leżą parami po bokach, na tej samej wysokości.
        let paired = self.zones.len() == SPOTS.len();
        let mut seen = 0;
        let place = |(index, zone): (usize, &Zone)| {
            let name = named(zone, count);
            let (x, y) = match name {
                _ if paired && plain(&zone) => {
                    (if index % 2 == 1 { 0.1 } else { 0.9 }, SPOTS[index])
                }
                Some(LightZone::Wheel) => (0.5, 0.05),
                Some(LightZone::Logo) => (0.5, 1.0),
                None => (0.5, 0.5),
                Some(_) => {
                    seen += 1;
                    let step = (high - low) / (count.max(2) - 1) as f32;
                    (0.5, low + step * (seen - 1) as f32)
                }
            };
            Spot {
                name,
                ..Spot::new(x, y)
            }
        };
        self.zones.iter().enumerate().map(place).collect()
    }

    /// Diody w jednej barwie, w których można zmienić tylko jasność.
    pub fn is_single_colour(&self) -> bool {
        self.zones.iter().all(|zone| zone.kind == ZoneKind::Level)
    }

    pub fn has_battery(&self) -> bool {
        self.battery.is_some()
    }

    pub fn dpi_packets(&self, levels: &[u16]) -> Vec<Packet> {
        let dpi = &self.dpi;
        let codes: Vec<u32> = levels
            .iter()
            .take(dpi.max)
            .map(|level| code(dpi.table, *level) as u32)
            .collect();
        let Some(first) = codes.first() else {
            return Vec::new();
        };
        if let Some(second) = &dpi.second {
            let other = codes.last().unwrap_or(first);
            return vec![
                dpi.route.packet(little(*first, dpi.width)),
                second.packet(little(*other, dpi.width)),
            ];
        }
        let count = codes.len();
        let mut value = vec![
            if dpi.flags {
                (1u8 << count) - 1
            } else {
                count as u8
            },
            dpi.first,
        ];
        let all: Vec<u32> = match dpi.axes {
            None => codes,
            Some(Axes::Xyxy) => codes.iter().flat_map(|c| [*c, *c]).collect(),
            Some(Axes::Xxyy) => {
                let mut axis = codes;
                axis.resize(dpi.max, 0);
                axis.repeat(2)
            }
        };
        value.extend(all.into_iter().flat_map(|c| little(c, dpi.width)));
        vec![dpi.route.packet(value)]
    }

    fn rate_packet(&self, hertz: u16) -> Packet {
        let code = code(self.rate.table, hertz) as u32;
        self.rate.route.packet(little(code, 1))
    }

    /// Czułość, odświeżanie, przyciski i usypianie, bez trwałego zapisu.
    pub fn setup(&self, mouse: &Mouse) -> Vec<Packet> {
        let mut packets = self.dpi_packets(&mouse.dpi);
        packets.push(self.rate_packet(mouse.hz));
        packets.extend(self.buttons.as_ref().map(|b| b.packet(&mouse.buttons)));
        for (span, value) in [(&self.sleep, mouse.sleep), (&self.dim, mouse.dim)] {
            if let (Some(span), Some(value)) = (span, value) {
                packets.push(span.packet(value as u32));
            }
        }
        packets
    }

    fn save(&self) -> Packet {
        self.save.packet([])
    }

    /// Wyłącza fabryczny efekt, żeby było widać nasze kolory.
    pub fn steady(&self) -> Vec<Packet> {
        self.steady.iter().map(|route| route.packet([])).collect()
    }

    /// Tylko strefy, których kolor różni się od pokazanego.
    pub fn colors(&self, colors: &[Rgb], shown: Option<&[Rgb]>) -> Vec<Packet> {
        if let Some(mask) = self.packed {
            let bits = (1u16 << self.zones.len()) - 1;
            let mut bytes = vec![0x21];
            bytes.extend(little(bits as u32, mask));
            bytes.extend(
                colors
                    .iter()
                    .take(self.zones.len())
                    .flat_map(|c| [c.0, c.1, c.2]),
            );
            return vec![Packet::write(0, bytes)];
        }
        let changed = |n: &usize| shown.and_then(|s| s.get(*n)) != colors.get(*n);
        (0..self.zones.len().min(colors.len()))
            .filter(changed)
            .map(|n| self.zones[n].packet(colors[n]))
            .collect()
    }

    pub fn battery_query(&self) -> Option<Packet> {
        self.battery.as_ref().map(|b| b.route.packet([]))
    }

    /// Procent i ładowanie. `None`, gdy mysz śpi albo odpowiedź jest cudza.
    pub fn battery(&self, reply: &[u8]) -> Option<(u8, bool)> {
        let battery = self.battery.as_ref()?;
        let (level, charging) = if battery.steps {
            let raw = *reply
                .get(1)
                .filter(|_| reply[0] == battery.route.command[0])?;
            // Aerox koduje 0% jako 1. Zero w polu kroków jest poza skalą.
            ((raw & 0x7f).checked_sub(1)? as u16 * 5, raw & 0x80 != 0)
        } else {
            (*reply.first()? as u16, *reply.get(2)? != 0)
        };
        (level <= 100).then_some((level as u8, charging))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::Value;

    fn hex(packet: &Packet) -> String {
        let kind = if packet.feature { 'f' } else { 'w' };
        let bytes: String = packet.bytes.iter().map(|b| format!("{b:02x}")).collect();
        format!("{kind}00{bytes}")
    }

    fn numbers(value: &Value) -> Vec<u16> {
        let one = |v: &Value| v.as_u64().unwrap() as u16;
        value
            .as_array()
            .map_or_else(|| vec![one(value)], |v| v.iter().map(one).collect())
    }

    /// Każdy pakiet, także na granicach zakresów, jest taki jak w rivalcfg.
    #[test]
    fn packets_match_the_reference_byte_for_byte() {
        let golden = include_str!("../tests/mice-golden.jsonl");
        let mut checked = 0;
        for line in golden.lines() {
            let case: Value = serde_json::from_str(line).unwrap();
            let profile = find(case["pid"].as_u64().unwrap() as u16).unwrap();
            let (kind, value) = (case["kind"].as_str().unwrap(), &case["value"]);
            let ours: Vec<Packet> = match kind {
                "dpi" => profile.dpi_packets(&numbers(value)),
                "hz" => {
                    let hz = code(profile.rate.table, numbers(value)[0]) as u8;
                    vec![profile.rate.route.packet([hz])]
                }
                "buttons" => {
                    let buttons = profile.buttons.as_ref().unwrap();
                    let mut own = buttons.defaults();
                    if value != "default" {
                        own[0] = MouseButton::Disabled;
                        own[1] = MouseButton::Key(0x04);
                        own[2] = MouseButton::Media(0xe9);
                    }
                    vec![buttons.packet(&own)]
                }
                "sleep" => vec![
                    profile
                        .sleep
                        .as_ref()
                        .unwrap()
                        .packet(numbers(value)[0].into()),
                ],
                "dim" => vec![
                    profile
                        .dim
                        .as_ref()
                        .unwrap()
                        .packet(numbers(value)[0].into()),
                ],
                "save" => vec![profile.save()],
                _ if kind.starts_with("steady") => {
                    vec![profile.steady()[kind[6..].parse::<usize>().unwrap()].clone()]
                }
                _ => {
                    let c = numbers(value);
                    let zone = &profile.zones[kind[4..].parse::<usize>().unwrap()];
                    vec![zone.packet(Rgb(c[0] as u8, c[1] as u8, c[2] as u8))]
                }
            };
            let ours: Vec<String> = ours.iter().map(hex).collect();
            let theirs: Vec<&str> = case["packets"]
                .as_array()
                .unwrap()
                .iter()
                .map(|p| p.as_str().unwrap())
                .collect();
            assert_eq!(ours, theirs, "{line}");
            checked += 1;
        }
        assert!(checked > 600, "{checked}");
    }

    #[test]
    fn rival_310_matches_the_usb_setup_transfers() {
        let profile = find(0x1720).unwrap();
        assert_eq!(profile.interface, 0);
        let mut mouse = profile.defaults(0x1720);
        mouse.hz = 1000;
        let packets = profile.setup(&mouse);
        let output = |prefix: &[u8]| Packet::write(0, prefix).padded(64);
        // The unnumbered report's HID API prefix is outside the USB payload.
        let mut buttons = [0; 262];
        buttons[0] = 0x31;
        for (i, code) in [1, 2, 3, 4, 5, 0x30].into_iter().enumerate() {
            buttons[2 + 5 * i] = code;
        }
        assert_eq!(
            packets,
            [
                output(&[0x53, 0, 1, 7, 0, 0x42]),
                output(&[0x53, 0, 2, 15, 0, 0x42]),
                output(&[0x54, 0, 1]),
                Packet::feature(0, buttons),
            ]
        );
        assert_eq!(profile.save(), output(&[0x59]));

        // The capture uses an animated gradient. Only framing and zone
        // selection are common to our single-colour gradient.
        let zones = profile.colors(&[Rgb(255, 0, 0); 2], None);
        assert_eq!(zones.len(), 2);
        for (led, zone) in zones.iter().enumerate() {
            assert!(zone.feature);
            assert_eq!((zone.id, zone.bytes.len()), (0, 262));
            assert_eq!(zone.bytes[..3], [0x5b, 0, led as u8]);
        }
        // The two special editions have separate, unverified transports.
        for pid in [0x171e, 0x1736] {
            let other = find(pid).unwrap();
            assert!(!other.setup(&other.defaults(pid))[3].feature);
        }
    }

    #[test]
    fn rival_5_keeps_the_packets_checked_on_hardware() {
        let profile = find(RIVAL_5).unwrap();
        let mut mouse = Mouse {
            dpi: vec![5000, 5000],
            ..Default::default()
        };
        assert_eq!(profile.defaults(RIVAL_5).buttons, mouse.buttons);
        mouse.buttons[5] = MouseButton::Key(58);
        let packets = profile.setup(&mouse);
        assert_eq!(packets.len(), 3);
        assert_eq!(packets[0].bytes, [0x2d, 2, 0, 0x3b, 0x3b]);
        assert_eq!(packets[1].bytes, [0x2b, 1]);
        assert_eq!(packets[2].bytes.len(), 1 + 11 * 5);
        assert_eq!(packets[2].bytes[1..6], [1, 0, 0, 0, 0]);
        assert_eq!(packets[2].bytes[26..31], [0x51, 58, 0, 0, 0]);
        assert_eq!(packets[2].bytes[46..], [0x31, 0, 0, 0, 0, 0x32, 0, 0, 0, 0]);
        assert_eq!(profile.save().bytes, [0x11, 0]);

        let colors = profile.colors(&[Rgb(1, 2, 3); 10], None);
        assert_eq!(colors.len(), 1);
        assert_eq!(colors[0].bytes[..6], [0x21, 0xff, 0x03, 1, 2, 3]);
        assert_eq!(colors[0].bytes.len(), 33);
    }

    #[test]
    fn zones_are_drawn_where_they_shine() {
        let rival_5 = find(RIVAL_5).unwrap().spots();
        let heights: Vec<f32> = rival_5.iter().map(|spot| spot.y).collect();
        assert_eq!(heights, SPOTS);
        assert_eq!(rival_5[0].name, Some(LightZone::Wheel));
        assert_eq!(rival_5[9].name, Some(LightZone::Logo));
        for (n, pair) in rival_5[1..9].chunks(2).enumerate() {
            assert_eq!((pair[0].x, pair[1].x), (0.1, 0.9));
            assert_eq!(pair[0].name, Some(LightZone::Extra(2 * n as u8 + 2)));
        }
        let aerox: Vec<_> = find(0x1838).unwrap().spots();
        assert_eq!(aerox[0], Spot::new(0.5, 0.0).named(LightZone::Top));
        assert_eq!(aerox[2], Spot::new(0.5, 1.0).named(LightZone::Bottom));
        for profile in profiles() {
            let spots = profile.spots();
            assert_eq!(spots.len(), profile.zones.len());
            for (n, spot) in spots.iter().enumerate() {
                assert!(!spots[..n].contains(spot), "{}", profile.models[0].1);
            }
        }
        assert!(!find(RIVAL_5).unwrap().is_single_colour());
    }

    #[test]
    fn unchanged_zones_are_not_sent_again() {
        let rival_600 = find(0x1724).unwrap();
        let mut now = vec![Rgb(9, 9, 9); 8];
        assert_eq!(rival_600.colors(&now, None).len(), 8);
        let before = now.clone();
        now[3] = Rgb(1, 1, 1);
        assert_eq!(rival_600.colors(&now, Some(&before)).len(), 1);
    }

    #[test]
    fn cable_and_radio_share_settings() {
        assert_eq!(family(0x183a), family(0x1838));
        assert_ne!(family(0x183a), family(0x1836));
        assert_ne!(family(0x1852), family(0x185c));
        assert_eq!(family(RIVAL_5), RIVAL_5);
    }

    #[test]
    fn battery_replies_are_understood() {
        let aerox = find(0x1838).unwrap();
        assert_eq!(aerox.battery(&[0xd2, 0x80 | 15]), Some((70, true)));
        assert_eq!(aerox.battery(&[0xd2, 0]), None);
        assert_eq!(aerox.battery(&[0xd2, 1]), Some((0, false)));
        assert_eq!(aerox.battery(&[0xd2, 0x81]), Some((0, true)));
        assert_eq!(find(0x1830).unwrap().battery(&[0, 0, 0]), Some((0, false)));
        assert_eq!(aerox.battery(&[0x40, 15]), None);
        assert_eq!(
            find(0x1830).unwrap().battery(&[55, 0, 0]),
            Some((55, false))
        );
        assert!(find(RIVAL_5).unwrap().battery_query().is_none());
    }

    #[test]
    fn every_model_fits_its_reports_and_has_sane_defaults() {
        for profile in profiles() {
            for (pid, name) in &profile.models {
                let mouse = profile.defaults(*pid);
                assert!(!mouse.managed && !name.is_empty());
                let packets = profile.setup(&mouse);
                let zones = vec![Rgb(1, 2, 3); profile.zones.len()];
                for packet in packets.iter().chain(&profile.colors(&zones, None)) {
                    assert!(packet.feature || packet.bytes.len() <= 64, "{name}");
                }
                assert!(profile.rates().contains(&1000) && profile.levels() >= 2);
            }
        }
        let ids: Vec<u16> = profiles()
            .iter()
            .flat_map(|p| &p.models)
            .map(|m| m.0)
            .collect();
        assert_eq!(ids.len(), 76);
    }
}
