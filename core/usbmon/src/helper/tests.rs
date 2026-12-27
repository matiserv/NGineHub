use super::*;
use crate::abi::transfer;
use crate::device::tests::{COMPOSITE, plug};
use crate::filter::tests::{event, read};
use crate::recorder::tests::{Pipe, pipe, send};
use std::io::Read;
use std::os::fd::OwnedFd;
use std::path::Path;
use std::process::{Command, Stdio};
use std::thread::JoinHandle;

fn order() -> Order {
    Order {
        load: false,
        port: "1-2.4".into(),
        bus: 1,
        address: 9,
        model: Model {
            vid: 0x046d,
            pid: 0xc08b,
            revision: 0x2703,
        },
    }
}

fn parse(arguments: &[&str]) -> Option<Order> {
    Order::parse(arguments.iter().map(OsString::from))
}

#[test]
fn an_order_has_exactly_one_accepted_spelling() {
    for load in [false, true] {
        let order = Order { load, ..order() };
        let arguments = order.arguments();
        assert_eq!(
            Order::parse(arguments.clone().map(OsString::from)),
            Some(order)
        );
        assert_eq!(arguments[1..], ["1-2.4", "1", "9", "046d:c08b:2703"]);
    }
    let good = ["record", "1-2.4", "1", "9", "046d:c08b:2703"];
    assert!(parse(&good).is_some());
    for (index, bad) in [
        (0, "Record"),
        (0, ""),
        (0, "--help"),
        (0, "/bin/sh"),
        (1, "../../etc"),
        (1, "1-2.4/../1-1"),
        (1, "usb1"),
        (1, "2-2.4"),
        (1, "1-2:1.0"),
        (2, "0"),
        (2, "01"),
        (2, "+1"),
        (2, "1 "),
        (2, "65536"),
        (3, "0"),
        (3, "128"),
        (3, "9\n"),
        (3, "-9"),
        (4, "046D:C08B:2703"),
        (4, "46d:c08b:2703"),
        (4, "046d:c08b"),
        (4, "046d:c08b:2703:1"),
        (4, "+46d:c08b:2703"),
    ] {
        let mut arguments = good;
        arguments[index] = bad;
        assert_eq!(parse(&arguments), None, "{index} {bad:?}");
    }
    assert_eq!(parse(&good[..4]), None);
    assert_eq!(
        parse(&[&good[..], &["--output=/etc/passwd"]].concat()),
        None
    );
    assert_eq!(parse(&[]), None);
    let long = "1".repeat(100_000);
    assert_eq!(parse(&["record", &long, "1", "9", "046d:c08b:2703"]), None);
}

#[test]
fn an_order_matches_only_the_device_it_was_made_for() {
    let sys = tempfile::tempdir().unwrap();
    plug(sys.path(), "1-2", 9, (0x046d, 0xc08b), COMPOSITE);
    let device = Device::open(sys.path(), "1-2").unwrap();
    let order = Order::new(&device, true);
    assert!(order.matches(&device));
    for other in [
        Order {
            address: 10,
            ..order.clone()
        },
        Order {
            port: "1-3".into(),
            ..order.clone()
        },
        Order {
            model: Model {
                revision: 1,
                ..order.model
            },
            ..order.clone()
        },
    ] {
        assert!(!other.matches(&device));
    }
}

/// Pętla pomocnika w wątku, z potokami zamiast NGineHub i jądra.
struct Bench {
    sys: tempfile::TempDir,
    kernel: File,
    control: Option<File>,
    output: File,
    status: File,
    worker: Option<JoinHandle<(End, u64)>>,
}

fn pair() -> (File, File) {
    let (reader, writer) = io::pipe().unwrap();
    (OwnedFd::from(reader).into(), OwnedFd::from(writer).into())
}

fn recorder(sys: &Path, source: Pipe) -> Recorder<Pipe> {
    Recorder::new(source, Device::open(sys, "1-2").unwrap())
}

const WIDE: Limits = Limits {
    time: Duration::from_secs(30),
    bytes: 1 << 30,
    queue: 1 << 20,
};

impl Bench {
    fn start(limits: Limits) -> Self {
        Self::with_events(limits, 0)
    }

    fn with_events(limits: Limits, count: u64) -> Self {
        let sys = tempfile::tempdir().unwrap();
        plug(sys.path(), "1-2", 9, (1, 2), COMPOSITE);
        let (source, mut kernel) = pipe();
        // Queue one batch before the worker can reach the limit and close
        // the reader. Fit the smallest Linux pipe (one page).
        assert!(count <= 32);
        for id in 0..count {
            send(
                &mut kernel,
                event(b'C', transfer::INTERRUPT, 0x83, id),
                &[4; 32],
            );
        }
        let mut recorder = recorder(sys.path(), source);
        let opening = self::recorder(sys.path(), pipe().0).opening().len();
        let ((control, closer), (output, writer)) = (pair(), pair());
        let (status, reporter) = pair();
        let streams = Streams {
            control,
            output: writer,
            status: reporter,
        };
        let worker = std::thread::spawn(move || stream(&mut recorder, &streams, &limits));
        let mut bench = Self {
            sys,
            kernel,
            control: Some(closer),
            output,
            status,
            worker: Some(worker),
        };
        let mut header = vec![0; opening];
        bench.output.read_exact(&mut header).unwrap();
        assert_eq!(header[20..24], 220u32.to_ne_bytes());
        assert_eq!(read(&header[24..]).len(), 10);
        bench
    }

    fn send(&mut self, id: u64) {
        let packet = event(b'C', transfer::INTERRUPT, 0x83, id);
        send(&mut self.kernel, packet, &[4; 32]);
    }

    fn end(&mut self) -> (End, u64) {
        self.worker.take().unwrap().join().unwrap()
    }

    fn rest(mut self) -> (Vec<u8>, String) {
        let (mut data, mut status) = (Vec::new(), String::new());
        self.output.read_to_end(&mut data).unwrap();
        self.status.read_to_string(&mut status).unwrap();
        (data, status)
    }
}

const RECORD: usize = 16 + 64 + 32;

/// Liczy się najlepsza próba, bo komputer z testami bywa zajęty czym innym.
#[test]
fn an_idle_bus_does_not_delay_the_cancellation() {
    let best = (0..5)
        .map(|_| {
            let mut bench = Bench::start(WIDE);
            std::thread::sleep(Duration::from_millis(120));
            let start = Instant::now();
            bench.control = None;
            assert_eq!(bench.end(), (End::Closed, 0));
            start.elapsed()
        })
        .min();
    assert!(best.unwrap() < Duration::from_millis(50), "{best:?}");
}

#[test]
fn any_byte_on_the_control_pipe_or_a_closed_reader_stops_it() {
    let mut bench = Bench::start(WIDE);
    bench.control.as_ref().unwrap().write_all(b"x").unwrap();
    assert_eq!(bench.end().0, End::Closed);

    let mut bench = Bench::start(WIDE);
    let (other, _) = pair();
    drop(std::mem::replace(&mut bench.output, other));
    assert_eq!(bench.end().0, End::Closed);
}

#[test]
fn events_arrive_while_the_recording_goes_on() {
    let mut bench = Bench::start(WIDE);
    let start = Instant::now();
    for id in 0..20 {
        bench.send(id);
        let mut record = [0; RECORD];
        bench.output.read_exact(&mut record).unwrap();
        assert_eq!(read(&record)[0].1, [4; 32]);
    }
    assert!(start.elapsed() < Duration::from_secs(2));
    bench.control = None;
    assert_eq!(bench.end(), (End::Closed, 0));
}

#[test]
fn a_reader_that_does_not_keep_up_costs_events_and_not_time_or_memory() {
    let mut bench = Bench::start(Limits {
        queue: 64 << 10,
        ..WIDE
    });
    // Potok mieści 64 KiB, kolejka drugie tyle. Reszta przepada.
    let sent = 4000;
    for id in 0..sent {
        bench.send(id);
    }
    std::thread::sleep(Duration::from_millis(250));
    std::fs::remove_dir_all(bench.sys.path().join("1-2")).unwrap();
    let start = Instant::now();
    let (end, lost) = bench.end();
    // Nikt nie czyta, więc pożegnanie też ma granicę.
    assert!(start.elapsed() < Duration::from_secs(2));
    assert_eq!(end, End::Gone);
    let (data, status) = bench.rest();
    let kept = (data.len() / RECORD) as u64;
    assert!(lost > 0 && kept + lost <= sent, "{kept} {lost}");
    // Sama kolejka mieści ponad pięćset zdarzeń, a więcej niż potok i kolejka
    // razem nigdy nie zajęliśmy.
    assert!((500..=1200).contains(&kept), "{kept}");
    assert!(status.ends_with(&format!("lost {lost}\n")), "{status:?}");
}

#[test]
fn unplugging_ends_an_idle_recording_and_earlier_events_survive() {
    let mut bench = Bench::start(WIDE);
    bench.send(1);
    std::thread::sleep(Duration::from_millis(50));
    let start = Instant::now();
    std::fs::remove_dir_all(bench.sys.path().join("1-2")).unwrap();
    plug(bench.sys.path(), "1-2", 9, (1, 2), COMPOSITE);
    bench.send(2);
    assert_eq!(bench.end().0, End::Gone);
    assert!(start.elapsed() < Duration::from_secs(2));
    let (data, _) = bench.rest();
    assert_eq!(read(&data).len(), 1);
}

#[test]
fn both_limits_end_the_recording_with_the_collected_data() {
    let mut bench = Bench::with_events(
        Limits {
            time: Duration::from_millis(200),
            ..WIDE
        },
        1,
    );
    let start = Instant::now();
    assert_eq!(bench.end().0, End::TimeLimit);
    assert!(start.elapsed() < Duration::from_secs(5));
    assert_eq!(bench.rest().0.len(), RECORD);

    let mut bench = Bench::with_events(
        Limits {
            bytes: 1000,
            ..WIDE
        },
        20,
    );
    assert_eq!(bench.end().0, End::SizeLimit);
    let (data, _) = bench.rest();
    assert!(!data.is_empty());
    assert_eq!(data.len() % RECORD, 0);
}

#[test]
fn a_broken_source_ends_the_recording() {
    let mut bench = Bench::start(WIDE);
    let (_, other) = pair();
    drop(std::mem::replace(&mut bench.kernel, other));
    assert_eq!(bench.end().0, End::Failed);
}

/// Trzy procesy, jak naprawdę: test, NGineHub na niby i pomocnik. Wyjściem
/// jest tu strumień błędów, bo na zwykłym pisze sam program testowy.
#[test]
fn the_helper_ends_when_the_application_is_killed() {
    const JOB: &str = "NGINE_TEST_USBMON";
    const NAME: &str = "helper::tests::the_helper_ends_when_the_application_is_killed";
    let again = |job: &str, sys: &Path| {
        let mut command = Command::new(std::env::current_exe().unwrap());
        command
            .args(["--exact", NAME])
            .env(JOB, job)
            .env("NGINE_TEST_SYS", sys)
            .stdout(Stdio::null());
        command
    };
    match std::env::var(JOB).as_deref() {
        Ok("application") => {
            let sys = std::env::var_os("NGINE_TEST_SYS").unwrap();
            let mut helper = again("helper", Path::new(&sys))
                .stdin(Stdio::piped())
                .spawn()
                .unwrap();
            // Wejście pomocnika zostaje otwarte do końca tego procesu, a ten
            // skończy się dopiero siłą.
            let _input = helper.stdin.take();
            helper.wait().unwrap();
            return;
        }
        Ok("helper") => {
            let sys = std::env::var_os("NGINE_TEST_SYS").unwrap();
            let (source, _kernel) = pipe();
            let copy = |fd: std::os::fd::BorrowedFd| File::from(fd.try_clone_to_owned().unwrap());
            use std::os::fd::AsFd;
            let streams = Streams {
                control: copy(io::stdin().as_fd()),
                output: copy(io::stderr().as_fd()),
                status: File::options().write(true).open("/dev/null").unwrap(),
            };
            stream(&mut recorder(Path::new(&sys), source), &streams, &WIDE);
            return;
        }
        _ => {}
    }
    let sys = tempfile::tempdir().unwrap();
    plug(sys.path(), "1-2", 9, (1, 2), COMPOSITE);
    let mut application = again("application", sys.path())
        .stderr(Stdio::piped())
        .spawn()
        .unwrap();
    let mut output = application.stderr.take().unwrap();
    let mut header = [0; 24];
    output.read_exact(&mut header).unwrap();
    assert_eq!(header, crate::filter::file_header());
    let start = Instant::now();
    application.kill().unwrap();
    application.wait().unwrap();
    // Koniec strumienia oznacza, że nie żyje już żaden proces, który go miał.
    output.read_to_end(&mut Vec::new()).unwrap();
    assert!(start.elapsed() < Duration::from_secs(3));
}
