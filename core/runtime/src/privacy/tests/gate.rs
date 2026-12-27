//! Bufor zgody i ostatnia kontrola.

use std::time::Duration;

use super::*;

const LIMITS: Limits = Limits {
    items: 100,
    bytes: 2000,
    age: Duration::from_secs(600),
};

struct Bench {
    store: Store,
    judge: Judge,
    channel: Channel,
    at: u64,
}

impl Bench {
    fn new(limits: Limits) -> Self {
        let judge = Judge::new((0x1234, 0x5678), []);
        let channel = judge.channel(Spot {
            interface: Some(1),
            usages: vec![(0xff13, 1)],
            inputs: Inputs::Vendor,
            keys: Some(Default::default()),
        });
        Self {
            store: Store::new(limits),
            judge,
            channel,
            at: 0,
        }
    }

    fn send(&mut self, data: &[u8]) -> Option<(Op, Option<ItemId>)> {
        self.put(Kind::Write, data)
    }

    fn put(&mut self, kind: Kind, data: &[u8]) -> Option<(Op, Option<ItemId>)> {
        self.at += 200_000;
        let report = Report {
            at: self.at,
            kind,
            data,
            length: data.len(),
            is_live: false,
            is_polled: false,
        };
        let verdict = self.judge.judge(&self.channel, &report);
        let op = Op::blank(self.at, 0, kind, data.len(), Outcome::Done);
        self.store.accept("if1", &verdict, op)
    }
}

#[test]
fn withheld_data_leaves_only_with_a_fresh_consent() {
    let mut bench = Bench::new(LIMITS);
    let (line, id) = bench.send(&[0, 7, 0x21, 6, 0x40]).unwrap();
    assert_eq!(line.body(), "00 ?5 :unrecognised");
    let id = id.unwrap();
    let store = &mut bench.store;
    assert_eq!((store.class(Class::Conditional), store.available()), (1, 1));
    assert!(store.agree().is_none());
    store.include(id, true);
    assert_eq!(store.included_size(), "00 07 21 06 40".len());
    let consent = store.agree();
    let released = store.release(consent);
    assert_eq!(released.ops[&id].body(), "00 07 21 06 40 :unrecognised");
    // Wybór i zgoda zużyły się razem z raportem.
    assert_eq!(store.groups()[0].included, 0);
    assert!(store.agree().is_none() && store.release(None).ops.is_empty());
}

#[test]
fn a_full_store_loses_data_and_keeps_the_rare_kinds() {
    let mut bench = Bench::new(LIMITS);
    bench.send(&[0, 0x21, 0xc1, 6, 0x40]);
    for n in 0..1000u32 {
        let [a, b, ..] = n.to_le_bytes();
        bench.send(&[&[0, 0x30, a, b][..], &[0x66; 60]].concat());
    }
    let store = &bench.store;
    assert!(store.available() <= LIMITS.items);
    let bytes: usize = store.groups().iter().map(|group| group.bytes).sum();
    assert!(bytes <= LIMITS.bytes);
    assert_eq!(store.lost() + store.available() as u64, 1001);
    let mut groups = store.groups().into_iter();
    let rare = groups.find(|group| group.command == Some(0x21));
    assert_eq!(rare.unwrap().items, 1);
}

#[test]
fn old_data_disappears_also_between_the_choice_and_the_report() {
    let mut bench = Bench::new(Limits {
        age: Duration::from_millis(300),
        ..LIMITS
    });
    bench.send(&[0, 7, 0x21, 6, 0x40]);
    bench.store.include_all(true);
    let consent = bench.store.agree();
    assert!(consent.is_some());
    std::thread::sleep(Duration::from_millis(310));
    assert!(bench.store.release(consent).ops.is_empty());
    assert_eq!((bench.store.available(), bench.store.lost()), (0, 1));
}

#[test]
fn a_reply_that_turns_out_to_be_an_event_is_withdrawn() {
    let mut bench = Bench::new(LIMITS);
    bench.send(&[0, 5, 0x44, 0xd8]);
    let (_, first) = bench.put(Kind::Read, &[5, 0x44, 0xd8, 0x17]).unwrap();
    assert_eq!(bench.store.class(Class::Conditional), 2);
    assert!(bench.put(Kind::Read, &[5, 0x44, 0xd8, 0x18]).is_none());
    let store = &bench.store;
    assert!(store.is_retracted(first.unwrap()));
    let classes = [Class::Safe, Class::Conditional, Class::Forbidden];
    // Pytanie o takim początku też znika, bo „odpowiedzią” był klawisz.
    assert_eq!(classes.map(|class| store.class(class)), [0, 0, 3]);
    assert_eq!(store.available(), 0);
}

#[test]
fn a_number_learned_late_is_hidden_in_what_already_waits() {
    let mut bench = Bench::new(LIMITS);
    bench.send(b"\x00\x07\x21kot-7xq");
    bench.store.hide(&crate::trace::spellings("kot-7xq"));
    let group = bench.store.groups()[0].id;
    let views: Vec<_> = bench.store.items(group).collect();
    assert_eq!(views[0].preview.text(), "00 07 21 ** ** ** ** ** ** **");
}

const UNKNOWN: &str = "[recording 1234:5678 if1 usbpcap]\n";

fn checked(text: &str, guard: &Guard) -> String {
    check(text, guard).into_text()
}

#[test]
fn lines_that_nobody_can_explain_lose_their_bytes() {
    let none = Guard::default();
    for (line, expected) in [
        // Bez zgody, także po dopisaniu albo skasowaniu powodu.
        (
            "> 0.5 00 07 21 06 :unrecognised",
            "> 0.5 00 ?4 :unrecognised",
        ),
        ("> 0.5 07 21 06 +4", "> 0.5 07 ?7 :unrecognised"),
        ("< 0.0 04 05 16 :live-lights", "< 0.0 ?3 :live-lights"),
        ("< 0.0 04 05 16 :input-report", "< 0.0 ?3 :input-report"),
        ("< 0.0 04 05 16 :new-word", "< 0.0 ?0 :unrecognised"),
        ("< 0.0 04 05 16 ! gone", "< 0.0 04 ?3 :unrecognised ! gone"),
        ("< 0.0 0405 16", "< 0.0 ?0 :unrecognised"),
    ] {
        let found = checked(&format!("{UNKNOWN}1.000 {line}\n"), &none);
        assert_eq!(found, format!("{UNKNOWN}1.000 {expected}\n"), "{line}");
    }
    // Znane polecenie nie potrzebuje zgody, ale tylko u tego producenta.
    let dpi = "-1.000 > 0.5 00 2D 02 01 12 24 +59\n";
    let mouse = format!("[traffic 1038:1836#1 if1 FFC0:0001 nginehub]\n{dpi}");
    assert_eq!(checked(&mouse, &none), mouse);
    let other = mouse.replace("1038:1836", "1234:5678");
    assert!(!checked(&other, &none).contains("12 24"));
    let buttons = mouse.replace("2D 02 01", "2A 02 01");
    assert!(checked(&buttons, &none).ends_with("00 2A ?65 :unrecognised\n"));
    // To samo w opisie awarii, który ma własne nagłówki.
    let crash = format!("[crash nginehub]\ntraffic 1234:5678\n{dpi}");
    assert!(!checked(&crash, &none).contains("12 24"));
}

#[test]
fn short_serials_are_scrubbed_as_words_without_rewriting_protocol_numbers() {
    let serials = ["Az", "bcd", "C08B", "ZX7Q2", "AB1234"].map(str::to_owned);
    let guard = Guard {
        serials: &serials,
        receipt: None,
    };
    let text = check(
        "did: AZ BcD c08b zx7q2 ab1234 Aztec\n[traffic 046D:C08B#1 if1 FF00:0002]",
        &guard,
    );
    assert_eq!(
        text.text(),
        "did: ** ** ** ** ** Aztec\n[traffic 046D:C08B#1 if1 FF00:0002]"
    );
}

#[test]
fn short_serials_leave_replay_markers_intact_but_not_free_text() {
    let serials = ["12", "if1", "lines", "answers", "046D:C08B"].map(str::to_owned);
    let guard = Guard {
        serials: &serials,
        receipt: None,
    };
    let section = "[recording 046D:C08B if1 usbpcap unit 12]\nrepeated 12, lines 2\n3.000 > 0.5 11 FF 00 0A 22 01 +14\nanswers 3.000\n3.002 < 0.0 11 FF 00 0A 0C +15\n";
    let prose = "[recording-info 046D:C08B]\nstep 1, at 3.000: if1 12\nrepeated 12, lines 2 extra\n[recording 046D:C08B if1 12]\n";
    let result = check(&format!("{section}{prose}"), &guard);
    assert!(result.text().starts_with(section), "{}", result.text());
    assert!(!result.text()[section.len()..].contains("12"));
    let replay = crate::trace::replay::Replay::from_report(result.text(), "046D:C08B if1").unwrap();
    assert_eq!(replay.left(), 24);
}

#[test]
fn numbers_of_connected_devices_are_removed_from_the_whole_text() {
    let serials = ["SN12AB34C".to_owned()];
    let guard = Guard {
        serials: &serials,
        receipt: None,
    };
    let wide = serials[0].encode_utf16().flat_map(u16::to_le_bytes);
    let wide: Vec<u8> = wide.take(17).collect();
    let secrets = [serials[0].as_bytes().to_vec(), wide];
    let mut lines = vec!["did: my mouse sn12ab34c broke".to_owned()];
    for spelling in secrets.iter().flat_map(|secret| corpus::spellings(secret)) {
        let text = String::from_utf8(spelling).unwrap();
        if !text.contains('\0') {
            lines.push(format!("-1.000 device: read {text} back"));
        }
    }
    let found = checked(&lines.join("\n"), &guard);
    for line in found.lines() {
        let is_whole = line.ends_with(" broke") || line.ends_with(" back");
        assert!(is_whole && line.contains("**"), "{line}");
    }
    corpus::assert_absent("text", found.as_bytes(), &secrets);
    // Zwykłe liczby, opis raportów i kroki zostają.
    let usual = "sent 1360, received 126\n    descriptor 06 00 FF 09 02 A1 01\nstep 1, at 12.345: DPI 800 to 1600";
    assert_eq!(checked(usual, &guard), usual);
}

#[test]
fn quiet_reports_give_only_an_order_of_magnitude() {
    for (count, expected) in [
        (1, "<10"),
        (9, "<10"),
        (10, "<100"),
        (999, "<1000"),
        (1000, "1000+"),
        (123_456, "1000+"),
    ] {
        assert_eq!(volume(count), expected);
    }
    let line = Quiet {
        reason: Reason::Input,
        id: None,
        length: 8,
        count: 57,
    };
    assert_eq!(line.line(), "quiet ?8 :input-report <100");
    for reason in Reason::ALL {
        assert_eq!(Reason::from_code(reason.code()), Some(reason));
    }
}
