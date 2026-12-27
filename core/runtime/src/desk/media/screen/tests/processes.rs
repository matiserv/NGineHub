//! Kopie programu testowego. Zwykły test używa wyłącznie sztucznych klatek.
//! `cargo test --release -p ngine-core --lib screen::tests::processes -- --ignored --nocapture`.
//! Wypisują tylko czasy i formaty, nigdy treści ekranu.
use super::timing::{Stir, percentile, process_cpu};
use super::*;
use std::io::{BufRead, BufReader, Write};
use std::process::{Child, Command, Stdio};
use std::sync::atomic::{AtomicBool, Ordering::Relaxed};
use std::sync::mpsc::{self, Receiver};
use std::thread;

const RATE: &str = "NGINEHUB_TEST_SCREEN_RATE";
const NAME: &str = "NGINEHUB_TEST_SCREEN_NAME";
const WARM_UP: Duration = Duration::from_secs(2);
const LENGTH: Duration = Duration::from_secs(10);
/// Po pomiarze programy pytają dalej, a test zabija ten, który czyta.
const AFTER: Duration = Duration::from_secs(4);

static CAPTURES: AtomicBool = AtomicBool::new(false);

fn role() -> &'static str {
    if CAPTURES.load(Relaxed) {
        "owner"
    } else {
        "reader"
    }
}

/// Pyta w stałym tempie. Zwraca wiek obrazów i najdłuższą przerwę między nimi.
fn ask(feed: &Feed, rate: u32, length: Duration) -> (Vec<f64>, u32, Duration) {
    let channel = feed.0.current().unwrap();
    let start = Instant::now();
    let (mut ages, mut fresh, mut gap) = (Vec::new(), 0, Duration::ZERO);
    let (mut last, mut changed) = (feed.0.state().seen, start);
    let mut due = start;
    while start.elapsed() < length {
        due += Duration::from_secs(1) / rate;
        thread::sleep(due.saturating_duration_since(Instant::now()));
        feed.latest().expect("the last picture is gone");
        let sequence = feed.0.state().seen;
        ages.push(channel.age() as f64 / 1e3);
        if sequence != last {
            fresh += 1;
            gap = gap.max(changed.elapsed());
            changed = Instant::now();
        }
        last = sequence;
    }
    ages.sort_by(f64::total_cmp);
    (ages, fresh, gap.max(changed.elapsed()))
}

/// Jeden program. Bez zmiennych środowiska od testu niżej nic nie robi.
#[test]
#[ignore = "uruchamia go drugi test"]
fn child() {
    let (Ok(rate), Ok(name)) = (std::env::var(RATE), std::env::var(NAME)) else {
        return;
    };
    let rate = rate.parse().unwrap();
    let feed = Feed::of(Box::leak(Box::new(Program::new(name.leak(), &|| {
        CAPTURES.store(true, Relaxed);
        Box::<Source>::default()
    }))));
    let start = Instant::now();
    while feed.latest().is_none() {
        assert!(start.elapsed() < Duration::from_secs(10), "no picture");
        thread::sleep(MS);
    }
    println!(
        "@  {} got its first picture in {:.0?}",
        role(),
        start.elapsed()
    );
    println!("@ready {}", role());
    ask(&feed, rate, WARM_UP);

    let (cpu, start) = (process_cpu(), Instant::now());
    let (ages, fresh, _) = ask(&feed, rate, LENGTH);
    let seconds = start.elapsed().as_secs_f64();
    println!(
        "@  {}: {:.1} pictures/s, age p50 {:.2} p99 {:.2} max {:.2} ms, CPU of the process {:.2}% of one core",
        role(),
        f64::from(fresh) / seconds,
        percentile(&ages, 0.5),
        percentile(&ages, 0.99),
        percentile(&ages, 1.),
        (process_cpu() - cpu).as_secs_f64() / seconds * 100.,
    );
    println!("@measured");
    let (_, fresh, gap) = ask(&feed, rate, AFTER);
    assert!(
        fresh >= 2 && gap < AFTER / 2,
        "stale capture after takeover"
    );
    println!(
        "@  now {}: {fresh} pictures in {AFTER:?}, longest gap {:.0?}, the last picture stayed",
        role(),
        gap
    );
    println!("@finished {}", role());
}

const MS: Duration = Duration::from_millis(1);

struct Running(Child, Receiver<String>);

impl Running {
    fn start(rate: u32, name: &str) -> Self {
        Self::launch("child", rate, name)
    }

    fn launch(test: &str, rate: u32, name: &str) -> Self {
        let mut child = Command::new(std::env::current_exe().unwrap())
            .args(["--ignored", "--exact", "--nocapture"])
            .arg(format!("desk::media::screen::tests::processes::{test}"))
            .env(RATE, rate.to_string())
            .env(NAME, name)
            .stdout(Stdio::piped())
            .spawn()
            .unwrap();
        let out = child.stdout.take().unwrap();
        let (send, receive) = mpsc::channel();
        thread::spawn(move || {
            for line in BufReader::new(out).lines().map_while(Result::ok) {
                if let Some((_, text)) = line.split_once('@')
                    && send.send(text.to_string()).is_err()
                {
                    break;
                }
            }
        });
        Self(child, receive)
    }

    /// Brak znacznika, również po przedwczesnym końcu strumienia, jest błędem.
    fn show(&self, last: &str) -> String {
        let end = Instant::now() + Duration::from_secs(30);
        loop {
            let text = self
                .1
                .recv_timeout(end.saturating_duration_since(Instant::now()))
                .expect("missing marker");
            if let Some(value) = text.strip_prefix(last) {
                return value.to_owned();
            }
            println!("{text}");
        }
    }
}

impl Drop for Running {
    fn drop(&mut self) {
        let _ = self.0.kill();
        let _ = self.0.wait();
    }
}

#[test]
#[ignore = "czyta prawdziwy pulpit w osobnych procesach"]
fn real_programs_share_one_capture_and_survive_its_death() {
    let _stir = Stir::start();
    for rate in [60, 120] {
        println!("three programs, {rate} questions/s each");
        let name = format!("NGineHub.test.screen.{}.{rate}", std::process::id());
        let owner = Running::start(rate, &name);
        assert_eq!(owner.show("ready "), "owner");
        let mut readers = [(); 2].map(|()| Running::start(rate, &name));
        for reader in &readers {
            assert_eq!(reader.show("ready "), "reader");
        }
        for program in std::iter::once(&owner).chain(&readers) {
            program.show("measured");
        }
        drop(owner);
        println!(" the owner is killed");
        let mut owners = 0;
        for reader in &mut readers {
            owners += usize::from(reader.show("finished ") == "owner");
            assert!(reader.0.wait().unwrap().success());
        }
        assert_eq!(owners, 1);
    }
}

/// Każdy piksel zawiera PID właściciela oraz licznik z jego procesu.
#[derive(Default)]
struct Counter(u32);

impl Eye for Counter {
    fn look(&mut self) -> Step {
        self.0 += 1;
        let bytes = [std::process::id().to_ne_bytes(), self.0.to_ne_bytes()].concat();
        Step::New(Some(
            ImageFrame::from_rgba(bytes.repeat(PIXELS / 8)).unwrap(),
        ))
    }
    fn is_busy(&self) -> bool {
        false
    }
    fn collect(&mut self) -> Step {
        Step::Same
    }
    fn path(&self) -> String {
        "synthetic".into()
    }
}

#[test]
#[ignore = "uruchamia go test przekazywania odczytu między procesami"]
fn synthetic_child() {
    let Ok(name) = std::env::var(NAME) else {
        return;
    };
    let feed = Feed::of(Box::leak(Box::new(Program::new(name.leak(), &|| {
        CAPTURES.store(true, Relaxed);
        Box::<Counter>::default()
    }))));
    let end = Instant::now() + Duration::from_secs(30);
    while Instant::now() < end {
        if let Some(picture) = feed.latest() {
            let pixel = &picture.0[..8];
            assert!(picture.0.as_chunks::<8>().0.iter().all(|p| p == pixel));
            let owner = u32::from_ne_bytes(pixel[..4].try_into().unwrap());
            let number = u32::from_ne_bytes(pixel[4..].try_into().unwrap());
            println!("@{} {owner} {number} {}", feed.0.state().seen, role());
            std::io::stdout().flush().unwrap();
        }
        thread::sleep(10 * MS);
    }
}

#[derive(Clone, Copy, Debug)]
struct Frame {
    sequence: u64,
    owner: u32,
    number: u32,
    captures: bool,
}

fn until_frame(input: &Receiver<String>, accept: impl Fn(Frame) -> bool) -> Option<Frame> {
    let end = Instant::now() + Duration::from_secs(5);
    while Instant::now() < end {
        let text = input
            .recv_timeout(end.saturating_duration_since(Instant::now()))
            .ok()?;
        let mut fields = text.split_whitespace();
        let frame = Frame {
            sequence: fields.next()?.parse().ok()?,
            owner: fields.next()?.parse().ok()?,
            number: fields.next()?.parse().ok()?,
            captures: match fields.next()? {
                "owner" => true,
                "reader" => false,
                _ => return None,
            },
        };
        if accept(frame) {
            return Some(frame);
        }
    }
    None
}

fn progress(input: &Receiver<String>, previous: Frame) -> Option<Frame> {
    until_frame(input, |next| {
        next.owner == previous.owner
            && next.sequence > previous.sequence
            && next.number > previous.number
    })
}

#[test]
fn a_frozen_frame_even_with_new_sequence_numbers_is_not_progress() {
    let (tx, rx) = mpsc::channel();
    for sequence in [4, 4, 6, 8] {
        tx.send(format!("{sequence} 88 17 reader")).unwrap();
    }
    drop(tx);
    let first = until_frame(&rx, |_| true).unwrap();
    assert!(progress(&rx, first).is_none());
}

#[test]
fn readers_receive_new_synthetic_frames_after_the_actual_owner_dies() {
    let name = format!("NGineHub.test.takeover.{}", std::process::id());
    let start = || Running::launch("synthetic_child", 0, &name);
    let owner = start();
    let pid = owner.0.id();
    let first = until_frame(&owner.1, |_| true).expect("no owner");
    assert!(first.captures && first.owner == pid);
    let readers = [start(), start()];
    let before = readers.each_ref().map(|reader| {
        let frame = until_frame(&reader.1, |_| true).expect("reader not ready");
        assert!(!frame.captures && frame.owner == pid);
        progress(&reader.1, frame).expect("reader was already stuck")
    });
    drop(owner);
    let mut owners = 0;
    let mut winner = None;
    for (reader, previous) in readers.iter().zip(before) {
        let first = until_frame(&reader.1, |f| {
            f.owner != pid && f.sequence > previous.sequence
        })
        .expect("reader saw no takeover");
        assert_eq!(*winner.get_or_insert(first.owner), first.owner);
        let next = progress(&reader.1, first).expect("reader still has the last frame");
        assert_eq!(next.captures, reader.0.id() == first.owner);
        owners += usize::from(next.captures);
    }
    assert_eq!(owners, 1);
}
