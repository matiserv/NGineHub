//! Liczniki raportów, których treści nie ma. Dokładna liczba i chwila naciśnięć
//! klawiszy same są informacją, więc do raportu idzie tylko rząd wielkości.

use serde::{Deserialize, Serialize};

use super::{Class, Reason, Verdict};

/// Ile raportów należy do każdej klasy i czego w nich brakuje. Dokładne liczby
/// są dla okna, a do raportu idą przez `volume`.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Tally {
    classes: [u64; 3],
    reasons: [u64; Reason::ALL.len()],
}

impl Tally {
    pub(crate) fn add(&mut self, verdict: &Verdict) {
        self.classes[verdict.class() as usize] += 1;
        if let Some(reason) = verdict.reason() {
            self.reasons[reason as usize] += 1;
        }
    }

    /// Raporty, które okazały się zabronione dopiero po ocenie.
    pub(crate) fn forbid(&mut self, count: u64, from: Class, old: Option<Reason>, new: Reason) {
        self.classes[from as usize] -= count;
        self.classes[Class::Forbidden as usize] += count;
        if let Some(old) = old {
            self.reasons[old as usize] -= count;
        }
        self.reasons[new as usize] += count;
    }

    pub fn class(&self, class: Class) -> u64 {
        self.classes[class as usize]
    }

    pub fn count(&self, reason: Reason) -> u64 {
        self.reasons[reason as usize]
    }

    /// Tylko te przyczyny, które wystąpiły.
    pub fn reasons(&self) -> impl Iterator<Item = (Reason, u64)> {
        let counts = Reason::ALL.map(|reason| (reason, self.count(reason)));
        counts.into_iter().filter(|(_, count)| *count > 0)
    }
}

/// Rząd wielkości: `<10`, `<100`, `<1000` albo `1000+`.
pub fn volume(count: u64) -> &'static str {
    match count {
        0..10 => "<10",
        10..100 => "<100",
        100..1000 => "<1000",
        _ => "1000+",
    }
}

/// Raporty bez wiersza: tylko numer, długość i ile ich było.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Quiet {
    pub reason: Reason,
    pub id: Option<u8>,
    pub length: u32,
    pub count: u64,
}

/// Więcej rodzajów raportów jedno miejsce nie ma. Reszta tylko się liczy.
const KINDS: usize = 16;

impl Quiet {
    /// Dolicza raport, po którym nie zostaje wiersz.
    pub(crate) fn add(all: &mut Vec<Self>, verdict: &Verdict) {
        let Verdict::Forbidden(dropped) = verdict else {
            return;
        };
        let new = Self {
            reason: dropped.reason,
            id: dropped.id,
            length: dropped.length as u32,
            count: 1,
        };
        Self::join(all, &[new]);
    }

    pub(crate) fn join(all: &mut Vec<Self>, others: &[Self]) {
        for new in others {
            let is_same = |one: &&mut Self| Self { count: 0, ..**one } == Self { count: 0, ..*new };
            if let Some(known) = all.iter_mut().find(is_same) {
                known.count += new.count;
            } else if all.len() < KINDS {
                all.push(*new);
                // Kolejność przyjścia też zdradzałaby, co było pierwsze.
                all.sort_unstable_by_key(|one| (one.id, one.length, one.reason));
            }
        }
    }

    /// `quiet 11 ?20 :no-matching-request <100`. Bez długości, gdy nie wolno jej
    /// pokazać.
    pub fn line(&self) -> String {
        let id = self.id.map_or(String::new(), |id| format!(" {id:02X}"));
        let length = match self.length {
            0 => String::new(),
            length => format!(" ?{length}"),
        };
        let reason = self.reason.code();
        format!("quiet{id}{length} :{reason} {}", volume(self.count))
    }
}
