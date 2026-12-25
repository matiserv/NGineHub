//! Polecenia dla kierownicy w trybie natywnym. Każde ma siedem bajtów.

pub type Command = [u8; 7];

pub const MIN_RANGE: u16 = 40;
pub const MAX_RANGE: u16 = 900;

/// Pełny obrót kierownicy w stopniach, od oporu do oporu.
pub fn range(degrees: u16) -> Command {
    let [low, high] = degrees.clamp(MIN_RANGE, MAX_RANGE).to_le_bytes();
    [0xf8, 0x81, low, high, 0, 0, 0]
}

/// Pięć par diod. Najniższy bit to para zewnętrzna, najwyższy środkowa.
pub fn leds(mask: u8) -> Command {
    [0xf8, 0x12, mask & 0x1f, 0, 0, 0, 0]
}

/// Zatrzymuje wszystkie siły wysłane do kierownicy.
pub const STOP_FORCES: Command = [0xf3, 0, 0, 0, 0, 0, 0];

pub const SPRING_OFF: Command = [0xf5, 0, 0, 0, 0, 0, 0];

/// Sprężyna centrująca o sile 0.0–1.0.
///
/// Do dwóch trzecich skali rośnie do połowy możliwości silników, a dalej
/// szybciej, aż do całości.
pub fn spring(strength: f32) -> Vec<Command> {
    const KNEE: f32 = 2.0 / 3.0;
    let strength = if strength.is_nan() {
        0.0
    } else {
        strength.clamp(0.0, 1.0)
    };
    if strength == 0.0 {
        return vec![SPRING_OFF];
    }
    let below = (strength / KNEE).min(1.0);
    let above = ((strength - KNEE) / (1.0 - KNEE)).max(0.0);
    let slope = (6.0 * below + 1.5 * above) as u8;
    let limit = (128.0 * below + 127.0 * above).round() as u8;
    vec![
        [0xfe, 0x0d, slope, slope, limit, 0, 0],
        [0x14, 0, 0, 0, 0, 0, 0],
    ]
}

/// Ostatnie z czterech miejsc na siły w kierownicy.
const OUR_SLOT: u8 = 0x80;

/// Tłumienie o sile 0.0–1.0: opór rośnie z szybkością obracania.
pub fn damper(strength: f32) -> Command {
    let strength = if strength.is_nan() {
        0.0
    } else {
        strength.clamp(0.0, 1.0)
    };
    if strength == 0.0 {
        return [OUR_SLOT | 0x03, 0, 0, 0, 0, 0, 0];
    }
    let slope = (strength * 15.0).round().max(1.0) as u8;
    [OUR_SLOT | 0x01, 0x0c, slope, 0, slope, 0, 0xff]
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn range_is_little_endian_and_clamped() {
        assert_eq!(range(900), [0xf8, 0x81, 0x84, 0x03, 0, 0, 0]);
        assert_eq!(range(540), [0xf8, 0x81, 0x1c, 0x02, 0, 0, 0]);
        assert_eq!(range(5), range(MIN_RANGE));
        assert_eq!(range(2000), range(MAX_RANGE));
    }

    #[test]
    fn damper_stops_at_zero_and_grows() {
        assert_eq!(damper(0.0), [0x83, 0, 0, 0, 0, 0, 0]);
        assert_eq!(damper(f32::NAN), damper(0.0));
        assert_eq!(damper(0.01)[..6], [0x81, 0x0c, 1, 0, 1, 0]);
        assert_eq!(damper(9.0)[..6], [0x81, 0x0c, 15, 0, 15, 0]);
    }

    #[test]
    fn only_five_led_bits_are_sent() {
        assert_eq!(leds(0xff)[2], 0x1f);
    }

    #[test]
    fn spring_matches_known_points() {
        assert_eq!(spring(0.0), [SPRING_OFF]);
        assert_eq!(spring(f32::NAN), [SPRING_OFF]);
        assert_eq!(spring(0.5)[0], [0xfe, 0x0d, 4, 4, 0x60, 0, 0]);
        assert_eq!(spring(1.0)[0], [0xfe, 0x0d, 7, 7, 0xff, 0, 0]);
        assert_eq!(spring(7.0), spring(1.0));
    }

    #[test]
    fn spring_never_weakens_as_it_goes_up() {
        let force = |n| {
            let first = spring(n as f32 / 100.0)[0];
            (first[2], first[4])
        };
        for n in 2..=100 {
            let (before, now) = (force(n - 1), force(n));
            assert!(now.0 >= before.0 && now.1 >= before.1, "{n}%");
        }
    }
}
