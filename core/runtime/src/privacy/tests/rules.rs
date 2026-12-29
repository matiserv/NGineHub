//! Tabela protokołów i zasady wspólne dla wszystkich urządzeń.

use std::collections::BTreeSet;
use std::path::Path;

use super::super::policy::{Models, TABLE, Test, Treat};
use super::*;

const MS: u64 = 1000;
const STRANGER: (u16, u16) = (0x1234, 0x5678);

/// Jedno urządzenie z jedną kolekcją.
struct Bench {
    judge: Judge,
    channel: Channel,
    at: u64,
}

impl Bench {
    fn new(model: (u16, u16), usage: (u16, u16)) -> Self {
        Self::at(model, vec![usage], Inputs::Vendor)
    }

    fn at(model: (u16, u16), usages: Vec<(u16, u16)>, inputs: Inputs) -> Self {
        let judge = Judge::new(model, []);
        let channel = judge.channel(Spot {
            interface: Some(1),
            keys: (!usages.is_empty()).then(BTreeSet::new),
            usages,
            inputs,
        });
        Self {
            judge,
            channel,
            at: 0,
        }
    }

    fn put(&mut self, kind: Kind, data: &[u8]) -> (Class, Option<Op>) {
        self.put_as(kind, data, false)
    }

    fn put_as(&mut self, kind: Kind, data: &[u8], is_live: bool) -> (Class, Option<Op>) {
        self.at += MS;
        let report = Report {
            at: self.at,
            kind,
            data,
            length: data.len(),
            is_live,
            is_polled: false,
        };
        let verdict = self.judge.judge(&self.channel, &report);
        let blank = Op::blank(0, 0, kind, data.len(), Outcome::Done);
        (verdict.class(), verdict.line(blank))
    }

    fn line(&mut self, kind: Kind, data: &[u8]) -> String {
        let (class, op) = self.put(kind, data);
        let line = op.map_or("nothing".into(), |op| op.body());
        format!("{class:?}: {line}")
    }
}

fn padded(data: &[u8], length: usize) -> Vec<u8> {
    let mut data = data.to_vec();
    data.resize(length, 0);
    data
}

/// Po jednym poleceniu z każdego wpisu tabeli. Nowy wpis dostaje tu wiersz,
/// najlepiej z danymi prywatnymi (`BB`), których w wyniku nie widać.
struct Example {
    name: &'static str,
    model: (u16, u16),
    usage: (u16, u16),
    kind: Kind,
    sent: &'static [u8],
    length: usize,
    shown: &'static str,
}

const fn example(
    name: &'static str,
    model: (u16, u16),
    usage: (u16, u16),
    kind: Kind,
    (sent, length): (&'static [u8], usize),
    shown: &'static str,
) -> Example {
    Example {
        name,
        model,
        usage,
        kind,
        sent,
        length,
        shown,
    }
}

const OUT: Kind = Kind::Write;
const SET: Kind = Kind::SetFeature;

#[rustfmt::skip]
const EXAMPLES: &[Example] = &[
    example("HID++ 2.0", (0x046d, 0xc08b), (0xff00, 1), OUT, (&[0x10, 0xff, 0, 0x0a, 0x22, 1], 7), "10 FF 00 0A 22 01 +1"),
    example("Logitech G300", (0x046d, 0xc246), (1, 2), SET, (&[0xf3, 1, 2, 3, 4, 5, 6, 7, 0xbb], 35), "F3 01 02 03 04 05 06 ?35 :key-assignment"),
    example("Logitech G600", (0x046d, 0xc24a), (1, 2), SET, (&[0xf0, 0x80], 4), "F0 80 +2"),
    example("Razer", (0x1532, 0x84), (1, 2), SET, (&[0, 0, 0x1f, 0, 0, 0, 5, 6, 9, 0xbb], 91), "00 00 1F 00 00 00 05 06 09 ?91 :macro"),
    example("Corsair iCUE LINK", (0x1b1c, 0x0c3f), (0xff42, 1), OUT, (&[0, 0, 1, 6, 0, 0xbb], 513), "00 00 01 06 00 ?513 :live-lights"),
    example("Corsair iCUE LINK LCD", (0x1b1c, 0x0c4e), (0xff00, 1), OUT, (&[2, 5, 1, 1, 0, 0, 1, 0, 0xbb], 1024), "02 ?1024 :screen-image"),
    example("Genesis Thor 230", (0x331a, 0x5020), (0xff00,1), SET, (&[8,10,122,1,0xbb],382), "08 0A 7A 01 ?382 :live-lights"),
    example("ASUS Delta S", (0x0b05,0x1943), (0xff00,1), OUT, (&[0xcc,0x60,0x20,0,0,0xbb],64), "CC 60 20 00 00 ?64 :live-lights"),
    example("ASUS Strix Go", (0x0b05,0x18d6), (0xff00,1), SET, (&[0xff,8,0,0xfd,4,0x12,0xf1,3,0x52,1],64), "FF 08 00 FD 04 12 F1 03 52 01 +54"),
    example("Endorfy VIRO", (0x3738,0x0072), (0xff13,1), OUT, (&[6,7,0x80,5,0x5a,3,0,0xd6,0x0c,0],62), "06 07 80 05 5A 03 00 D6 0C +53"),
    example("Logitech GamePanel", (0x046d,0xc222), (0xff00,1), OUT, (&[3,0,0,0xbb],992), "03 ?992 :screen-image"),
    example("MSI Mystic Light 761", (0x0db0, 0x0076), (0xff00, 1), SET, (&[0x51, 0x09, 0x00, 0x01, 0x00, 0x00, 0xf0, 0xbb], 65), "51 ?65 :onboard-memory"),
    example("Cooler Master keyboard", (0x2516, 0x0069), (0xff00, 1), OUT, (&[0x00, 0x56, 0x83, 0x01, 0x00, 0xbb], 65), "00 ?65 :onboard-memory"),
    example("Roccat XP Air", (0x1e7d, 0x2cb2), (0xff03, 1), SET, (&[0x06, 0x00, 0x46, 0x06, 0x19, 0xbb], 65), "06 ?65 :onboard-memory"),
    example("Roccat wireless and audio", (0x1e7d, 0x3a34), (0xff00, 1), OUT, (&[0x8a, 0x07, 0x06, 0xbb], 65), "8A ?65 :onboard-memory"),
    example("Razer audio bridge", (0x1532, 0x0550), (0xff00, 1), OUT, (&[0x02, 0x80, 0x08, 0x00, 0x00, 0x50, 0x41, 0x08, 0xbb], 65), "02 ?65 :onboard-memory"),
    example("Logitech headset", (0x046d, 0x0a1f), (0xff00, 1), OUT, (&[0x00, 0x80, 0xbb], 65), "00 ?65 :onboard-memory"),
    example("Logitech Centurion", (0x046d, 0x0b2e), (0xffa0, 1), OUT, (&[0x01, 0x01, 0x01, 0x04, 0xbb], 65), "01 ?65 :onboard-memory"),
    example("Pulsar Pro profiles", (0x3710, 0x5405), (0xff00, 1), OUT, (&[0x01, 0x01, 0xbb], 65), "01 ?65 :onboard-memory"),
    example("AULA F99 receiver", (0x3554, 0xfa09), (0xff02, 2), OUT, (&[0x13, 0x11, 0xbb], 65), "13 ?65 :onboard-memory"),
    example("Attack Shark keyboard", (0x3151, 0x502d), (0xffff, 2), SET, (&[0, 0x13, 0x00, 0xbb], 65), "00 ?65 :onboard-memory"),
    example("Glorious keyboard profiles", (0x320f, 0x5045), (0xff01, 1), SET, (&[7, 0x05, 0xbb], 65), "07 ?65 :onboard-memory"),
    example("GearHub profiles", (0x3151, 0x4026), (0xff00, 1), SET, (&[0x01, 0x8f, 0xbb], 65), "01 ?65 :onboard-memory"),
    example("Glorious Model I", (0x22d4, 0x1503), (0xff00, 1), SET, (&[0xa0, 0x01, 0xbb], 65), "A0 ?65 :onboard-memory"),
    example("Glorious radio", (0x258a, 0x2011), (0xff00, 1), SET, (&[0x00, 0x01, 0xbb], 65), "00 ?65 :onboard-memory"),
    example("8BitDo Retro", (0x2dc8, 0x5206), (0xff00, 1), SET, (&[0x01, 0x01, 0xbb], 65), "01 ?65 :onboard-memory"),
    example("A4Tech Bloody", (0x09da, 0xfa38), (0xff00, 1), SET, (&[0x01, 0x01, 0xbb], 65), "01 ?65 :onboard-memory"),
    example("HECATE profile", (0x320f, 0x706b), (0xff1c, 1), SET, (&[0x01, 0x06, 0xbb], 65), "01 ?65 :onboard-memory"),
    example("Holtek mouse profiles", (0x04d9, 0xfc7a), (0xff00, 1), SET, (&[0x01, 0x01, 0xbb], 65), "01 ?65 :onboard-memory"),
    example("Endgame OT", (0x3367, 0x1903), (0xffa1, 1), SET, (&[0x00, 0x01, 0xbb], 65), "00 ?65 :onboard-memory"),
    example("Endgame profile fallback", (0x3367, 0x9999), (0xff01, 1), SET, (&[0xa0, 1, 0xbb], 64), "A0 ?64 :key-assignment"),
    example("Corsair channel protocol", (0x1b1c, 0x2b1b), (0xff42, 1), OUT, (&[0, 1, 1, 1, 7, 0, 0xa7, 0x5b, 0x93], 65), "00 ?65 :onboard-memory"),
    example("Corsair Bragi", (0x1b1c, 0x1b93), (0xff42, 1), OUT, (&[0, 8, 6, 0, 9, 0, 0, 0, 0xbb], 65), "00 08 06 00 09 00 00 00 ?65 :live-lights"),
    example("Corsair NXP", (0x1b1c, 0x1b34), (0xffc2, 4), OUT, (&[0, 7, 0x15, 0xbb], 65), "00 07 15 ?65 :name"),
    example("Compx", (0x3554, 0xf58a), (0xff02, 2), OUT, (&[8, 7, 0, 1, 0, 1, 0xbb, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0x89], 17), "08 07 00 01 00 01 ?17 :macro"),
    example("AJAZZ AK820 EVision", (0x320f, 0x505b), (0xff1c, 0x92), OUT, (&[4, 0xfe, 0, 6, 29], 64), "04 ?64 :onboard-memory"),
    example("AJAZZ AK820 Pro TFT", (0x0c45, 0x8009), (0xff68, 1), OUT, (&[0, 0xaa, 0x22, 0x93], 4097), "00 ?4097 :screen-image"),
    example("AJAZZ AK820 Pro", (0x0c45, 0x800a), (0xff13, 1), SET, (&[0, 4, 0x11, 0x22], 65), "00 ?65 :onboard-memory"),
    example("SONiX keyboard", (0x0c45, 0x7680), (0xff68, 0x61), OUT, (&[0, 0xaa, 0x22, 1, 2, 3, 4, 5, 6, 0xbb], 65), "00 AA 22 01 02 03 04 05 06 ?65 :key-assignment"),
    example("QMK VIA", (0x3434, 0x110), (0xff60, 0x61), OUT, (&[0, 5, 0, 2, 3, 0, 0xbb], 33), "00 05 00 02 03 ?33 :key-assignment"),
    example("Wooting", (0x31e3, 0x1322), (0xff55, 1), SET, (&[1, 0xd1, 0xda, 9, 1], 8), "01 D1 DA 09 01 +3"),
    example("ASUS", (0x0b05, 0x18e3), (0xff01, 1), OUT, (&[0, 0x51, 0x21, 1, 2, 3, 4, 0xbb], 65), "00 51 21 01 02 03 04 ?65 :key-assignment"),
    example("SteelSeries mouse on a cable", (0x1038, 0x1836), (0xffc0, 1), OUT, (&[0, 0x2a, 0xbb], 65), "00 2A ?65 :key-assignment"),
    example("SteelSeries wireless mouse", (0x1038, 0x1838), (0xffc0, 1), OUT, (&[0, 0x6a, 0xbb], 65), "00 6A ?65 :key-assignment"),
    example("SteelSeries older mouse", (0x1038, 0x1702), (0xffc0, 1), OUT, (&[0, 0x31, 0xbb], 65), "00 31 ?65 :key-assignment"),
    example("SteelSeries Rival 3", (0x1038, 0x1824), (0xffc0, 1), OUT, (&[0, 7, 0xbb], 65), "00 07 ?65 :key-assignment"),
    example("SteelSeries Prime", (0x1038, 0x182e), (0xffc0, 1), OUT, (&[0, 0x5b, 0xbb], 65), "00 5B ?65 :key-assignment"),
    example("SteelSeries Rival 650 and Rival 3 Wireless", (0x1038, 0x1726), (0xffc0, 1), OUT, (&[0, 0x19, 0xbb], 65), "00 19 ?65 :key-assignment"),
    example("SteelSeries Arctis", (0x1038, 0x12e0), (0xffc0, 1), SET, (&[6, 0x93, 0xbb], 1024), "06 ?1024 :screen-image"),
    example("Apex Pro profile", (0x1038, 0x1628), (0xffc0, 1), SET, (&[0, 0x83, 1, 0xbb], 65), "00 ?65 :onboard-memory"),
    example("SteelSeries Apex", (0x1038, 0x1612), (0xffc0, 1), OUT, (&[0, 0x3a, 0xbb], 643), "00 3A ?643 :live-lights"),
    example("HyperX mouse", (0x03f0, 0x098d), (0xff00, 1), OUT, (&[0xa0, 1, 0xbb], 64), "A0 ?64 :key-assignment"),
    example("Pulsar Sonix", (0x3710, 0x1403), (0xffff, 1), SET, (&[0, 0, 4, 1, 1, 2, 3, 4, 5, 0xbb], 65), "00 00 04 01 01 02 03 04 05 ?65 :key-assignment"),
    example("Lamzu", (0x373e, 0x001c), (0xffff, 1), SET, (&[0, 0, 0, 2, 1, 1, 0], 65), "00 00 00 02 01 01 +59"),
    example("Glorious on a cable", (0x258a, 0x36), (0xff00, 1), SET, (&[4, 0x12, 0xbb], 520), "04 ?520 :onboard-memory"),
    example("Genesis Xenon 770", (0x258a, 0x27), (0xff00, 1), SET, (&[4, 0x12, 0, 0, 0, 0, 0, 1, 0xbb], 520), "04 12 00 00 00 00 00 01 ?520 :key-assignment"),
    example("Genesis Zircon 500", (0x248a, 0x5b2e), (0xff00, 1), SET, (&[0x0c, 1, 0x30, 0xbb], 32), "0C ?32 :macro"),
    example("Endgame Gear 4K", (0x3367, 0x1970), (0xff01,2), SET, (&[0xa1,0x16,0xbb],64), "A1 16 ?64 :key-assignment"),
    example("Endgame Gear 8K", (0x3367, 0x1964), (0xff01, 2), SET, (&[0xa1, 0x12], 64), "A1 12 +62"),
    example("EVision keyboard", (0x3299, 0x4e9f), (0xff1c, 0x92), OUT, (&[4, 0xbb, 0, 0x12, 0xbb], 64), "04 ?64 :live-lights"),
    example("Roccat", (0x1e7d, 0x2c94), (0x000b, 0), SET, (&[4, 1, 2], 3), "04 01 02"),
    example("AORUS K9", (0x1044, 0x7a35), (0xff02, 1), SET, (&[0, 8, 0, 1], 9), "00 08 00 01 +5"),
    example("Dark Project One 87", (0x1a2c, 0x1513), (0xff00, 2), SET, (&[0, 0, 0, 0, 0, 0, 0, 9, 1, 0xbb], 521), "00 00 00 00 00 00 00 09 01 ?521 :key-assignment"),
    example("Dark Project One 87", (0x1a2c, 0x1513), (0xff00, 2), SET, (&[0, 0, 0, 0, 0, 0, 0, 10, 1, 0xbb], 521), "00 00 00 00 00 00 00 0A 01 ?521 :macro"),
    example("Dark Project ALU87", (0x342d, 0xe40f), (0xff01, 1), SET, (&[7, 5, 1, 0xbb], 256), "07 05 01 ?256 :macro"),
    example("Dark Project ALU87", (0x342d, 0xe40f), (0xff01, 1), SET, (&[7, 3, 1, 0xbb], 256), "07 03 01 ?256 :key-assignment"),
    example("Witmod keyboard", (0x0416, 0xc345), (0xff1b, 0x91), OUT, (&[1, 7, 1], 64), "01 07 01 +61"),
    example("Witmod keyboard", (0x0416, 0xc345), (0xff1b, 0x91), OUT, (&[1, 15, 0, 0, 7, 18, 0xbb], 64), "01 0F 00 00 07 12 ?64 :live-lights"),
    example("Witmod keyboard", (0x0416, 0xc345), (0xff1b, 0x91), OUT, (&[1, 0x19, 0, 0, 0, 58, 0xbb], 64), "01 19 00 00 00 3A ?64 :macro"),
    example("Witmod keyboard", (0x0416, 0xc345), (0xff1b, 0x91), OUT, (&[1, 0x18, 0, 0, 0, 58, 0xbb], 64), "01 18 00 00 00 3A ?64 :key-assignment"),
    example("Dark Project KD3B", (0x195d, 0x2061), (0xffc2, 4), OUT, (&[8, 7, 0, 0, 1, 0xbb], 64), "08 07 00 00 01 ?64 :live-lights"),
];

#[test]
fn profiles_have_a_privacy_rule_and_a_recording_scene() {
    use super::corpus::{PEOPLE, scenes};
    let samples = scenes(&PEOPLE[0]);
    for p in TABLE.iter().filter(|p| {
        p.usages.is_empty()
            && p.rules.is_empty()
            && p.ids.is_empty()
            && matches!(p.otherwise, Treat::Drop(Reason::Memory))
    }) {
        let Models::Of(vid, pids) = p.models else {
            continue;
        };
        assert!(samples.iter().any(|s| p.models.has(s.model)), "{}", p.name);
        for &pid in pids {
            let mut bench = Bench::new((vid, pid), (0xff00, 1));
            for kind in [SET, OUT] {
                assert_eq!(
                    bench.put(kind, &padded(&[1, 2, 3, 4, 0xbb], 65)).0,
                    Class::Forbidden,
                    "{}",
                    p.name
                );
            }
        }
    }
    for pid in [0x1988, 0xabcd] {
        let mut bench = Bench::new((0x3367, pid), (0xff01, 1));
        let mut data = padded(&[0xa0], 128);
        data[73] = 0xbb;
        let text = bench.line(SET, &data);
        assert!(
            text.contains(":key-assignment") && !text.contains("BB"),
            "{text}"
        );
    }
}

#[test]
fn corsair_channel_writes_never_expose_profile_fragments() {
    for pid in [0x2b1b, 0x2b42, 0x2b43, 0x2b1c, 0x2b31] {
        let mut bench = Bench::new((0x1b1c, pid), (0xff42, 1));
        for opcode in [6, 7] {
            let frame = padded(&[0, 1, 1, 1, opcode, 0, 0xa7, 0x5b, 0x93], 65);
            assert_eq!(bench.put(OUT, &frame).0, Class::Forbidden);
        }
    }
}

#[test]
fn link_inventory_and_jpeg_chunks_never_offer_private_data() {
    let mut hub = Bench::new((0x1b1c, 0x0c3f), (0xff42, 1));
    for data in [&[0x21, 0, 1, 0xbb][..], &[0xbb; 16]] {
        hub.put(OUT, &padded(&[0, 0, 1, 8, 1], 513));
        let reply = padded(&[&[0, 1, 8, 0][..], data].concat(), 512);
        assert_eq!(hub.put(Kind::Read, &reply).0, Class::Forbidden);
    }
    let mut lcd = Bench::new((0x1b1c, 0x0c4e), (0xff00, 1));
    for index in [0, 1, 31] {
        let sent = padded(&[2, 5, 1, 0, index, 0, 2, 0, 0xbb, 0xee], 1024);
        assert_eq!(lcd.put(OUT, &sent).0, Class::Forbidden);
    }
}

#[test]
fn every_entry_of_the_table_hides_what_its_example_says() {
    let mut names: Vec<_> = TABLE.iter().map(|protocol| protocol.name).collect();
    let mut wrong = Vec::new();
    for one in EXAMPLES {
        let mut bench = Bench::new(one.model, one.usage);
        let sent = padded(one.sent, one.length);
        let line = bench.line(one.kind, &sent);
        let is_expected =
            line == format!("Safe: {}", one.shown) || line == format!("Forbidden: {}", one.shown);
        if !is_expected {
            wrong.push(format!("{}: {line}", one.name));
            continue;
        }
        // Ta sama reguła wystarcza ostatniej kontroli.
        let ((vid, pid), (page, usage)) = (one.model, one.usage);
        let (mark, shown) = (one.kind.symbol(), one.shown);
        let head = format!("[traffic {vid:04X}:{pid:04X}#1 if1 {page:04X}:{usage:04X} test]");
        let text = format!("{head}\n-1.000 {mark} 0.1 {shown}\n");
        assert_eq!(check(&text, &Guard::default()).text(), text, "{}", one.name);
        names.retain(|name| *name != one.name);
    }
    assert!(wrong.is_empty(), "{wrong:#?}");
    assert!(names.is_empty(), "add an example of {names:?}");
}

#[test]
fn every_entry_cites_a_file_and_proves_the_link_of_a_reply() {
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
    for protocol in TABLE {
        let name = protocol.name;
        let source = protocol.source;
        assert!(root.join(source).is_file(), "{name}: {source}");
        // Odpowiedź bez wspólnych bajtów nie różni się od zdarzenia.
        let mut answers = protocol.answers.iter();
        assert!(answers.all(|answer| !answer.echo.is_empty()), "{name}");
        // Dla dowolnego modelu wystarczyłby przypadkowy raport.
        let is_any = matches!(protocol.models, Models::Any);
        assert!(!is_any || !protocol.usages.is_empty(), "{name}");
        for rule in protocol.rules {
            assert!(!rule.when.is_empty() && !rule.what.is_empty(), "{name}");
            // Miejsce funkcji zna tylko protokół z ich spisem.
            let needs_index = |test: &Test| matches!(test, Test::Feature(_) | Test::Unmapped);
            let has_index = protocol.index.is_some();
            assert!(has_index || !rule.when.iter().any(needs_index), "{name}");
            // Czego nie wolno wysłać do raportu, tego urządzenie nie może oddać.
            let is_dropped = matches!(rule.ask, Treat::Drop(_));
            let is_kept = !matches!(rule.reply, Treat::Drop(_) | Treat::Cut(..));
            assert!(!(is_dropped && is_kept), "{name}: {}", rule.what);
        }
    }
}

#[test]
fn the_steelseries_entries_agree_with_the_catalogue_of_mice() {
    let path = "../../integrations/steel/core/data/mice.json";
    let path = Path::new(env!("CARGO_MANIFEST_DIR")).join(path);
    let data = std::fs::read(path).unwrap();
    let data: serde_json::Value = serde_json::from_slice(&data).unwrap();
    let mut checked = 0;
    for profile in data["profiles"].as_array().unwrap() {
        for model in profile["models"].as_array().unwrap() {
            let model = (0x1038, model[0].as_u64().unwrap() as u16);
            let line = |route: &serde_json::Value, rest| {
                let command = route["command"].as_array()?.iter();
                let command = command.map(|byte| byte.as_u64().unwrap() as u8);
                let mut sent: Vec<u8> = std::iter::once(0).chain(command).collect();
                sent.resize(8, rest);
                Some(Bench::new(model, (0xffc0, 1)).line(OUT, &sent))
            };
            let settings = ["dpi", "rate", "battery"].map(|name| &profile[name]["route"]);
            for route in settings.into_iter().chain([&profile["save"]]) {
                if let Some(line) = line(route, 0) {
                    let is_whole = line.starts_with("Safe") && !line.contains('?');
                    assert!(is_whole, "{model:04X?} {line}");
                    checked += 1;
                }
            }
            if let Some(line) = line(&profile["buttons"]["route"], 0xbb) {
                let is_hidden = line.ends_with("?8 :key-assignment") && !line.contains("BB");
                assert!(is_hidden, "{model:04X?} {line}");
                checked += 1;
            }
        }
    }
    assert!(checked > 200, "{checked}");
}

#[test]
fn reports_that_may_be_input_are_refused_whatever_they_say() {
    let question = [7, 0x21, 0xc1, 6];
    let numbers = Inputs::Numbers([7].into());
    for (inputs, expected) in [
        (Inputs::Unknown, Class::Forbidden),
        (Inputs::User, Class::Forbidden),
        (Inputs::Vendor, Class::Conditional),
        (numbers.clone(), Class::Conditional),
    ] {
        let mut bench = Bench::at(STRANGER, vec![(0xff13, 1)], inputs.clone());
        assert_eq!(bench.put(OUT, &question).0, Class::Conditional);
        let reply = bench.put(Kind::Read, &question);
        assert_eq!(reply.0, expected, "{inputs:?}");
        assert_eq!(reply.1.is_none(), expected == Class::Forbidden);
    }
    // Ten sam interfejs, ale numer należy do klawiatury.
    let mut bench = Bench::at(STRANGER, vec![(0xff13, 1), (1, 6)], numbers);
    let question = [1, 0x21, 0xc1, 6];
    bench.put(OUT, &question);
    assert_eq!(bench.put(Kind::Read, &question).0, Class::Forbidden);
    // Stan pobrany na żądanie to nadal stan klawiszy.
    let mut bench = Bench::new(STRANGER, (0xff13, 1));
    bench.put(OUT, &question);
    let polled = Report {
        at: bench.at + MS,
        kind: Kind::Read,
        data: &question,
        length: 4,
        is_live: false,
        is_polled: true,
    };
    let verdict = bench.judge.judge(&bench.channel, &polled);
    assert_eq!(verdict.reason(), Some(Reason::Input));
}

#[test]
fn a_reply_needs_its_own_recent_question() {
    let question = [7, 0x21, 0xc1, 6];
    let class = |bench: &mut Bench, data: &[u8]| bench.put(Kind::Read, data).0;
    let mut bench = Bench::new(STRANGER, (0xff13, 1));
    assert_eq!(class(&mut bench, &question), Class::Forbidden);
    bench.put(OUT, &question);
    // Inne polecenie, za krótkie powtórzenie i zdarzenie z jednym takim bajtem.
    for other in [[7, 0x22, 0xc1, 6], [7, 0x21, 0xc2, 6], [7, 9, 9, 9]] {
        assert_eq!(class(&mut bench, &other), Class::Forbidden);
    }
    assert_eq!(class(&mut bench, &question), Class::Conditional);
    // Jedno pytanie ma jedną odpowiedź.
    assert_eq!(class(&mut bench, &question), Class::Forbidden);
    bench.put(OUT, &question);
    bench.at += 1_100 * MS;
    assert_eq!(class(&mut bench, &question), Class::Forbidden);
    // Pytanie z innego interfejsu nie wystarczy.
    let question = [7, 0x23, 0xc1, 6];
    bench.put(OUT, &question);
    bench.channel = bench.judge.channel(Spot {
        interface: Some(2),
        usages: vec![(0xff13, 1)],
        inputs: Inputs::Vendor,
        keys: Some(BTreeSet::new()),
    });
    assert_eq!(class(&mut bench, &question), Class::Forbidden);
}

/// Zdarzenie z tym samym pierwszym bajtem nie jest odpowiedzią i nie zabiera
/// pytania prawdziwej.
#[test]
fn an_event_that_starts_like_a_command_is_not_its_reply() {
    let via = ((0x3434, 0x110), (0xff60, 0x61), 33);
    let steel = ((0x1038, 0x1836), (0xffc0, 1), 65);
    for ((model, usage, length), question, reply) in [
        (via, &[0, 7, 3, 1][..], &[7, 3, 1, 0x55][..]),
        (via, &[0, 1], &[1, 0, 0x0c]),
        (via, &[0, 0x11], &[0x11, 4]),
        (steel, &[0, 0x92], &[0x92, 0x45]),
    ] {
        let mut bench = Bench::new(model, usage);
        assert_eq!(bench.put(OUT, &padded(question, length)).0, Class::Safe);
        let event = padded(&[reply[0], 0x0b, 0x18, 0x11, 0x17], length - 1);
        assert_eq!(bench.line(Kind::Read, &event), "Forbidden: nothing");
        let reply = padded(reply, length - 1);
        assert_eq!(bench.put(Kind::Read, &reply).0, Class::Safe, "{reply:02X?}");
    }
}

#[test]
fn only_bytes_that_our_code_understands_are_included() {
    let compx = |bytes: &[u8]| {
        let mut report = padded(bytes, 17);
        let sum = report.iter().fold(0u8, |sum, byte| sum.wrapping_add(*byte));
        report[16] = 0x55u8.wrapping_sub(sum);
        report
    };
    let new = || Bench::new((0x3554, 0xf58a), (0xff02, 2));
    // Radio podaje za stanem połączenia adres.
    let mut bench = new();
    bench.put(OUT, &compx(&[8, 3]));
    let reply = compx(&[8, 3, 0, 0, 0, 4, 1, 0xa1, 0xb2, 0xc3]);
    let line = bench.line(Kind::Read, &reply);
    assert!(line.starts_with("Safe: 08 03 00 00 00 04 01 ?"), "{line}");
    // Granice pamięci: ustawienia, przyciski, nieznany blok, makra i DPI.
    for (address, is_shown) in [
        (0x004b, true),
        (0x004c, false),
        (0x005e, false),
        (0x0060, false),
        (0x009f, false),
        (0x00a0, true),
        (0x00fc, false),
        (0x0100, false),
        (0x1aff, false),
        (0x1b00, true),
    ] {
        let [high, low] = u16::to_be_bytes(address);
        let (class, op) = new().put(OUT, &compx(&[8, 7, 0, high, low, 1, 0xbb]));
        let is_visible = class == Class::Safe && op.unwrap().contents().contains("BB");
        // O nieznanym miejscu decyduje użytkownik.
        let is_offered = class == Class::Conditional;
        assert_eq!(is_visible, is_shown, "{address:04X}");
        let is_unknown = [0x004c, 0x005e, 0x00fc].contains(&address);
        assert_eq!(is_offered, is_unknown, "{address:04X}");
    }
}

#[test]
fn hidpp_functions_with_names_and_numbers_are_hidden() {
    let long = |bytes: &[u8]| padded(&[&[0x11, 0xff], bytes].concat(), 20);
    for feature in [0x0007u16, 0x0021, 0x1815, 0x1c00, 0x8101] {
        let mut bench = Bench::new((0x046d, 0xc08b), (0xff00, 2));
        let [high, low] = feature.to_be_bytes();
        assert_eq!(bench.put(OUT, &long(&[0, 0x0a, high, low])).0, Class::Safe);
        assert_eq!(bench.put(Kind::Read, &long(&[0, 0x0a, 9])).0, Class::Safe);
        for call in [0x0a, 0x1a, 0x3a, 0xfa] {
            let text = long(&[&[9, call][..], b"Anna-PC-Work"].concat());
            for kind in [OUT, Kind::Read, SET] {
                let line = bench.line(kind, &text);
                assert!(
                    line.starts_with("Forbidden") && !line.contains("41"),
                    "{line}"
                );
            }
        }
    }
}

/// Program pyta o stan klawiszy, a klawisz przychodzi przed odpowiedzią.
#[test]
fn a_key_between_a_question_and_its_reply_hides_the_reply() {
    let question = padded(&[0, 0x0a, 0xe1, 0xe2], 33);
    let state = padded(&[0x0a, 0xe1, 0xe2, 0x17], 32);
    for (late, is_recalled) in [(5, true), (90, true), (700, false)] {
        let mut bench = Bench::new(STRANGER, (0xff13, 1));
        let keyboard = bench.judge.channel(Spot {
            interface: Some(0),
            usages: vec![(1, 6)],
            inputs: Inputs::User,
            keys: Some([0].into()),
        });
        bench.at = 5_950 * MS;
        assert_eq!(bench.put(OUT, &question).0, Class::Conditional);
        let asked = bench.at;
        bench.at += late * MS;
        let vendor = std::mem::replace(&mut bench.channel, keyboard);
        let press = Report {
            at: bench.at,
            kind: Kind::Read,
            data: &[0, 0, 0x17, 0, 0, 0, 0, 0],
            length: 8,
            is_live: false,
            is_polled: false,
        };
        let since = bench.judge.judge(&bench.channel, &press).recalls().unwrap();
        // Bez wiersza pytania brak odpowiedzi niczego nie mówi.
        assert_eq!(asked >= since, is_recalled, "{late}");
        assert_eq!(since % 1_000_000, 0);
        bench.channel = vendor;
        assert_eq!(bench.line(Kind::Read, &state), "Forbidden: nothing");
    }
}

/// Za odbiornikiem mogło się pojawić inne urządzenie, a odpowiedź na pytanie
/// o jego tabelę przyszła nie wiadomo skąd.
#[test]
fn an_uncertain_lookup_makes_the_whole_function_table_uncertain() {
    let mut bench = Bench::new((0x046d, 0xc52b), (0xff00, 2));
    let long = |data: &[u8]| padded(&[&[0x11, 1][..], data].concat(), 20);
    let dpi = long(&[9, 0x3a, 0, 6, 0x40, 0xe7]);
    bench.put(Kind::Write, &long(&[0, 0x0a, 0x22, 1]));
    bench.put(Kind::Read, &long(&[0, 0x0a, 9]));
    assert_eq!(bench.put(Kind::Write, &dpi).0, Class::Safe);
    assert_eq!(bench.put(Kind::SetFeature, &dpi).0, Class::Conditional);
    let doubtful = [
        (Kind::Write, long(&[0, 0x0b, 0x1b, 4])),
        (Kind::Read, long(&[0, 0x0b, 9])),
    ];
    for (kind, data) in &doubtful {
        bench.at += MS;
        let report = Report {
            at: bench.at,
            kind: *kind,
            data,
            length: data.len(),
            is_live: false,
            is_polled: false,
        };
        let verdict = bench.judge.overhear(&bench.channel, &report);
        assert_eq!(*kind == Kind::Read, verdict.class() == Class::Forbidden);
    }
    for kind in [Kind::Write, Kind::SetFeature] {
        assert_eq!(bench.put(kind, &dpi).0, Class::Forbidden, "{kind:?}");
    }
}

#[test]
fn a_report_to_a_keyboard_collection_is_its_lights_whatever_its_length() {
    let spot = |keys: &[u8]| Spot {
        interface: Some(1),
        usages: vec![(1, 6), (0xff13, 1)],
        inputs: Inputs::Numbers([7].into()),
        keys: Some(keys.iter().copied().collect()),
    };
    let line = |keys: &[u8], data: &[u8]| {
        let mut bench = Bench::new(STRANGER, (0xff13, 1));
        bench.channel = bench.judge.channel(spot(keys));
        bench.line(OUT, data)
    };
    for length in 2..=9 {
        for id in [0, 1] {
            let lights = padded(&[id, 2], length);
            assert_eq!(line(&[id], &lights), "Forbidden: nothing", "{lights:02X?}");
        }
        let command = padded(&[7, 2], length);
        assert!(line(&[1], &command).starts_with("Conditional"));
    }
}

#[test]
fn a_known_protocol_hides_even_when_the_collection_is_unknown() {
    // Bez strony HID wpis może tylko ukrywać, a o reszcie decyduje użytkownik.
    let mut bench = Bench::at((0x046d, 0xc08b), Vec::new(), Inputs::Unknown);
    let register = [0x10, 0xff, 0x83, 0xb5, 0x20, 0, 0];
    assert_eq!(
        bench.line(OUT, &register),
        "Forbidden: 10 ?7 :serial-number"
    );
    let ping = [0x10, 0xff, 0, 0x1a, 0, 0, 0xbb];
    assert_eq!(bench.put(OUT, &ping).0, Class::Conditional);
}

#[test]
fn hidpp_functions_are_known_only_after_their_lookup() {
    let mut bench = Bench::new((0x046d, 0xc547), (0xff00, 1));
    let long = |bytes: &[u8]| padded(&[&[0x11], bytes].concat(), 20);
    let learn = |bench: &mut Bench, unit, feature: u16, slot| {
        let [high, low] = feature.to_be_bytes();
        bench.put(OUT, &long(&[unit, 0, 0x0a, high, low]));
        bench.put(Kind::Read, &long(&[unit, 0, 0x0a, slot]));
    };
    let dpi = long(&[1, 9, 0x3a, 0, 6, 0x40]);
    // Każda z nich mogłaby pisać nazwę, makro albo litery pod klawiszami.
    assert_eq!(bench.line(OUT, &dpi), "Forbidden: nothing");
    assert_eq!(bench.line(Kind::Read, &dpi), "Forbidden: nothing");
    learn(&mut bench, 1, 0x2201, 9);
    assert_eq!(bench.put(OUT, &dpi).0, Class::Safe);
    // Drugie urządzenie za tym samym odbiornikiem ma własny spis.
    let other = long(&[2, 9, 0x3a, 0, 6, 0x40]);
    assert_eq!(bench.line(OUT, &other), "Forbidden: nothing");
    // Pod tym numerem jest już inne urządzenie, więc stary spis nie obowiązuje.
    learn(&mut bench, 1, 0x8100, 9);
    assert_eq!(bench.put(OUT, &long(&[1, 9, 0x5a, 1])).0, Class::Safe);
    let reply = bench.line(Kind::Read, &long(&[1, 9, 0x5a, 0x41, 0x42]));
    assert_eq!(reply, "Forbidden: 11 ?20 :onboard-memory");
}

#[test]
fn our_live_frames_show_only_their_command() {
    let frame = padded(&[0, 0x3a, 0x69, 4, 0xff, 0xff, 0xff], 643);
    for (model, usage) in [((0x1038, 0x1612), (0xffc0, 1)), (STRANGER, (0xff13, 1))] {
        let (class, op) = Bench::new(model, usage).put_as(OUT, &frame, true);
        assert_eq!(class, Class::Safe);
        assert_eq!(op.unwrap().body(), "00 3A ?643 :live-lights");
    }
}

#[test]
fn a_report_cut_by_the_recording_is_not_guessed() {
    let mut bench = Bench::new((0x3434, 0x110), (0xff60, 0x61));
    let data = [0, 7, 3, 1];
    for kind in [OUT, SET, Kind::GetFeature, Kind::Read] {
        let report = Report {
            at: 0,
            kind,
            data: &data,
            length: 33,
            is_live: false,
            is_polled: false,
        };
        let verdict = bench.judge.judge(&bench.channel, &report);
        assert_eq!(verdict.class(), Class::Forbidden);
    }
}

#[test]
fn settings_dragged_for_a_moment_are_not_a_stream() {
    let mut bench = Bench::new(STRANGER, (0xff13, 1));
    // Suwak: 30 raportów na sekundę przez dwie sekundy.
    for n in 0..60u8 {
        bench.at += 32 * MS;
        assert_eq!(bench.put(OUT, &[0, 9, 0x71, n, 1]).0, Class::Conditional);
    }
}
