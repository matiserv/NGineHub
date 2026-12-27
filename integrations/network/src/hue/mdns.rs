//! Szukanie usług w sieci lokalnej (mDNS, RFC 6762). Pytamy ze zwykłego portu,
//! więc urządzenia odpowiadają prosto do nas i nie trzeba dołączać do grupy.

use std::net::{IpAddr, Ipv4Addr};
use std::thread;
use std::time::{Duration, Instant};

use crate::net::{is_local, multicast, own_addresses};

const GROUP: (Ipv4Addr, u16) = (Ipv4Addr::new(224, 0, 0, 251), 5353);
const WAIT: Duration = Duration::from_millis(2500);
/// Pierwsze pytanie może zginąć, bo UDP niczego nie powtarza.
const REPEAT: Duration = Duration::from_millis(900);
/// Tyle odpowiedzi wystarczy każdej sieci domowej, a zalew nie zajmie pamięci.
const MAX_PACKETS: usize = 256;

const A: u16 = 1;
const PTR: u16 = 12;
const TXT: u16 = 16;
const SRV: u16 = 33;

type Name = Vec<String>;

#[derive(Debug, PartialEq, Eq)]
pub struct Service {
    pub name: String,
    pub address: IpAddr,
    text: Vec<String>,
}

impl Service {
    #[cfg(test)]
    pub fn new(name: &str, address: IpAddr, text: &[&str]) -> Self {
        Self {
            name: name.into(),
            address,
            text: text.iter().map(|entry| (*entry).into()).collect(),
        }
    }

    /// Wartość wpisu `klucz=wartość`. Wielkość liter w kluczu nie ma znaczenia.
    pub fn text(&self, key: &str) -> Option<&str> {
        self.text.iter().find_map(|entry| {
            let (name, value) = entry.split_once('=')?;
            name.eq_ignore_ascii_case(key).then_some(value)
        })
    }
}

/// `service` to pełna nazwa, np. `_hue._tcp.local`. Trwa około 2,5 sekundy.
pub fn browse(service: &str) -> std::io::Result<Vec<Service>> {
    let question = question(service);
    let sockets: Vec<_> = own_addresses()
        .into_iter()
        .filter_map(|card| multicast(card, 0).ok())
        .filter(|socket| socket.set_nonblocking(true).is_ok())
        .collect();
    let mut sent = false;
    let mut found: Vec<Service> = Vec::new();
    let started = Instant::now();
    let mut asked = 0;
    let mut packets = 0;
    let mut buffer = [0; 9000];
    while started.elapsed() < WAIT && packets < MAX_PACKETS && !sockets.is_empty() {
        if asked < 2 && started.elapsed() >= REPEAT * asked {
            asked += 1;
            for socket in &sockets {
                sent |= socket.send_to(&question, GROUP).is_ok();
            }
        }
        for socket in &sockets {
            while let Ok((size, sender)) = socket.recv_from(&mut buffer) {
                packets += 1;
                for service in services(&buffer[..size], service, sender.ip()) {
                    if !found.contains(&service) {
                        found.push(service);
                    }
                }
                if packets >= MAX_PACKETS {
                    break;
                }
            }
        }
        thread::sleep(Duration::from_millis(20));
    }
    if sent {
        Ok(found)
    } else {
        Err(std::io::ErrorKind::NetworkUnreachable.into())
    }
}

fn question(service: &str) -> Vec<u8> {
    let mut packet = vec![0, 0, 0, 0, 0, 1, 0, 0, 0, 0, 0, 0];
    for label in service.split('.') {
        packet.push(label.len() as u8);
        packet.extend(label.as_bytes());
    }
    packet.push(0);
    packet.extend(PTR.to_be_bytes());
    packet.extend(1u16.to_be_bytes());
    packet
}

/// Pakiet pochodzi z sieci, więc każdy odczyt może się nie udać.
struct Reader<'a> {
    packet: &'a [u8],
    at: usize,
}

impl<'a> Reader<'a> {
    fn take(&mut self, count: usize) -> Option<&'a [u8]> {
        let end = self.at.checked_add(count)?;
        let bytes = self.packet.get(self.at..end)?;
        self.at = end;
        Some(bytes)
    }

    fn u16(&mut self) -> Option<u16> {
        Some(u16::from_be_bytes(self.take(2)?.try_into().ok()?))
    }

    fn name(&mut self) -> Option<Name> {
        let mut labels = Name::new();
        let mut at = self.at;
        let mut limit = self.packet.len();
        let mut jumped = false;
        loop {
            let length = usize::from(*self.packet.get(at)?);
            if length >= 0xc0 {
                let low = usize::from(*self.packet.get(at + 1)?);
                if !jumped {
                    self.at = at + 2;
                    jumped = true;
                }
                at = (length & 0x3f) << 8 | low;
                // Skok tylko wstecz, inaczej wskaźniki mogą krążyć bez końca.
                if at >= limit {
                    return None;
                }
                limit = at;
                continue;
            }
            if length > 63 {
                return None;
            }
            at += 1;
            if length == 0 {
                if !jumped {
                    self.at = at;
                }
                return Some(labels);
            }
            let label = self.packet.get(at..at + length)?;
            labels.push(String::from_utf8_lossy(label).into_owned());
            at += length;
        }
    }
}

fn same(a: &[String], b: &[String]) -> bool {
    a.len() == b.len() && a.iter().zip(b).all(|(a, b)| a.eq_ignore_ascii_case(b))
}

#[derive(Default)]
struct Records {
    instances: Vec<Name>,
    hosts: Vec<(Name, Name)>,
    texts: Vec<(Name, Vec<String>)>,
    addresses: Vec<(Name, Ipv4Addr)>,
}

fn records(packet: &[u8], service: &[String]) -> Option<Records> {
    let mut reader = Reader { packet, at: 2 };
    let is_reply = reader.u16()? & 0x8000 != 0;
    let questions = reader.u16()?;
    let count = (0..3)
        .map(|_| reader.u16().map(usize::from))
        .sum::<Option<usize>>()?;
    if !is_reply {
        return None;
    }
    for _ in 0..questions {
        reader.name()?;
        reader.take(4)?;
    }
    let mut records = Records::default();
    for _ in 0..count {
        let owner = reader.name()?;
        let kind = reader.u16()?;
        reader.take(6)?;
        let size = usize::from(reader.u16()?);
        let start = reader.at;
        let data = reader.take(size)?;
        // Nazwa w danych może wskazywać na wcześniejszą część pakietu.
        let mut inner = Reader { packet, at: start };
        match kind {
            PTR if same(&owner, service) => records.instances.push(inner.name()?),
            SRV => {
                inner.take(6)?;
                records.hosts.push((owner, inner.name()?));
            }
            TXT => records.texts.push((owner, texts(data)?)),
            A => {
                let bytes: [u8; 4] = data.try_into().ok()?;
                records.addresses.push((owner, bytes.into()));
            }
            _ => {}
        }
    }
    Some(records)
}

fn texts(data: &[u8]) -> Option<Vec<String>> {
    let mut reader = Reader {
        packet: data,
        at: 0,
    };
    let mut entries = Vec::new();
    while reader.at < data.len() {
        let length = usize::from(reader.take(1)?[0]);
        entries.push(String::from_utf8_lossy(reader.take(length)?).into_owned());
    }
    Some(entries)
}

fn services(packet: &[u8], service: &str, sender: IpAddr) -> Vec<Service> {
    let wanted: Name = service.split('.').map(str::to_owned).collect();
    let Some(records) = records(packet, &wanted) else {
        return Vec::new();
    };
    fn find<'a, T>(list: &'a [(Name, T)], name: &[String]) -> Option<&'a T> {
        let found = list.iter().find(|(owner, _)| same(owner, name));
        found.map(|(_, value)| value)
    }
    let found = records.instances.iter().filter_map(|instance| {
        let host = find(&records.hosts, instance);
        // Bez rekordu A odpowiada samo urządzenie.
        let address = host
            .and_then(|host| find(&records.addresses, host))
            .map_or(sender, |address| IpAddr::V4(*address));
        is_local(address).then_some(())?;
        Some(Service {
            name: instance.first()?.clone(),
            address,
            text: find(&records.texts, instance).cloned().unwrap_or_default(),
        })
    });
    found.collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    const HUE: &str = "_hue._tcp.local";
    const SENDER: IpAddr = IpAddr::V4(Ipv4Addr::new(10, 0, 0, 9));

    fn record(packet: &mut Vec<u8>, owner: &[u8], kind: u16, data: &[u8]) {
        packet.extend(owner);
        packet.extend(kind.to_be_bytes());
        packet.extend([0x80, 1, 0, 0, 0, 120]);
        packet.extend((data.len() as u16).to_be_bytes());
        packet.extend(data);
    }

    /// Odpowiedź ze skróconymi nazwami, taka jak z prawdziwego serwera mDNS.
    fn answer(address: Option<[u8; 4]>) -> Vec<u8> {
        let mut packet = question(HUE);
        packet[2] = 0x84;
        packet[7] = 1;
        packet[11] = 2 + u8::from(address.is_some());
        let service = [0xc0, 12];
        let instance_at = packet.len() + 12;
        let mut instance = vec![12];
        instance.extend(b"Hue Bridge.1");
        instance.extend(service);
        record(&mut packet, &service, PTR, &instance);
        let instance = [0xc0, instance_at as u8];
        let host_at = packet.len() + 12 + 6;
        let mut srv = vec![0, 0, 0, 0, 1, 0xbb, 4];
        srv.extend(b"host");
        srv.push(0);
        record(&mut packet, &instance, SRV, &srv);
        let mut text = vec![25];
        text.extend(b"bridgeid=001788fffe123456");
        text.push(14);
        text.extend(b"modelid=BSB002");
        record(&mut packet, &instance, TXT, &text);
        if let Some(address) = address {
            record(&mut packet, &[0xc0, host_at as u8], A, &address);
        }
        packet
    }

    #[test]
    fn the_question_asks_for_one_service() {
        let packet = question(HUE);
        assert_eq!(packet[..12], [0, 0, 0, 0, 0, 1, 0, 0, 0, 0, 0, 0]);
        assert_eq!(packet[12..], *b"\x04_hue\x04_tcp\x05local\0\0\x0c\0\x01");
    }

    #[test]
    fn a_reply_gives_the_name_the_address_and_the_texts() {
        let found = services(&answer(Some([192, 168, 1, 20])), HUE, SENDER);
        assert_eq!(found.len(), 1);
        assert_eq!(found[0].name, "Hue Bridge.1");
        assert_eq!(found[0].address, IpAddr::from([192, 168, 1, 20]));
        assert_eq!(found[0].text("BridgeId"), Some("001788fffe123456"));
        assert_eq!(found[0].text("missing"), None);
        // Bez adresu w pakiecie liczy się nadawca.
        assert_eq!(services(&answer(None), HUE, SENDER)[0].address, SENDER);
        assert!(services(&answer(None), "_wled._tcp.local", SENDER).is_empty());
        assert!(services(&question(HUE), HUE, SENDER).is_empty());
        // Nikt z zewnątrz nie podsunie adresu z internetu.
        assert!(services(&answer(Some([8, 8, 8, 8])), HUE, SENDER).is_empty());
    }

    #[test]
    fn broken_packets_are_ignored() {
        let packet = answer(Some([192, 168, 1, 20]));
        for size in 0..packet.len() {
            services(&packet[..size], HUE, SENDER);
        }
        for at in 0..packet.len() {
            for value in [0, 1, 63, 64, 0xc0, 0xff] {
                let mut packet = packet.clone();
                packet[at] = value;
                services(&packet, HUE, SENDER);
            }
        }
        // Wskaźnik na samego siebie.
        let mut looped = vec![0, 0, 0x84, 0, 0, 0, 0, 1, 0, 0, 0, 0];
        looped.extend([0xc0, 12, 0, 12]);
        assert!(services(&looped, HUE, SENDER).is_empty());
    }
}
