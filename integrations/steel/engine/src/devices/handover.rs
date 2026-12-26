//! Oddanie pokrętła ChatMix programowi. Stacja może o nim zapomnieć, gdy
//! słuchawki się wyłączą albo komputer zaśnie, więc po powrocie prosimy znowu.

use std::time::{Duration, Instant};

/// Wracające słuchawki rozłączają się czasem kilka razy z rzędu. Prosimy
/// dopiero, gdy połączenie się ustoi.
const SETTLE: Duration = Duration::from_millis(500);
/// Pętla kręci się co kilkanaście milisekund. Taka przerwa to uśpiony komputer.
const ASLEEP: Duration = Duration::from_secs(10);

pub struct Handover {
    given: bool,
    due: Option<Instant>,
    present: bool,
    turned: Instant,
}

impl Handover {
    pub fn new(now: Instant) -> Self {
        Self {
            given: false,
            due: None,
            present: false,
            turned: now,
        }
    }

    pub fn is_given(&self) -> bool {
        self.given
    }

    /// Czy słuchawki są teraz włączone i w zasięgu.
    pub fn seen(&mut self, present: bool, now: Instant) {
        match (self.present, present) {
            (false, true) => self.again(now),
            (_, false) => self.due = None,
            _ => {}
        }
        self.present = present;
    }

    pub fn again(&mut self, now: Instant) {
        self.due = Some(now + SETTLE);
    }

    /// Wołane w każdym obrocie pętli. Zwraca to, co trzeba wysłać.
    pub fn turn(&mut self, wanted: bool, now: Instant) -> Option<bool> {
        if now.saturating_duration_since(self.turned) > ASLEEP {
            self.again(now);
        }
        self.turned = now;
        if self.given != wanted {
            self.given = wanted;
            return Some(wanted);
        }
        self.due.take_if(|due| now >= *due)?;
        wanted.then_some(true)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn at(start: Instant, millis: u64) -> Instant {
        start + Duration::from_millis(millis)
    }

    #[test]
    fn a_returning_headset_is_asked_once_after_it_settles() {
        let start = Instant::now();
        let mut dial = Handover::new(start);
        assert_eq!(dial.turn(true, start), Some(true));
        // Seria połączeń i rozłączeń w ciągu pół sekundy.
        for (millis, present) in [(100, true), (200, false), (300, true), (400, false)] {
            dial.seen(present, at(start, millis));
            assert_eq!(dial.turn(true, at(start, millis)), None);
        }
        dial.seen(true, at(start, 500));
        assert_eq!(dial.turn(true, at(start, 900)), None);
        assert_eq!(dial.turn(true, at(start, 1000)), Some(true));
        // Kolejne odczyty tego samego stanu niczego nie wysyłają.
        dial.seen(true, at(start, 1100));
        assert_eq!(dial.turn(true, at(start, 2000)), None);
    }

    #[test]
    fn sleep_brings_the_dial_back_but_only_when_wanted() {
        let start = Instant::now();
        let mut dial = Handover::new(start);
        assert_eq!(dial.turn(true, start), Some(true));
        assert_eq!(dial.turn(true, at(start, 60_000)), None);
        assert_eq!(dial.turn(true, at(start, 60_600)), Some(true));
        assert_eq!(dial.turn(false, at(start, 60_700)), Some(false));
        dial.again(at(start, 60_800));
        assert_eq!(dial.turn(false, at(start, 62_000)), None);
        assert!(!dial.is_given());
    }
}
