//! Granice zaufania sprawdzamy na złożonych w pamięci nagraniach.

use super::*;
use crate::trace::Outcome;

#[test]
fn pcapng_sources_never_share_addresses_or_transfers() {
    let mut first = Capture::default();
    first.plug(0, 7, LOGITECH, MOUSE_SHAPE);
    let mut other = Capture::default();
    other.set(500 * MS, 7, 2, 1, &[0x10, 0xff, 0, 0x0a, 0x22, 1, 0]);
    let two_sections = [first.usual(), other.usual()].concat();
    // W jednej sekcji urządzenie na interfejsie 1 i żądanie na drugim USB.
    let mut two_sources = first.usual();
    let offset = Capture::default().usual().len();
    let second = other.usual();
    two_sources.extend(&second[48..84]);
    let mut rest = second[offset..].to_vec();
    let mut next = &mut rest[..];
    while !next.is_empty() {
        let length = Order::Little.u32(next, 4).unwrap() as usize;
        next[8..12].copy_from_slice(&2u32.to_le_bytes());
        next = &mut next[length..];
    }
    two_sources.extend(rest);
    for data in [two_sections, two_sources] {
        assert_eq!(load(&data, LOGITECH, &[]), Err(Problem::NoRequests));
    }
    // Własny w pełni opisany interfejs pozostaje użyteczny mimo innych źródeł.
    let mut b = dpi_session();
    for packet in &mut b.packets {
        packet.at += 4_000 * MS;
    }
    let both = [dpi_session().usual(), b.usual()].concat();
    assert_eq!(load(&both, MOUSE, &[]).unwrap().units.len(), 2);
    let linux = b.write(
        Style::Linux(64, Order::Little),
        Container::Blocks,
        Order::Little,
    );
    let mixed = [dpi_session().usual(), linux, b.usual()].concat();
    let recording = load(&mixed, MOUSE, &[]).unwrap();
    assert_eq!(recording.tool, "mixed");
    assert_eq!(recording.units.len(), 3);
}

#[test]
fn a_new_release_at_the_same_address_cannot_complete_an_old_request() {
    let mut capture = dpi_session();
    capture.set(1500 * MS, 5, 2, 1, &[0x11, 0xff, 0x0c, 0x3a, 0, 7]);
    let mut stale = capture.packets.pop().unwrap();
    capture.plug(2000 * MS, 5, MOUSE, MOUSE_SHAPE);
    for p in &mut capture.packets {
        if p.at >= 2000 * MS && p.data == device(MOUSE, 0x2703) {
            p.data = device(MOUSE, 0x2704);
        }
    }
    stale.at = 2200 * MS;
    capture.packets.push(stale);
    change(&mut capture, 3000 * MS, 5, 8);
    for style in STYLES {
        let order = match style {
            Style::Windows => Order::Little,
            Style::Linux(_, order) => order,
        };
        let data = capture.write(style, Container::Blocks, order);
        let recorded = load(&data, MOUSE, &[]).unwrap();
        assert_eq!(recorded.units.len(), 2, "{style:?}");
        let first = ops(&recorded.units[0], VENDOR);
        assert_eq!(
            Op::parse(first.last().unwrap()).unwrap().outcome,
            Outcome::Failed("USB completion not recorded".into())
        );
        assert_eq!(ops(&recorded.units[1], VENDOR).len(), 4);
    }
}

#[test]
fn a_reconnect_requires_a_positive_identity() {
    for (first, last, release) in [
        (false, false, 0x2703),
        (true, false, 0x2703),
        (false, true, 0x2703),
        (true, true, 0x2704),
    ] {
        let mut capture = dpi_session();
        capture.plug(2000 * MS, 6, MOUSE, MOUSE_SHAPE);
        change(&mut capture, 3000 * MS, 6, 7);
        for p in &mut capture.packets {
            if p.data == text(SERIAL) && !(if p.address == 5 { first } else { last }) {
                p.data.clear();
            }
            if p.address == 6 && p.data == device(MOUSE, 0x2703) {
                p.data = device(MOUSE, release);
            }
        }
        assert_eq!(capture.read(MOUSE).unwrap().units.len(), 2);
    }
}

#[test]
fn a_reused_or_missing_completion_is_not_success() {
    let mut capture = Capture::default();
    capture.plug(0, 7, KEYBOARD, KEYBOARD_SHAPE);
    capture.out(1000 * MS, 7, 3, &[1, 2, 3]);
    let reused = capture.packets.pop().unwrap().id;
    capture.next = reused - 1;
    capture.out(1010 * MS, 7, 3, &[1, 2, 4]);
    capture.packets.last_mut().unwrap().at = 1010 * MS;
    capture.out(1020 * MS, 7, 3, &[1, 2, 5]);
    capture.packets.last_mut().unwrap().is_stalled = true;
    capture.set(1030 * MS, 7, 3, 1, &[1, 2, 6]);
    capture.packets.pop();
    let recorded = capture.read(KEYBOARD).unwrap();
    let results: Vec<_> = ops(&recorded.units[0], VENDOR)
        .into_iter()
        .map(|line| Op::parse(&line).unwrap().outcome)
        .collect();
    let gap = Outcome::Failed("USB completion not recorded".into());
    assert_eq!(
        results,
        [
            gap.clone(),
            Outcome::Done,
            Outcome::Failed("USB status C0000004".into()),
            gap
        ]
    );
}

const OUT: &[u8] = &[
    0x06, 0x13, 0xff, 0x09, 0x61, 0xa1, 0x01, 0x85, 0x05, 0x75, 8, 0x95, 8, 0x09, 0x63, 0x91, 2,
    0xc0,
];
const BOTH: &[u8] = &[
    0x06, 0x13, 0xff, 0x09, 0x61, 0xa1, 0x01, 0x85, 0x05, 0x75, 8, 0x95, 8, 0x09, 0x63, 0x91, 2,
    0x09, 0x64, 0x81, 2, 0xc0,
];
const INPUT: &[u8] = &[5, 2, 0, 4, 0, 0, 0, 0, 0];
const STYLES: [Style; 4] = [
    Style::Windows,
    Style::Linux(48, Order::Little),
    Style::Linux(64, Order::Little),
    Style::Linux(64, Order::Big),
];

fn exercise(source: &Capture) {
    for style in STYLES {
        let order = match style {
            Style::Windows => Order::Little,
            Style::Linux(_, order) => order,
        };
        let data = source.write(style, Container::Plain, order);
        let connected = [collection(0, BOTH)];
        let wanted = Wanted {
            model: KEYBOARD,
            connected: &connected,
            serials: &[],
        };
        match read(&data[..], &wanted) {
            Err(Problem::NoRequests) => (),
            Ok(mut capture) => {
                assert_eq!(capture.store().available(), 0, "{style:?}");
                for recording in [capture.finish(None), everything(capture)] {
                    for part in recording.units.iter().flat_map(|u| &u.parts) {
                        for row in part.groups.iter().flat_map(|(_, rows)| rows) {
                            if let Row::Op(op) = row {
                                assert!(op.data.is_empty(), "{op:?}");
                            }
                        }
                    }
                }
            }
            Err(other) => panic!("{other:?}"),
        }
    }
}

fn keypress(capture: &mut Capture) {
    capture.out(1000 * MS, 7, 3, &[5, 2, 0, 0, 0, 0, 0, 0, 0]);
    capture.input(1004 * MS, 7, 0x82, INPUT);
}

#[test]
fn a_complete_report_matching_the_requested_length_is_trusted() {
    let mut capture = Capture::default();
    capture.describe(0, 7, 1, 0, &device(KEYBOARD, 0x2703));
    capture.describe(
        2 * MS,
        7,
        2,
        0,
        &configuration(&[([3, 0, 0], &[0x82, 3], BOTH)]),
    );
    capture.control(
        4 * MS,
        7,
        [0x81, 6, 0, 0x22, 0, 0, BOTH.len() as u8, 0],
        &[],
        BOTH,
    );
    keypress(&mut capture);
    let record = capture.read(KEYBOARD).unwrap();
    assert_eq!(record.units[0].parts[0].description, Description::Recording);
    assert_eq!(record.units[0].parts[0].descriptor, BOTH);
}

#[test]
fn hid_report_prefix_never_authorises_input_or_output() {
    let mut keys = KEYS_REPORT.to_vec();
    keys.splice(6..6, [0x85, 5]);
    for full in [[OUT, &keys].concat(), [&keys[..], OUT].concat()] {
        for cut in 0..full.len() {
            let mut capture = Capture::default();
            capture.describe(0, 7, 1, 0, &device(KEYBOARD, 0x2703));
            let mut config = configuration(&[([3, 0, 0], &[0x82, 3], OUT)]);
            config[25] = full.len() as u8;
            capture.describe(2 * MS, 7, 2, 0, &config);
            capture.control(
                4 * MS,
                7,
                [0x81, 6, 0, 0x22, 0, 0, cut as u8, 0],
                &[],
                &full[..cut],
            );
            keypress(&mut capture);
            exercise(&capture);
        }
    }
    for stalled in [true, false] {
        let mut capture = Capture::default();
        capture.plug(0, 7, KEYBOARD, &[([3, 0, 0], &[0x82, 3], BOTH)]);
        let last = capture.packets.last_mut().unwrap();
        last.is_stalled = stalled;
        last.is_cut = !stalled;
        keypress(&mut capture);
        exercise(&capture);
    }
    assert_eq!(spot(None, collections(OUT).as_deref()).inputs, Inputs::User);
}

#[test]
fn selecting_a_different_configuration_or_alternate_revokes_hid_permissions() {
    for alternate in [false, true] {
        let mut capture = Capture::default();
        let mut dev = device(KEYBOARD, 0x2703);
        dev[17] = 2;
        capture.describe(0, 7, 1, 0, &dev);
        let primary = configuration(&[([3, 0, 0], &[0x82, 3], KEYS_REPORT)]);
        capture.describe(2 * MS, 7, 2, 0, &primary);
        let mut secondary = configuration(&[([3, 0, 0], &[0x82, 3], BOTH)]);
        secondary[5] = 2;
        capture.control(4 * MS, 7, [0x80, 6, 1, 2, 0, 0, 0xff, 0], &[], &secondary);
        capture.control(6 * MS, 7, [0, 9, 2, 0, 0, 0, 0, 0], &[], &[]);
        capture.describe(8 * MS, 7, 0x22, 0, BOTH);
        let change = if alternate {
            [1, 11, 1, 0, 0, 0, 0, 0]
        } else {
            [0, 9, 1, 0, 0, 0, 0, 0]
        };
        capture.control(10 * MS, 7, change, &[], &[]);
        keypress(&mut capture);
        exercise(&capture);
    }
}

#[test]
fn a_security_key_is_not_a_configuration_channel() {
    const FIDO: &[u8] = &[
        0x06, 0xd0, 0xf1, 0x09, 1, 0xa1, 1, 0x09, 0x20, 0x75, 8, 0x95, 0x40, 0x81, 2, 0x09, 0x21,
        0x95, 0x40, 0x91, 2, 0xc0,
    ];
    for desc in [FIDO, &FIDO[..10], &[][..]] {
        let mut capture = Capture::default();
        capture.plug(
            0,
            7,
            KEYBOARD,
            &[
                ([3, 0, 0], &[0x82, 3], desc),
                ([3, 0, 0], &[0x83, 4], RAW_REPORT),
            ],
        );
        let mut data = vec![0x29, 0x28, 0x42, 0x36, 0x12, 0x80, 0x12, 0x23];
        data.resize(64, 0);
        capture.out(1000 * MS, 7, 3, &data);
        capture.set(1010 * MS, 7, 3, 0, &data);
        capture.out(4000 * MS, 7, 4, &[1, 7, 9, 2]);
        for style in STYLES {
            let order = match style {
                Style::Windows => Order::Little,
                Style::Linux(_, order) => order,
            };
            let file = capture.write(style, Container::Plain, order);
            let mut seen = read(
                &file[..],
                &Wanted {
                    model: KEYBOARD,
                    connected: &[],
                    serials: &[],
                },
            )
            .unwrap();
            assert_eq!(seen.store().available(), 1);
            for record in [seen.finish(None), everything(seen)] {
                assert_eq!(ops(&record.units[0], VENDOR).len(), 1);
                assert!(!format!("{record:?}").contains("41, 40, 66, 54"));
            }
        }
    }
}
