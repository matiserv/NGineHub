//! Te same nagrania z pełnym opisem konfiguracji i bez punktów końcowych.

use std::collections::BTreeSet;

use super::super::{Capture, Description, Part, Place, Problem, Recording, Row, Wanted, read};
use super::*;
use crate::privacy::tests::corpus::{
    self, Act, MS, PEOPLE, Person, Scene, Step, TOOLS, Tool, assert_absent, consumer, keyboard,
    mouse, vendor,
};
use crate::privacy::{Class, Reason};
use crate::trace::Kind;

const NONE: fn(u8) -> bool = |_| false;

/// Nagranie, w którym opis konfiguracji wymienia tylko punkty z `is_listed`.
/// Tak wygląda opis złożony w Windows.
fn listing_only(file: &[u8], is_listed: impl Fn(u8) -> bool) -> Vec<u8> {
    let mut file = file.to_vec();
    let mut at = 0;
    while let Some(part) = file.get_mut(at..at + 7) {
        if let [7, kind @ 5, endpoint, 3, 64, 0, 1] = part
            && !is_listed(*endpoint)
        {
            // Nieznany opis każdy czytnik pomija.
            *kind = 0xee;
        }
        at += 1;
    }
    file
}

fn open(scene: &Scene, file: &[u8]) -> Result<Capture, Problem> {
    let wanted = Wanted {
        model: scene.model,
        connected: &[],
        serials: &[],
    };
    read(file, &wanted)
}

/// Raport ze wszystkim, co użytkownik może dołączyć.
fn everything(scene: &Scene, file: &[u8]) -> Option<Recording> {
    let mut capture = match open(scene, file) {
        Err(Problem::NoRequests) => return None,
        other => other.unwrap_or_else(|why| panic!("{}: {why:?}", scene.name)),
    };
    capture.store_mut().include_all(true);
    let consent = capture.store_mut().agree();
    Some(capture.finish(consent))
}

fn parts(recording: &Option<Recording>) -> impl Iterator<Item = &Part> {
    let units = recording.iter().flat_map(|one| &one.units);
    units.flat_map(|unit| &unit.parts)
}

/// Miejsce, rodzaj i treść każdej operacji w raporcie.
type Shown = (String, &'static str, u32, u32, String);

fn shown(recording: &Option<Recording>) -> BTreeSet<Shown> {
    let ops = parts(recording).flat_map(|part| {
        let rows = part.groups.iter().flat_map(|(_, rows)| rows);
        rows.filter_map(|row| match row {
            Row::Op(op) => Some((
                part.place.name(),
                op.kind.symbol(),
                op.length,
                op.hidden,
                op.contents(),
            )),
            _ => None,
        })
    });
    ops.collect()
}

fn text(recording: &Option<Recording>) -> String {
    let mut text = String::new();
    for part in parts(recording) {
        text += &format!("{} {:?}\n", part.place.name(), part.matched);
        for line in part.quiet.iter().map(crate::privacy::Quiet::line) {
            text += &format!("{line}\n");
        }
        for row in part.groups.iter().flat_map(|(_, rows)| rows) {
            text += &format!("{}\n", row.line());
        }
    }
    text
}

fn has(text: &str, wanted: &[u8]) -> bool {
    corpus::contains(text.as_bytes(), &corpus::spellings(wanted)[1])
}

fn count(recording: &Recording, reason: Reason) -> u64 {
    recording.tally.count(reason)
}

fn padded(bytes: &[u8], length: usize) -> Vec<u8> {
    let mut data = bytes.to_vec();
    data.resize(length, 0);
    data
}

fn hid(class: [u8; 3], collections: &[Vec<u8>]) -> corpus::Interface {
    corpus::Interface {
        class,
        collections: collections.to_vec(),
    }
}

/// Zwykły interfejs HID.
fn plain(collections: &[Vec<u8>]) -> corpus::Interface {
    hid([3, 0, 0], collections)
}

const UNKNOWN: (u16, u16) = (0x1234, 0x5678);
const LOGITECH: (u16, u16) = (0x046d, 0xc08b);

fn scene(model: (u16, u16), interfaces: &[corpus::Interface], steps: &[Step]) -> Scene {
    Scene {
        name: "endpoints",
        model,
        serial: "SN12AB34C",
        interfaces: interfaces.to_vec(),
        steps: steps.to_vec(),
        forbidden: Vec::new(),
        conditional: Vec::new(),
        useful: Vec::new(),
    }
}

fn step(at: u64, interface: u8, act: Act, data: &[u8]) -> Step {
    Step {
        at: at * MS,
        interface,
        act,
        data: data.to_vec(),
    }
}

/// Pytanie i odpowiedź z numerem raportu na początku.
fn ask(at: u64, interface: u8, length: usize, question: &[u8], reply: &[u8]) -> [Step; 2] {
    [
        step(at, interface, Act::Write, &padded(question, length)),
        step(at + 2, interface, Act::Read, &padded(reply, length)),
    ]
}

/// Nagranie, w którym żaden punkt końcowy nie ma właściciela.
fn unlisted(scene: &Scene) -> Vec<u8> {
    listing_only(&corpus::pcap(scene, &PEOPLE[0], Tool::UsbPcap), NONE)
}

/// Program pyta, gdzie jest funkcja DPI. Bez tego HID++ zostaje ukryte.
fn lookup(at: u64, interface: u8, slot: u8) -> [Step; 2] {
    let question = hidpp(0x11, &[0, 0x0a, 0x22, 0x01]);
    ask(at, interface, 20, &question, &hidpp(0x11, &[0, 0x0a, slot]))
}

fn hidpp(report: u8, bytes: &[u8]) -> Vec<u8> {
    let length = if report == 0x10 { 7 } else { 20 };
    padded(&[&[report, 0xff], bytes].concat(), length)
}

/// Prywatny tekst z klawiatury, tak jak w korpusie.
fn typing(at: u64, interface: u8, id: u8, who: &Person) -> Vec<Step> {
    let codes = who.keys().into_iter().enumerate();
    let steps = codes.flat_map(|(n, code)| {
        let at = at + n as u64 * 90 + who.delay / MS;
        let report = |code| {
            let report = [id, 0, 0, code, 0, 0, 0, 0, 0];
            report[usize::from(id == 0)..].to_vec()
        };
        [
            step(at, interface, Act::Read, &report(code)),
            step(at + 40, interface, Act::Read, &report(0)),
        ]
    });
    steps.collect()
}

#[test]
fn removed_endpoints_never_show_more_than_the_full_configuration() {
    type Listed = fn(u8) -> bool;
    let all = PEOPLE.map(|who| corpus::scenes(&who));
    let (mut useful, mut found) = (0, 0);
    for (n, a) in all[0].iter().enumerate() {
        for tool in TOOLS {
            for (what, is_listed) in [
                ("no endpoints", NONE),
                ("only to the device", |one| one < 0x80),
                ("only from the device", |one| one >= 0x80),
                ("only the first interface", |one| one & 0x7f == 1),
            ] as [(&str, Listed); 4]
            {
                let name = format!("{} {tool:?}, {what}", a.name);
                let texts = [0, 1].map(|person| {
                    let scene = &all[person][n];
                    let file = corpus::pcap(scene, &PEOPLE[person], tool);
                    let full = everything(scene, &file);
                    let less = everything(scene, &listing_only(&file, is_listed));
                    let (more, less_shown) = (shown(&full), shown(&less));
                    let extra: Vec<_> = less_shown.difference(&more).collect();
                    assert!(extra.is_empty(), "{name}: {extra:02X?}");
                    let text = text(&less);
                    assert_absent(&name, text.as_bytes(), &scene.forbidden);
                    let mut wanted = scene.useful.iter().chain(&scene.conditional);
                    useful += scene.useful.len() + scene.conditional.len();
                    found += wanted.by_ref().filter(|one| has(&text, one)).count();
                    text
                });
                assert_eq!(texts[0], texts[1], "{name}");
            }
        }
    }
    // Wykluczanie ma też do czegoś służyć: w tych rozmowach rozpoznaje wszystko.
    assert_eq!(found, useful);
}

/// Powtarzalna losowość.
struct Dice(u64);

impl Dice {
    fn roll(&mut self, sides: usize) -> usize {
        self.0 = self
            .0
            .wrapping_mul(6_364_136_223_846_793_005)
            .wrapping_add(1);
        (self.0 >> 33) as usize % sides
    }

    fn pick<'a, T>(&mut self, all: &'a [T]) -> &'a T {
        &all[self.roll(all.len())]
    }
}

/// Dowolne interfejsy i dowolna rozmowa zgodna z opisami. Bajty powtarzają się
/// tak często, żeby zdarzenia udawały odpowiedzi.
fn random_scene(dice: &mut Dice) -> Scene {
    let pool = [
        plain(&[keyboard(0)]),
        plain(&[mouse(0)]),
        plain(&[keyboard(1), consumer(3)]),
        plain(&[vendor(0xff00, 1, 0x10, 6), vendor(0xff00, 2, 0x11, 19)]),
        plain(&[keyboard(1), vendor(0xff00, 2, 0x11, 19)]),
        plain(&[vendor(0xff00, 2, 0x11, 19)]),
        plain(&[vendor(0xff60, 0x61, 0, 32)]),
        plain(&[vendor(0xff13, 1, 0, 32)]),
        plain(&[vendor(0xff13, 1, 0, 8)]),
        plain(&[vendor(0xff13, 1, 1, 8)]),
        plain(&[vendor(0xff13, 1, 0x20, 2), vendor(0xff13, 2, 0x21, 8)]),
        hid([3, 1, 1], &[keyboard(0)]),
    ];
    let count = 2 + dice.roll(2);
    let interfaces: Vec<_> = (0..count).map(|_| dice.pick(&pool).clone()).collect();
    let model = *dice.pick(&[UNKNOWN, LOGITECH, (0x3434, 0x0110)]);
    let mut at = 1000;
    // Zwykłe tempo albo tyle pytań naraz, że nie mieszczą się w pamięci. Dłuższą
    // listę raport by skrócił i nie dałoby się jej porównać.
    let (length, pauses) = *dice.pick(&[
        (120, &[1, 1, 3, 40, 90, 130, 700][..]),
        // Przerwy, po których polecenia nie są już reakcją na klawisze.
        (120, &[1, 2, 5, 2500, 4000]),
        (120, &[1, 3, 20, 60]),
        (190, &[1, 2]),
    ]);
    let steps = (0..length).map(|_| {
        at += dice.pick(pauses);
        let n = dice.roll(count);
        let collection = dice.pick(&interfaces[n].collections);
        let sizes = sizes(collection).unwrap();
        let size = dice.pick(&sizes);
        let act = match size.way {
            Way::Input => Act::Read,
            Way::Output => Act::Write,
            Way::Feature if dice.roll(2) == 0 => Act::SetFeature,
            Way::Feature => Act::GetFeature,
        };
        let mut data = vec![size.id];
        for place in 0..size.bits / 8 {
            data.push(match (model, place) {
                (LOGITECH, 0) => 0xff,
                (LOGITECH, 2) => *dice.pick(&[3, 0x0a, 0x1a, 0x5a]),
                (_, 0..5) => *dice.pick(&[0, 3, 0x0a, 0x0e]),
                _ if place < 7 => dice.roll(256) as u8,
                _ => 0,
            });
        }
        if model == LOGITECH && data.len() >= 7 && dice.roll(3) == 0 {
            // Pytanie o miejsce funkcji: nazwa, numer seryjny, pamięć, DPI.
            data[2..4].copy_from_slice(&[0, *dice.pick(&[3, 0x0a])]);
            let feature = *dice.pick(&[[0, 3], [0, 5], [0x81, 0], [0x22, 1]]);
            let answer = [*dice.pick(&[3, 0x0a, 0x0e]), 0];
            data[4..6].copy_from_slice(if act == Act::Read { &answer } else { &feature });
        }
        let is_bare = act == Act::Read && size.id == 0;
        step(at, n as u8, act, &data[usize::from(is_bare)..])
    });
    let steps: Vec<_> = steps.collect();
    scene(model, &interfaces, &steps)
}

#[test]
fn any_conversation_shows_no_more_without_its_endpoints() {
    let (mut hidden, mut matched) = (0, 0);
    // Dalsze kiedyś pokazywały więcej: 20 000 rozmów trwa za długo na każdy raz.
    for seed in (0..400).chain([1105, 2071, 5594, 6619, 14316]) {
        let mut dice = Dice(seed);
        let scene = random_scene(&mut dice);
        let file = corpus::pcap(&scene, &PEOPLE[0], Tool::UsbPcap);
        let mask = dice.roll(64);
        let is_listed = |one: u8| {
            let place = usize::from(one & 0x7f) - 1 + if one < 0x80 { 3 } else { 0 };
            seed % 2 == 1 && place < 6 && mask & 1 << place != 0
        };
        let full = shown(&everything(&scene, &file));
        let less = everything(&scene, &listing_only(&file, is_listed));
        let extra: Vec<_> = shown(&less).difference(&full).cloned().collect();
        assert!(extra.is_empty(), "{seed}: {extra:02X?}");
        let less = less.iter();
        hidden += less.clone().filter(|one| one.lacks_replies()).count();
        let parts = less.flat_map(|one| &one.units).flat_map(|unit| &unit.parts);
        matched += parts.filter(|part| !part.matched.is_empty()).count();
    }
    // Losowanie sprawdziło obie możliwości, a nie same puste nagrania.
    assert!(hidden > 50 && matched > 50, "{hidden} {matched}");
}

/// Urządzenie podobne do G502 HERO: mysz bez numerów, a obok klawiatura,
/// multimedia i HID++.
fn mouse_with_hidpp() -> [corpus::Interface; 2] {
    let mixed = [
        keyboard(1),
        consumer(3),
        vendor(0xff00, 1, 0x10, 6),
        vendor(0xff00, 2, 0x11, 19),
    ];
    [hid([3, 1, 2], &[mouse(0)]), plain(&mixed)]
}

#[test]
fn hidpp_replies_are_shown_and_keys_from_the_same_endpoint_are_not() {
    let long = hidpp(0x11, &[0x0c, 0x3a, 0, 6, 0x40]);
    let short = hidpp(0x10, &[0x0c, 0x2a, 1]);
    let mut steps = typing(900, 1, 1, &PEOPLE[0]);
    steps.extend(lookup(100, 1, 0x0c));
    steps.extend(ask(1000, 1, 20, &long, &long));
    steps.extend(ask(1100, 1, 7, &short, &short));
    steps.push(step(1105, 0, Act::Read, &[1, 0x5b, 0x93]));
    steps.sort_by_key(|one| one.at);
    let scene = scene(LOGITECH, &mouse_with_hidpp(), &steps);
    let found = everything(&scene, &unlisted(&scene));
    let text = text(&found);
    assert_eq!(text.matches("11 FF 0C 3A 00 06 40").count(), 2, "{text}");
    assert!(!has(&text, &[0x5b, 0x93]) && !has(&text, &PEOPLE[0].keys()[..3]));
    let part = parts(&found).next().unwrap();
    assert_eq!(
        (part.place, &part.matched[..]),
        (Place::Interface(1), &[2, 0x82][..])
    );
    assert_eq!(part.description, Description::Recording);
    assert_eq!(count(found.as_ref().unwrap(), Reason::Undescribed), 0);
}

#[test]
fn commands_sent_through_an_endpoint_find_their_interface() {
    // Klawiatura też ma raport do urządzenia: diody blokad.
    let lights = [0x75, 1, 0x95, 8, 0x05, 8, 0x19, 1, 0x29, 8, 0x91, 2, 0xc0];
    let mut keys = keyboard(0);
    keys.pop();
    keys.extend(lights);
    let interfaces = [hid([3, 1, 1], &[keys]), plain(&[vendor(0xffc0, 1, 0, 64)])];
    let command = padded(&[0, 0x2d, 2, 1, 0x12, 0x24], 65);
    let steps = [
        step(1000, 0, Act::Write, &[0, 2]),
        step(1100, 1, Act::Write, &command),
    ];
    let scene = scene((0x1038, 0x1836), &interfaces, &steps);
    let found = everything(&scene, &unlisted(&scene));
    assert!(has(&text(&found), &[0x2d, 2, 1, 0x12, 0x24]));
    let part = parts(&found).next().unwrap();
    assert_eq!(
        (part.place, &part.matched[..]),
        (Place::Interface(1), &[2][..])
    );
    // Caps Lock zdradza pisanie, więc zostaje z niego sam licznik.
    assert_eq!(count(found.as_ref().unwrap(), Reason::Locks), 1);
}

/// Polecenie przez punkt sterujący. Ma znanego właściciela, więc nagranie
/// zawsze ma o czym mówić.
fn known_command() -> Step {
    step(500, 0, Act::GetFeature, &hidpp(0x11, &[0x77, 0x78, 0x79]))
}

/// Same punkty bez właściciela: nic z nich nie zostaje, tylko licznik.
fn assert_all_hidden(scene: &Scene) {
    let quiet = Scene {
        steps: vec![known_command()],
        ..scene.clone()
    };
    let file = unlisted(scene);
    let mut capture = open(scene, &file).unwrap();
    let mut without = open(&quiet, &unlisted(&quiet)).unwrap();
    let expected = everything(&quiet, &unlisted(&quiet));
    let found = everything(scene, &file);
    assert_eq!(shown(&found), shown(&expected));
    assert_eq!(capture.store().available(), without.store().available());
    let recording = capture.finish(None);
    let packets = scene.steps.len() as u64 - 1;
    assert_eq!(count(&recording, Reason::Undescribed), packets);
    let forbidden = |one: &Recording| one.tally.class(Class::Forbidden);
    assert_eq!(
        forbidden(&recording) - packets,
        forbidden(&without.finish(None))
    );
    assert!(recording.lacks_replies());
    assert!(parts(&found).all(|part| part.matched.is_empty()));
    // Bez tego jednego polecenia nagranie nie ma czego pokazać i mówi to wprost.
    let nothing = Scene {
        steps: scene.steps[1..].to_vec(),
        ..scene.clone()
    };
    assert_eq!(
        open(&nothing, &unlisted(&nothing)).err(),
        Some(Problem::NoRequests)
    );
}

/// Długa rozmowa obu bliźniaków w losowej kolejności: pytania, odpowiedzi
/// i zdarzenia o obu numerach.
fn twin_steps(dice: &mut Dice, interfaces: usize, length: usize) -> Vec<Step> {
    let mut steps = vec![known_command()];
    for n in 0..length as u64 {
        let act = *dice.pick(&[Act::Write, Act::Read]);
        let report = *dice.pick(&[0x10, 0x11]);
        let data = hidpp(report, &[*dice.pick(&[1, 0x0c]), 0x3a, 0xa7, n as u8]);
        steps.push(step(1000 + 7 * n, dice.roll(interfaces) as u8, act, &data));
    }
    steps
}

#[test]
fn interfaces_with_identical_reports_stay_ambiguous_and_hidden() {
    let twin = plain(&[vendor(0xff00, 1, 0x10, 6), vendor(0xff00, 2, 0x11, 19)]);
    for seed in 0..40 {
        let mut dice = Dice(seed);
        let length = *dice.pick(&[1, 2, 10, 600]);
        let steps = twin_steps(&mut dice, 2, length);
        for model in [LOGITECH, UNKNOWN] {
            assert_all_hidden(&scene(model, &[twin.clone(), twin.clone()], &steps));
        }
    }
}

#[test]
fn a_keyboard_shaped_like_a_vendor_interface_stays_hidden_with_it() {
    // Bez numerów po 8 bajtów, z numerem 01 i mysz: treść nie mówi, czyj to
    // raport, więc nie wolno pokazać żadnego.
    for (id, private, public) in [
        (0, keyboard(0), vendor(0xff13, 1, 0, 8)),
        (1, keyboard(1), vendor(0xff13, 1, 1, 8)),
    ] {
        let texts = PEOPLE.map(|who| {
            let length = 8 + usize::from(id != 0);
            let mut steps = typing(3000, 0, id, &who);
            // Bez polecenia sprzed pisania nagranie byłoby puste.
            steps.push(step(500, 1, Act::Write, &padded(&[id, 9, 0x22, 0x5d], 9)));
            for (n, code) in who.keys().into_iter().enumerate() {
                let at = 3010 + 90 * n as u64;
                // Odpowiedź producenta i klawisz, który ją udaje.
                let head = [id, 7, 0x21, 0x5c, 0x40];
                let reply = &head[usize::from(id == 0)..];
                steps.push(step(at, 1, Act::Write, &padded(&head, 9)));
                steps.push(step(at + 2, 1, Act::Read, &padded(reply, length)));
                let key = [reply, &[code, 0xa9]].concat();
                steps.push(step(at + 4, 0, Act::Read, &padded(&key, length)));
            }
            steps.sort_by_key(|one| one.at);
            let interfaces = [&private, &public].map(|one| plain(std::slice::from_ref(one)));
            let mut scene = scene(UNKNOWN, &interfaces, &steps);
            let keys = who.keys();
            scene.forbidden = keys.iter().map(|code| vec![0x40, *code, 0xa9]).collect();
            scene.forbidden.push(keys);
            let found = everything(&scene, &unlisted(&scene));
            let text = text(&found);
            assert_absent("twin keyboard", text.as_bytes(), &scene.forbidden);
            let ops = shown(&found);
            assert!(ops.iter().all(|(_, kind, ..)| *kind != Kind::Read.symbol()));
            let inputs = steps.iter().filter(|one| one.act == Act::Read).count();
            let hidden = count(found.as_ref().unwrap(), Reason::Undescribed);
            assert_eq!(hidden, inputs as u64);
            text
        });
        assert_eq!(texts[0], texts[1]);
    }
}

#[test]
fn a_mouse_shaped_like_a_vendor_interface_stays_hidden_with_it() {
    let texts = PEOPLE.map(|who| {
        let mut steps = vec![step(500, 1, Act::SetFeature, &[0, 7, 0x21, 0x5c])];
        for (n, byte) in who.bytes.iter().enumerate() {
            let at = 1000 + 8 * n as u64 + who.delay / MS;
            steps.push(step(at, 0, Act::Read, &[byte & 7, *byte, byte ^ 0x5a]));
            steps.push(step(at + 1, 1, Act::Read, &[7, 0x21, 0x5c]));
        }
        let interfaces = [plain(&[mouse(0)]), plain(&[vendor(0xff13, 1, 0, 3)])];
        let mut scene = scene(UNKNOWN, &interfaces, &steps);
        let moves = who
            .bytes
            .iter()
            .map(|byte| vec![byte & 7, *byte, byte ^ 0x5a]);
        scene.forbidden = moves.collect();
        let found = everything(&scene, &unlisted(&scene));
        let text = text(&found);
        assert_absent("twin mouse", text.as_bytes(), &scene.forbidden);
        assert!(!text.contains(" < "), "{text}");
        text
    });
    assert_eq!(texts[0], texts[1]);
}

#[test]
fn a_report_only_one_twin_has_proves_the_owner_from_then_on() {
    let short = vendor(0xff00, 1, 0x10, 6);
    let long = vendor(0xff00, 2, 0x11, 19);
    let interfaces = [plain(&[short, long.clone()]), plain(&[long])];
    // Każda rozmowa pyta o inną funkcję. Taką samą można by pomylić.
    let exchange = |at, interface, report, mark: u8| {
        let data = hidpp(report, &[mark & 0x0f, 0x3a, mark, mark]);
        ask(at, interface, data.len(), &data, &data)
    };
    let mut steps = Vec::new();
    steps.extend(exchange(1000, 0, 0x11, 0x61));
    steps.extend(exchange(1100, 1, 0x11, 0x65));
    for (n, slot) in [2u8, 3, 4].into_iter().enumerate() {
        // Pytania o miejsca funkcji idą raportem, który ma tylko jeden z nich.
        let feature = [[0x22, 0x01], [0x80, 0x60], [0x10, 0x04]][n];
        let question = hidpp(0x10, &[&[0, 0x0a], &feature[..]].concat());
        let reply = hidpp(0x10, &[0, 0x0a, slot]);
        steps.extend(ask(1150 + 10 * n as u64, 0, 7, &question, &reply));
    }
    steps.extend(exchange(1200, 0, 0x10, 0x62));
    steps.extend(exchange(1300, 0, 0x11, 0x63));
    steps.extend(exchange(1400, 1, 0x11, 0x64));
    let scene = scene(LOGITECH, &interfaces, &steps);
    let found = everything(&scene, &unlisted(&scene));
    let text = text(&found);
    for (mark, times) in [(0x61, 0), (0x65, 0), (0x62, 2), (0x63, 2), (0x64, 0)] {
        let shown = format!("3A {mark:02X} {mark:02X}");
        assert_eq!(text.matches(&shown).count(), times, "{mark:02X} in\n{text}");
    }
    assert!(parts(&found).all(|part| part.place == Place::Interface(0)));
    assert_eq!(count(found.as_ref().unwrap(), Reason::Undescribed), 6);
}

#[test]
fn a_third_interface_with_its_own_reports_does_not_help_the_twins() {
    let twin = plain(&[vendor(0xff00, 1, 0x10, 6), vendor(0xff00, 2, 0x11, 19)]);
    let third = plain(&[vendor(0xff43, 1, 0x20, 30)]);
    for seed in 0..20 {
        let mut dice = Dice(seed);
        let mut steps = twin_steps(&mut dice, 2, 200);
        for n in 0..20 {
            let data = padded(&[0x20, 0xc7, 0xc8, 0xc9, n], 31);
            steps.extend(ask(1001 + 70 * u64::from(n), 2, 31, &data, &data));
        }
        steps.sort_by_key(|one| one.at);
        let interfaces = [twin.clone(), twin.clone(), third.clone()];
        let scene = scene(UNKNOWN, &interfaces, &steps);
        let found = everything(&scene, &unlisted(&scene));
        let ops = shown(&found);
        assert!(ops.iter().any(|(place, ..)| place == "if2"));
        let twins = ops.iter().filter(|(place, ..)| place != "if2");
        assert_eq!(twins.count(), 1, "{ops:?}");
        assert_eq!(count(found.as_ref().unwrap(), Reason::Undescribed), 200);
        let matched = parts(&found).filter(|part| !part.matched.is_empty());
        let matched: Vec<_> = matched
            .map(|part| (part.place, part.matched.clone()))
            .collect();
        assert_eq!(matched, [(Place::Interface(2), vec![3, 0x83])]);
    }
}

#[test]
fn twins_that_differ_only_in_bytes_missing_from_the_description_stay_hidden() {
    // Raport 11 drugiego interfejsu ma w opisie 18 bajtów, a jego kolekcja
    // najwyżej 20. Tyle może mieć naprawdę.
    let mut longer = vendor(0xff00, 2, 0x11, 17);
    longer.pop();
    longer.extend([
        0x85, 0x12, 0x95, 19, 0x09, 2, 0x81, 2, 0x09, 2, 0x91, 2, 0xc0,
    ]);
    let interfaces = [plain(&[vendor(0xff00, 2, 0x11, 19)]), plain(&[longer])];
    let mut steps = vec![known_command()];
    for n in 0..50 {
        let data = hidpp(0x11, &[0x0c, 0x3a, n]);
        steps.extend(ask(1000 + 100 * u64::from(n), n % 2, 20, &data, &data));
    }
    for model in [LOGITECH, UNKNOWN] {
        assert_all_hidden(&scene(model, &interfaces, &steps));
    }
}

#[test]
fn one_interface_that_nobody_describes_blocks_every_guess() {
    let long = hidpp(0x11, &[0x0c, 0x3a, 0, 6]);
    let mut steps = lookup(500, 1, 0x0c).to_vec();
    steps.extend((0..20).flat_map(|n| ask(1000 + 50 * n, 1, 20, &long, &long)));
    for class in [
        [3, 0, 0],
        [0, 0, 0],
        [0xff, 0x5d, 1],
        [2, 2, 1],
        [8, 6, 0x50],
    ] {
        let mut interfaces = mouse_with_hidpp().to_vec();
        interfaces.push(hid(class, &[]));
        let scene = scene(LOGITECH, &interfaces, &steps);
        assert_eq!(
            open(&scene, &unlisted(&scene)).err(),
            Some(Problem::NoRequests),
            "{class:02X?}"
        );
        // Punkty z opisu działają jak zawsze.
        let file = corpus::pcap(&scene, &PEOPLE[0], Tool::UsbPcap);
        assert!(has(&text(&everything(&scene, &file)), &long[..6]));
    }
}

fn interface(number: u8, class: u8, endpoints: &[u8]) -> Interface {
    Interface {
        number,
        class,
        is_boot_keyboard: false,
        is_boot_mouse: false,
        endpoints: endpoints.to_vec(),
        ..Interface::default()
    }
}

/// Opis konfiguracji 1: liczy się tylko nagłówek.
fn header(count: usize, value: u8) -> [u8; 9] {
    [9, 2, 9, 0, count as u8, value, 0, 0x80, 0]
}

fn prepared(interfaces: &[Interface], reports: &[(u8, Vec<u8>)]) -> Endpoints {
    let mut endpoints = Endpoints::default();
    endpoints.configure(&header(interfaces.len(), 1), interfaces);
    for (number, descriptor) in reports {
        endpoints.describe(*number, descriptor, true);
    }
    endpoints
}

/// Klawiatura bez numerów i producent z raportem `10` po 7 bajtów.
fn usual() -> Endpoints {
    prepared(
        &[interface(0, 3, &[]), interface(1, 3, &[])],
        &[(0, keyboard(0)), (1, vendor(0xff00, 1, 0x10, 6))],
    )
}

const REPLY: &[u8] = &[0x10, 1, 2, 3, 4, 5, 6];

#[test]
fn a_packet_without_its_contents_decides_nothing() {
    let mut all = usual();
    assert_eq!(all.see(0x82, None), Owner::Unsure(vec![0, 1]));
    assert_eq!(all.see(0x82, Some(&[])), Owner::Unsure(vec![0, 1]));
    assert_eq!(all.owner(0x82), None);
    assert_eq!(all.see(0x82, Some(REPLY)), Owner::Sure);
    assert_eq!(all.owner(0x82), Some(1));
    // Właściciela już znamy, więc ucięty raport ocenia zwykła reguła.
    assert_eq!(all.see(0x82, None), Owner::Sure);
    assert_eq!(all.owner(2), None);
}

#[test]
fn a_report_that_fits_nobody_ends_the_guessing_for_good() {
    let mut all = usual();
    assert_eq!(all.see(0x82, Some(REPLY)), Owner::Sure);
    assert_eq!(all.see(0x82, Some(&REPLY[..5])), Owner::Unsure(vec![0, 1]));
    for endpoint in [0x82, 0x81] {
        assert_eq!(all.see(endpoint, Some(REPLY)), Owner::Unsure(vec![0, 1]));
        assert_eq!(all.owner(endpoint), None);
    }
    // Ponowny odczyt opisów nie zdejmuje blokady.
    all.describe(1, &vendor(0xff00, 1, 0x10, 6), true);
    assert_eq!(all.see(0x82, Some(REPLY)), Owner::Unsure(vec![0, 1]));
    // Polecenia układa komputer, więc sprzeczność w odpowiedziach ich nie dotyczy.
    assert_eq!(all.see(2, Some(REPLY)), Owner::Sure);
}

#[test]
fn two_endpoints_with_one_owner_contradict_each_other() {
    let mut all = usual();
    assert_eq!(all.see(0x82, Some(REPLY)), Owner::Sure);
    assert_eq!(all.see(2, Some(REPLY)), Owner::Sure);
    assert_eq!(all.see(0x83, Some(REPLY)), Owner::Unsure(vec![0, 1]));
    assert_eq!((all.owner(0x82), all.owner(0x83)), (None, None));
    assert_eq!(all.owner(2), Some(1));
}

#[test]
fn doubtful_descriptions_prove_nothing() {
    let interfaces = [interface(0, 3, &[]), interface(1, 3, &[])];
    let reports = [(0, keyboard(0)), (1, vendor(0xff00, 1, 0x10, 6))];
    let is_sure = |mut all: Endpoints| all.see(0x82, Some(REPLY)) == Owner::Sure;
    assert!(is_sure(prepared(&interfaces, &reports)));
    // Opis zapowiada więcej interfejsów, niż wymienia.
    let mut all = prepared(&interfaces, &reports);
    all.configure(&header(3, 1), &interfaces);
    assert!(!is_sure(all));
    // Druga konfiguracja, a potem znowu pierwsza.
    let mut all = prepared(&interfaces, &reports);
    for value in [2, 2, 1, 1] {
        all.configure(&header(2, value), &interfaces);
    }
    assert!(!is_sure(all));
    // Ten sam opis drugi raz niczego nie psuje.
    let mut all = prepared(&interfaces, &reports);
    all.configure(&header(2, 1), &interfaces);
    assert!(is_sure(all));
    // Ucięty opis raportów, raporty z numerem i bez, raport w dwóch kolekcjach.
    let mut all = prepared(&interfaces, &reports);
    all.describe(0, &keyboard(0), false);
    assert!(!is_sure(all));
    for unclear in [
        [keyboard(0), vendor(0xff00, 1, 5, 6)].concat(),
        [vendor(0xff00, 1, 5, 6), vendor(0xff00, 2, 5, 6)].concat(),
        keyboard(0)[..9].to_vec(),
    ] {
        assert!(!is_sure(prepared(
            &interfaces,
            &[(0, unclear), reports[1].clone()]
        )));
    }
    // Tryb BIOS.
    let mut all = prepared(&interfaces, &reports);
    all.give_up();
    assert!(!is_sure(all));
}

#[test]
fn only_interfaces_without_an_endpoint_in_that_direction_are_considered() {
    let interfaces = [interface(0, 3, &[0x81]), interface(1, 3, &[])];
    let mut all = prepared(&interfaces, &[(1, vendor(0xff00, 1, 0x10, 6))]);
    assert_eq!(all.see(0x82, Some(REPLY)), Owner::Sure);
    // W drugą stronę pierwszy interfejs nadal wchodzi w grę, a nie ma opisu.
    assert_eq!(all.see(2, Some(REPLY)), Owner::Unsure(vec![0, 1]));
    // Dźwięk wysyła najwyżej kilka bajtów stanu i niczego nie przyjmuje.
    let interfaces = [interface(0, 1, &[]), interface(1, 3, &[])];
    let mut all = prepared(&interfaces, &[(1, vendor(0xff00, 1, 0x10, 6))]);
    assert_eq!(all.see(0x82, Some(REPLY)), Owner::Unsure(vec![1]));
    assert_eq!(all.see(2, Some(REPLY)), Owner::Sure);
    assert_eq!(all.see(0x83, Some(&[1, 2])), Owner::Sure);
    assert_eq!((all.owner(0x82), all.owner(0x83)), (None, Some(0)));
    let longer = prepared(&interfaces, &[(1, vendor(0xff00, 2, 0x11, 19))]);
    assert!({ longer }.see(0x82, Some(&hidpp(0x11, &[1]))) == Owner::Sure);
}

#[test]
fn a_keyboard_may_also_speak_like_in_the_bios() {
    let mut keys = interface(0, 3, &[]);
    keys.is_boot_keyboard = true;
    let reports = [(0, keyboard(1)), (1, vendor(0xff00, 1, 0, 8))];
    let mut all = prepared(&[keys, interface(1, 3, &[])], &reports);
    assert_eq!(all.see(0x82, Some(&[7; 8])), Owner::Unsure(vec![0, 1]));
    let mut plain = prepared(&[interface(0, 3, &[]), interface(1, 3, &[])], &reports);
    assert_eq!(plain.see(0x82, Some(&[7; 8])), Owner::Sure);
}

#[test]
fn the_size_of_every_report_is_read_from_the_description() {
    let [low, high] = 300u16.to_le_bytes();
    // Push i Pop, długi element, dwa pola jednego raportu.
    let descriptor = [
        &[
            0x06, 0, 0xff, 0x09, 1, 0xa1, 1, 0x75, 8, 0x95, 2, 0x85, 4, 0x81, 2, 0xa4,
        ][..],
        &[
            0x96, low, high, 0x85, 5, 0xb1, 2, 0xb4, 0xfe, 2, 0, 9, 9, 0x81, 2, 0xc0,
        ],
    ]
    .concat();
    let size = |way, id, bits| Size {
        collection: 1,
        way,
        id,
        bits,
    };
    let expected = vec![size(Way::Input, 4, 32), size(Way::Feature, 5, 2400)];
    assert_eq!(sizes(&descriptor), Some(expected));
    for length in 1..descriptor.len() {
        // Ucięty opis nigdy nie udaje całego.
        let is_open = privacy::collections(&descriptor[..length]).is_none();
        assert!(is_open && Reports::of(&descriptor[..length]).is_none());
    }
    for broken in [
        &[0x75][..],
        &[0xb4],
        &[0xc0],
        &[0xfe, 9, 0],
        // Pole poza kolekcją, numer ponad bajt i raport dłuższy od możliwego.
        &[0x75, 8, 0x95, 1, 0x81, 2],
        &[0xa1, 1, 0x86, 0, 1, 0x81, 2, 0xc0],
        &[
            0xa1, 1, 0x77, 0xff, 0xff, 0xff, 0xff, 0x95, 0xff, 0x81, 0, 0xc0,
        ],
    ] {
        assert_eq!(sizes(broken), None);
    }
}
