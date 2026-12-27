//! Czy komputer spał. Po uśpieniu urządzenia mogły stracić kolory, a uchwyty
//! przestać działać.

use std::time::{Duration, Instant};

/// Dłuższa cisza między obrotami pętli to uśpiony komputer. W Windows zegar
/// `Instant` liczy także ten czas.
const SILENCE: Duration = Duration::from_secs(20);

/// Pytaj przy każdym obrocie pętli.
pub struct Asleep {
    last: Instant,
    #[cfg(not(windows))]
    uptime: Uptime,
}

impl Asleep {
    pub fn new(now: Instant) -> Self {
        Self {
            last: now,
            #[cfg(not(windows))]
            uptime: Uptime::new(now),
        }
    }

    /// Czy od poprzedniego pytania komputer był uśpiony.
    pub fn passed(&mut self, now: Instant) -> bool {
        let silence = now.saturating_duration_since(self.last);
        self.last = now;
        #[cfg(not(windows))]
        let stood_still = self.uptime.ran_ahead(now);
        #[cfg(windows)]
        let stood_still = false;
        silence > SILENCE || stood_still
    }
}

/// W Linuksie `Instant` podczas uśpienia stoi, a czas od startu systemu biegnie.
#[cfg(not(windows))]
struct Uptime {
    checked: Instant,
    uptime: Option<Duration>,
}

#[cfg(not(windows))]
impl Uptime {
    /// Animacje pytają przy każdej klatce, a plik wystarczy czytać co sekundę.
    const EVERY: Duration = Duration::from_secs(1);

    fn new(now: Instant) -> Self {
        Self {
            checked: now,
            uptime: Self::read(),
        }
    }

    fn read() -> Option<Duration> {
        let text = std::fs::read_to_string("/proc/uptime").ok()?;
        let seconds = text.split_whitespace().next()?.parse().ok()?;
        Duration::try_from_secs_f64(seconds).ok()
    }

    fn ran_ahead(&mut self, now: Instant) -> bool {
        let clock = now.saturating_duration_since(self.checked);
        if clock < Self::EVERY {
            return false;
        }
        let before = std::mem::replace(&mut self.uptime, Self::read());
        self.checked = now;
        is_ahead(clock, before, self.uptime)
    }
}

/// Zapas na odczyt pliku i wątek, który długo czekał na procesor.
#[cfg(any(not(windows), test))]
fn is_ahead(clock: Duration, before: Option<Duration>, after: Option<Duration>) -> bool {
    const SPARE: Duration = Duration::from_secs(2);
    match (before, after) {
        (Some(before), Some(after)) => after.saturating_sub(before) > clock + SPARE,
        _ => false,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_a_long_silence_means_sleep() {
        let start = Instant::now();
        let mut asleep = Asleep::new(start);
        assert!(!asleep.passed(start + Duration::from_secs(10)));
        assert!(asleep.passed(start + Duration::from_secs(40)));
        assert!(!asleep.passed(start + Duration::from_secs(41)));
    }

    #[test]
    fn a_clock_that_stood_still_is_noticed_by_the_system_uptime() {
        let seconds = |count| Some(Duration::from_secs(count));
        let clock = Duration::from_secs(1);
        assert!(!is_ahead(clock, seconds(100), seconds(101)));
        assert!(!is_ahead(clock, seconds(100), seconds(103)));
        assert!(is_ahead(clock, seconds(100), seconds(400)));
        assert!(!is_ahead(clock, None, seconds(400)) && !is_ahead(clock, seconds(100), None));
    }

    #[cfg(not(windows))]
    #[test]
    fn the_system_uptime_can_be_read() {
        assert!(Uptime::read().is_some_and(|uptime| uptime > Duration::ZERO));
    }
}
