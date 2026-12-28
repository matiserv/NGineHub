//! Jedna skala suwaka szybkości dla wspólnego RGB, świateł urządzeń i podglądu.

/// Położenie suwaka, przy którym efekt idzie w zwykłym tempie.
pub const USUAL: f32 = 0.4;
/// Zwykłe tempo wzorów pojedynczych urządzeń, w obrotach na sekundę.
const TURNS: f32 = 0.29;

/// Równe przesunięcia suwaka mnożą tempo tyle samo razy, więc zmianę widać
/// na całej długości. `usual` wypada dokładnie na 40%.
pub(crate) fn span(speed: f32, slow: f32, usual: f32, fast: f32) -> f32 {
    let speed = speed.clamp(0., 1.);
    if speed <= USUAL {
        usual * (slow / usual).powf(1. - speed / USUAL)
    } else {
        usual * (fast / usual).powf((speed - USUAL) / (1. - USUAL))
    }
}

/// Od pięć razy wolniej do pięć razy szybciej niż zwykle.
pub fn factor(speed: f32) -> f32 {
    span(speed, 0.2, 1., 5.)
}

/// Obroty wzoru na sekundę w efektach pojedynczych urządzeń.
pub fn turns(speed: f32) -> f32 {
    TURNS * factor(speed)
}

/// Odwrotność `turns`, dla ustawień podanych w obrotach na sekundę.
pub fn from_turns(turns: f32) -> f32 {
    let log = (turns / TURNS).ln() / 5f32.ln();
    let speed = USUAL + log * if log < 0. { USUAL } else { 1. - USUAL };
    speed.clamp(0., 1.)
}

/// Podpis suwaka, na przykład „1,5×”.
pub fn label(speed: f32) -> String {
    format!("{}×", crate::i18n::decimal(factor(speed), 1))
}

/// Czas podglądu. Zmiana tempa nie przestawia wzoru w inne miejsce, tylko
/// od tej chwili prowadzi go szybciej lub wolniej.
#[derive(Clone, Copy, Debug)]
pub struct Clock {
    seconds: f32,
    at: std::time::Instant,
    speed: f32,
}

impl Clock {
    pub fn new(speed: f32) -> Self {
        Self {
            seconds: 0.,
            at: std::time::Instant::now(),
            speed,
        }
    }

    pub fn restart(&mut self) {
        *self = Self::new(self.speed);
    }

    /// Bieżąca chwila bez zmiany tempa.
    pub fn now(&self) -> f32 {
        self.seconds + self.at.elapsed().as_secs_f32()
    }

    /// Sekundy, które po przemnożeniu przez `factor(speed)` dają ciągły ruch.
    pub fn seconds(&mut self, speed: f32) -> f32 {
        self.advance(self.at.elapsed().as_secs_f32(), speed);
        self.seconds
    }

    fn advance(&mut self, passed: f32, speed: f32) {
        self.seconds += passed;
        self.at += std::time::Duration::from_secs_f32(passed);
        if speed != self.speed {
            self.seconds *= factor(self.speed) / factor(speed);
            self.speed = speed;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_part_of_the_slider_changes_the_tempo_and_the_default_stays() {
        assert_eq!((factor(USUAL), turns(USUAL)), (1., TURNS));
        assert!((factor(0.) - 0.2).abs() < 1e-5 && (factor(1.) - 5.).abs() < 1e-4);
        assert_eq!((factor(-1.), factor(2.)), (factor(0.), factor(1.)));
        for step in 0..10 {
            let (slow, fast) = (step as f32 / 10., (step + 1) as f32 / 10.);
            assert!(factor(fast) / factor(slow) > 1.25, "{slow}");
        }
    }

    #[test]
    fn a_tempo_in_turns_finds_its_place_on_the_slider() {
        for speed in [0., 0.2, USUAL, 0.7, 1.] {
            assert!((from_turns(turns(speed)) - speed).abs() < 1e-4, "{speed}");
        }
        assert_eq!((from_turns(0.), from_turns(90.)), (0., 1.));
    }

    #[test]
    fn moving_the_slider_keeps_the_pattern_in_place() {
        let mut clock = Clock::new(USUAL);
        clock.advance(100., USUAL);
        let before = clock.seconds * factor(USUAL);
        for speed in [0.41, 0.6, 1., 0.05] {
            clock.advance(0., speed);
            assert!((clock.seconds * factor(speed) - before).abs() < 0.01);
        }
        clock.advance(10., 0.05);
        assert!((clock.seconds * factor(0.05) - before - 10. * factor(0.05)).abs() < 0.01);
    }
}
