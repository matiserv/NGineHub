//! Co tabela z `policy` mówi o jednym raporcie. Ukrywa także wtedy, gdy raport
//! nie zgadza się w szczegółach, a pokazuje tylko wtedy, gdy zgadza się wszystko.

use std::hash::{BuildHasher, Hasher, RandomState};
use std::ops::Range;

use super::Reason;
use super::policy::{Answer, Models, Protocol, Rule, Span, Test, Treat};
use crate::trace::Kind;

/// Bajty z numerem raportu na początku, nawet gdy w danych go nie ma.
#[derive(Clone, Copy)]
pub(super) struct View<'a> {
    pub data: &'a [u8],
    pub has_id: bool,
    /// Dane są całe, więc można liczyć sumę kontrolną i długość.
    pub is_whole: bool,
}

impl View<'_> {
    pub fn get(&self, at: usize) -> Option<u8> {
        match (self.has_id, at) {
            (true, at) => self.data.get(at).copied(),
            (false, 0) => Some(0),
            (false, at) => self.data.get(at - 1).copied(),
        }
    }

    pub fn len(&self) -> usize {
        self.data.len() + usize::from(!self.has_id)
    }

    /// Miejsce z tabeli jako miejsce w danych.
    pub fn place(&self, at: usize) -> usize {
        at.saturating_sub(usize::from(!self.has_id))
            .min(self.data.len())
    }

    pub fn word(&self, at: usize, is_big: bool) -> Option<usize> {
        let (a, b) = (self.get(at)?, self.get(at + 1)?);
        let word = if is_big { [a, b] } else { [b, a] };
        Some(u16::from_be_bytes(word).into())
    }

    /// Adresy, o których mówi polecenie.
    pub fn span(&self, span: &Span) -> Option<Range<usize>> {
        let start = self.word(span.address, span.is_big)?;
        let size = usize::from(self.get(span.size)?);
        Some(start..start + size.max(1))
    }
}

/// Funkcja urządzenia, na którą wskazuje polecenie.
#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) enum Function {
    /// Protokół nie ma takiej tabeli.
    None,
    Unmapped,
    Known(u16),
}

impl Test {
    pub fn holds(&self, kind: Kind, view: &View, function: Function) -> bool {
        let is = |at: &usize, test: &dyn Fn(u8) -> bool| view.get(*at).is_some_and(test);
        let within = |span, test: &dyn Fn(Range<usize>) -> bool| view.span(span).is_some_and(test);
        match self {
            Self::By(wanted) => *wanted == kind,
            Self::Is(at, byte) => view.get(*at) == Some(*byte),
            Self::Any(at, all) => is(at, &|byte| all.contains(&byte)),
            Self::Range(at, from, to) => is(at, &|byte| (*from..=*to).contains(&byte)),
            Self::Bits(at, mask, bits) => is(at, &|byte| byte & mask == *bits),
            Self::Lit(at, mask) => is(at, &|byte| byte & mask != 0),
            Self::Sum(sum) => {
                let sums = |all: &[u8]| all.iter().fold(0u8, |sum, byte| sum.wrapping_add(*byte));
                !view.is_whole || sums(view.data) == *sum
            }
            Self::Long(length) => !view.is_whole || view.len() == *length,
            Self::Feature(wanted) => function == Function::Known(*wanted),
            Self::Unmapped => function == Function::Unmapped,
            Self::Inside(span, from, to) => within(span, &|at| {
                at.start >= usize::from(*from) && at.end <= usize::from(*to)
            }),
            Self::Touches(span, from, to) => within(span, &|at| {
                at.start < usize::from(*to) && at.end > usize::from(*from)
            }),
        }
    }

    /// Bajt, o którym mówi warunek, jeśli jest jeden.
    pub fn place(&self) -> Option<usize> {
        match self {
            Self::Is(at, _)
            | Self::Any(at, _)
            | Self::Range(at, ..)
            | Self::Bits(at, ..)
            | Self::Lit(at, _) => Some(*at),
            _ => None,
        }
    }
}

/// Skąd wiadomo, że kolekcja używa tego protokołu.
#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub(super) enum Trust {
    /// Zgadza się model i kolekcja.
    Sure,
    /// Kolekcji nie znamy, więc wpis może tylko ukrywać.
    Undescribed,
    /// Ten producent, ale inna kolekcja. Wystarcza tylko do ukrycia tego, o czym
    /// wprost mówi reguła.
    Elsewhere,
}

impl Protocol {
    /// Czy raport ma kształt tego protokołu.
    pub fn has_shape(&self, kind: Kind, view: &View) -> bool {
        let has_id = view.get(0).is_some_and(|id| self.ids.contains(&id));
        (self.ids.is_empty() || has_id)
            && (!view.is_whole || self.length.is_none_or(|length| length == view.len()))
            && all(self.marks, kind, view, Function::None)
    }

    pub fn takes(&self, kind: Kind, view: &View) -> bool {
        self.asks.contains(&kind)
            && self.has_shape(kind, view)
            && all(self.proof, kind, view, Function::None)
    }

    /// Czy urządzenie odpowiada w tym protokole takim raportem.
    pub fn replies_by(&self, kind: Kind) -> bool {
        (self.is_direct && kind == Kind::GetFeature)
            || self.answers.iter().any(|answer| answer.by == kind)
    }

    pub fn rule(&self, kind: Kind, view: &View, function: Function) -> Option<&'static Rule> {
        let mut rules = self.rules.iter();
        rules.find(|rule| all(rule.when, kind, view, function))
    }

    /// `None`, gdy to na pewno inny protokół.
    pub fn trust(&self, model: (u16, u16), usages: &[(u16, u16)]) -> Option<Trust> {
        let is_here = |(page, usage): &(u16, u16)| {
            let mut all = self.usages.iter();
            all.any(|(p, u)| p == page && u.is_none_or(|u| u == *usage))
        };
        if !self.models.has(model) {
            None
        } else if self.usages.is_empty() || usages.iter().any(is_here) {
            Some(Trust::Sure)
        } else if usages.is_empty() {
            Some(Trust::Undescribed)
        } else {
            (!self.needs_place()).then_some(Trust::Elsewhere)
        }
    }

    /// Wpis dla każdego producenta poznajemy po kolekcji albo po sumie
    /// kontrolnej. Inny protokół potrafi mieć taki sam bajt, ale nie sumę.
    fn needs_place(&self) -> bool {
        matches!(self.models, Models::Any) && self.marks.is_empty()
    }

    /// Powód, dla którego raport trzeba ukryć, chociaż nie zgadza się kształt.
    /// W obcej kolekcji liczy się tylko to, co wprost mówi reguła.
    pub fn hides(
        &self,
        trust: Trust,
        kind: Kind,
        view: &View,
        function: Function,
    ) -> Option<Reason> {
        let is_any = matches!(self.models, Models::Any) && trust != Trust::Sure;
        if is_any && (self.needs_place() || !self.has_shape(kind, view)) {
            return None;
        }
        let function = match (trust, function) {
            // W obcej kolekcji brak tabeli funkcji niczego nie znaczy.
            (Trust::Elsewhere, Function::Unmapped) => Function::None,
            _ => function,
        };
        if !all(self.proof, kind, view, Function::None) {
            return None;
        }
        match self.rule(kind, view, function) {
            Some(rule) => rule.private(),
            None if trust == Trust::Elsewhere => None,
            None => self.otherwise.private(),
        }
    }
}

impl Rule {
    pub fn private(&self) -> Option<Reason> {
        self.ask.private().or(self.reply.private())
    }

    /// Czy to polecenie może być reakcją na klawisz.
    pub fn may_react(&self) -> bool {
        self.is_light || self.ask == Treat::Offer || self.private().is_some_and(Reason::may_react)
    }
}

pub(super) fn all(tests: &[Test], kind: Kind, view: &View, function: Function) -> bool {
    tests.iter().all(|test| test.holds(kind, view, function))
}

impl Answer {
    /// Oczekiwane echo może zachodzić na prywatny fragment innego polecenia.
    /// Porównujemy skróty z losowym kluczem lokalnym dla tej rozmowy.
    pub fn echo_key(&self, hash: &RandomState, view: &View, asking: bool) -> Option<u64> {
        let mut key = hash.build_hasher();
        for echo in self.echo {
            let byte = if asking {
                view.get(echo.ask)?.wrapping_add(echo.plus)
            } else {
                view.get(echo.reply)?
            };
            key.write_u8(byte & echo.mask);
        }
        Some(key.finish())
    }

    pub fn fits(
        &self,
        expected: Option<u64>,
        hash: &RandomState,
        kind: Kind,
        reply: &View,
    ) -> bool {
        self.by == kind
            && expected.is_some()
            && all(self.marks, kind, reply, Function::None)
            && self.echo_key(hash, reply, false) == expected
    }
}
