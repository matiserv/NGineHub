//! Porównuje dawny rytm świateł (praca, a po niej stała przerwa) z terminami
//! z `pacing`. Urządzenia są udawane, więc niczego nie wysyła. Trwa około 10 s:
//! `cargo run --release -p ngine-core --example pacing`

use std::{
    thread,
    time::{Duration, Instant},
};

use ngine_core::{
    lights::watch,
    pacing::{self, Alarm, Pace},
};

const RUN: Duration = Duration::from_secs(1);

/// Wysłanie jednej klatki.
type Send<'a> = &'a dyn Fn();

fn before(interval: Duration, send: Send) -> Vec<Instant> {
    let (start, mut frames) = (Instant::now(), Vec::new());
    while start.elapsed() < RUN {
        frames.push(Instant::now());
        send();
        thread::sleep(interval);
    }
    frames
}

fn after(name: &str, interval: Duration, send: Send) -> Vec<Instant> {
    let (start, mut frames) = (Instant::now(), Vec::new());
    let (alarm, mut pace) = (Alarm::default(), Pace::new(name));
    pace.tune(interval, interval);
    while start.elapsed() < RUN {
        if let Some(next) = pace.next() {
            alarm.wait(next);
        }
        let now = Instant::now();
        frames.push(now);
        send();
        let end = Instant::now();
        pace.sent(now, end);
        pace.finish(now, end, true);
    }
    frames
}

/// Tempo i o ile później niż po `interval` ruszała następna klatka.
fn report(name: &str, interval: Duration, frames: &[Instant]) {
    let gaps = frames.windows(2).map(|pair| pair[1] - pair[0]);
    let mut late: Vec<_> = gaps.map(|gap| gap.saturating_sub(interval)).collect();
    late.sort_unstable();
    let ms = |time: Duration| time.as_secs_f64() * 1000.;
    let at = |percent: usize| ms(late[(late.len() * percent).div_ceil(100) - 1]);
    let span = frames[frames.len() - 1] - frames[0];
    println!(
        "{name:<8} {:>6.1} fps   p50 {:>6.2}   p99 {:>6.2}   max {:>6.2} ms",
        late.len() as f64 / span.as_secs_f64(),
        at(50),
        at(99),
        at(100),
    );
}

fn compare(title: &str, interval: Duration, cost: Duration) {
    let send = || thread::sleep(cost);
    println!("\n{title}");
    report("before", interval, &before(interval, &send));
    report("after", interval, &after(title, interval, &send));
}

/// Ile razy na sekundę budzi się wątek, u którego nic się nie zmienia.
fn idle(mut sleep: impl FnMut()) -> f64 {
    let (start, mut wakes) = (Instant::now(), 0);
    while start.elapsed() < RUN {
        sleep();
        wakes += 1;
    }
    // Ostatnia pobudka tylko kończy pomiar.
    f64::from(wakes - 1) / RUN.as_secs_f64()
}

fn main() {
    let ms = Duration::from_millis;
    for hz in [30, 60, 120] {
        let title = format!("{hz} Hz, sending takes 3 ms");
        compare(&title, Duration::from_secs(1) / hz, ms(3));
    }
    compare("25 Hz, sending takes 45 ms", ms(40), ms(45));

    let old = idle(|| thread::sleep(ms(249)));
    let alarm = Alarm::default();
    watch::subscribe(&alarm);
    let end = Instant::now() + RUN;
    let new = idle(|| {
        alarm.wait(end);
    });
    println!("\nidle worker: before {old:.0} wake-ups/s, after {new:.0}");
    println!("plus one thread per process that waits for saved settings: 1 wake-up/s");

    println!("\npacing::stats()");
    for device in pacing::stats() {
        println!("{device:?}");
    }
}
