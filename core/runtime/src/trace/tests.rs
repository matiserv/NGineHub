use super::replay::Replay;
use super::*;
use crate::privacy::Inputs;

mod leaks;

const G502: (u16, u16) = (0x046d, 0xc08b);

/// Jedna kolekcja z własną oceną raportów.
struct Bench {
    recorder: Recorder,
}

impl Bench {
    /// Kolekcja HID++ w Windows.
    fn new() -> Self {
        Self::at(Spot {
            interface: Some(1),
            usages: vec![(0xff00, 2)],
            inputs: Inputs::Vendor,
            keys: Some(Default::default()),
        })
    }

    fn at(spot: Spot) -> Self {
        let mut bench = Self {
            recorder: Recorder::default(),
        };
        bench.plug("path", spot, None);
        bench
    }

    fn plug(&mut self, path: &str, spot: Spot, serial: Option<&str>) {
        let identity = Identity {
            model: G502,
            instance: Some("one".into()),
            spot,
            ..Identity::default()
        };
        let place = Place {
            vid: G502.0,
            pid: G502.1,
            ..Place::default()
        };
        self.recorder.add(path, identity, place, serial).unwrap();
    }

    fn record(
        &mut self,
        kind: Kind,
        data: &[u8],
        outcome: Outcome,
        end: Moment,
        took: u32,
        frame: u64,
    ) {
        let last = self.recorder.links.len() - 1;
        let turn = Turn {
            end,
            took,
            frame,
            is_polled: false,
        };
        self.recorder.record(Some(last), kind, data, outcome, turn);
    }

    fn link(&self) -> &Link {
        &self.recorder.links.last().unwrap().link
    }

    fn lines(&self) -> Vec<String> {
        self.link().talk.iter().map(|op| op.line(0)).collect()
    }
}

fn failed(text: &str) -> Outcome {
    Outcome::Failed(text.into())
}

#[test]
fn a_conversation_reads_back_from_its_lines() {
    let mut device = Bench::new();
    device.record(
        Kind::Write,
        &[0x10, 0xff, 0, 0x1a, 0, 0, 0],
        Outcome::Done,
        1_000_800,
        800,
        0,
    );
    device.record(Kind::Read, &[], Outcome::Silent, 1_100_000, 5_000, 0);
    device.record(Kind::Read, &[], Outcome::Silent, 1_105_000, 5_000, 0);
    let reply = [0x11, 0xff, 0, 0x1a, 4, 2, 0, 0];
    device.record(Kind::Read, &reply, Outcome::Done, 1_200_000, 0, 0);
    device.record(
        Kind::SetFeature,
        &[3, 1],
        failed("gone\r\nnow"),
        1_300_000,
        0,
        0,
    );
    let lines: Vec<_> = device
        .link()
        .talk
        .iter()
        .map(|op| op.line(2_000_000))
        .collect();
    assert_eq!(
        lines,
        [
            "-1.000 > 0.8 10 FF 00 1A +3",
            "-0.905 < 10.0 - x2",
            "-0.800 < 0.0 11 FF 00 1A 04 02 +2",
            "-0.700 >f 0.0 03 ?2 :unrecognised ! gone  now",
        ]
    );
    for (op, line) in device.link().talk.iter().zip(&lines) {
        let read = Op::parse(line).unwrap();
        assert_eq!((read.kind, read.repeats), (op.kind, op.repeats));
        assert_eq!((read.hidden, read.reason), (op.hidden, op.reason));
        assert_eq!(read.report(), op.report());
    }
    assert_eq!(Op::parse(&lines[1]).unwrap().outcome, Outcome::Silent);
    assert_eq!(Op::parse(&lines[3]).unwrap().outcome, failed("gone now"));
    for other in [
        "",
        "opened 3, sent 4",
        "-1.0 ? 0.1 00",
        "-1.0 > 0.1 0G",
        "-1.0 < 0.1 ?8 :new",
    ] {
        assert_eq!(Op::parse(other), None, "{other}");
    }
    let stats = device.link().stats;
    assert_eq!((stats.sent, stats.received), (1, 1));
    assert_eq!((stats.silent, stats.failed, stats.slowest), (2, 1, 800));
}

#[test]
fn light_frames_and_unasked_reports_do_not_push_out_the_conversation() {
    let mut device = Bench::new();
    device.record(Kind::Read, &[1, 2], Outcome::Done, 0, 0, 0);
    device.record(Kind::Read, &[], Outcome::Silent, 0, 0, 0);
    device.record(Kind::Write, &[9], Outcome::Done, 10, 0, 0);
    // Dwa pakiety na klatkę co 50 ms, a po postoju jeszcze jedna klatka.
    for frame in 1..=101u64 {
        let pause = if frame == 101 { 5_000_000 } else { 0 };
        let end = 10_000_000 + frame * 50_000 + pause;
        device.record(
            Kind::Write,
            &[7, frame as u8],
            Outcome::Done,
            end,
            300,
            frame,
        );
        device.record(
            Kind::Write,
            &[8, frame as u8],
            Outcome::Done,
            end,
            200,
            frame,
        );
    }
    assert_eq!(device.link().talk.len(), 1);
    assert_eq!(device.link().stream.len(), STREAM.ops);
    let stats = device.link().stats;
    assert_eq!((stats.frames, stats.slowest_frame), (101, 500));
    assert_eq!(stats.frames_took, 101 * 500);
    let rate = stats.rate().unwrap();
    assert_eq!(rate, 20.0);
    assert_eq!(Stats::default().rate(), None);
}

#[test]
fn input_is_only_counted_and_serial_numbers_are_masked() {
    let mut device = Bench::new();
    // Pytanie o numer egzemplarza i odpowiedź z numerem znanym z opisu USB.
    let device_info = [0x10, 0xff, 0x00, 0x0a, 0x00, 0x03, 0x00];
    device.record(Kind::Write, &device_info, Outcome::Done, 0, 0, 0);
    let slot = [0x11, 0xff, 0x00, 0x0a, 0x02, 0x00];
    device.record(Kind::Read, &slot, Outcome::Done, 0, 0, 0);
    device.record(Kind::Write, &[0x10, 0xff, 2, 0x0a], Outcome::Done, 0, 0, 0);
    let unit = [0x11, 0xff, 2, 0x0a, 1, 0xde, 0xad, 0xbe, 0xef, 0, 7];
    device.record(Kind::Read, &unit, Outcome::Done, 0, 0, 0);
    // Klawisz G: ta sama droga, ale nikt o niego nie pytał.
    device.record(Kind::Write, &device_info, Outcome::Done, 0, 0, 0);
    for _ in 0..12 {
        device.record(Kind::Read, &[0x11, 0xff, 8, 0, 4], Outcome::Done, 0, 0, 0);
    }
    assert_eq!(
        device.lines(),
        [
            "0.000 > 0.0 10 FF 00 0A 00 03 +1",
            "0.000 < 0.0 11 FF 00 0A 02 +1",
            "0.000 > 0.0 10 FF 02 0A",
            "0.000 < 0.0 11 FF 02 0A 01 ** ** ** ** ** ** :serial-number",
            "0.000 > 0.0 10 FF 00 0A 00 03 +1",
        ]
    );
    let quiet: Vec<_> = device.link().quiet.iter().map(Quiet::line).collect();
    assert_eq!(quiet, ["quiet ?5 :no-matching-request <100"]);
    assert_eq!(device.link().stats.received, 2);
    let journal = serde_json::to_string(device.link()).unwrap();
    assert_eq!(
        serde_json::from_str::<Link>(&journal).unwrap(),
        *device.link()
    );
}

#[test]
fn a_panic_message_loses_its_quotes_but_not_its_meaning() {
    for (message, expected) in [
        (
            "byte index 8 is not a char boundary; it is inside 'ż' (bytes 7..9) of `hunterż`",
            "byte index 8 is not a char boundary; it is inside \"…\" (bytes 7..9) of \"…\"",
        ),
        // Znak cytatu w samych danych i cytat bez końca.
        ("end 9 out of range of `a`b`", "end 9 out of range of \"…\""),
        (r#"no key "it's \"me\"" and more"#, "no key \"…\" and more"),
        ("cut in `hunter2", "cut in \"…\""),
        (
            "called `Result::unwrap()` on an `Err` value: Os { code: 5, message: \"Access\" }",
            "called `Result::unwrap()` on an `Err` value: Os { code: 5, message: \"…\" }",
        ),
        (
            "assertion `left == right` failed: it isn't\n  left: [1, 2]\n right: [104, 117]",
            "assertion `left == right` failed: it isn't\n  left: \"…\"",
        ),
        ("the worker didn't stop", "the worker didn't stop"),
        (
            "the worker didn't see 'example device name' in logs",
            "the worker didn't see \"…\" in logs",
        ),
        ("bad 'name isn't closed", "bad \"…\""),
    ] {
        assert_eq!(crash::without_quotes(message), expected);
    }
}

/// W Linuksie program widzi też klawiaturę tego samego urządzenia.
#[test]
fn nothing_tells_when_an_unknown_command_followed_a_key() {
    type Sent = (Kind, &'static [u8]);
    const UNKNOWN: Sent = (Kind::SetFeature, &[3, 1]);
    const PING: Sent = (Kind::Write, &[0x10, 0xff, 0, 0x1a]);
    const SILENCE: Sent = (Kind::Read, &[]);
    const KEY: Sent = (Kind::Read, &[0, 0, 0x17, 0, 0, 0, 0, 0]);
    let play = |steps: &[(Sent, Moment, u64)]| {
        let mut device = Bench::at(Spot {
            interface: Some(0),
            usages: vec![(1, 6)],
            inputs: Inputs::User,
            keys: Some([0].into()),
        });
        let vendor = Spot {
            interface: Some(1),
            usages: vec![(0xff00, 2)],
            inputs: Inputs::Vendor,
            keys: Some(Default::default()),
        };
        device.plug("vendor", vendor, None);
        assert_eq!(device.recorder.devices.len(), 1);
        for &((kind, data), at, frame) in steps {
            let link = usize::from((kind, data) != KEY);
            let outcome = match data {
                [] => Outcome::Silent,
                _ => Outcome::Done,
            };
            let turn = Turn {
                end: at * 1000,
                frame,
                ..Turn::default()
            };
            device
                .recorder
                .record(Some(link), kind, data, outcome, turn);
        }
        let link = device.link();
        let count = |ops: &VecDeque<Op>| ops.len();
        (count(&link.talk), count(&link.stream))
    };
    // Klawisz zapisany tuż po reakcji cofa ją razem z ciszą i klatką światła.
    let early = [(UNKNOWN, 5900, 0), (SILENCE, 5950, 0), (UNKNOWN, 5955, 7)];
    assert_eq!(play(&early), (2, 1));
    assert_eq!(play(&[&early[..], &[(KEY, 5960, 0)]].concat()), (0, 0));
    // Reakcja po klawiszu nie zostawia po sobie ciszy.
    let late = [(KEY, 5960, 0), (UNKNOWN, 5970, 0), (SILENCE, 5990, 0)];
    assert_eq!(play(&late), (0, 0));
    // Pytanie sprzed klawisza zostaje, ale cisza po nim już nie.
    let between = [(UNKNOWN, 5500, 0), (KEY, 6300, 0), (SILENCE, 6400, 0)];
    assert_eq!(play(&between), (1, 0));
    // Znane pytanie nie zależy od klawiszy.
    let known = [(KEY, 5960, 0), (PING, 5970, 0), (SILENCE, 5990, 0)];
    assert_eq!(play(&known), (2, 0));
}

#[test]
fn a_question_repeated_until_it_works_is_one_failure() {
    let mut device = Bench::new();
    let ping = [0x10, 0xff, 0, 0x1a];
    device.record(Kind::Write, &ping, Outcome::Done, 0, 0, 0);
    for _ in 0..3 {
        device.record(Kind::Read, &[], failed("not ready"), 0, 1000, 0);
    }
    device.record(Kind::Read, &ping, Outcome::Done, 0, 0, 0);
    assert_eq!(device.link().stats.failed, 1);
    assert_eq!(device.link().talk.len(), 3);
    assert_eq!(
        device.link().talk[1].line(0),
        "0.000 < 3.0 +0 ! not ready x3"
    );
    let read = Op::parse("0.000 < 3.0 +0 ! not ready x3").unwrap();
    assert_eq!((read.outcome, read.repeats), (failed("not ready"), 3));
}

#[test]
fn old_operations_make_room_for_new_ones() {
    let mut device = Bench::new();
    let ping = [0x11, 0xff, 0, 0x1a, 1, 1, 1];
    for _ in 0..TALK.ops + 5 {
        device.record(Kind::Write, &ping, Outcome::Done, 0, 0, 0);
    }
    assert_eq!(device.link().talk.len(), TALK.ops);
    let mut recorder = Recorder::default();
    for number in 0..EVENTS + 5 {
        recorder.event("scan", &number.to_string(), false, 0);
    }
    assert_eq!(recorder.events.len(), EVENTS);
    recorder.event("rgb", "worker stopped", true, 1_000_000);
    recorder.event("rgb", "worker stopped", true, 2_000_000);
    let last = recorder.events.back().unwrap();
    assert_eq!(last.line(3_000_000), "-1.000 ! rgb: worker stopped x2");
}

#[test]
fn another_program_reads_the_journal_through_a_pipe() {
    let program: &'static str = format!("test-{}", std::process::id()).leak();
    assert_eq!(ask(program).unwrap_err().kind(), io::ErrorKind::NotFound);
    serve(program);
    note("test", "hello from the pipe");
    let journal = ask(program).unwrap();
    assert_eq!(journal.program, program);
    let mut texts = journal.events.iter().map(|event| event.text.as_str());
    assert!(texts.any(|text| text == "hello from the pipe"));
}

#[test]
fn a_recording_answers_only_the_recorded_requests() {
    let report = "\
[events]
-9.000 scan: ok
[traffic 1234:5678#1 if0 FF00:0001 nginehub]
opened 1, sent 2
-3.000 > 0.5 01 02 +2
-2.900 < 1.0 01 AA +2
-2.800 < 9.0 -
-2.000 >f 0.5 05 +1
-1.900 <f 0.5 05 07
~ lights
-1.000 > 0.1 FF
[crash nginehub]
";
    assert!(Replay::from_report(report, "9999:0000").is_none());
    let summary = "[traffic 1234:5678#1]\n-3.000 > 0.5 ?20 ! gone";
    assert!(Replay::from_report(summary, "1234:5678").is_none());
    let mut device = Replay::from_report(report, "1234:5678").unwrap();
    assert_eq!(device.left(), 5);
    device.send(Kind::Write, &[1, 2, 0, 0]).unwrap();
    assert_eq!(
        device.receive(Kind::Read).unwrap().unwrap(),
        [1, 0xaa, 0, 0]
    );
    // Nieodebrana cisza nie przeszkadza w następnym pytaniu.
    device.send(Kind::SetFeature, &[5, 0]).unwrap();
    assert_eq!(device.receive(Kind::Read).unwrap(), None);
    assert_eq!(device.receive(Kind::GetFeature).unwrap().unwrap(), [5, 7]);
    assert_eq!(device.left(), 0);
}

#[test]
#[should_panic(expected = "recorded Write 01, sent Write 02")]
fn a_different_packet_is_reported_with_both_contents() {
    let recorded = Op::parse("-1.0 > 0.1 01").unwrap();
    let _ = Replay::new([recorded]).send(Kind::Write, &[2]);
}

#[test]
fn hidden_bytes_are_not_compared_with_what_the_program_sends() {
    let report = "[traffic 1234:5678#1]\n-3 > 0.1 01 ** ** 04 +1\n-2 < 1.0 01 ** 03";
    let mut device = Replay::from_report(report, "1234:5678").unwrap();
    device.send(Kind::Write, &[1, 7, 8, 4, 0]).unwrap();
    let reply = device.receive(Kind::Read).unwrap().unwrap();
    assert_eq!(reply, [1, b'*', 3]);
    let op = Op::parse("-3.000 > 0.1 01 ** ** 04 ** +1").unwrap();
    assert_eq!((op.length, op.masked), (6, vec![1..3, 4..5]));
}

#[test]
#[should_panic(expected = "recorded")]
fn bytes_next_to_the_hidden_ones_still_count() {
    let report = "[traffic 1234:5678#1]\n-3 > 0.1 01 ** 04";
    let mut device = Replay::from_report(report, "1234:5678").unwrap();
    let _ = device.send(Kind::Write, &[1, 7, 5]);
}

#[test]
fn frame_rate_uses_only_measured_intervals_in_each_burst() {
    let mut device = Bench::new();
    for (n, end) in [30_000, 50_000, 2_000_000, 2_020_000]
        .into_iter()
        .enumerate()
    {
        device.record(Kind::Write, &[7], Outcome::Done, end, 100, n as u64 + 1);
        assert_eq!(device.link().stats.rate(), (n != 0).then_some(50.0));
    }
    assert_eq!(device.link().stats.frame_gaps, 2);
}

#[test]
fn clearing_in_the_middle_of_a_frame_starts_a_new_measurement() {
    let mut device = Bench::new();
    device.record(Kind::Write, &[7], Outcome::Done, 30_000, 900, 42);
    device.recorder.clear();
    device.record(Kind::Write, &[7], Outcome::Done, 31_000, 100, 42);
    device.record(Kind::Write, &[7], Outcome::Done, 51_000, 200, 43);
    let stats = &device.link().stats;
    assert_eq!(
        (stats.frames, stats.slowest_frame, stats.frames_took),
        (2, 200, 300)
    );
    assert_eq!(stats.rate(), Some(50.0));
}
