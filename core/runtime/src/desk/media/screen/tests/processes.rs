//! Prawdziwe osobne procesy: kopie programu testowego, które pytają o pulpit.
//! `cargo test --release -p ngine-core --lib screen::tests::processes -- --ignored --nocapture`.
//! Wypisują tylko czasy i formaty, nigdy treści ekranu.
use super::timing::{Stir, percentile, process_cpu};
use super::*;
use std::io::{BufRead, BufReader, Lines};
use std::process::{Child, ChildStdout, Command, Stdio};
use std::sync::atomic::{AtomicBool, Ordering::Relaxed};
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
    let (mut last, mut changed) = (None::<ImageFrame>, start);
    let mut due = start;
    while start.elapsed() < length {
        due += Duration::from_secs(1) / rate;
        thread::sleep(due.saturating_duration_since(Instant::now()));
        let picture = feed.latest().expect("the last picture is gone");
        ages.push(channel.age() as f64 / 1e3);
        if last.is_none_or(|last| !Arc::ptr_eq(&last.0, &picture.0)) {
            fresh += 1;
            gap = gap.max(changed.elapsed());
            changed = Instant::now();
        }
        last = Some(picture);
    }
    ages.sort_by(f64::total_cmp);
    (ages, fresh, gap)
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
    println!(
        "@  now {}: {fresh} pictures in {AFTER:?}, longest gap {:.0?}, the last picture stayed",
        role(),
        gap
    );
}

const MS: Duration = Duration::from_millis(1);

struct Running(Child, Lines<BufReader<ChildStdout>>);

impl Running {
    fn start(rate: u32, name: &str) -> Self {
        let mut child = Command::new(std::env::current_exe().unwrap())
            .args(["--ignored", "--exact", "--nocapture"])
            .arg("desk::media::screen::tests::processes::child")
            .env(RATE, rate.to_string())
            .env(NAME, name)
            .stdout(Stdio::piped())
            .spawn()
            .unwrap();
        let lines = BufReader::new(child.stdout.take().unwrap()).lines();
        Self(child, lines)
    }

    /// Przepisuje wiersze programu do podanego znacznika albo do końca.
    fn show(&mut self, last: &str) {
        for line in self.1.by_ref().map_while(Result::ok) {
            // Pierwszy wiersz dokleja się do nazwy testu.
            let Some((_, text)) = line.split_once('@') else {
                continue;
            };
            if text == last {
                return;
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
        let mut owner = Running::start(rate, &name);
        thread::sleep(Duration::from_secs(1));
        let mut readers = [(); 2].map(|()| Running::start(rate, &name));
        for program in std::iter::once(&mut owner).chain(&mut readers) {
            program.show("measured");
        }
        drop(owner);
        println!(" the owner is killed");
        for reader in &mut readers {
            reader.show("");
            assert!(reader.0.wait().unwrap().success());
        }
    }
}
