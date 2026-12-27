//! Czas po klawiszu, w którym nieznane raporty przepadają.

use crate::privacy::typing::Typing;

const MS: u64 = 1000;
const KEY: (Option<u8>, u8) = (Some(0), 0);

/// Klawisz naciśnięty i puszczony w tej chwili.
fn pressed(at: u64) -> Typing {
    let mut typing = Typing::default();
    typing.key(at * MS);
    typing
}

#[test]
fn the_gap_around_a_key_shows_only_whole_seconds() {
    for late in [150, 300, 999] {
        let at = 10_000 + late;
        assert_eq!(Typing::default().key(at * MS), Some(10_000 * MS));
        assert!(pressed(at).refuses(12_990 * MS), "{late}");
        assert!(!pressed(at).refuses(13_000 * MS), "{late}");
    }
    // Reakcja zapisana przed klawiszem może być jeszcze z poprzedniej sekundy.
    assert_eq!(Typing::default().key(10_050 * MS), Some(9_000 * MS));
    // Następny klawisz nie ma już czego cofać.
    assert_eq!(pressed(10_300).key(11_000 * MS), None);
}

#[test]
fn a_held_key_hides_everything_until_it_is_released() {
    let mut typing = pressed(10_300);
    typing.hold(KEY, true);
    typing.hold((Some(1), 4), true);
    assert!(typing.refuses(60_000 * MS));
    typing.hold((Some(1), 4), false);
    assert!(typing.refuses(90_000 * MS));
    typing.key(100_300 * MS);
    typing.hold(KEY, false);
    assert!(typing.refuses(102_900 * MS));
    assert!(!typing.refuses(103_500 * MS));
}

#[test]
fn a_light_that_fades_after_a_key_is_hidden_to_its_end() {
    let mut typing = pressed(10_300);
    for at in (10_500..21_000).step_by(250) {
        assert!(typing.refuses(at * MS), "{at}");
    }
    // Animacja bez końca nie może zasłonić reszty rozmowy.
    assert!(!typing.refuses(21_000 * MS));
    // Raport po przerwie to już nie to samo gaśnięcie.
    assert!(!pressed(10_300).refuses(13_250 * MS));
}
