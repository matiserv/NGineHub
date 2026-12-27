//! Ile z jednego raportu zna tabela. Z tego samego korzysta ocena raportu
//! i ostatnia kontrola gotowego tekstu.

use std::ops::Range;

use super::Reason;
use super::policy::{Map, Treat};
use super::ruling::View;

/// Miejsca liczone tak jak w tabeli: zero to numer raportu.
pub(super) struct Extent {
    /// Tyle bajtów od początku zostaje.
    pub shown: usize,
    /// Dlaczego nie ma dalszych.
    pub cut: Option<Reason>,
    pub masked: Vec<Range<usize>>,
    pub mask: Option<Reason>,
}

impl Treat {
    /// Powód ukrycia danych prywatnych. Bajty, których po prostu nie znamy, nim
    /// nie są.
    pub fn private(self) -> Option<Reason> {
        match self {
            Self::Only(_, reason)
            | Self::Mask(_, reason)
            | Self::Cut(_, reason)
            | Self::Drop(reason) => {
                Some(reason).filter(|reason| !matches!(reason, Reason::NoRequest | Reason::Unknown))
            }
            Self::Keep(_) | Self::Known(_) | Self::Offer => None,
        }
    }

    /// Bez alokacji, gdy raport zostaje cały albo ucięty.
    pub fn extent(self, sum: Option<(usize, usize)>, view: &View) -> Extent {
        let all = view.len();
        let mut found = Extent {
            shown: all,
            cut: None,
            masked: Vec::new(),
            mask: None,
        };
        let is_sum = |at| sum.is_some_and(|(from, to)| (from..to).contains(&at));
        // Zero w nieznanym miejscu niczego nie mówi, a sumę liczymy sami.
        let is_unknown = |at| view.get(at) != Some(0) && !is_sum(at);
        match self {
            Self::Offer => {}
            Self::Drop(reason) => (found.shown, found.cut) = (0, Some(reason)),
            Self::Cut(at, reason) => (found.shown, found.cut) = (at.min(all), Some(reason)),
            Self::Mask(places, reason) => {
                let places = places.iter().map(|(from, to)| *from..(*to).min(all));
                // W polu bez wartości nie ma czego ukrywać.
                let has_value = |range: &Range<usize>| range.clone().any(is_unknown);
                found.masked = places.filter(has_value).collect();
                found.mask = (!found.masked.is_empty()).then_some(reason);
            }
            Self::Keep(known) => found.only(&[(0, known)], Reason::Unknown, all, is_unknown),
            Self::Only(places, reason) => found.only(places, reason, all, is_unknown),
            Self::Known(map) => {
                let addresses = addresses(map, view);
                let is_known = |at: usize| {
                    let known = addresses.clone().nth(at - map.data);
                    known.is_some_and(|address| map.has(address))
                };
                for at in (map.data..all).filter(|at| is_unknown(*at) && !is_known(*at)) {
                    found.hide(at..at + 1);
                }
            }
        }
        // Suma zdradza to, czego brakuje.
        if let Some((from, to)) = sum
            && (found.shown < all || !found.masked.is_empty() || !view.is_whole)
            && from < found.shown
        {
            found.hide(from..to.min(found.shown));
        }
        found
    }
}

impl Map {
    fn has(&self, address: usize) -> bool {
        let mut known = self.known.iter();
        known.any(|(from, to)| (*from..*to).contains(&address))
    }
}

/// Adresy kolejnych bajtów danych. Żadnych, gdy polecenie jest za krótkie.
fn addresses(map: &Map, view: &View) -> Range<usize> {
    view.span(map.span).unwrap_or(0..0)
}

impl Extent {
    fn only(
        &mut self,
        places: &[(usize, usize)],
        reason: Reason,
        all: usize,
        is_unknown: impl Fn(usize) -> bool,
    ) {
        let mut end = 0;
        for &(from, to) in places {
            let gap = end.min(all)..from.min(all);
            if gap.clone().any(&is_unknown) {
                self.hide(gap);
            }
            end = to;
        }
        let end = end.min(all);
        if reason != Reason::Unknown || (end..all).any(is_unknown) {
            (self.shown, self.cut) = (end, Some(reason));
        }
    }

    fn hide(&mut self, range: Range<usize>) {
        if range.is_empty() {
            return;
        }
        self.mask = self.mask.or(Some(Reason::Unknown));
        match self
            .masked
            .last_mut()
            .filter(|last| last.end == range.start)
        {
            Some(last) => last.end = range.end,
            None => self.masked.push(range),
        }
    }
}
