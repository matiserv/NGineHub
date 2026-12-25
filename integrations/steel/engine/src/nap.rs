//! Czekanie bez marnowania procesora.

use std::thread;
use std::time::{Duration, Instant};

use windows::Win32::Foundation::{CloseHandle, HANDLE};
use windows::Win32::System::Threading::{
    CREATE_WAITABLE_TIMER_HIGH_RESOLUTION, CreateWaitableTimerExW, INFINITE, SetWaitableTimer,
    TIMER_ALL_ACCESS, WaitForSingleObject,
};
use windows::core::PCWSTR;

/// Drzemka na jednym, stałym zegarze. `thread::sleep` za każdym razem zakłada
/// w Windows nowy, a przy stu drzemkach na sekundę to już widać.
pub struct Nap(Option<HANDLE>);

impl Nap {
    pub fn new() -> Self {
        let flags = CREATE_WAITABLE_TIMER_HIGH_RESOLUTION;
        let access = TIMER_ALL_ACCESS.0;
        Self(unsafe { CreateWaitableTimerExW(None, PCWSTR::null(), flags, access) }.ok())
    }

    pub fn rest(&self, time: Duration) {
        // Wartość ujemna to czas od teraz, w porcjach po 100 ns.
        let due = -((time.as_nanos() / 100) as i64);
        let set = |timer| unsafe { SetWaitableTimer(timer, &due, 0, None, None, false) }.is_ok();
        match self.0 {
            Some(timer) if set(timer) => unsafe {
                WaitForSingleObject(timer, INFINITE);
            },
            _ => thread::sleep(time),
        }
    }
}

impl Drop for Nap {
    fn drop(&mut self) {
        if let Some(timer) = self.0 {
            let _ = unsafe { CloseHandle(timer) };
        }
    }
}

/// Przewiduje następną porcję dźwięku, żeby nie zaglądać po nią co chwilę.
pub struct Pace {
    every: Duration,
    came: Option<Instant>,
    /// Zaglądaliśmy już po tę porcję i jeszcze jej nie było.
    early: bool,
}

/// Tak często zaglądamy, gdy porcja ma przyjść lada chwila.
const PEEK: Duration = Duration::from_millis(1);

impl Pace {
    pub fn new(every: Duration) -> Self {
        Self {
            every,
            came: None,
            early: false,
        }
    }

    /// Ile odpocząć. `got`: przed chwilą była porcja.
    pub fn next(&mut self, got: bool, now: Instant) -> Duration {
        if got {
            // Porcja czekała już przy pierwszym spojrzeniu, więc nie wiadomo
            // jak długo. Następnym razem zajrzymy odrobinę wcześniej.
            let waited = if self.early { Duration::ZERO } else { PEEK / 2 };
            self.came = now.checked_sub(waited);
        }
        self.early = !got;
        let due = self.came.map(|came| came + self.every - PEEK);
        due.map_or(PEEK, |due| due.saturating_duration_since(now).max(PEEK))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Udaje mikrofon oddający porcje w podanych chwilach (w mikrosekundach).
    /// Zwraca największe spóźnienie i średnią liczbę spojrzeń na porcję.
    fn play(arrivals: &[u64], every: Duration) -> (u64, f32) {
        let start = Instant::now();
        let mut pace = Pace::new(every);
        let (mut at, mut looks, mut worst) = (0u64, 0u32, 0u64);
        let mut left = arrivals.iter().enumerate().peekable();
        while left.peek().is_some() {
            looks += 1;
            let mut got = false;
            while let Some((n, when)) = left.next_if(|(_, when)| **when <= at) {
                got = true;
                // Początek to strojenie.
                if n > 50 {
                    worst = worst.max(at - when);
                }
            }
            let rest = pace.next(got, start + Duration::from_micros(at));
            // Zegar Windows budzi trochę za późno.
            at += rest.as_micros() as u64 + 300;
        }
        (worst, looks as f32 / arrivals.len() as f32)
    }

    #[test]
    fn steady_blocks_are_met_on_time_with_few_looks() {
        let ten = Duration::from_millis(10);
        let blocks: Vec<u64> = (0..2000).map(|n| 5_000 + n * 10_000).collect();
        let (worst, looks) = play(&blocks, ten);
        assert!(
            worst <= 1_600 && looks < 2.6,
            "{worst} us, {looks} spojrzeń"
        );
        // Zegar mikrofonu odrobinę szybszy i wolniejszy od naszego.
        for step in [9_990, 10_010] {
            let blocks: Vec<u64> = (0..2000).map(|n| 5_000 + n * step).collect();
            let (worst, looks) = play(&blocks, ten);
            assert!(
                worst <= 1_600 && looks < 2.6,
                "{step}: {worst} us, {looks} spojrzeń"
            );
        }
    }

    #[test]
    fn uneven_blocks_are_never_far_behind() {
        // Porcje po 128 próbek: 480 zbiera się raz po 8, raz po 10,7 ms.
        let blocks: Vec<u64> = (1..2000u64)
            .map(|n| (n * 480).div_ceil(128) * 128 * 1_000 / 48)
            .collect();
        let (worst, looks) = play(&blocks, Duration::from_millis(10));
        assert!(worst < 4_000 && looks < 3.5, "{worst} us, {looks} spojrzeń");
    }

    #[test]
    fn naps_last_as_long_as_asked() {
        let nap = Nap::new();
        assert!(nap.0.is_some());
        let start = Instant::now();
        (0..20).for_each(|_| nap.rest(Duration::from_millis(5)));
        let spent = start.elapsed().as_millis();
        assert!((98..180).contains(&spent), "{spent} ms");
    }
}
