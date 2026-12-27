//! Jedna polityka prywatności dla wszystkiego, co z ruchu USB trafia do raportu:
//! dziennika programu, nagrań programów producenta i przechwytywania na żywo.
//!
//! Każdy raport HID należy do jednej z trzech klas:
//!
//! - `Safe`: znamy polecenie i nie ma w nim danych prywatnych. Trafia do raportu.
//! - `Conditional`: nie znamy polecenia, ale nie może to być klawisz ani ruch.
//!   Leży tylko w pamięci, w `Store`, i trafia do raportu za zgodą użytkownika.
//! - `Forbidden`: klawisze, ruch, makra, numery seryjne i wszystko, czego nie
//!   umiemy odróżnić od wejścia. Zostaje sama informacja, że coś takiego było.
//!
//! O klasie decyduje tylko `Judge`, według tabeli z `policy`. Zakaz jest w typach:
//! `Dropped` nie ma pola na treść, a z `Withheld` prowadzi tylko jedna droga,
//! przez `Store` i `Consent`. Jak dopisać protokół, mówi `docs/diagnostics.md`.
//!
//! Żaden typ, który trzyma treść, nie jest `Clone` ani `Serialize`, a `Debug`
//! pokazuje same liczby.

use std::fmt;
use std::ops::Range;

use serde::{Deserialize, Serialize};

use crate::trace::{Kind, Moment, Op, Outcome, used};

mod check;
mod classify;
mod descriptor;
mod extent;
mod policy;
mod ruling;
mod store;
mod tally;
#[cfg(test)]
pub(crate) mod tests;
mod typing;

pub use check::{Checked, Guard, check};
pub use classify::{Channel, Inputs, Judge, Report, Spot};
pub(crate) use descriptor::{Collection, are_numbered, collections, spot};
pub use store::{Consent, GroupId, GroupView, ItemId, ItemView, Limits, Preview, Receipt, Store};
pub use tally::{Quiet, Tally, volume};

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
pub enum Class {
    Safe,
    Conditional,
    Forbidden,
}

/// Dlaczego czegoś nie widać. Kod trafia do raportu, więc nie wolno go zmieniać.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
pub enum Reason {
    /// Klawisze, przyciski, ruch i inne raporty spoza kolekcji producenta.
    Input,
    /// Raport producenta, o który nikt nie pytał. W trybie programowym tak
    /// przychodzą naciśnięcia klawiszy.
    NoRequest,
    /// Nie wiadomo, co znaczy raport, bo brakuje opisu.
    Undescribed,
    /// Caps Lock i pozostałe blokady: system zapala je po naciśnięciu klawisza.
    Locks,
    /// Kolory wysyłane na bieżąco. Efekt reagujący na klawisze pokazuje nimi,
    /// co i kiedy naciśnięto.
    Lights,
    /// Długi strumień coraz innych raportów, zwykle takie same klatki świateł.
    Stream,
    /// Wysłane zaraz po naciśnięciu klawisza, więc może być na nie reakcją.
    Typing,
    /// Obraz na ekranie urządzenia, np. z treścią powiadomienia.
    Picture,
    Serial,
    LooksLikeSerial,
    /// Nazwa urządzenia albo profilu.
    Name,
    /// Przypisania klawiszy i przycisków.
    Buttons,
    Macro,
    /// Pamięć urządzenia, w której leżą także makra i nazwy profili.
    Memory,
    OtherDevice,
    /// Nagranie ma tylko początek raportu.
    Cut,
    Sound,
    /// Coś innego niż raport HID.
    Transfer,
    /// Funkcja, o którą program zapytał przed nagraniem, więc nie wiadomo, co
    /// robi to polecenie.
    Unmapped,
    /// Bajty znanego polecenia, których nasz kod nie rozumie.
    Unknown,
    /// Nieznane polecenie. Jedyny powód klasy `Conditional`.
    Unrecognised,
}

impl Reason {
    pub const ALL: [Self; 21] = [
        Self::Input,
        Self::NoRequest,
        Self::Undescribed,
        Self::Locks,
        Self::Lights,
        Self::Stream,
        Self::Typing,
        Self::Picture,
        Self::Serial,
        Self::LooksLikeSerial,
        Self::Name,
        Self::Buttons,
        Self::Macro,
        Self::Memory,
        Self::OtherDevice,
        Self::Cut,
        Self::Sound,
        Self::Transfer,
        Self::Unmapped,
        Self::Unknown,
        Self::Unrecognised,
    ];

    pub fn code(self) -> &'static str {
        match self {
            Self::Input => "input-report",
            Self::NoRequest => "no-matching-request",
            Self::Undescribed => "no-description",
            Self::Locks => "lock-lights",
            Self::Lights => "live-lights",
            Self::Stream => "stream",
            Self::Typing => "after-key-press",
            Self::Picture => "screen-image",
            Self::Serial => "serial-number",
            Self::LooksLikeSerial => "looks-like-serial",
            Self::Name => "name",
            Self::Buttons => "key-assignment",
            Self::Macro => "macro",
            Self::Memory => "onboard-memory",
            Self::OtherDevice => "other-device",
            Self::Cut => "not-recorded",
            Self::Sound => "sound",
            Self::Transfer => "other-transfer",
            Self::Unmapped => "function-not-seen",
            Self::Unknown => "unknown-bytes",
            Self::Unrecognised => "unrecognised",
        }
    }

    pub fn from_code(code: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|reason| reason.code() == code)
    }

    /// Chwila i liczba takich raportów zdradzają pisanie, nawet bez treści.
    /// Dlatego nie mają osobnych wierszy, tylko licznik w `Quiet`.
    pub fn follows_the_user(self) -> bool {
        matches!(
            self,
            Self::Input
                | Self::NoRequest
                | Self::Undescribed
                | Self::Locks
                | Self::Stream
                | Self::Typing
                | Self::Unmapped
        )
    }

    /// Światła i obraz potrafią reagować na klawisze, a nieznanej pamięci od nich
    /// nie odróżnimy. Dokładnej chwili takich raportów też nie pokazujemy.
    pub(crate) fn may_react(self) -> bool {
        matches!(
            self,
            Self::Lights | Self::Picture | Self::Memory | Self::Cut | Self::Unrecognised
        )
    }
}

/// Stoi w pamięci w miejscu usuniętego bajtu. W raporcie jest tam `**`.
pub(crate) const MASK: u8 = b'*';

/// To, co wolno pokazać z jednego raportu. Usunięte bajty znikają przy
/// przepisaniu do wiersza dziennika, a dostęp do oryginału ma tylko ten moduł.
struct Visible<'a> {
    raw: &'a [u8],
    /// Tyle bajtów od początku wolno pokazać.
    shown: usize,
    /// Dlaczego reszty nie ma.
    cut: Option<Reason>,
    masked: Vec<Range<usize>>,
    /// Najważniejszy powód zasłonięcia bajtów.
    mask: Option<Reason>,
}

impl Visible<'_> {
    fn reason(&self) -> Option<Reason> {
        let is_cut = self.shown < self.raw.len();
        self.cut.filter(|_| is_cut).or(self.mask)
    }

    /// Dopisuje treść do wiersza, który zna już czas i długość.
    fn fill(&self, op: &mut Op) {
        let shown = &self.raw[..self.shown.min(self.raw.len())];
        let is_cut = shown.len() < self.raw.len();
        // Zero na końcu prywatnego pola też jest jego treścią.
        let private = self.masked.iter().map(|range| range.end).max();
        let end = used(shown).max(private.unwrap_or_default().min(shown.len()));
        op.data = match is_cut {
            // Zera przed uciętą częścią są ważne, bo mówią, gdzie się zaczyna.
            true => shown.to_vec(),
            false => shown[..end].to_vec(),
        };
        op.mask(&self.masked);
        op.hidden = (self.raw.len() - shown.len()) as u32;
        op.reason = self.reason();
    }
}

/// Raport bezpieczny. Usunięte są z niego prywatne pola.
pub struct Kept<'a> {
    visible: Visible<'a>,
    /// Mógł być reakcją na klawisz.
    may_react: bool,
}

/// Raport, o którym zdecyduje użytkownik. Treść oddaje tylko do `Store`.
pub struct Withheld<'a> {
    visible: Visible<'a>,
    kind: Kind,
    id: Option<u8>,
    command: Option<u8>,
    /// Co to za polecenie. Puste, gdy nie znamy protokołu.
    pub what: &'static str,
    tags: Tags,
}

/// Do czego należy raport: seria takich samych i pytania o tym samym początku.
/// Zero nic nie znaczy.
type Tags = [u32; 3];

/// Ślad po raporcie, którego treści już nie ma i nie da się jej odzyskać.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Dropped {
    pub reason: Reason,
    /// Numer raportu. `None`, gdy nie wiadomo, czy raport go ma.
    pub id: Option<u8>,
    pub length: usize,
    /// Sama chwila zdradza, co robi użytkownik, więc zostaje tylko licznik.
    pub is_quiet: bool,
    /// Wcześniejsze raporty z tymi numerami też nie mogą zostać.
    retracts: Tags,
    /// Pierwszy klawisz po przerwie. Od tej chwili nie może zostać nic, co mogło
    /// być na niego reakcją.
    recalls: Option<Moment>,
}

impl Dropped {
    fn new(reason: Reason, id: Option<u8>, length: usize) -> Self {
        // Sama długość mówiłaby, co wysłano po którym klawiszu.
        let (id, length) = match reason {
            Reason::Typing => (None, 0),
            _ => (id, length),
        };
        Self {
            reason,
            id,
            length,
            is_quiet: reason.follows_the_user(),
            retracts: Tags::default(),
            recalls: None,
        }
    }

    fn quiet(self) -> Self {
        Self {
            is_quiet: true,
            ..self
        }
    }
}

pub enum Verdict<'a> {
    Safe(Kept<'a>),
    Conditional(Withheld<'a>),
    Forbidden(Dropped),
}

impl Verdict<'_> {
    pub fn class(&self) -> Class {
        match self {
            Self::Safe(_) => Class::Safe,
            Self::Conditional(_) => Class::Conditional,
            Self::Forbidden(_) => Class::Forbidden,
        }
    }

    pub fn reason(&self) -> Option<Reason> {
        match self {
            Self::Safe(kept) => kept.visible.reason(),
            Self::Conditional(_) => Some(Reason::Unrecognised),
            Self::Forbidden(dropped) => Some(dropped.reason),
        }
    }

    /// Raport, który odpada, zanim w ogóle wiadomo, co w nim jest: cudze
    /// urządzenie, dźwięk albo transfer spoza HID.
    pub(crate) fn outside(reason: Reason, length: usize) -> Self {
        Self::Forbidden(Dropped::new(reason, None, length).quiet())
    }

    /// Czy ten raport mógł być reakcją na klawisz.
    pub(crate) fn may_react(&self) -> bool {
        match self {
            Self::Safe(kept) => kept.may_react,
            Self::Conditional(_) => true,
            Self::Forbidden(dropped) => dropped.reason.may_react(),
        }
    }

    /// Od tej chwili nie może zostać nic, co mogło być reakcją na klawisz.
    pub(crate) fn recalls(&self) -> Option<Moment> {
        match self {
            Self::Forbidden(dropped) => dropped.recalls,
            _ => None,
        }
    }

    /// Wcześniejsze odpowiedzi nieznanego urządzenia mogły być zdarzeniami.
    pub(crate) fn is_retracting(&self) -> bool {
        matches!(self, Self::Forbidden(dropped) if dropped.retracts != Tags::default())
    }

    /// Wiersz dziennika. Z raportu, który nie jest bezpieczny, zostaje numer
    /// i długość. `None`, gdy nie może zostać nawet wiersz.
    pub(crate) fn line(&self, mut op: Op) -> Option<Op> {
        let (id, reason) = match self {
            Self::Safe(kept) => {
                kept.visible.fill(&mut op);
                return Some(op);
            }
            Self::Conditional(withheld) => (withheld.id, Reason::Unrecognised),
            Self::Forbidden(dropped) if dropped.is_quiet => return None,
            Self::Forbidden(dropped) => (dropped.id, dropped.reason),
        };
        op.data = id.into_iter().collect();
        op.hidden = op.length.saturating_sub(op.data.len() as u32);
        op.reason = Some(reason);
        Some(op)
    }
}

impl fmt::Debug for Verdict<'_> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let reason = self.reason().map_or("", Reason::code);
        write!(f, "{:?} {reason}", self.class())
    }
}

impl Op {
    /// Wiersz bez treści, do wypełnienia przez `Verdict::line`.
    pub(crate) fn blank(at: u64, took: u32, kind: Kind, length: usize, outcome: Outcome) -> Self {
        Self {
            at,
            took,
            kind,
            data: Vec::new(),
            masked: Vec::new(),
            length: length as u32,
            hidden: 0,
            reason: None,
            outcome,
            repeats: 1,
        }
    }
}
