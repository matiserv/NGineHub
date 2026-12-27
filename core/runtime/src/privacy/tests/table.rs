//! Cała tabela naraz: warunek, który nie dotyczy samego polecenia, może tylko
//! ograniczać pokazywanie, nigdy ukrywanie.

use std::collections::BTreeSet;

use super::super::policy::{Models, Protocol, Rule, Span, TABLE, Test};
use super::super::ruling::{Function, View};
use super::*;

/// Bajt w miejscu, o którym tabela nic nie wie.
const FILLER: u8 = 0xbb;
/// Dłużej niż najdalszy bajt, który zna tabela.
const LONGEST: usize = 300;
/// Miejsce funkcji HID++ w teście.
const SLOT: u8 = 9;
const STRANGE: (u16, u16) = (0xff77, 7);

struct Bench {
    judge: Judge,
    at: u64,
}

impl Bench {
    fn new(model: (u16, u16)) -> Self {
        Self {
            judge: Judge::new(model, []),
            at: 0,
        }
    }

    /// Nieznane bajty, które widać po zgodzie na wszystko. `None`, gdy nie ma
    /// na co się zgodzić.
    fn put(&mut self, usages: &[(u16, u16)], kind: Kind, data: &[u8]) -> Option<BTreeSet<usize>> {
        self.at += 1000;
        let channel = self.judge.channel(Spot {
            interface: Some(1),
            usages: usages.to_vec(),
            inputs: Inputs::Vendor,
            keys: Some(BTreeSet::new()),
        });
        let report = Report {
            at: self.at,
            kind,
            data,
            length: data.len(),
            is_live: false,
            is_polled: false,
        };
        let verdict = self.judge.judge(&channel, &report);
        let mut op = Op::blank(0, 0, kind, data.len(), Outcome::Done);
        match &verdict {
            Verdict::Conditional(withheld) => withheld.visible.fill(&mut op),
            Verdict::Safe(kept) => kept.visible.fill(&mut op),
            Verdict::Forbidden(_) => return None,
        }
        let masked = |at: &usize| op.masked.iter().any(|range| range.contains(at));
        let seen = (0..op.data.len()).filter(|at| !masked(at) && data[*at] == FILLER);
        Some(seen.collect())
    }

    /// Pytanie o miejsce funkcji i odpowiedź.
    fn learn(&mut self, protocol: &Protocol, feature: u16) {
        let [high, low] = feature.to_be_bytes();
        let question = [0x10, 1, 0, 0x0a, high, low, 0];
        let reply = [0x10, 1, 0, 0x0a, SLOT, 0, 0];
        let own = collection(protocol);
        assert!(self.put(&own, Kind::Write, &question).is_some());
        assert!(self.put(&own, Kind::Read, &reply).is_some());
    }
}

fn model(protocol: &Protocol) -> (u16, u16) {
    match protocol.models {
        Models::Any => (0x1234, 0x5678),
        Models::Vendors(all) => (all[0], 0x9999),
        Models::Of(vendor, all) => (vendor, all[0]),
        Models::List(all) => all[0],
    }
}

fn collection(protocol: &Protocol) -> Vec<(u16, u16)> {
    let first = protocol.usages.first();
    vec![first.map_or((1, 2), |(page, usage)| (*page, usage.unwrap_or(1)))]
}

fn point(data: &mut [u8], span: &Span, address: u16) {
    let address = match span.is_big {
        true => address.to_be_bytes(),
        false => address.to_le_bytes(),
    };
    data[span.address..span.address + 2].copy_from_slice(&address);
    data[span.size] = 1;
}

/// Wpisuje do raportu to, czego wymaga warunek. `choice` wybiera jedną
/// z możliwości.
fn satisfy(data: &mut [u8], test: &Test, choice: usize) {
    match test {
        Test::Is(at, byte) | Test::Bits(at, _, byte) => data[*at] = *byte,
        Test::Any(at, all) => data[*at] = all[choice % all.len()],
        Test::Range(at, from, to) => {
            let count = usize::from(to - from) + 1;
            data[*at] = from + (choice % count) as u8;
        }
        Test::Lit(at, mask) => data[*at] |= mask & mask.wrapping_neg(),
        Test::Inside(span, from, _) | Test::Touches(span, from, _) => point(data, span, *from),
        Test::Feature(_) | Test::Unmapped | Test::By(_) | Test::Long(_) | Test::Sum(_) => {}
    }
}

fn balance(data: &mut [u8], tests: &[Test]) {
    let Some(Test::Sum(wanted)) = tests.iter().find(|test| matches!(test, Test::Sum(_))) else {
        return;
    };
    let last = data.len() - 1;
    let rest = data[..last]
        .iter()
        .fold(0u8, |sum, byte| sum.wrapping_add(*byte));
    data[last] = wanted.wrapping_sub(rest);
}

/// Raport, dla którego obowiązuje ta reguła, a poza poleceniem ma same nieznane
/// bajty. `None`, gdy przy tym wyborze pierwsza jest inna.
fn example(protocol: &Protocol, rule: &Rule, kind: Kind, choice: usize) -> Option<Vec<u8>> {
    let mut data = vec![FILLER; protocol.length.unwrap_or(LONGEST)];
    data[0] = *protocol
        .ids
        .get(choice % protocol.ids.len().max(1))
        .unwrap_or(&1);
    let tests = [protocol.proof, protocol.marks, rule.when];
    for test in tests.into_iter().flatten() {
        satisfy(&mut data, test, choice);
    }
    balance(&mut data, protocol.marks);
    if let Some(index) = protocol.index {
        data[index.unit] = 1;
        if !rule
            .when
            .iter()
            .any(|test| test.place() == Some(index.slot))
        {
            data[index.slot] = SLOT;
        }
    }
    let function = function(rule);
    let view = whole(&data);
    let is_first = match protocol.rule(kind, &view, function) {
        Some(first) => std::ptr::eq(first, rule),
        // Wszystko, o czym nie mówi żadna reguła.
        None => rule.when.is_empty(),
    };
    (is_first && protocol.takes(kind, &view)).then_some(data)
}

/// Wszystkie różne, po jednym na wartość, którą wymienia reguła.
fn examples(protocol: &Protocol, rule: &Rule) -> Vec<(Kind, Vec<u8>)> {
    let mut found = Vec::new();
    for kind in protocol.asks {
        for choice in 0..32 {
            let data = example(protocol, rule, *kind, choice);
            let one = data.map(|data| (*kind, data));
            found.extend(one.filter(|one| !found.contains(one)));
        }
    }
    found
}

fn function(rule: &Rule) -> Function {
    let mut tests = rule.when.iter();
    tests
        .find_map(|test| match test {
            Test::Feature(feature) => Some(Function::Known(*feature)),
            Test::Unmapped => Some(Function::Unmapped),
            _ => None,
        })
        .unwrap_or(Function::None)
}

fn whole(data: &[u8]) -> View<'_> {
    View {
        data,
        has_id: true,
        is_whole: true,
    }
}

/// Ten sam raport ze zmianą, która nie dotyczy polecenia.
fn variants(protocol: &Protocol, rule: &Rule, kind: Kind, data: &[u8]) -> Vec<Variant> {
    let is_command = |at| rule.when.iter().any(|test| test.place() == Some(at));
    let last = rule.when.iter().filter_map(Test::place).max().unwrap_or(0);
    let mut found = vec![("nothing", kind, data.to_vec())];
    if !rule.when.iter().any(|test| matches!(test, Test::By(_))) {
        for other in [Kind::Write, Kind::SetFeature] {
            found.push(("the way it was sent", other, data.to_vec()));
        }
    }
    if !is_command(0) {
        for id in [0, 1, 2, 5, 7, 0x10, 0x3f, 0x99] {
            let mut data = data.to_vec();
            data[0] = id;
            found.push(("report number", kind, data));
        }
    }
    let same = data.len();
    for length in [same - 1, same + 1, 7, 20, 33, 64, 65, 91] {
        if length > last + 1 {
            let mut data = data.to_vec();
            data.resize(length, FILLER);
            found.push(("length", kind, data));
        }
    }
    let tests = protocol.marks.iter().map(|test| ("mark", test));
    for (what, test) in tests.chain(protocol.proof.iter().map(|test| ("proof", test))) {
        let place = match test {
            Test::Sum(_) => same - 1,
            _ => test.place().unwrap_or(0),
        };
        if place != 0 && !is_command(place) {
            for change in [1, 0x40, 0x5a] {
                let mut data = data.to_vec();
                data[place] ^= change;
                found.push((what, kind, data));
            }
        }
    }
    found
}

type Variant = (&'static str, Kind, Vec<u8>);

/// Wszystkie odpowiedzi, które protokół połączy z tym pytaniem. Liczba mówi,
/// o ile dane są przesunięte względem tabeli.
fn replies(protocol: &Protocol, question: &[u8]) -> Vec<(Kind, usize, Vec<u8>)> {
    let answers = protocol.answers.iter().map(|answer| {
        let mut reply = vec![FILLER; protocol.length.unwrap_or(LONGEST)];
        reply[0] = question[0];
        for test in answer.marks {
            satisfy(&mut reply, test, 0);
        }
        for echo in answer.echo {
            reply[echo.reply] = question[echo.ask].wrapping_add(echo.plus);
        }
        // Raport odebrany bez numeru nie ma zera na początku.
        let start = usize::from(answer.by == Kind::Read && reply[0] == 0);
        (answer.by, start, reply[start..].to_vec())
    });
    answers.collect()
}

#[test]
fn no_condition_except_the_command_itself_decides_about_hiding() {
    // Tutaj naprawdę nie da się odróżnić znanego protokołu od obcego, więc
    // decyduje użytkownik.
    let expected = [
        // Numery 10–12 ma tylko HID++, a producent używa też innych protokołów.
        ("HID++ 2.0", "its own", "report number"),
        ("HID++ 2.0", "undescribed", "report number"),
        ("HID++ 2.0", "another", "report number"),
        // Ramka dowolnej marki: poznajemy ją po numerze, długości i sumie, a
        // bez sumy po kolekcji.
        ("Compx", "its own", "report number"),
        ("Compx", "its own", "length"),
        ("Compx", "undescribed", "report number"),
        ("Compx", "undescribed", "length"),
        ("Compx", "undescribed", "mark"),
        ("Compx", "another", "report number"),
        ("Compx", "another", "length"),
        ("Compx", "another", "mark"),
        // Klawiatura dowolnej marki. Poza swoją kolekcją zostaje jej sam kształt
        // raportu, a w obcej nawet on nic nie mówi.
        ("QMK VIA", "undescribed", "the way it was sent"),
        ("QMK VIA", "undescribed", "report number"),
        ("QMK VIA", "undescribed", "length"),
        ("QMK VIA", "another", "nothing"),
        ("QMK VIA", "another", "the way it was sent"),
        ("QMK VIA", "another", "report number"),
        ("QMK VIA", "another", "length"),
        // Bez `AA` i bez `DA` to nie są te protokoły.
        ("SONiX keyboard", "its own", "proof"),
        ("SONiX keyboard", "undescribed", "proof"),
        ("SONiX keyboard", "another", "proof"),
        ("Wooting", "its own", "proof"),
        ("Wooting", "undescribed", "proof"),
        ("Wooting", "another", "proof"),
    ];
    let expected: BTreeSet<_> = expected.into();
    let mut found = BTreeSet::new();
    let mut checked = 0;
    for protocol in TABLE {
        let rest = Rule {
            what: "anything else",
            when: &[],
            ask: protocol.otherwise,
            reply: protocol.otherwise,
            is_light: false,
        };
        let rules = protocol.rules.iter().chain([&rest]);
        for rule in rules.filter(|rule| rule.private().is_some()) {
            let examples = examples(protocol, rule);
            assert!(!examples.is_empty(), "{}: {}", protocol.name, rule.what);
            for (kind, data) in examples {
                let own = collection(protocol);
                let exchange = |usages: &[(u16, u16)], kind, data: &[u8]| {
                    let mut bench = Bench::new(model(protocol));
                    if let Function::Known(feature) = function(rule) {
                        bench.learn(protocol, feature);
                    }
                    let mut seen = vec![bench.put(usages, kind, data).unwrap_or_default()];
                    for (by, start, reply) in replies(protocol, data) {
                        // Każda odpowiedź potrzebuje własnego pytania.
                        bench.put(usages, kind, data);
                        let places = bench.put(usages, by, &reply).unwrap_or_default();
                        seen.push(places.into_iter().map(|at| at + start).collect());
                    }
                    seen
                };
                // To pokazuje sama reguła.
                let usual = exchange(&own, kind, &data);
                let mut places = vec![("its own", own.clone())];
                if !protocol.usages.is_empty() {
                    places.push(("undescribed", Vec::new()));
                }
                // W obcej kolekcji nic nie mówi, że to w ogóle numer funkcji albo
                // polecenie, a wtedy byłoby ukryte wszystko od tego producenta.
                let is_named = !rule.when.is_empty() && function(rule) != Function::Unmapped;
                if !protocol.usages.is_empty() && is_named {
                    places.push(("another", vec![STRANGE]));
                }
                for (place, usages) in places {
                    for (what, kind, data) in variants(protocol, rule, kind, &data) {
                        checked += 1;
                        let seen = exchange(&usages, kind, &data);
                        let is_more = seen.iter().zip(&usual).any(|(a, b)| !a.is_subset(b));
                        if is_more {
                            found.insert((protocol.name, place, what));
                        }
                    }
                }
            }
        }
    }
    assert!(checked > 5_000, "{checked}");
    assert_eq!(found, expected);
}

#[test]
fn a_reply_repeats_more_than_one_byte() {
    // Tu odpowiedź powtarza tylko kod, ale słuchawki nie mają klawiszy, a u
    // HyperX kodem jest też numer raportu.
    let known = ["SteelSeries Arctis", "HyperX mouse"];
    for protocol in TABLE {
        let answers = protocol
            .answers
            .iter()
            .filter(|answer| answer.by == Kind::Read);
        let is_weak = |count: usize| count < 2;
        let count = answers.map(|answer| answer.echo.iter().filter(|echo| echo.ask > 0).count());
        let is_any_weak = count.into_iter().any(is_weak);
        assert_eq!(
            is_any_weak,
            known.contains(&protocol.name),
            "{}",
            protocol.name
        );
    }
}
