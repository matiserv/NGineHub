//! Chwile naciśnięć klawiszy. Efekt świetlny potrafi wysłać raport po każdym
//! z nich, a program producenta pytać o stan klawiszy, więc nieznane raporty
//! z tego czasu przepadają.
//!
//! Granice liczymy do pełnych sekund, bo brak wierszy też mówi, kiedy ktoś
//! zaczął i skończył pisać.

use crate::trace::Moment;

const SECOND: Moment = 1_000_000;
/// Tyle po klawiszu raport może być na niego reakcją.
const REACTION: Moment = 2 * SECOND;
/// Światło gaśnie w wielu krokach. Raport tak blisko poprzedniego należy do tej
/// samej reakcji.
const CHAIN: Moment = 300_000;
const LONGEST: Moment = 10 * SECOND;
/// Raport klawisza bywa zapisany później niż reakcja na niego, a pytanie wysłane
/// tuż przed nim może dostać odpowiedź już z tym klawiszem.
const EARLIER: Moment = 100_000;

#[derive(Default)]
pub(super) struct Typing {
    last: Option<Moment>,
    /// Ostatni odrzucony raport.
    refused: Moment,
    /// Interfejs i numer raportu, w którym jest wciśnięty klawisz.
    held: Vec<(Option<u8>, u8)>,
}

/// Koniec sekundy, w której mija ten czas.
fn until(at: Moment, time: Moment) -> Moment {
    let end = at.saturating_add(time);
    end.checked_next_multiple_of(SECOND).unwrap_or(end)
}

impl Typing {
    fn covers(&self, at: Moment) -> bool {
        let Some(last) = self.last else {
            return false;
        };
        let is_chained = at.saturating_sub(self.refused) <= CHAIN;
        !self.held.is_empty()
            || at < until(last, REACTION)
            || (is_chained && at < until(last, LONGEST))
    }

    /// Czy raport wysłany teraz może być reakcją na klawisz.
    pub fn refuses(&mut self, at: Moment) -> bool {
        let is_covered = self.covers(at);
        if is_covered {
            self.refused = self.refused.max(at);
        }
        is_covered
    }

    /// Raport klawiatury. Przy pierwszym po przerwie zwraca chwilę, od której
    /// trzeba cofnąć wcześniejsze raporty.
    pub fn key(&mut self, at: Moment) -> Option<Moment> {
        let is_first = !self.covers(at);
        self.last = self.last.max(Some(at));
        is_first.then(|| at.saturating_sub(EARLIER) / SECOND * SECOND)
    }

    /// Czy w tym raporcie jest wciśnięty klawisz.
    pub fn hold(&mut self, place: (Option<u8>, u8), is_down: bool) {
        self.held.retain(|known| *known != place);
        if is_down {
            self.held.push(place);
        }
    }
}
