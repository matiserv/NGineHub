//! Dane, o których zdecyduje użytkownik. Leżą tylko w pamięci kreatora raportu:
//! nie trafiają na dysk, do dziennika ani do innych programów, a znikają razem
//! z kreatorem, po czasie albo gdy zabraknie miejsca.
//!
//! Zgoda dotyczy jednego raportu. `Consent` nie da się skopiować ani zapisać,
//! a `release` je zużywa i odznacza wszystko, więc następny raport pyta od nowa.

use std::collections::{HashMap, HashSet, VecDeque};
use std::fmt;
use std::hash::{BuildHasher, RandomState};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::time::{Duration, Instant};

use super::{Class, Reason, Tags, Tally, Verdict};
use crate::trace::{Kind, Op, known};

/// Prawdziwe nagranie ma ich kilkadziesiąt. Każda to osobny wiersz w oknie.
const MAX_GROUPS: usize = 256;

/// Ile może leżeć w pamięci i jak długo.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Limits {
    pub items: usize,
    pub bytes: usize,
    pub age: Duration,
}

impl Limits {
    /// Nagranie kilku zmian w programie producenta z dużym zapasem.
    pub const WIZARD: Self = Self {
        items: 20_000,
        bytes: 4 << 20,
        age: Duration::from_secs(30 * 60),
    };
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct ItemId(u64);

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct GroupId(usize);

/// Raporty jednego rodzaju z jednego miejsca.
#[derive(Clone, PartialEq, Eq)]
struct Group {
    place: String,
    kind: Kind,
    id: Option<u8>,
    command: Option<u8>,
    what: &'static str,
}

struct Item {
    id: ItemId,
    group: usize,
    op: Op,
    tags: Tags,
    is_included: bool,
    since: Instant,
}

impl Drop for Item {
    fn drop(&mut self) {
        // Zwolniona pamięć mogłaby jeszcze trafić do zrzutu po awarii.
        self.op.data.fill(0);
        std::hint::black_box(&self.op.data);
    }
}

/// Bufor jednego kreatora.
pub struct Store {
    /// Zgoda na inny bufor tu nie działa.
    number: u64,
    limits: Limits,
    groups: Vec<Group>,
    items: VecDeque<Item>,
    /// Numery z `Item::tags`. Bez nich każde zdarzenie urządzenia przeglądałoby
    /// cały bufor.
    tags: HashSet<u32>,
    bytes: usize,
    next: u64,
    /// Zmienia się z każdą zmianą wyboru.
    turn: u64,
    tally: Tally,
    /// Tyle danych warunkowych zniknęło z braku miejsca albo po czasie.
    lost: u64,
    retracted: HashSet<ItemId>,
}

/// Grupa danych warunkowych, tak jak pokazuje ją kreator.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct GroupView {
    pub id: GroupId,
    /// Interfejs, np. `if1`.
    pub place: String,
    pub kind: Kind,
    /// Numer raportu i pierwszy bajt polecenia, o ile są znane.
    pub report: Option<u8>,
    pub command: Option<u8>,
    /// Co wiemy o poleceniu, po angielsku. Zwykle nic.
    pub what: &'static str,
    pub items: usize,
    pub included: usize,
    pub bytes: usize,
}

#[derive(Debug)]
pub struct ItemView {
    pub id: ItemId,
    pub at: u64,
    pub kind: Kind,
    pub length: u32,
    pub is_included: bool,
    pub preview: Preview,
}

/// Bajty do pokazania w kreatorze. `Debug` ich nie zdradza, żeby nie trafiły
/// przypadkiem do dziennika.
#[derive(PartialEq, Eq)]
pub struct Preview(String);

impl Preview {
    pub fn text(&self) -> &str {
        &self.0
    }
}

impl fmt::Debug for Preview {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "Preview({} characters)", self.0.len())
    }
}

/// Zgoda na dołączenie zaznaczonych teraz danych do jednego raportu. Celowo bez
/// `Clone` i `Serialize`: nie da się jej zapisać ani użyć drugi raz.
#[must_use]
#[derive(Debug)]
pub struct Consent {
    store: u64,
    turn: u64,
}

/// Skróty raportów, które użytkownik świadomie dołączył. Z nich końcowa kontrola
/// wie, które nierozpoznane wiersze wolno zostawić.
///
/// Kopie mają wspólny stan: po zapisaniu raportu żadna już niczego nie
/// przepuszcza, więc zapomniana kopia nagrania nie przeniesie zgody dalej.
#[derive(Clone, Default)]
pub struct Receipt(Arc<Allowed>);

#[derive(Default)]
struct Allowed {
    selected: usize,
    hasher: RandomState,
    prints: HashSet<u64>,
    is_spent: AtomicBool,
}

impl Receipt {
    fn of<'a>(ops: impl Iterator<Item = &'a Op>) -> Self {
        let mut allowed = Allowed::default();
        let prints = ops
            .map(|op| {
                allowed.selected += 1;
                allowed.print(op)
            })
            .collect();
        allowed.prints = prints;
        Self(Arc::new(allowed))
    }

    /// Ile operacji użytkownik zatwierdził, wliczając powtórzenia i operacje
    /// pomijane później przy skracaniu raportu.
    pub fn count(&self) -> usize {
        self.0.selected
    }

    /// Raport jest już zapisany. Następny wymaga nowej zgody.
    pub fn spend(&self) {
        self.0.is_spent.store(true, Ordering::Relaxed);
    }

    pub(super) fn allows(&self, op: &Op) -> bool {
        let allowed = &self.0;
        !allowed.is_spent.load(Ordering::Relaxed) && allowed.prints.contains(&allowed.print(op))
    }
}

impl Allowed {
    fn print(&self, op: &Op) -> u64 {
        let content = (op.kind, &op.data, op.length, op.hidden);
        self.hasher.hash_one((content, &op.masked))
    }
}

impl PartialEq for Receipt {
    fn eq(&self, other: &Self) -> bool {
        Arc::ptr_eq(&self.0, &other.0) || self.count() == other.count()
    }
}

impl Eq for Receipt {}

impl fmt::Debug for Receipt {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "Receipt({})", self.count())
    }
}

/// Dane dołączone za zgodą.
pub(crate) struct Released {
    pub ops: HashMap<ItemId, Op>,
    pub receipt: Receipt,
}

impl Store {
    pub fn new(limits: Limits) -> Self {
        static NEXT: AtomicU64 = AtomicU64::new(1);
        Self {
            number: NEXT.fetch_add(1, Ordering::Relaxed),
            limits,
            groups: Vec::new(),
            items: VecDeque::new(),
            tags: HashSet::new(),
            bytes: 0,
            next: 0,
            turn: 0,
            tally: Tally::default(),
            lost: 0,
            retracted: HashSet::new(),
        }
    }

    /// Liczy pakiet, który odpadł przed oceną.
    pub(crate) fn count(&mut self, verdict: &Verdict) {
        self.tally.add(verdict);
    }

    /// Raport, którego treść przepada bez względu na ocenę. Może jeszcze cofnąć
    /// wcześniejsze.
    pub(crate) fn withdraw(&mut self, verdict: &Verdict) {
        if let Verdict::Forbidden(dropped) = verdict {
            self.retract(dropped.retracts, dropped.reason);
        }
    }

    /// Liczy raport i oddaje jego wiersz. Treść warunkowa zostaje tutaj,
    /// a zabroniona nigdzie. `None`, gdy nie może zostać nawet wiersz.
    pub(crate) fn accept(
        &mut self,
        place: &str,
        verdict: &Verdict,
        op: Op,
    ) -> Option<(Op, Option<ItemId>)> {
        self.tally.add(verdict);
        let line = verdict.line(op.clone());
        let withheld = match verdict {
            Verdict::Conditional(withheld) => withheld,
            Verdict::Forbidden(dropped) => {
                self.retract(dropped.retracts, dropped.reason);
                return line.map(|line| (line, None));
            }
            Verdict::Safe(_) => return line.map(|line| (line, None)),
        };
        let mut op = op;
        withheld.visible.fill(&mut op);
        op.reason = Some(Reason::Unrecognised);
        let group = Group {
            place: place.to_owned(),
            kind: withheld.kind,
            id: withheld.id,
            command: withheld.command,
            what: withheld.what,
        };
        let known = self.groups.iter().position(|known| *known == group);
        if known.is_none() && self.groups.len() == MAX_GROUPS {
            self.lost += 1;
            return line.map(|line| (line, None));
        }
        let group = known.unwrap_or_else(|| {
            self.groups.push(group);
            self.groups.len() - 1
        });
        let id = ItemId(self.next);
        self.next += 1;
        self.bytes += op.data.len();
        self.tags.extend(withheld.tags);
        self.items.push_back(Item {
            id,
            group,
            op,
            tags: withheld.tags,
            is_included: false,
            since: Instant::now(),
        });
        while self.items.len() > self.limits.items || self.bytes > self.limits.bytes {
            self.make_room();
        }
        line.map(|line| (line, Some(id)))
    }

    /// Usuwa najstarsze części największych grup, żeby odpytywanie w tle nie
    /// wyparło jedynej zmiany ustawienia. Robi miejsce na zapas, bo za każdym
    /// razem przegląda cały bufor.
    fn make_room(&mut self) {
        let mut wanted = self.items.len().div_ceil(32);
        let mut groups = vec![(0usize, 0usize); self.groups.len()];
        for item in &self.items {
            let (size, count) = &mut groups[item.group];
            // Krótki raport też zajmuje miejsce.
            *size += item.op.data.len() + 16;
            *count += 1;
        }
        let mut extra = vec![0usize; groups.len()];
        while wanted > 0
            && let Some(largest) = (0..groups.len()).max_by_key(|&n| groups[n].0)
        {
            let (size, count) = &mut groups[largest];
            let part = count.div_ceil(8);
            *size -= *size / (*count).max(1) * part;
            *count -= part;
            extra[largest] += part;
            wanted = wanted.saturating_sub(part);
        }
        self.lost += self.remove(|item| {
            let extra = &mut extra[item.group];
            let is_extra = *extra > 0;
            *extra -= usize::from(is_extra);
            is_extra
        });
    }

    fn remove(&mut self, mut is_removed: impl FnMut(&Item) -> bool) -> u64 {
        let before = self.items.len();
        self.items.retain(|item| !is_removed(item));
        self.bytes = self.items.iter().map(|item| item.op.data.len()).sum();
        (before - self.items.len()) as u64
    }

    fn retract(&mut self, tags: Tags, reason: Reason) {
        let is_here = |tag: &u32| *tag != 0 && self.tags.contains(tag);
        if !tags.iter().any(is_here) {
            return;
        }
        let is_same = |item: &Item| item.tags.iter().any(|tag| *tag != 0 && tags.contains(tag));
        let ids = self.items.iter().filter(|item| is_same(item));
        self.retracted.extend(ids.map(|item| item.id));
        let count = self.remove(is_same);
        for tag in &tags {
            self.tags.remove(tag);
        }
        let old = Some(Reason::Unrecognised);
        self.tally.forbid(count, Class::Conditional, old, reason);
    }

    /// Usuwa raporty, które okazały się reakcją na klawisz.
    pub(crate) fn recall(&mut self, items: &HashSet<ItemId>) {
        self.remove(|item| items.contains(&item.id));
    }

    /// Jeden raport zmienia klasę dopiero teraz. Liczy się tak samo, gdy jego
    /// treść zniknęła już z braku miejsca.
    pub(crate) fn forbid(&mut self, from: Class, old: Option<Reason>, new: Reason) {
        self.tally.forbid(1, from, old, new);
    }

    /// Czy to wcześniejsza część czegoś, co okazało się zabronione.
    pub(crate) fn is_retracted(&self, id: ItemId) -> bool {
        self.retracted.contains(&id)
    }

    /// Zasłania numer seryjny, który poznaliśmy dopiero teraz.
    pub(crate) fn hide(&mut self, secrets: &[Vec<u8>]) {
        for item in &mut self.items {
            item.op.mask(&known(&item.op.data, secrets));
        }
    }

    /// Usuwa dane starsze niż limit. Kreator woła to także wtedy, gdy nic się
    /// nie dzieje.
    pub fn expire(&mut self) {
        let age = self.limits.age;
        self.lost += self.remove(|item| item.since.elapsed() >= age);
    }

    pub fn tally(&self) -> &Tally {
        &self.tally
    }

    /// Ile danych warunkowych zniknęło, zanim użytkownik je zobaczył.
    pub fn lost(&self) -> u64 {
        self.lost
    }

    /// Ile z nich można teraz dołączyć.
    pub fn available(&self) -> usize {
        self.items.len()
    }

    pub fn groups(&self) -> Vec<GroupView> {
        let views = self.groups.iter().enumerate().map(|(n, group)| GroupView {
            id: GroupId(n),
            place: group.place.clone(),
            kind: group.kind,
            report: group.id,
            command: group.command,
            what: group.what,
            items: 0,
            included: 0,
            bytes: 0,
        });
        let mut views: Vec<_> = views.collect();
        for item in &self.items {
            let view = &mut views[item.group];
            view.items += 1;
            view.included += usize::from(item.is_included);
            view.bytes += item.op.length as usize;
        }
        views.retain(|view| view.items > 0);
        views
    }

    pub fn items(&self, group: GroupId) -> impl Iterator<Item = ItemView> {
        let items = self.items.iter().filter(move |item| item.group == group.0);
        items.map(|item| ItemView {
            id: item.id,
            at: item.op.at,
            kind: item.op.kind,
            length: item.op.length,
            is_included: item.is_included,
            preview: Preview(item.op.contents()),
        })
    }

    fn choose(&mut self, is_included: bool, mut wanted: impl FnMut(&Item) -> bool) {
        // Zgoda dotyczyła innego wyboru.
        self.turn += 1;
        for item in &mut self.items {
            if wanted(item) {
                item.is_included = is_included;
            }
        }
    }

    pub fn include_all(&mut self, is_included: bool) {
        self.choose(is_included, |_| true);
    }

    pub fn include_group(&mut self, group: GroupId, is_included: bool) {
        self.choose(is_included, |item| item.group == group.0);
    }

    pub fn include(&mut self, id: ItemId, is_included: bool) {
        self.choose(is_included, |item| item.id == id);
    }

    /// O tyle znaków urośnie raport po dołączeniu zaznaczonych danych.
    pub fn included_size(&self) -> usize {
        let chosen = self.items.iter().filter(|item| item.is_included);
        chosen.map(|item| item.op.contents().len()).sum()
    }

    /// Zgoda na to, co jest teraz zaznaczone. `None`, gdy nic nie jest.
    pub fn agree(&mut self) -> Option<Consent> {
        self.expire();
        let is_any = self.items.iter().any(|item| item.is_included);
        is_any.then_some(Consent {
            store: self.number,
            turn: self.turn,
        })
    }

    /// Wydaje zaznaczone dane na jeden raport. Zgoda na inny bufor albo inny
    /// wybór nie działa i wtedy raport ma same dane bezpieczne.
    pub(crate) fn release(&mut self, consent: Option<Consent>) -> Released {
        self.expire();
        let is_valid = consent
            .is_some_and(|consent| consent.store == self.number && consent.turn == self.turn);
        let chosen = self
            .items
            .iter()
            .filter(|item| is_valid && item.is_included);
        let ops: HashMap<_, _> = chosen.map(|item| (item.id, item.op.clone())).collect();
        let receipt = Receipt::of(ops.values());
        self.include_all(false);
        Released { ops, receipt }
    }

    pub fn class(&self, class: Class) -> u64 {
        self.tally.class(class)
    }
}

/// Same liczby, bo ta wartość może trafić do opisu awarii.
impl fmt::Debug for Store {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "Store({} items, {} bytes)", self.items.len(), self.bytes)
    }
}
