//! Raport z wymyślonego komputera. Ten sam plik czytają testy `scripts/report.py`,
//! więc zapis i odczyt nie mogą się rozjechać. Po zmianie formatu:
//!
//! ```powershell
//! $env:UPDATE_REPORT = 1; cargo test -p ngine-ui --lib report::
//! ```

use std::collections::VecDeque;
use std::sync::Arc;
use std::time::{Duration, UNIX_EPOCH};

use ngine_core::adapters::{Adapter, UsbDescription, UsbInstance};
use ngine_core::hid::{Interface, Shape};
use ngine_core::pacing;
use ngine_core::privacy::{Quiet, Reason};
use ngine_core::trace::replay::Replay;
use ngine_core::trace::{Crash, Event, Kind, Link, Op, Outcome, Place, Snapshot, Stats};
use ngine_core::usb_record::{self, Capture, Recording, Row, Wanted};

use super::corpus::{self, Act, PEOPLE, Scene, Step, TOOLS, Tool, assert_absent};
use super::devices::{Claim, Owner, arrange};
use super::programs::Program;
use super::text::Scope;
use super::{Answers, Engine, Facts, Problem, address, findings, public_name};
use crate::{DetectedDevice, DeviceKind};

fn render(facts: &Facts, answers: &Answers, scope: Scope) -> String {
    super::render(facts, answers, scope).into_text()
}

/// 27 grudnia 2026, 12:31:05 UTC.
const NOW: u64 = 1_798_374_665_000_000;
const MOUSE: &str = "a1a1a1a1a1a1a1a1a1a1a1a1a1a1a1a1";
const RECEIVER: &str = "b2b2b2b2b2b2b2b2b2b2b2b2b2b2b2b2";
const KEYBOARD: &str = "c3c3c3c3c3c3c3c3c3c3c3c3c3c3c3c3";
const FIRST: &str = "d4d4d4d4d4d4d4d4d4d4d4d4d4d4d4d4";
const SECOND: &str = "e5e5e5e5e5e5e5e5e5e5e5e5e5e5e5e5";
const NEW_MODEL: &str = "f6f6f6f6f6f6f6f6f6f6f6f6f6f6f6f6";

fn at(seconds: f64) -> u64 {
    (NOW as f64 + seconds * 1e6) as u64
}

fn interface(model: (u16, u16), key: &str, number: i32, usage: (u16, u16)) -> Interface {
    Interface {
        path: format!("{key} {number} {usage:?}"),
        vid: model.0,
        pid: model.1,
        instance: (!key.is_empty()).then(|| key.to_owned()),
        maker: "Example".into(),
        product: "HID name".into(),
        release: 0x2703,
        number,
        usage_page: usage.0,
        usage: usage.1,
        shape: Shape::default(),
        descriptor: Vec::new(),
    }
}

fn usb(model: (u16, u16), key: &str, product: &str) -> UsbDescription {
    UsbDescription {
        usb: UsbInstance {
            vid: model.0,
            pid: model.1,
            id: key.into(),
        },
        product: product.into(),
        serial: "sn-0042-secret".into(),
    }
}

fn claim(id: &'static str, kind: DeviceKind, name: &str, instance: Option<&str>) -> Claim {
    Claim {
        owner: Owner {
            id,
            kind,
            name: name.into(),
            shown: true,
        },
        instance: instance.map(str::to_owned),
    }
}

fn event(seconds: f64, area: &str, text: impl Into<String>, is_error: bool) -> Event {
    Event {
        at: at(seconds),
        area: area.into(),
        text: text.into(),
        is_error,
        repeats: 1,
    }
}

/// Raport ma 20 bajtów, a podane są tylko te przed zerami.
fn op(seconds: f64, took: u32, kind: Kind, data: &[u8]) -> Op {
    Op {
        at: at(seconds),
        took,
        kind,
        data: data.to_vec(),
        masked: Vec::new(),
        length: 20,
        hidden: 0,
        reason: None,
        outcome: Outcome::Done,
        repeats: 1,
    }
}

fn place(model: (u16, u16), key: &str, interface: i32, usage: (u16, u16)) -> Place {
    Place {
        vid: model.0,
        pid: model.1,
        interface,
        usage_page: usage.0,
        usage: usage.1,
        instance: key.into(),
    }
}

fn journal(program: &str, uptime: u64, events: Vec<Event>, links: Vec<Link>) -> Snapshot {
    Snapshot {
        program: program.into(),
        version: "0.4.0".into(),
        uptime,
        events: events.into(),
        links,
        pace: Vec::new(),
    }
}

/// Kolekcja HID++ myszy i opis zwykłej klawiatury.
const HIDPP: &[u8] = &[
    0x06, 0x00, 0xff, 0x09, 0x02, 0xa1, 0x01, 0x85, 0x11, 0x75, 0x08, 0x95, 0x13, 0x15, 0x00, 0x26,
    0xff, 0x00, 0x09, 0x02, 0x81, 0x00, 0x09, 0x02, 0x91, 0x00, 0xc0,
];
const KEYS: &[u8] = &[
    0x05, 0x01, 0x09, 0x06, 0xa1, 0x01, 0x05, 0x07, 0x19, 0xe0, 0x29, 0xe7, 0x15, 0x00, 0x25, 0x01,
    0x75, 0x01, 0x95, 0x08, 0x81, 0x02, 0x95, 0x06, 0x75, 0x08, 0x25, 0x65, 0x19, 0x00, 0x29, 0x65,
    0x81, 0x00, 0x05, 0x08, 0x19, 0x01, 0x29, 0x05, 0x95, 0x08, 0x75, 0x01, 0x91, 0x02, 0xc0,
];

/// G HUB zmienia DPI dwa razy, a potem pyta o baterię. Rozmowa przechodzi tę
/// samą drogę co prawdziwe nagranie.
fn g_hub() -> Scene {
    let mut steps = Vec::new();
    let mut add = |at: u64, act, data: &[u8]| {
        let mut data = [&[0x11, 0xff], data].concat();
        data.resize(20, 0);
        steps.push(Step {
            at: at * corpus::MS,
            interface: 1,
            act,
            data,
        });
    };
    // Miejsca funkcji: DPI, odpytywanie, bateria, opis egzemplarza i kółko, którego
    // nasza tabela nie zna.
    for (n, (feature, slot)) in [
        (0x2201u16, 0x0c),
        (0x8060, 0x10),
        (0x1004, 4),
        (3, 3),
        (0x2121, 0x16),
    ]
    .into_iter()
    .enumerate()
    {
        let ([high, low], at) = (feature.to_be_bytes(), 3000 + 10 * n as u64);
        add(at, Act::SetOutput, &[0, 0x0a, high, low]);
        add(at + 2, Act::Read, &[0, 0x0a, slot]);
    }
    let dpi = [0x0c, 0x3a, 0, 3, 0x20];
    add(3120, Act::SetOutput, &dpi);
    // Klawisz G między pytaniem a odpowiedzią.
    add(3121, Act::Read, &[8, 0, 0, 0xc4]);
    add(3123, Act::Read, &dpi);
    add(3200, Act::SetOutput, &[0x10, 0x1a, 1]);
    add(3201, Act::SetOutput, &[0x10, 0x2a]);
    add(3204, Act::Read, &[0x10, 0x1a, 1]);
    let dpi = [0x0c, 0x3a, 0, 6, 0x40];
    add(8400, Act::SetOutput, &dpi);
    add(8402, Act::Read, &dpi);
    for n in 0..9 {
        add(9000 + 50 * n, Act::SetOutput, &[4, 0x1a]);
        add(9002 + 50 * n, Act::Read, &[4, 0x1a, 0x5a]);
    }
    add(9500, Act::SetOutput, &[3, 0x0a]);
    let unit = [3, 0x0a, 1, 0xde, 0xad, 0xbe, 0xef, 0, 0x0f, 0xc0, 0x8b];
    add(9502, Act::Read, &unit);
    // Kółko jest w raporcie tylko za zgodą.
    let unknown = [0x16, 0x3a, 0xc1, 0x5e, 0xd7];
    add(9600, Act::SetOutput, &unknown);
    add(9602, Act::Read, &unknown);
    Scene {
        name: "g hub",
        model: (0x046d, 0xc08b),
        serial: "SN12AB34C",
        interfaces: [corpus::mouse(0), HIDPP.to_vec()]
            .map(|collection| corpus::Interface {
                class: [3, 0, 0],
                collections: vec![collection],
            })
            .into(),
        steps,
        forbidden: vec![vec![0xde, 0xad, 0xbe, 0xef], b"SN12AB34C".to_vec()],
        conditional: vec![unknown.to_vec()],
        useful: vec![dpi.to_vec()],
    }
}

fn open(scene: &Scene, file: &[u8]) -> Capture {
    let wanted = Wanted {
        model: scene.model,
        connected: &[],
        serials: &[],
    };
    usb_record::read(file, &wanted).unwrap()
}

/// Ze zgodą na wszystko, na co można się zgodzić.
fn everything(capture: &mut Capture) -> Recording {
    capture.store_mut().include_all(true);
    let consent = capture.store_mut().agree();
    capture.finish(consent)
}

fn recording() -> Recording {
    let scene = g_hub();
    let file = corpus::pcap(&scene, &PEOPLE[0], Tool::UsbPcap);
    let mut found = everything(&mut open(&scene, &file));
    let part = &mut found.units[0].parts[0];
    // W prawdziwym nagraniu pojawia się to dopiero po tysiącach operacji.
    part.groups[1].1.insert(5, Row::Skipped(12));
    let seconds = |time: f64| (time * 1e6) as u64;
    found.length = seconds(84.2);
    found.steps = vec![
        (seconds(3.05), "DPI 1600 to 800".into()),
        (seconds(8.2), "DPI back to 1600".into()),
    ];
    found
}

/// Mysz nie zapisała DPI, a przy tym świeciła animacją.
fn mouse_link() -> Link {
    let silent = Op {
        outcome: Outcome::Silent,
        data: Vec::new(),
        length: 0,
        repeats: 3,
        ..op(-3.18, 300_000, Kind::Read, &[])
    };
    let frame = |took| Op {
        hidden: 16,
        reason: Some(Reason::Lights),
        ..op(-1., took, Kind::Write, &[0x11, 0xff, 0x07, 0x1a])
    };
    Link {
        place: place((0x046d, 0xc08b), MOUSE, 1, (0xff00, 2)),
        stats: Stats {
            opened: 1,
            sent: 1360,
            received: 126,
            silent: 1,
            failed: 0,
            slowest: 4100,
            frames: 1234,
            frames_took: 1_110_600,
            slowest_frame: 4100,
            frame_gaps: 1233,
            frames_span: 75_250_000,
        },
        talk: VecDeque::from([
            op(-12.341, 800, Kind::Write, &[0x11, 0xff, 0x00, 0x1a]),
            op(
                -12.339,
                1900,
                Kind::Read,
                &[0x11, 0xff, 0x00, 0x1a, 0x04, 0x02],
            ),
            op(-12.33, 700, Kind::Write, &[0x11, 0xff, 0x0c, 0x2a]),
            op(
                -12.328,
                1800,
                Kind::Read,
                &[0x11, 0xff, 0x0c, 0x2a, 0x00, 0x03, 0x20],
            ),
            op(
                -3.84,
                800,
                Kind::Write,
                &[0x11, 0xff, 0x0c, 0x3a, 0x00, 0x06, 0x40],
            ),
            op(
                -3.838,
                1900,
                Kind::Read,
                &[0x11, 0xff, 0x0c, 0x3a, 0x00, 0x03, 0x20],
            ),
            op(-3.21, 700, Kind::Write, &[0x11, 0xff, 0x10, 0x1a, 0x01]),
            silent,
        ]),
        stream: VecDeque::from([frame(300), frame(400)]),
        quiet: vec![Quiet {
            reason: Reason::NoRequest,
            id: Some(0x11),
            length: 20,
            count: 126,
        }],
    }
}

fn keyboard_link() -> Link {
    let failed = Op {
        outcome: Outcome::Failed("The device is not connected.".into()),
        ..op(-95.2, 100, Kind::Write, &[0x00, 0x57, 0x7a, 0x7b])
    };
    Link {
        place: place((0x1038, 0x1612), KEYBOARD, 1, (0xffc0, 1)),
        stats: Stats {
            opened: 2,
            sent: 41,
            received: 12,
            failed: 1,
            slowest: 2300,
            ..Stats::default()
        },
        talk: VecDeque::from([
            op(-95.3, 200, Kind::Write, &[0x00, 0x57, 0x7c, 0x7d]),
            failed,
        ]),
        ..Link::default()
    }
}

fn example() -> Facts {
    let vendor = |number, reports: &[(char, u8)], usage| Interface {
        shape: Shape {
            input: 20,
            output: 20,
            feature: 20,
            reports: reports.to_vec(),
        },
        descriptor: HIDPP.to_vec(),
        ..interface((0x046d, 0xc08b), MOUSE, number, usage)
    };
    let unknown = |key| Interface {
        release: 0x0100,
        shape: Shape {
            input: 9,
            output: 2,
            feature: 0,
            reports: vec![('i', 0), ('o', 0)],
        },
        descriptor: KEYS.to_vec(),
        ..interface((0x1234, 0x5678), key, 0, (1, 6))
    };
    let survey = vec![
        interface((0x046d, 0xc08b), MOUSE, 0, (1, 2)),
        vendor(1, &[('i', 0x11), ('o', 0x11), ('f', 0x11)], (0xff00, 2)),
        interface((0x046d, 0xc547), RECEIVER, 2, (0xff00, 2)),
        interface((0x1038, 0x1612), KEYBOARD, 1, (0xffc0, 1)),
        unknown(SECOND),
        unknown(FIRST),
        interface((0x1532, 0x0fff), NEW_MODEL, -1, (1, 2)),
    ];
    let descriptions = [
        usb((0x046d, 0xc08b), MOUSE, "G502 HERO Gaming Mouse"),
        usb((0x046d, 0xc547), RECEIVER, "USB Receiver"),
        usb((0x1038, 0x1612), KEYBOARD, "Apex 7"),
        usb((0x1234, 0x5678), FIRST, "Example Keyboard"),
        usb((0x1234, 0x5678), SECOND, "Example Keyboard"),
        usb((0x1532, 0x0fff), NEW_MODEL, "Razer \"Example\""),
        usb(
            (0x0781, 0x5583),
            "11111111111111111111111111111111",
            "Ultra Fit",
        ),
    ];
    let behind = format!("{RECEIVER}:1");
    let claims = vec![
        claim(
            "lifengine",
            DeviceKind::Mouse,
            "Logitech G502 HERO",
            Some(MOUSE),
        ),
        claim("lifengine", DeviceKind::Keyboard, "G915 TKL", Some(&behind)),
        claim("steelngine", DeviceKind::Keyboard, "Apex 7", Some(KEYBOARD)),
        claim(
            "gigabyte",
            DeviceKind::Motherboard,
            "B550 AORUS ELITE V2",
            None,
        ),
        claim(
            "network",
            DeviceKind::Strip,
            "wled light",
            Some("wled:aabbccddeeff"),
        ),
    ];
    let journals = vec![
        journal(
            "nginehub",
            812,
            vec![
                event(
                    -811.2,
                    "scan",
                    "4 devices: lifengine: Logitech G502 HERO (mouse)",
                    false,
                ),
                event(-810.9, "rgb", "shared on, computer lights off", false),
                event(-94.1, "engine", "steelngine-engine.exe started", false),
                event(
                    -12.301,
                    "device",
                    format!("{MOUSE} read ok in 812 ms"),
                    false,
                ),
                event(
                    -3.21,
                    "device",
                    "DpiStage(1) not confirmed: asked Number(1600), read Number(800)",
                    true,
                ),
                event(
                    -3.209,
                    "device",
                    format!(
                        "{MOUSE} save failed in 640 ms with NotConfirmed: \
                         DpiStage(1) Number(800) -> Number(1600)"
                    ),
                    true,
                ),
            ],
            vec![],
        ),
        journal(
            "logingine",
            809,
            vec![Event {
                repeats: 3,
                ..event(
                    -600.,
                    "hid",
                    "046D:C547 cannot be opened: Access is denied.",
                    true,
                )
            }],
            vec![mouse_link()],
        ),
        journal(
            "steelngine",
            94,
            vec![event(-93.9, "hid", "devices changed", false)],
            vec![keyboard_link()],
        ),
    ];
    let places: Vec<_> = journals
        .iter()
        .flat_map(|j| &j.links)
        .map(|link| link.place.clone())
        .collect();
    let crash = "steelngine 0.4.0 windows-x86_64\n\
        base 0x7ff6a0000000\n\
        panicked at integrations/steel/engine/src/lights.rs:212:9:\n\
        index out of bounds: the len is 104 but the index is 104\n   \
        0: 0x7ff6a0012345 - <unknown>\n   \
        1: 0x7ff6a0023456 - <unknown>\n\
        \n\
        events\n\
        -0.012 hid: devices changed\n\
        \n\
        traffic 1038:1612\n\
        -0.110 > 0.2 00 57 7E 7F +16\n\
        -0.012 > 0.1 00 57 7E 7F +16 ! The device is not connected.\n";
    let program = |file| Program::known(file).unwrap();
    Facts {
        now: NOW,
        app: "0.4.0 release windows-x86_64 hub en".into(),
        commit: Some("ff02b67f35a1c683d7d26d2b0ea8e8e9cc296777".into()),
        system: "Windows 11 25H2 26200.1234".into(),
        board: Some((
            "Gigabyte Technology Co., Ltd.".into(),
            "B550 AORUS ELITE V2".into(),
        )),
        gpus: vec![Adapter {
            vendor: 0x10de,
            device: 0x2489,
            subsystem: 0x405e_1458,
            name: "NVIDIA GeForce RTX 3060 Ti".into(),
        }],
        units: arrange(survey, &descriptions, claims, &places),
        integrations: vec!["lifengine", "steelngine", "razer", "gigabyte", "network"],
        programs: programs().map(program).into(),
        foreign_openrgb: false,
        state: [
            ("shared rgb", "on"),
            ("computer lights", "off"),
            ("scan", "4 devices, 3 with rgb"),
            ("openrgb", "ready"),
            ("rgb lifengine", "active"),
        ]
        .map(|(name, value)| (name.into(), value.into()))
        .into(),
        engines: vec![
            ("logingine", running(809)),
            ("steelngine", running(94)),
            ("audiongine", Engine::Stopped),
        ],
        journals,
        crashes: vec![Crash {
            program: "steelngine".into(),
            when: UNIX_EPOCH + Duration::from_micros(at(-95.1)),
            text: crash.into(),
        }],
        serials: vec!["sn-0042-secret".into()],
    }
}

#[cfg(windows)]
fn programs() -> [&'static str; 2] {
    ["lghub_agent.exe", "lghub.exe"]
}

/// Tabela zależy od systemu, a plik z przykładem powstaje w Windows.
#[cfg(not(windows))]
fn programs() -> [&'static str; 0] {
    []
}

fn running(uptime: u64) -> Engine {
    Engine::Running {
        version: "0.4.0".into(),
        uptime,
    }
}

fn answers(facts: &Facts, key: &str) -> Answers {
    let unit = facts.units.iter().find(|unit| unit.key == key).unwrap();
    Answers {
        problem: Some(Problem::Settings),
        device: Some(unit.identity()),
        did: "Changed DPI to 1600 and saved".into(),
        happened: "The value went back to 800".into(),
        expected: "1600 stays".into(),
        conversation: true,
        recording: None,
        attached: Some(unit.identity()),
        live: None,
        changes: String::new(),
    }
}

fn with_recording(facts: &Facts, key: &str) -> Answers {
    Answers {
        recording: Some(Arc::new(recording())),
        changes: r"DPI 1600 to 800; ; back to 1600; opened C:\Users\Jan\x".into(),
        ..answers(facts, key)
    }
}

fn codes(facts: &Facts, answers: &Answers) -> Vec<&'static str> {
    let found = findings(facts, answers);
    found.iter().map(|finding| finding.code()).collect()
}

/// Nagłówki sekcji wraz z ich wierszami.
fn sections(text: &str) -> Vec<(&str, Vec<&str>)> {
    let mut found: Vec<(&str, Vec<&str>)> = Vec::new();
    for line in text.lines() {
        match found.last_mut() {
            Some((_, lines)) if !line.starts_with('[') => lines.push(line),
            _ => found.push((line, Vec::new())),
        }
    }
    found
}

/// Wiersze z bajtami rozmowy.
fn with_bytes(text: &str) -> Vec<&str> {
    let has_bytes = |line: &&str| Op::parse(line).is_some_and(|op| !op.data.is_empty());
    text.lines().filter(has_bytes).collect()
}

#[cfg(windows)]
#[test]
fn the_example_is_the_same_file_that_the_python_tests_read() {
    let facts = example();
    let text = render(&facts, &with_recording(&facts, MOUSE), Scope::File);
    let path =
        std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../scripts/testdata/report.txt");
    if std::env::var_os("UPDATE_REPORT").is_some() {
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        std::fs::write(&path, &text).unwrap();
    }
    let saved = std::fs::read_to_string(path).unwrap().replace("\r\n", "\n");
    assert_eq!(
        text, saved,
        "set UPDATE_REPORT=1 after a change of the format"
    );
}

#[test]
fn the_conversation_can_be_replayed_from_the_report() {
    let facts = example();
    let text = render(&facts, &answers(&facts, MOUSE), Scope::File);
    let replay = Replay::from_report(&text, "046D:C08B").unwrap();
    assert_eq!(replay.left(), mouse_link().talk.len());
    let lights = text.split_once("~ lights\n").unwrap().1;
    assert!(lights.starts_with("-1.000 > 0.3 11 FF 07 1A ?20 :live-lights\n"));
    assert!(text.contains("\nquiet 11 ?20 :no-matching-request <1000\n"));
}

#[test]
fn bytes_are_written_only_for_the_chosen_device_and_only_with_consent() {
    let facts = example();
    let mouse = answers(&facts, MOUSE);
    let text = render(&facts, &mouse, Scope::File);
    for (head, lines) in sections(&text) {
        let expected = head.starts_with("[traffic 046D:C08B#1 ");
        assert_eq!(
            !with_bytes(&lines.join("\n")).is_empty(),
            expected,
            "{head}"
        );
    }
    // Z cudzej rozmowy zostaje błąd, bez zapisanych wtedy klawiszy.
    assert!(text.contains("-95.200 > 0.1 ?20 ! The device is not connected."));
    assert!(text.contains("-0.012 > 0.1 ?20 ! The device is not connected."));
    assert!(!text.contains("7A 7B") && !text.contains("7E 7F"));

    let text = render(&facts, &answers(&facts, KEYBOARD), Scope::File);
    assert!(text.contains("00 57 7C 7D") && !text.contains("00 57 7E 7F"));
    assert!(!text.contains("11 FF"));

    let refused = Answers {
        conversation: false,
        ..mouse.clone()
    };
    for (answers, scope) in [
        (&refused, Scope::File),
        (&Answers::default(), Scope::File),
        (&mouse, Scope::Summary),
    ] {
        let text = render(&facts, answers, scope);
        assert_eq!(with_bytes(&text), [""; 0]);
        assert!(text.contains("frames 1234, rate 16.4, average 0.9, slowest 4.1"));
    }
}

#[test]
fn short_serials_are_scrubbed_in_the_preview_file_and_summary() {
    let mut facts = example();
    facts.serials.push("ZX7Q2".into());
    let mut answer = answers(&facts, MOUSE);
    answer.did = "Saved zx7q2, checked ZX7Q2A".into();
    let preview = render(&facts, &answer, Scope::File);
    assert_eq!(render(&facts, &answer, Scope::File), preview);
    for text in [preview, render(&facts, &answer, Scope::Summary)] {
        assert!(text.contains("Saved **, checked ZX7Q2A"), "{text}");
    }
}

#[test]
fn simultaneous_reports_choose_distinct_files_and_cleanup_their_own_failure() {
    let dir = tempfile::tempdir().unwrap();
    let folder = dir.path();
    std::thread::scope(|scope| {
        let attempts: Vec<_> = (0..8u8)
            .map(|id| {
                scope.spawn(move || {
                    use std::io::Write;
                    let path = super::write_new(folder, NOW, |file| file.write_all(&[id])).unwrap();
                    (path, id)
                })
            })
            .collect();
        let paths: Vec<_> = attempts
            .into_iter()
            .map(|one| one.join().unwrap())
            .collect();
        let failed = super::write_new(folder, NOW, |file| {
            use std::io::Write;
            file.write_all(b"partial")?;
            Err(std::io::ErrorKind::WriteZero.into())
        });
        assert!(failed.is_err());
        assert_eq!(std::fs::read_dir(folder).unwrap().count(), 8);
        for (path, id) in paths {
            assert_eq!(std::fs::read(path).unwrap(), [id]);
        }
    });
}

#[test]
fn a_missing_instance_prevents_saving_and_does_not_spend_consent() {
    let mut facts = example();
    let mut answer = with_recording(&facts, MOUSE);
    let mut twin = facts.units.iter().find(|u| u.key == MOUSE).unwrap().clone();
    twin.key = SECOND.into();
    let id = twin.identity();
    facts.units.push(twin);
    let marker = "11 FF 16 3A C1 5E D7";
    assert!(render(&facts, &answer, Scope::File).contains(marker));
    let first = answer.device.replace(id);
    assert!(!answer.can_export(&facts));
    assert!(!render(&facts, &answer, Scope::File).contains("[recording"));
    answer.device = first;
    let first = facts
        .units
        .remove(facts.units.iter().position(|u| u.key == MOUSE).unwrap());
    assert!(!answer.can_export(&facts));
    assert_eq!(
        super::save(&facts, &answer).unwrap_err().kind(),
        std::io::ErrorKind::InvalidInput
    );
    facts.units.push(first);
    assert!(answer.can_export(&facts));
    assert!(render(&facts, &answer, Scope::File).contains(marker));
    answer.detach();
    assert!(answer.recording.is_none() && answer.changes.is_empty() && answer.attached.is_none());
}

#[test]
fn local_and_system_drops_are_independent_in_saved_reports() {
    let facts = example();
    for (dropped, lost, want) in [
        (0, None, "unknown"),
        (7, None, "unknown"),
        (8, Some(0), "0"),
        (8, Some(3), "3"),
    ] {
        let mut answer = with_recording(&facts, MOUSE);
        answer.live = Some(super::Loss {
            finish: ngine_core::usb_capture::Finish::TimeLimit,
            dropped,
            lost,
        });
        let text = render(&facts, &answer, Scope::File);
        assert!(text.contains(&format!(
            "capture: TimeLimit, queue dropped {dropped}, system lost {want}"
        )));
    }
}

#[test]
fn recording_metadata_and_long_utf8_steps_share_the_final_byte_budget() {
    let facts = example();
    let mut answer = with_recording(&facts, MOUSE);
    let record = Arc::make_mut(answer.recording.as_mut().unwrap());
    record.steps.push((20, "żęł🙃".repeat(150_000)));
    let unit = &mut record.units[0];
    for at in 2u64..18_002 {
        unit.groups.push(usb_record::Group {
            at: at * 3_000_000,
            requests: 1,
            is_after_reconnect: false,
        });
        unit.parts[0]
            .groups
            .push((unit.groups.len(), vec![Row::Skipped(1)]));
    }
    let text = render(&facts, &answer, Scope::File);
    assert!(text.len() <= 1_000_000 && text.contains("shortened:") && text.contains("żęł🙃"));
    let metadata = text
        .lines()
        .filter(|l| l.starts_with("group ") && l.contains(", requests "))
        .count();
    assert!((1..18_000).contains(&metadata));
    assert!(!text.contains(&format!("\ngroup {}, at", metadata + 1)));
    assert!(text.contains(&format!("\ngroup {metadata}, at")));
    assert!(render(&facts, &answer, Scope::Summary).len() <= 60_000);
}

#[test]
fn a_recording_is_written_only_to_the_file_of_the_device_it_shows() {
    let facts = example();
    let mouse = with_recording(&facts, MOUSE);
    let text = render(&facts, &mouse, Scope::File);
    let found = sections(&text);
    let of = |head: &str| {
        let lines = found.iter().find(|(name, _)| *name == head);
        lines.unwrap_or_else(|| panic!("{head}")).1.join("\n")
    };
    let info = of("[recording-info 046D:C08B]");
    let expected = "classes: safe 37, unrecognised 2, included 2, protected <100\n\
        left out: no-matching-request <10, serial-number <10, name <10, other-device <100, sound <10";
    assert!(info.contains(expected), "{info}");
    assert!(info.contains("group 2, at 8.400, requests 12"));
    assert!(info.contains("step 2, at 8.200: DPI back to 1600"));
    assert!(info.contains("change 2: back to 1600\nchange 3: opened C:\\Users\\~\\x"));
    let talk = of("[recording 046D:C08B if1 usbpcap]");
    assert!(talk.contains("descriptor 06 00 FF 09 02 A1 01"));
    assert!(talk.contains("\nquiet 11 ?20 :no-matching-request <10\n"));
    assert!(!talk.contains("3.121 "));
    let serial = "9.502 < 0.0 11 FF 03 0A 01 ** ** ** ** ** ** C0 8B +7 :serial-number\n";
    assert!(talk.contains(serial), "{talk}");
    assert!(talk.contains("9.600 > 0.5 11 FF 16 3A C1 5E D7 +13 :unrecognised\n"));
    let vendor = Replay::from_report(&text, "recording 046D:C08B").unwrap();
    // Osiem dalszych par pytanie–odpowiedź w bloku repeated 9, lines 2.
    assert_eq!(vendor.left(), 23 + 8 * 2);
    // Własna rozmowa jest pierwsza, więc zwykłe pytanie o model jej nie gubi.
    let ours = Replay::from_report(&text, "046D:C08B").unwrap();
    assert_eq!(ours.left(), mouse_link().talk.len());

    // Zgoda na naszą rozmowę dotyczy tylko jej.
    let refused = Answers {
        conversation: false,
        ..mouse.clone()
    };
    assert!(render(&facts, &refused, Scope::File).contains("[recording 046D:C08B if1"));
    let other = with_recording(&facts, KEYBOARD);
    for (answers, scope) in [(&mouse, Scope::Summary), (&other, Scope::File)] {
        assert!(!render(&facts, answers, scope).contains("[recording"));
    }
}

/// Zgoda na wszystko, najdłuższy raport i oba programy nagrywające.
#[test]
fn a_finished_report_has_no_protected_data() {
    let [first, second] = PEOPLE.map(|who| (corpus::scenes(&who), who));
    for (a, b) in first.0.iter().zip(&second.0) {
        for tool in TOOLS {
            let both = [(a, &first.1), (b, &second.1)].map(|(scene, who)| {
                let mut facts = example();
                let unit = facts.units.iter_mut().find(|unit| unit.key == MOUSE);
                unit.unwrap().usb = Some((scene.model.0, scene.model.1, 1));
                facts.serials.push(who.serial.into());
                // Numer przepisany przez zgłaszającego też znika.
                let crash = &mut facts.crashes[0].text;
                *crash += &format!("events\n-1.000 device: {} gone\n", who.serial);
                let mut capture = open(scene, &corpus::pcap(scene, who, tool));
                let mut answers = Answers {
                    did: format!("My mouse {} stopped", who.serial),
                    ..answers(&facts, MOUSE)
                };
                let mut texts = Vec::new();
                for recording in [everything(&mut capture), capture.finish(None)] {
                    answers.recording = Some(Arc::new(recording));
                    texts.push(render(&facts, &answers, Scope::File));
                }
                texts.push(render(&facts, &answers, Scope::Summary));
                for text in &texts {
                    assert_absent(scene.name, text.as_bytes(), &scene.forbidden);
                }
                for text in &texts[1..] {
                    assert_absent(scene.name, text.as_bytes(), &scene.conditional);
                }
                let has = |text: &str, wanted: &Vec<u8>| {
                    corpus::contains(text.as_bytes(), &corpus::spellings(wanted)[1])
                };
                assert!(
                    scene
                        .conditional
                        .iter()
                        .all(|wanted| has(&texts[0], wanted))
                );
                for text in &texts[..2] {
                    assert!(text.contains("[recording "));
                    assert!(scene.useful.iter().all(|wanted| has(text, wanted)));
                }
                texts
            });
            assert_eq!(both[0], both[1], "{} {tool:?}", a.name);
        }
    }
}

#[test]
fn a_consent_ends_with_the_saved_report() {
    let facts = example();
    let answers = with_recording(&facts, MOUSE);
    // Zapomniana kopia odpowiedzi, np. w stanie okna.
    let copy = answers.clone();
    assert!(render(&facts, &copy, Scope::File).contains("16 3A C1 5E D7"));
    answers.recording.as_ref().unwrap().receipt.spend();
    let text = render(&facts, &copy, Scope::File);
    assert!(!text.contains("C1 5E D7") && text.contains("11 FF 0C 3A 00 06 40"));
}

/// Dziennik starszego programu albo plik awarii zmieniony ręcznie.
#[test]
fn foreign_journals_and_crash_files_cannot_bring_input_back() {
    let mut facts = example();
    let keys = [0u8, 0, 0x17, 0x0b, 0x1a, 0, 0, 0];
    let link = &mut facts.journals[1].links[0];
    let mut typed = op(-1., 0, Kind::Read, &keys[..5]);
    typed.length = 8;
    for reason in [Reason::Unrecognised, Reason::Input] {
        typed.reason = Some(reason);
        link.talk.push_back(typed.clone());
        link.stream.push_back(typed.clone());
    }
    let crash = &mut facts.crashes[0].text;
    *crash = crash.replace("1038:1612", "1234:5678");
    *crash += "-0.010 < 0.0 00 00 17 0B 1A\n-0.009 < 0.0 00 00 17 0B 1A :hello\n";
    for key in [MOUSE, FIRST, KEYBOARD] {
        for scope in [Scope::File, Scope::Summary] {
            let text = render(&facts, &answers(&facts, key), scope);
            assert!(!text.contains("17 0B 1A"), "{text}");
        }
    }
}

/// Klucze świateł mają w sobie numer egzemplarza albo adres lampy.
#[test]
fn keys_of_paced_devices_stay_out_of_the_report() {
    let mut facts = example();
    let secrets = [MOUSE, "f7f7f7f7f7f7f7f7f7f7f7f7f7f7f7f7", "a4cf12fe0001"];
    let keys = [
        format!("mouse/{MOUSE}"),
        format!("mouse/{}:left", secrets[1]),
        format!("strip/wled:{}", secrets[2]),
    ];
    facts.journals[0].pace = keys
        .map(|device| pacing::Stats {
            device,
            frames: 5,
            ..pacing::Stats::default()
        })
        .into();
    for scope in [Scope::File, Scope::Summary] {
        let text = render(&facts, &answers(&facts, MOUSE), scope);
        assert!(text.contains("[pace]\nnginehub 046D:C08B#1 mouse: every "));
        let text = text.to_ascii_lowercase();
        assert!(secrets.iter().all(|secret| !text.contains(secret)));
    }
}

#[test]
fn identical_devices_in_a_recording_have_their_own_sections() {
    let facts = example();
    let mut twins = recording();
    twins.units.push(twins.units[0].clone());
    twins.units[1].parts[0].matched = vec![2, 0x82];
    twins.is_cut = true;
    let answers = Answers {
        recording: Some(Arc::new(twins)),
        ..answers(&facts, MOUSE)
    };
    let text = render(&facts, &answers, Scope::File);
    for expected in [
        "[recording 046D:C08B if1 usbpcap unit 1]\n",
        "[recording 046D:C08B if1 usbpcap unit 2]\nreports: described by the recording, \
         endpoint 02 matched by its reports, endpoint 82 matched by its reports\n",
        "identical devices: 2, each has its own sections\nunit 1\ngroup 1, at",
        "cut: the file is damaged or too long",
    ] {
        assert!(text.contains(expected), "{expected}");
    }
    assert!(!text.contains("changes: "));
}

#[test]
fn descriptors_are_written_for_the_chosen_and_the_unknown_devices() {
    let mut facts = example();
    let count = |facts: &Facts, key: &str| {
        let text = render(facts, &answers(facts, key), Scope::Summary);
        text.matches("\n    descriptor ").count()
    };
    assert_eq!(count(&facts, MOUSE), 3);
    assert_eq!(count(&facts, KEYBOARD), 2);
    let mouse = facts.units.iter_mut().find(|unit| unit.key == MOUSE);
    mouse.unwrap().interfaces[1].descriptor = vec![0x75; 5000];
    let text = render(&facts, &answers(&facts, MOUSE), Scope::File);
    let line = text.lines().find(|line| line.ends_with(" 75 ?2952"));
    assert_eq!(line.unwrap().matches(" 75").count(), 2048);

    // Gdy skrót jest za długi, najpierw znikają opisy pozostałych urządzeń.
    for unit in facts.units.iter_mut().filter(|unit| unit.owners.is_empty()) {
        unit.interfaces[0].descriptor = vec![0x05; 1000];
    }
    let summary = |facts: &Facts| render(facts, &answers(facts, MOUSE), Scope::Summary);
    let line = "   2: 0x7ff6a0023456 - <unknown>\n";
    let missing = 61_000 - summary(&facts).len();
    facts.crashes[0].text += &line.repeat(missing / line.len());
    let text = summary(&facts);
    let count = |start: &str| text.matches(&format!("\n    descriptor {start}")).count();
    assert_eq!((count("75 75"), count("05 05")), (1, 2));
    assert!(text.contains("shortened: ") && text.len() <= 60_000);
}

/// Światła mikrofonu mają osobny numer USB, którego integracja nie zgłasza.
#[test]
fn a_second_usb_device_of_a_known_one_is_called_its_part() {
    let mut facts = example();
    let model = |facts: &Facts, vid| {
        let mut units = facts.units.iter();
        units
            .position(|unit| unit.model() == Some((vid, 0x5678)))
            .unwrap()
    };
    let part = model(&facts, 0x1234);
    facts.units[part].usb = Some((0x046d, 0x5678, 1));
    facts.units[part].product = "G502 HERO Gaming Mouse Lights".into();
    let text = render(&facts, &Answers::default(), Scope::File);
    assert!(text.contains("046D:5678#1 \"G502 HERO Gaming Mouse Lights\" | part of 046D:C08B#1"));
}

#[test]
fn a_crash_of_twins_does_not_say_whose_bytes_it_holds() {
    let mut facts = example();
    let mut twin = facts
        .units
        .iter()
        .find(|u| u.key == KEYBOARD)
        .unwrap()
        .clone();
    twin.key = FIRST.into();
    facts.units.push(twin);
    let text = render(&facts, &answers(&facts, KEYBOARD), Scope::File);
    assert!(text.contains("00 57 7C 7D") && !text.contains("7E 7F"));
}

#[test]
fn unit_keys_and_personal_data_stay_out_of_the_report() {
    let mut facts = example();
    facts.journals[0].events.push_back(event(
        -1.,
        "device",
        "99999999999999999999999999999999 read ok in 5 ms",
        false,
    ));
    let answers = Answers {
        did: r"Opened C:\Users\Someone\macros.json".into(),
        ..answers(&facts, MOUSE)
    };
    let text = render(&facts, &answers, Scope::File);
    for key in [MOUSE, RECEIVER, KEYBOARD, FIRST, SECOND, NEW_MODEL] {
        assert!(!text.contains(key));
    }
    assert!(!text.contains("sn-0042") && !text.contains("aabbccddeeff"));
    assert!(text.contains("-1.000 device: * read ok in 5 ms"));
    assert!(text.contains("-12.301 device: 046D:C08B#1 read ok in 812 ms"));
    assert!(text.contains(r"did: Opened C:\Users\~\macros.json"));
}

#[test]
fn foreign_text_cannot_start_a_section_or_a_line() {
    let mut facts = example();
    let fake = "x\n[state]\r\nshared rgb: fake\u{2028}[crash fake]\u{85}y";
    let answers = Answers {
        did: fake.into(),
        happened: "[state]".into(),
        ..answers(&facts, MOUSE)
    };
    let known: Vec<String> = sections(&render(&facts, &answers, Scope::File))
        .iter()
        .map(|(head, _)| (*head).to_owned())
        .collect();
    facts.units[0].product = fake.into();
    facts.state.push(("[events]".into(), fake.into()));
    facts.journals[0]
        .events
        .push_back(event(-1., "device", fake, true));
    facts.crashes[0].text += "[events]\n-1.000 device: fake\n";
    let text = render(&facts, &answers, Scope::File);
    let heads: Vec<_> = sections(&text).iter().map(|(head, _)| *head).collect();
    assert_eq!(heads, known);
    assert!(text.contains("did: x [state]  shared rgb: fake [crash fake] y\n"));
    assert!(text.contains("happened: [state]\n"));
    let breaks = |c: char| (c.is_control() && c != '\n') || c == '\u{2028}';
    assert!(!text.contains(breaks));
    let answer = "a".repeat(100_000);
    let long = Answers {
        did: answer.clone(),
        ..Answers::default()
    };
    assert!(!render(&facts, &long, Scope::File).contains(&answer));
}

#[test]
fn a_long_report_loses_the_oldest_traffic_first() {
    let mut facts = example();
    let talk = &mut facts.journals[1].links[0].talk;
    let mut data: Vec<u8> = (1..=64).collect();
    data[..4].copy_from_slice(&[0x11, 0xff, 0x0c, 0x3a]);
    talk.extend((0..8000).map(|n| Op {
        length: 64,
        ..op(-8000. + f64::from(n), 10, Kind::Write, &data)
    }));
    let mouse = answers(&facts, MOUSE);
    let text = render(&facts, &mouse, Scope::File);
    assert!(
        (900_000..=1_000_000).contains(&text.len()),
        "{}",
        text.len()
    );
    let note = text
        .lines()
        .find(|line| line.starts_with("shortened: "))
        .unwrap();
    assert!(note.ends_with("lines left out, the oldest reports first"));
    assert!(!text.contains("\n-8000.000 >") && text.contains("\n-1.000 >"));
    assert!(text.contains("scan: 4 devices") && text.contains("[crash steelngine]"));

    let crash = &mut facts.crashes[0].text;
    *crash += &"   2: 0x7ff6a0023456 - <unknown>\n".repeat(20_000);
    let text = render(&facts, &mouse, Scope::Summary);
    assert!((50_000..=60_000).contains(&text.len()), "{}", text.len());
    assert!(text.contains("index out of bounds") && text.contains("scan: 4 devices"));
    assert!(!render(&example(), &mouse, Scope::File).contains("shortened: "));
}

#[test]
fn empty_sections_are_left_out() {
    let text = render(&Facts::default(), &Answers::default(), Scope::File);
    assert_eq!(
        text,
        "NGineHub report 2\ncreated: 1970-01-01T00:00:00Z\napp: \nsystem: \n"
    );
}

#[test]
fn devices_from_all_lists_meet_under_one_number() {
    let facts = example();
    let titles: Vec<_> = facts.units.iter().map(|unit| unit.title()).collect();
    assert_eq!(
        titles,
        [
            "046D:C08B#1 Logitech G502 HERO",
            "046D:C547#1 G915 TKL",
            "1038:1612#1 Apex 7",
            "1234:5678#1 Example Keyboard",
            "1234:5678#2 Example Keyboard",
            "1532:0FFF#1 Razer \"Example\"",
            "gigabyte B550 AORUS ELITE V2",
            "network wled light",
        ]
    );
    // Odłączone urządzenie ma jeszcze zapis rozmowy. Bluetooth nie ma klucza.
    let units = arrange(
        vec![
            interface((0x045e, 0x0b13), "", -1, (1, 5)),
            interface((0x045e, 0x0b13), FIRST, 0, (1, 5)),
        ],
        &[],
        vec![],
        &[place((0x045e, 0x0b13), SECOND, 0, (1, 5))],
    );
    let found: Vec<_> = units
        .iter()
        .map(|u| (u.key.as_str(), u.connected))
        .collect();
    assert_eq!(found, [(FIRST, true), (SECOND, false), ("", true)]);
    assert_eq!(units[2].mark(), "045E:0B13#3");
}

#[test]
fn addresses_and_names_of_network_lights_are_not_recorded() {
    let device = DetectedDevice {
        kind: DeviceKind::Strip,
        name: "Bedroom of Anna".into(),
        shared_rgb: true,
        instance: Some("hue:0017881234".into()),
    };
    assert_eq!(public_name("network", &device), "hue light");
    for id in ["external-sdk", "windows-lighting"] {
        assert_eq!(public_name(id, &device), "strip");
    }
    assert_eq!(public_name("razer", &device), "Bedroom of Anna");
    assert_eq!(address("hue:0017881234", DeviceKind::Strip), "strip");
    let behind = format!("{RECEIVER}:2");
    assert_eq!(address(&behind, DeviceKind::Mouse), behind);
}

#[cfg(windows)]
#[test]
fn findings_name_the_causes_visible_in_the_data() {
    let facts = example();
    let mouse = answers(&facts, MOUSE);
    assert_eq!(
        codes(&facts, &mouse),
        [
            "vendor-app",
            "cannot-open",
            "not-confirmed",
            "unknown-model",
            "crash"
        ]
    );
    let text = |answers: &Answers| findings(&facts, answers)[0].text();
    assert_eq!(
        text(&mouse),
        "G HUB is running and uses the same device (lghub_agent.exe, lghub.exe)"
    );
    let other = text(&answers(&facts, KEYBOARD));
    assert!(other.starts_with("G HUB is running and uses other connected devices"));
    let unknown = codes(&facts, &answers(&facts, FIRST));
    assert!(unknown.contains(&"unknown-device"));
    for finding in findings(&facts, &mouse) {
        assert!(!finding.advice().contains("{}"));
    }
}

#[test]
fn findings_disappear_with_their_cause() {
    let mut facts = example();
    let none = Answers::default();
    // Udana rozmowa po nieudanym otwarciu.
    let mut link = mouse_link();
    link.place = place((0x046d, 0xc547), RECEIVER, 2, (0xff00, 2));
    facts.journals[1].links.push(link);
    assert!(!codes(&facts, &none).contains(&"cannot-open"));

    let link = &mut facts.journals[1].links[0];
    link.stats.received = 0;
    link.quiet.clear();
    // Udany odczyt świadczy o rozmowie, nawet gdy dziennik nie pokazuje odpowiedzi.
    assert!(!codes(&facts, &none).contains(&"no-reply"));
    for journal in &mut facts.journals {
        journal
            .events
            .retain(|event| !event.text.contains(" ok in "));
    }
    assert!(codes(&facts, &none).contains(&"no-reply"));
    for (text, is_error, is_silent) in [
        (format!("{MOUSE} read ok in 718 ms"), false, false),
        (
            format!("{MOUSE} save ok in 617 ms: PollingRate"),
            false,
            false,
        ),
        (
            format!("{MOUSE} save failed in 90 ms with Asleep"),
            true,
            true,
        ),
        (format!("{KEYBOARD} read ok in 5 ms"), false, true),
    ] {
        let events = &mut facts.journals[0].events;
        events.push_back(event(-1., "device", &text, is_error));
        assert_eq!(
            codes(&facts, &none).contains(&"no-reply"),
            is_silent,
            "{text}"
        );
        facts.journals[0].events.pop_back();
    }
    facts.journals[1].links[0].stats.silent = 0;
    assert!(!codes(&facts, &none).contains(&"no-reply"));

    let is_unknown = |product: &str, model: (u16, u16)| {
        let mut facts = example();
        let unit = facts.units.iter_mut().find(|unit| unit.key == NEW_MODEL);
        let unit = unit.unwrap();
        unit.usb = Some((model.0, model.1, 1));
        unit.product = product.into();
        codes(&facts, &Answers::default()).contains(&"unknown-model")
    };
    assert!(is_unknown("G502 New Mouse", (0x046d, 0xc999)));
    // Druga część rozpoznanego urządzenia i klawiatura, którą tworzy G HUB.
    assert!(!is_unknown(
        "G502 HERO Gaming Mouse Lights",
        (0x046d, 0xc999)
    ));
    assert!(!is_unknown("", (0x046d, 0xc232)));
    // Stacja ładująca, której kartą jest mysz.
    let mut named = example();
    let part = named.units.iter_mut().find(|unit| unit.key == NEW_MODEL);
    part.unwrap().known = Some("msi: MSI MOUSE DOCK PRO".into());
    assert!(!codes(&named, &none).contains(&"unknown-model"));
    let text = render(&named, &none, Scope::File);
    assert!(text.contains("known, without its own page, msi: MSI MOUSE DOCK PRO"));

    facts.integrations.retain(|id| *id != "razer");
    assert!(!codes(&facts, &none).contains(&"unknown-model"));

    let save = |facts: &mut Facts, text: String| {
        let events = &mut facts.journals[0].events;
        events.push_back(event(-1., "device", text, false));
        codes(facts, &Answers::default())
    };
    let other = save(&mut facts, format!("{KEYBOARD} save ok in 30 ms"));
    assert!(other.contains(&"not-confirmed"));
    let same = save(&mut facts, format!("{MOUSE} save ok in 30 ms"));
    assert!(!same.contains(&"not-confirmed"));
}

#[test]
fn findings_cover_engines_openrgb_and_shared_devices() {
    let mut facts = example();
    let none = Answers::default();
    facts.engines[0].1 = Engine::Silent;
    facts.engines[1].1 = Engine::Stopped;
    facts.foreign_openrgb = true;
    let owner = facts.units[2].owners[0].clone();
    facts.units[2].owners.push(Owner {
        id: "dark",
        ..owner.clone()
    });
    let found = codes(&facts, &none);
    for code in [
        "engine-silent",
        "engine-stopped",
        "other-openrgb",
        "two-integrations",
    ] {
        assert!(found.contains(&code), "{code}");
    }
    // Hub oddał urządzenie pewniejszej integracji, a silnik nie ma czego robić.
    facts.units[2].owners[1].shown = false;
    assert!(!codes(&facts, &none).contains(&"two-integrations"));
    facts.units[2].owners.clear();
    assert!(!codes(&facts, &none).contains(&"engine-stopped"));
}
