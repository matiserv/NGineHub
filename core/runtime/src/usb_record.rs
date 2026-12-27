//! Nagranie rozmowy programu producenta z urządzeniem, zrobione w Wiresharku
//! (USBPcap albo usbmon). Zostaje z niego jeden model, gotowy do raportu
//! o problemie. Sami niczego nie nagrywamy ani nie instalujemy.
//!
//! Takie nagranie zawiera cały ruch z magistrali, także wpisywany tekst,
//! dlatego `filter` usuwa prywatne dane z każdego pakietu, zanim zobaczy go
//! reszta programu. `frames` czyta pakiety z dowolnego strumienia, `filter`
//! zamienia je na operacje takie jak w dzienniku, a `listing` dzieli je na
//! grupy i skraca.
//!
//! Pomysł i zasady doboru raportów są z PeriHub (MIT,
//! `usb_record/perihub-LICENSE.txt`).

use std::collections::BTreeMap;
use std::fs::File;
use std::io::{BufReader, Read};
use std::path::Path;

use crate::hid;
use crate::privacy::{self, Class, Consent, ItemId, Quiet, Reason, Receipt, Store, Tally};
use crate::trace::{BLUR, Kind, Moment, Op};

mod descriptors;
mod endpoints;
mod filter;
mod frames;
mod listing;
mod packet;

#[cfg(windows)]
pub(crate) use endpoints::{Way, sizes};
pub use packet::Transfer;

/// Kilka minut ruchu bardzo szybkiej myszy. Większy plik to zwykle dźwięk
/// albo obraz z tej samej magistrali.
const MAX_FILE: u64 = 1 << 30;

/// Czego szukamy w nagraniu.
#[derive(Clone, Copy, Debug)]
pub struct Wanted<'a> {
    pub model: (u16, u16),
    /// Podłączone urządzenie tego modelu z wczytanymi opisami raportów, gdy
    /// nagranie ich nie ma. Zobacz `hid::describe`.
    pub connected: &'a [hid::Interface],
    /// Numery seryjne do zasłonięcia. Te z nagrania dochodzą same.
    pub serials: &'a [String],
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Problem {
    /// Nie da się otworzyć pliku.
    Unreadable,
    TooBig,
    /// To nie jest plik pcap ani pcapng.
    NotRecording,
    /// Nagranie nie ma pakietów USB.
    NoUsb,
    /// Nagranie nie ma opisu tego modelu. W środku modele, które ma.
    NoDevice(Vec<(u16, u16)>),
    /// Program producenta niczego do urządzenia nie wysłał.
    NoRequests,
}

/// Skąd znamy opis raportów interfejsu.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Description {
    Recording,
    /// Z podłączonego urządzenia tego samego modelu i wydania.
    Connected,
    Missing,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum Place {
    Interface(u8),
    /// Bez opisu konfiguracji znamy tylko punkt końcowy.
    Endpoint(u8),
}

/// Którędy szedł raport.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Route {
    pub transfer: Transfer,
    pub endpoint: u8,
}

#[derive(Clone, Debug)]
struct Entry {
    place: Place,
    route: Route,
    op: Op,
    /// Chwila wysłania polecenia, na które odpowiada ten raport.
    answers: Option<Moment>,
    /// Treść czeka w `Store` na decyzję użytkownika.
    item: Option<ItemId>,
    /// Odróżnia polecenia, których treści tu nie ma. Nie trafia do raportu.
    print: u64,
    /// `None` dla pytań bez odpowiedzi, bo tych nie oceniamy.
    class: Option<Class>,
    /// Mógł być reakcją na klawisz.
    may_react: bool,
}

impl Entry {
    /// Światła potrafią reagować także na klawisze innego urządzenia, których
    /// nagranie nie ma, więc taki raport ma w pliku czas co do sekundy.
    fn blur(&mut self) {
        self.op.at -= self.op.at % BLUR;
        self.answers = None;
    }
}

/// Wiersz sekcji raportu.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Row {
    Op(Op),
    /// Odtąd raporty z tym znakiem idą tą drogą.
    Route(Kind, Route),
    /// Następny raport odpowiada na polecenie z tej chwili. Bez tego wiersza
    /// odpowiada na najbliższe wcześniejsze.
    Answers(Moment),
    /// Tyle następnych wierszy powtórzyło się tyle razy z rzędu.
    Repeated {
        times: usize,
        lines: usize,
    },
    /// Tyle operacji pominięto z braku miejsca.
    Skipped(usize),
}

/// Operacje jednego interfejsu, podzielone na grupy.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Part {
    pub place: Place,
    /// Oryginalny opis raportów, o ile był w nagraniu.
    pub descriptor: Vec<u8>,
    pub description: Description,
    /// Punkty końcowe, których nie wymienia opis konfiguracji. Że należą do tego
    /// interfejsu, wynika z ich raportów.
    pub matched: Vec<u8>,
    pub quiet: Vec<Quiet>,
    /// Numer grupy od 1 i jej wiersze.
    pub groups: Vec<(usize, Vec<Row>)>,
}

/// Polecenia rozdzielone przerwą co najmniej dwóch sekund.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Group {
    pub at: Moment,
    pub requests: usize,
    /// Zaczyna się po ponownym podłączeniu urządzenia.
    pub is_after_reconnect: bool,
}

/// Jeden egzemplarz urządzenia.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Unit {
    pub groups: Vec<Group>,
    pub parts: Vec<Part>,
}

/// Czasy są mikrosekundami od początku nagrania.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Recording {
    pub model: (u16, u16),
    /// `usbpcap`, `usbmon` lub `mixed` przy obu źródłach w jednym pliku.
    pub tool: &'static str,
    pub length: Moment,
    /// Zwykle jeden. Takich samych urządzeń nigdy nie łączymy.
    pub units: Vec<Unit>,
    pub tally: Tally,
    /// Co użytkownik dołączył świadomie.
    pub receipt: Receipt,
    /// Co i kiedy zrobił zgłaszający. Wpisuje je kreator, po `trace::scrub`.
    pub steps: Vec<(Moment, String)>,
    /// Brakuje końca, bo plik jest uszkodzony albo nagranie za długie.
    pub is_cut: bool,
}

impl Recording {
    pub fn requests(&self) -> usize {
        let groups = self.units.iter().flat_map(|unit| &unit.groups);
        groups.map(|group| group.requests).sum()
    }

    /// Nie wiadomo, co znaczą raporty od urządzenia, więc ich nie ma.
    pub fn lacks_replies(&self) -> bool {
        self.tally.count(Reason::Undescribed) > 0
    }

    /// Program producenta poznał funkcje urządzenia przed nagraniem, więc nie
    /// wiadomo, co znaczą jego polecenia.
    pub fn began_late(&self) -> bool {
        self.tally.count(Reason::Unmapped) > 0
    }
}

/// Opisy raportów podłączonego urządzenia.
struct Known {
    release: u16,
    /// `None`, gdy choć jednej kolekcji interfejsu nie udało się odczytać:
    /// mogłaby to być klawiatura.
    interfaces: BTreeMap<u8, Option<Vec<privacy::Collection>>>,
}

impl Known {
    fn new(connected: &[hid::Interface]) -> Option<Self> {
        let release = connected.first()?.release;
        let mut interfaces = BTreeMap::new();
        for one in connected {
            // W Linuksie kilka kolekcji ma wspólną ścieżkę i jeden opis.
            let same =
                |other: &&hid::Interface| other.path == one.path && !other.descriptor.is_empty();
            let source = connected.iter().find(same);
            let found = source.and_then(|one| privacy::collections(&one.descriptor));
            // Urządzenie z jednym interfejsem nie ma jego numeru w ścieżce.
            let number = u8::try_from(one.number).unwrap_or(0);
            let all = interfaces.entry(number).or_insert_with(|| Some(Vec::new()));
            match (found, &mut *all) {
                (Some(found), Some(all)) => all.extend(found),
                _ => *all = None,
            }
        }
        Some(Self {
            release,
            interfaces,
        })
    }
}

/// Trwa do kilku sekund, więc nigdy w wątku okna.
pub fn open(path: &Path, wanted: &Wanted) -> Result<Capture, Problem> {
    let info = std::fs::metadata(path).map_err(|_| Problem::Unreadable)?;
    if !info.is_file() {
        return Err(Problem::Unreadable);
    }
    if info.len() > MAX_FILE {
        return Err(Problem::TooBig);
    }
    let file = File::open(path).map_err(|_| Problem::Unreadable)?;
    read(BufReader::with_capacity(1 << 18, file), wanted)
}

/// Strumień pcap albo pcapng, czytany raz od początku.
pub fn read(source: impl Read, wanted: &Wanted) -> Result<Capture, Problem> {
    let mut frames = frames::Frames::new(source.take(MAX_FILE)).ok_or(Problem::NotRecording)?;
    let mut filter = filter::Filter::new(wanted);
    let mut tool = "";
    while let Some(frame) = frames.next() {
        let current = frame.tool.name();
        tool = if tool.is_empty() || tool == current {
            current
        } else {
            "mixed"
        };
        filter.push(&frame);
        if filter.is_full {
            break;
        }
    }
    filter.close()?;
    let is_cut = frames.cut || filter.is_full;
    let mut capture = Capture {
        model: wanted.model,
        tool,
        is_cut,
        filter,
    };
    // Program, który działał przed nagraniem, zna już funkcje urządzenia. Jego
    // poleceń nie widać, ale użytkownik ma się dowiedzieć dlaczego.
    let is_unmapped = capture.store().tally().count(Reason::Unmapped) > 0;
    match capture.finish(None).requests() {
        0 if !is_unmapped => Err(Problem::NoRequests),
        _ => Ok(capture),
    }
}

/// Przeczytane nagranie, o którym użytkownik jeszcze decyduje. Treść warunkowa
/// jest tylko tutaj i znika razem z tą wartością, także po anulowaniu.
pub struct Capture {
    model: (u16, u16),
    tool: &'static str,
    is_cut: bool,
    filter: filter::Filter,
}

impl Capture {
    /// Czas od 1970 roku, od którego liczymy chwile grup i wierszy.
    pub fn start(&self) -> Moment {
        self.filter.start.unwrap_or_default()
    }

    /// Dane warunkowe: grupy, podgląd i wybór.
    pub fn store(&self) -> &Store {
        &self.filter.store
    }

    pub fn store_mut(&mut self) -> &mut Store {
        &mut self.filter.store
    }

    /// Nagranie do jednego raportu. Bez zgody ma same dane bezpieczne. Zgoda
    /// zużywa się tutaj, więc następny raport wymaga nowej.
    pub fn finish(&mut self, consent: Option<Consent>) -> Recording {
        let mut released = self.filter.store.release(consent);
        let sessions = &mut self.filter.sessions;
        // Dalej w pamięci zostają te same wiersze, bez dołączonej treści.
        let kept: Vec<_> = sessions.iter().map(|one| one.entries.clone()).collect();
        for session in sessions {
            for entry in &mut session.entries {
                let content = entry.item.and_then(|item| released.ops.remove(&item));
                match content {
                    Some(content) => {
                        entry.op = Op {
                            at: entry.op.at,
                            took: entry.op.took,
                            outcome: entry.op.outcome.clone(),
                            ..content
                        }
                    }
                    // Na dokładną chwilę też nikt się nie zgodził.
                    None if entry.may_react => entry.blur(),
                    None => {}
                }
            }
            session.entries.sort_by_key(|entry| entry.op.at);
        }
        let units = listing::units(&self.filter);
        for (session, entries) in self.filter.sessions.iter_mut().zip(kept) {
            session.entries = entries;
        }
        Recording {
            model: self.model,
            tool: self.tool,
            length: self.filter.end - self.start(),
            units,
            tally: *self.filter.store.tally(),
            receipt: released.receipt,
            steps: Vec::new(),
            is_cut: self.is_cut,
        }
    }
}

/// Same liczby, bo ta wartość może trafić do opisu awarii.
impl std::fmt::Debug for Capture {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "Capture({:?})", self.filter.store)
    }
}

impl Place {
    /// `if1` albo `ep02`, gdy interfejs nie jest znany.
    pub fn name(self) -> String {
        match self {
            Self::Interface(number) => format!("if{number}"),
            Self::Endpoint(endpoint) => format!("ep{endpoint:02X}"),
        }
    }
}

impl Row {
    /// Raport ma ten sam zapis co w dzienniku. Pozostałe wiersze zaczynają się
    /// od słowa, więc `Op::parse` je pomija.
    pub fn line(&self) -> String {
        match self {
            Self::Op(op) => op.line(0),
            Self::Route(kind, route) => format!(
                "route {} {} {:02X}",
                kind.symbol(),
                route.transfer.name(),
                route.endpoint
            ),
            Self::Answers(at) => format!("answers {:.3}", *at as f64 / 1e6),
            Self::Repeated { times, lines } => format!("repeated {times}, lines {lines}"),
            Self::Skipped(count) => format!("skipped {count}"),
        }
    }
}

#[cfg(test)]
mod tests;
