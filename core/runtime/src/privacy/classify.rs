//! Przydziela raport do klasy. Co znaczą polecenia, mówi tabela w `policy`,
//! a tu są zasady dla wszystkich urządzeń:
//!
//! - Raport od urządzenia bez opisu albo z kolekcji klawiatury, myszy lub
//!   multimediów to zawsze wejście, także gdy przyszedł zaraz po poleceniu.
//! - Raport producenta ma treść tylko jako odpowiedź na widziane pytanie.
//! - Czego nie znamy, o tym decyduje użytkownik, a w razie wątpliwości nikt.
//! - Nieznany raport wysłany zaraz po naciśnięciu klawisza może mówić, co i kiedy
//!   naciśnięto, więc przepada.

use std::collections::{BTreeSet, VecDeque};
use std::hash::{BuildHasher, RandomState};
use std::sync::Arc;

use super::policy::{Index, Protocol, TABLE, Treat};
use super::ruling::{Function, Trust, View, all};
use super::typing::Typing;
use super::{Dropped, Kept, Reason, Tags, Verdict, Visible, Withheld};
use crate::trace::{Kind, Moment, known, lookalikes, merged, spellings, used};

/// Tyle czasu ma na odpowiedź urządzenie o znanym protokole. Nieznane ma mniej,
/// bo tam zdarzenie łatwiej pomylić z odpowiedzią.
const KNOWN_REPLY: Moment = 2_000_000;
const REPLY: Moment = 1_000_000;
const IN_FLIGHT: usize = 64;
/// Liczba wariantów odpowiedzi na pytanie. Test sprawdza całą tabelę.
const ANSWERS: usize = 2;
/// Tyle bajtów polecenia nieznane urządzenie musi powtórzyć.
const ECHO: usize = 3;
/// Dalsze części jednej odpowiedzi przychodzą szybciej, niż człowiek pisze.
const BURST: Moment = 100_000;
const SIGNATURES: usize = 64;
const SLOTS: usize = 512;

/// Bez tabeli funkcji polecenie mogłoby dotyczyć nazwy albo numeru seryjnego.
const LOST: Treat = Treat::Drop(Reason::Undescribed);

/// Tyle takich samych raportów w każdej z tylu kolejnych sekund to animacja
/// albo odpytywanie o stan klawiszy, a nie ustawianie.
const BUSY: u32 = 15;
const BUSY_SECONDS: u32 = 3;
const STREAKS: usize = 32;
/// Zapytanie bez danych bywa częste, ale samo niczego nie zdradza.
const SHORT: usize = 16;

/// Tyle zostaje z klatki świateł: polecenie bez numeru klawisza i koloru.
const LIVE_KNOWN: usize = 4;
const LIVE_UNKNOWN: usize = 2;

/// Co mogą zawierać raporty od urządzenia, według pełnego opisu raportów
/// interfejsu. Nie wystarczy pierwsza kolekcja ze ścieżki, bo w Linuksie jedna
/// ścieżka ma je wszystkie.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub enum Inputs {
    /// Brak opisu.
    #[default]
    Unknown,
    /// Klawiatura, mysz, multimedia i wszystko, co może być ich częścią.
    User,
    /// Same kolekcje producenta.
    Vendor,
    /// Raporty mają numery, a te należą tylko do kolekcji producenta.
    Numbers(BTreeSet<u8>),
}

/// Skąd pochodzi raport.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Spot {
    pub interface: Option<u8>,
    /// Strony HID i funkcje wszystkich kolekcji tej ścieżki. Puste, gdy nieznane.
    pub usages: Vec<(u16, u16)>,
    pub inputs: Inputs,
    /// Numery raportów z kolekcji klawiatury, zero dla raportów bez numeru.
    /// `None`, gdy klawisze mogą przyjść w każdym.
    pub keys: Option<BTreeSet<u8>>,
}

/// Miejsce z wybranymi wpisami tabeli. Wybór jest jeden na otwarcie, więc
/// kolejne raporty nie szukają go od nowa.
#[derive(Default)]
pub struct Channel {
    interface: Option<u8>,
    inputs: Inputs,
    /// To samo co w `Spot`. Caps Lock zapala się raportem wyjściowym klawiatury.
    keys: Option<BTreeSet<u8>>,
    fits: Vec<Fit>,
}

#[derive(Clone, Copy)]
struct Fit {
    protocol: &'static Protocol,
    trust: Trust,
}

/// Co tabela mówi o poleceniu.
#[derive(Clone, Copy)]
struct Ruling {
    protocol: &'static Protocol,
    what: &'static str,
    ask: Treat,
    reply: Treat,
    /// Zgadza się kształt i kolekcja, więc wolno pokazywać.
    is_sure: bool,
    may_react: bool,
}

impl Ruling {
    fn reason(&self) -> Option<Reason> {
        self.ask.private().or(self.reply.private())
    }

    fn is_private(&self) -> bool {
        self.reason().is_some()
    }
}

pub struct Report<'a> {
    pub at: Moment,
    pub kind: Kind,
    /// Tak jak w `hidapi`: z numerem raportu, a przy odczycie bez numeru bez zera.
    pub data: &'a [u8],
    /// Prawdziwa długość. Większa od `data`, gdy nagranie ucięło dalszy ciąg.
    pub length: usize,
    /// Klatka świateł wysłana przez nasz program.
    pub is_live: bool,
    /// Odczyt stanu przez GET_REPORT(Input).
    pub is_polled: bool,
}

/// Pytanie bez zer na końcu, bo w ich miejsce urządzenie wpisuje wynik. `None`,
/// gdy jest za krótkie, żeby poznać po nim odpowiedź.
fn command(data: &[u8]) -> Option<&[u8]> {
    let data = &data[..data.len().min(1 + ECHO)];
    let head = &data[..used(data)];
    let has_number = *head.first()? != 0;
    (head.len() > 1 && head.len() - 1 + usize::from(has_number) >= 2).then_some(head)
}

#[derive(Clone, Copy)]
struct Lookup {
    unit: u8,
    feature: u16,
    slot: u8,
    /// Odpowiedź podaje jednostkę i znak wywołania, ale nie numer funkcji.
    call: u64,
}

/// Nieznane pytanie może być początkiem prywatnej treści. Zachowujemy tylko
/// skrót i sposób wyrównania odpowiedzi względem numeru raportu.
#[derive(Clone, Copy, PartialEq, Eq)]
struct Command {
    hash: u64,
    length: usize,
    numbered: bool,
}

impl Command {
    fn new(hash: &RandomState, data: &[u8]) -> Option<Self> {
        let bytes = command(data)?;
        Some(Self {
            hash: hash.hash_one(bytes),
            length: bytes.len(),
            numbered: bytes[0] != 0,
        })
    }

    fn matches(self, hash: &RandomState, reply: &View) -> bool {
        let mut bytes = [0; 1 + ECHO];
        let bytes = &mut bytes[..self.length];
        for (at, byte) in bytes.iter_mut().enumerate() {
            let Some(value) = reply.get(at) else {
                return false;
            };
            *byte = value;
        }
        hash.hash_one(&*bytes) == self.hash
    }
}

struct Question {
    at: Moment,
    interface: Option<u8>,
    kind: Kind,
    id: u8,
    key: u64,
    prefix: [Option<u64>; 2],
    echoes: [Option<u64>; ANSWERS],
    command: Option<Command>,
    lookup: Option<Lookup>,
    /// `None`, gdy nie znamy protokołu.
    protocol: Option<&'static Protocol>,
    is_sure: bool,
    reply: Treat,
    may_react: bool,
    what: &'static str,
    is_live: bool,
    is_answered: bool,
    /// Mogło trafić do innego interfejsu albo nie wiadomo, czy już ma odpowiedź.
    /// Raportu, który do niego pasuje, nie wolno pokazać.
    is_doubtful: bool,
    /// Kiedy pewne pytanie dostało pierwszą niepewną odpowiedź.
    doubted: Option<Moment>,
    /// Numer z `Signature`.
    signature: u32,
    /// Seria, do której należy samo pytanie.
    streak: u64,
}

impl Question {
    fn window(&self) -> Moment {
        match self.protocol {
            Some(_) => KNOWN_REPLY,
            None => REPLY,
        }
    }

    /// Co zrobić z raportem, jeśli na to pytanie odpowiada.
    fn answered_by(&self, hash: &RandomState, kind: Kind, reply: &View) -> Option<Treat> {
        match self.protocol {
            Some(protocol) => {
                let mut answers = protocol.answers.iter().zip(self.echoes);
                let (answer, _) =
                    answers.find(|(answer, echo)| answer.fits(*echo, hash, kind, reply))?;
                let is_refused = matches!(self.reply, Treat::Drop(Reason::Typing));
                let own = answer.treat.filter(|_| !is_refused);
                Some(own.unwrap_or(self.reply))
            }
            None => {
                (kind == Kind::Read && self.command?.matches(hash, reply)).then_some(self.reply)
            }
        }
    }
}

/// Początek pytania do nieznanego urządzenia. Gdy taki sam raport przychodzi też
/// bez pytania, to nie odróżnimy odpowiedzi od zdarzenia. Pamiętamy tylko
/// pytania, nigdy to, co przyszło.
struct Signature {
    number: u32,
    interface: Option<u8>,
    command: Command,
    used: Moment,
    replied: Option<Moment>,
    is_blocked: bool,
}

/// Seria raportów o tym samym początku.
struct Streak {
    key: u64,
    number: u32,
    second: u64,
    count: u32,
    /// Ile kolejnych sekund było pełnych.
    busy: u32,
}

/// Zna jeden egzemplarz urządzenia i wszystkie jego kolekcje, bo odpowiedź
/// bywa w innej niż pytanie.
pub struct Judge {
    model: (u16, u16),
    /// Wspólne dla wszystkich podłączeń z jednego nagrania.
    secrets: Arc<Vec<Vec<u8>>>,
    asked: VecDeque<Question>,
    /// Które urządzenie za odbiornikiem, miejsce w tabeli i numer funkcji.
    slots: Vec<(u8, u8, u16)>,
    /// Powtórzone znaki nierozstrzygniętych pytań. Opóźniona odpowiedź
    /// pozostaje niejednoznaczna także po wygaśnięciu pytania.
    ambiguous: Vec<u64>,
    signatures: Vec<Signature>,
    streaks: Vec<Streak>,
    numbers: u32,
    hasher: RandomState,
    /// Chwila pytania, na które odpowiada ostatni raport.
    answered: Option<Moment>,
    /// Oceniany raport mógł należeć do innego interfejsu.
    is_doubtful: bool,
    /// Był już taki raport, więc nasza pamięć może się różnić od prawdy.
    has_doubts: bool,
    /// Kiedy niepewne pytania wypchnęły inne z pamięci.
    crowded: Option<Moment>,
    /// Tabela funkcji urządzenia może być błędna.
    is_lost: bool,
    typing: Typing,
}

/// Raport w trakcie oceny.
struct Case<'a, 'r> {
    report: &'r Report<'a>,
    view: View<'a>,
    treat: Treat,
    /// Suma kontrolna znanego protokołu.
    sum: Option<(usize, usize)>,
    is_sure: bool,
    is_live: bool,
    /// Mógł być reakcją na klawisz.
    may_react: bool,
    what: &'static str,
    signature: u32,
    /// Seria, do której należy, jeśli nie wiemy, co to jest.
    key: u64,
}

impl Judge {
    /// `serials` to numery seryjne egzemplarza znane z opisu USB.
    pub fn new<'a>(model: (u16, u16), serials: impl IntoIterator<Item = &'a str>) -> Self {
        Self {
            model,
            secrets: Arc::new(serials.into_iter().flat_map(spellings).collect()),
            asked: VecDeque::with_capacity(IN_FLIGHT),
            slots: Vec::new(),
            ambiguous: Vec::new(),
            signatures: Vec::new(),
            streaks: Vec::with_capacity(STREAKS),
            numbers: 0,
            hasher: RandomState::new(),
            answered: None,
            is_doubtful: false,
            has_doubts: false,
            crowded: None,
            is_lost: false,
            typing: Typing::default(),
        }
    }

    /// Otwarte uchwyty nadal chronią znane numery i ostatnie naciśnięcia.
    /// Nie przenosimy przez granicę historii powiązań pytań z odpowiedziami.
    pub(crate) fn clear_history(&mut self) {
        while !self.asked.is_empty() {
            self.expire();
        }
        self.slots.clear();
        self.signatures.clear();
        self.streaks.clear();
        self.answered = None;
    }

    fn expire(&mut self) {
        if let Some(question) = self.asked.pop_front()
            && !question.is_answered
            && let Some(lookup) = question.lookup
        {
            self.invalidate(lookup);
        }
    }

    fn invalidate(&mut self, lookup: Lookup) {
        self.slots.retain(|known| known.0 != lookup.unit);
        if !self.ambiguous.contains(&lookup.call) {
            if self.ambiguous.len() < SLOTS {
                self.ambiguous.push(lookup.call);
            } else {
                self.is_lost = true;
            }
        }
        // Pytania o starą funkcję też nie mają już pewnej interpretacji.
        for question in &mut self.asked {
            if question
                .protocol
                .is_some_and(|protocol| protocol.index.is_some())
                && question.lookup.is_none()
            {
                question.reply = LOST;
            }
        }
    }

    /// Numer seryjny, który poznaliśmy dopiero teraz.
    pub fn hide(&mut self, serial: &str) {
        Arc::make_mut(&mut self.secrets).extend(spellings(serial));
    }

    /// To samo dla wielu podłączeń naraz, bez kopiowania listy.
    pub(crate) fn share(&mut self, secrets: &Arc<Vec<Vec<u8>>>) {
        self.secrets = secrets.clone();
    }

    pub fn channel(&self, spot: Spot) -> Channel {
        let fits = TABLE.iter().filter_map(|protocol| {
            let trust = protocol.trust(self.model, &spot.usages)?;
            Some(Fit { protocol, trust })
        });
        let mut fits: Vec<_> = fits.collect();
        fits.sort_by_key(|fit| fit.trust);
        Channel {
            interface: spot.interface,
            inputs: spot.inputs,
            keys: spot.keys,
            fits,
        }
    }

    pub fn judge<'a>(&mut self, channel: &Channel, report: &Report<'a>) -> Verdict<'a> {
        while let Some(first) = self.asked.front()
            && report.at.saturating_sub(first.at) > KNOWN_REPLY
        {
            self.expire();
        }
        self.answered = None;
        match report.kind {
            Kind::Write | Kind::SetFeature => self.sent(channel, report),
            Kind::GetFeature => self.fetched(channel, report),
            Kind::Read => {
                let recalls = self.typed(channel, report);
                if let Some(since) = recalls {
                    // Odpowiedź przyjdzie już po klawiszu.
                    let asked = self.asked.iter_mut();
                    asked
                        .filter(|question| question.may_react && question.at >= since)
                        .for_each(|question| question.reply = Treat::Drop(Reason::Typing));
                }
                match self.received(channel, report) {
                    Verdict::Forbidden(dropped) => {
                        Verdict::Forbidden(Dropped { recalls, ..dropped })
                    }
                    verdict => verdict,
                }
            }
        }
    }

    /// Zapamiętuje raport klawiatury. Zwraca chwilę, od której trzeba cofnąć
    /// wcześniejsze raporty.
    fn typed(&mut self, channel: &Channel, report: &Report) -> Option<Moment> {
        let Some(first) = report.data.first().copied() else {
            // Nagranie bez treści. Klawisz mógł przyjść wszędzie tam, gdzie jest
            // klawiatura.
            let is_free = channel.keys.as_ref().is_some_and(BTreeSet::is_empty);
            return (!is_free).then(|| self.typing.key(report.at))?;
        };
        let Some(keys) = &channel.keys else {
            return (!self.repeats_ours(channel, report)).then(|| self.typing.key(report.at))?;
        };
        // Raport bez numeru zajmuje cały interfejs.
        let number = [0, first].into_iter().find(|id| keys.contains(id))?;
        let content = &report.data[usize::from(number != 0)..];
        let recalls = self.typing.key(report.at);
        let place = (channel.interface, number);
        self.typing
            .hold(place, content.iter().any(|&byte| byte != 0));
        recalls
    }

    /// Bez opisu każdy raport może być klawiszem, chyba że zaczyna się tak jak
    /// niedawne polecenie. Raport klawiatury ma na drugim miejscu zero. Gdy nie
    /// wiadomo, z którego interfejsu przyszedł, musi się zgadzać więcej.
    fn repeats_ours(&self, channel: &Channel, report: &Report) -> bool {
        let hashes = [2, ECHO].map(|n| report.data.get(..n).map(|p| self.hasher.hash_one(p)));
        self.asked.iter().any(|question| {
            let n = usize::from(question.interface != channel.interface);
            hashes[n].is_some() && hashes[n] == question.prefix[n]
        })
    }

    /// Co wiadomo o poleceniu. Pokazać pozwala tylko wpis, w którym zgadza się
    /// wszystko, a ukryć każdy.
    fn ruling(&self, channel: &Channel, kind: Kind, view: &View) -> Option<Ruling> {
        let strict = |fit: &Fit| self.strict(fit, kind, view);
        let first = channel.fits.iter().find_map(strict);
        let sure = first.filter(|ruling| ruling.is_sure);
        if sure.is_some_and(|ruling| ruling.ask != Treat::Offer) {
            return sure;
        }
        let hiding = |fit: &Fit| {
            let strict = strict(fit).filter(|ruling| !ruling.is_sure && ruling.is_private());
            strict.or_else(|| self.loose(fit, kind, view))
        };
        let mut all = channel.fits.iter().filter_map(hiding);
        let one = all.next();
        // Każdy z tych protokołów ma dane prywatne w innym miejscu.
        if let (Some(ruling), true) = (one, all.next().is_some())
            && let Some(reason) = ruling.reason()
        {
            let treat = Treat::Drop(reason);
            return Some(Ruling {
                ask: treat,
                reply: treat,
                ..ruling
            });
        }
        one.or(first)
    }

    fn strict(&self, Fit { protocol, trust }: &Fit, kind: Kind, view: &View) -> Option<Ruling> {
        if *trust == Trust::Elsewhere || !protocol.takes(kind, view) {
            return None;
        }
        let rule = protocol.rule(kind, view, self.function(protocol.index, view));
        let mut ruling = Ruling {
            protocol,
            what: rule.map_or(protocol.name, |rule| rule.what),
            ask: rule.map_or(protocol.otherwise, |rule| rule.ask),
            reply: rule.map_or(protocol.otherwise, |rule| rule.reply),
            is_sure: *trust == Trust::Sure,
            may_react: *trust != Trust::Sure || rule.is_none_or(|rule| rule.may_react()),
        };
        let mut index = protocol.index.iter().filter(|_| self.is_lost);
        if index.any(|index| view.get(index.slot) != Some(0)) {
            (ruling.ask, ruling.reply) = (LOST, LOST);
        }
        Some(ruling)
    }

    /// Kształt się nie zgadza, ale reguła mówi o danych prywatnych. Nie wiadomo,
    /// gdzie wtedy leżą, więc znika wszystko.
    fn loose(&self, Fit { protocol, trust }: &Fit, kind: Kind, view: &View) -> Option<Ruling> {
        let function = self.function(protocol.index, view);
        let reason = protocol.hides(*trust, kind, view, function)?;
        Some(Ruling {
            protocol,
            what: protocol.name,
            ask: Treat::Drop(reason),
            reply: Treat::Drop(reason),
            is_sure: false,
            may_react: true,
        })
    }

    /// Czy polecenie na interfejsie bez opisu nie ma numeru raportu. Tylko
    /// tabela potrafi to rozstrzygnąć, a gdy się waha, wygrywa ukrycie.
    pub(crate) fn lacks_number(&self, channel: &Channel, kind: Kind, data: &[u8]) -> bool {
        let found = |has_id| {
            let view = View {
                data,
                has_id,
                is_whole: true,
            };
            self.ruling(channel, kind, &view)
        };
        let is_private = |ruling: Option<Ruling>| ruling.is_some_and(|one| one.is_private());
        let bare = found(false);
        is_private(bare) || (bare.is_some() && !is_private(found(true)))
    }

    /// Raport, którego właściciela nie znamy, u jednego z możliwych. Jego treści
    /// nie wolno pokazać. Zapamiętany zmienia następne oceny tak, żeby pomyłka
    /// mogła tylko ukrywać.
    pub fn overhear<'a>(&mut self, channel: &Channel, report: &Report<'a>) -> Verdict<'a> {
        (self.is_doubtful, self.has_doubts) = (true, true);
        let verdict = self.judge(channel, report);
        self.is_doubtful = false;
        verdict
    }

    /// Kiedy wysłano polecenie, na które odpowiada ostatnio oceniony raport.
    pub fn answered(&self) -> Option<Moment> {
        self.answered
    }

    fn sent<'a>(&mut self, channel: &Channel, report: &Report<'a>) -> Verdict<'a> {
        let (kind, data) = (report.kind, report.data);
        if data.len() != report.length || data.is_empty() {
            return refuse(Reason::Cut, data.first().copied(), report.length);
        }
        let view = View {
            data,
            has_id: true,
            is_whole: true,
        };
        let ruling = self.ruling(channel, kind, &view);
        let treat = ruling.map_or(Treat::Offer, |ruling| ruling.ask);
        let is_known = ruling.is_some_and(|ruling| ruling.is_sure) && treat != Treat::Offer;
        if kind == Kind::Write && !is_known {
            // Numer z kolekcji klawiatury wystarcza. Bez opisu mówi o tym tylko
            // długość.
            let is_locks = match &channel.keys {
                Some(keys) => keys.contains(&data[0]),
                None => treat == Treat::Offer && data.len() <= 3,
            };
            if is_locks {
                return refuse(Reason::Locks, Some(data[0]), report.length);
            }
        }
        let mut case = Case {
            report,
            view,
            treat,
            sum: ruling.and_then(|ruling| ruling.protocol.sum),
            is_sure: ruling.is_none_or(|ruling| ruling.is_sure),
            is_live: report.is_live,
            may_react: report.is_live || ruling.is_none_or(|ruling| ruling.may_react),
            what: ruling.map_or("", |ruling| ruling.what),
            signature: 0,
            key: self.hasher.hash_one((kind as u8, data[0], data.get(1))),
        };
        let mut reply = ruling.map_or(Treat::Offer, |ruling| ruling.reply);
        if self.is_reaction(&case) {
            // Odpowiedź mówi to samo co polecenie.
            reply = Treat::Drop(Reason::Typing);
        }
        let mut is_doubtful = self.is_doubtful;
        let can_answer = match ruling {
            Some(Ruling { protocol, .. }) => {
                !protocol.answers.is_empty()
                    && all(protocol.answerable, kind, &view, Function::None)
            }
            None => {
                let signature = self.signature(channel.interface, data, report.at);
                let is_open = signature.is_some_and(|(_, is_blocked)| !is_blocked);
                // Zdarzenie musi umieć cofnąć także polecenie, którego odpowiedzi
                // zablokowaliśmy bez pewności.
                let mut number = signature.iter().filter(|_| is_open || self.has_doubts);
                case.signature = number.next().map_or(0, |(number, _)| *number);
                // Odpowiedź przez GET_REPORT nie potrzebuje pytania, ale seria
                // takich samych pytań to odpytywanie.
                is_doubtful |= self.has_doubts && !is_open;
                is_open || kind == Kind::SetFeature || is_doubtful
            }
        };
        if can_answer {
            if self.asked.len() == IN_FLIGHT {
                self.expire();
                if is_doubtful || self.asked.iter().any(|question| question.is_doubtful) {
                    (self.crowded, self.is_lost) = (Some(report.at), true);
                }
            }
            let protocol = ruling.map(|ruling| ruling.protocol);
            let mut echoes = [None; ANSWERS];
            if let Some(protocol) = protocol {
                for (key, answer) in echoes.iter_mut().zip(protocol.answers) {
                    *key = answer.echo_key(&self.hasher, &view, true);
                }
            }
            let index = protocol.and_then(|protocol| protocol.index);
            let lookup = index
                .filter(|index| all(index.when, kind, &view, Function::None))
                .and_then(|index| {
                    Some(Lookup {
                        unit: view.get(index.unit)?,
                        slot: view.get(index.slot)?,
                        feature: view.word(index.asked, true)? as u16,
                        call: echoes[0]?,
                    })
                });
            // Nie wybieramy ani najstarszego, ani najnowszego pytania.
            // Znak można pomylić już przed odebraniem pierwszej odpowiedzi.
            if let Some(lookup) = lookup
                && (self.ambiguous.contains(&lookup.call)
                    || self.asked.iter().any(|q| {
                        !q.is_answered && q.lookup.is_some_and(|prior| prior.call == lookup.call)
                    }))
            {
                self.invalidate(lookup);
            }
            let payload = &data[usize::from(data[0] == 0)..];
            let prefix = [2, ECHO].map(|n| {
                payload
                    .get(..n)
                    .filter(|p| !p.contains(&0))
                    .map(|p| self.hasher.hash_one(p))
            });
            self.asked.push_back(Question {
                at: report.at,
                interface: channel.interface,
                kind,
                id: data[0],
                key: self.hasher.hash_one(&data[..data.len().min(16)]),
                prefix,
                echoes,
                command: if protocol.is_none() {
                    Command::new(&self.hasher, data)
                } else {
                    None
                },
                lookup,
                protocol,
                is_sure: case.is_sure,
                reply,
                may_react: case.may_react,
                what: case.what,
                is_live: report.is_live,
                is_answered: false,
                is_doubtful,
                doubted: None,
                signature: case.signature,
                // Odpowiedź na krótkie pytanie zdejmuje je z serii.
                streak: if used(data) < SHORT { case.key } else { 0 },
            });
        }
        self.settle(case)
    }

    /// GET_REPORT(Feature): odpowiedź zawsze jest na własne pytanie programu.
    fn fetched<'a>(&mut self, channel: &Channel, report: &Report<'a>) -> Verdict<'a> {
        let (kind, data) = (report.kind, report.data);
        let Some(id) = data.first().copied() else {
            return refuse(Reason::Cut, None, report.length);
        };
        if data.len() != report.length {
            return refuse(Reason::Cut, Some(id), report.length);
        }
        let view = View {
            data,
            has_id: true,
            is_whole: true,
        };
        let mut case = Case {
            report,
            view,
            treat: Treat::Offer,
            sum: None,
            is_sure: true,
            is_live: report.is_live,
            may_react: true,
            what: "",
            signature: 0,
            key: self.hasher.hash_one((kind as u8, id)),
        };
        let here = || {
            let asked = self.asked.iter().rev();
            asked.filter(|question| question.interface == channel.interface)
        };
        // Zajęte urządzenie odpowiada kilka razy na to samo pytanie.
        let linked = here().find_map(|question| {
            Some((question, question.answered_by(&self.hasher, kind, &view)?))
        });
        if let Some((question, treat)) = linked {
            case.treat = treat;
            case.sum = question.protocol.and_then(|protocol| protocol.sum);
            case.what = question.what;
            case.is_sure = question.is_sure;
            case.is_live |= question.is_live;
            case.may_react = question.may_react;
            case.key = question.key;
            if question.is_doubtful || self.is_crowded(report.at) {
                case.treat = Treat::Drop(Reason::NoRequest);
            }
        } else if let Some(fit) = channel.fits.iter().find(|fit| {
            fit.trust != Trust::Elsewhere
                && fit.protocol.replies_by(kind)
                && fit.protocol.has_shape(kind, &view)
        }) {
            // Bez pytania reguła może tylko ukrywać, chyba że mówi za nią numer.
            let rule = fit.protocol.rule(kind, &view, Function::None);
            case.treat = rule.map_or(fit.protocol.otherwise, |rule| rule.reply);
            case.sum = fit.protocol.sum;
            case.what = rule.map_or(fit.protocol.name, |rule| rule.what);
            case.is_sure = fit.trust == Trust::Sure && fit.protocol.is_direct;
            case.may_react = !case.is_sure || rule.is_none_or(|rule| rule.may_react());
        } else if let Some(question) = here().find(|question| {
            question.protocol.is_none() && question.kind == Kind::SetFeature && question.id == id
        }) {
            case.key = question.key;
        }
        case.treat = self.guarded(channel, kind, &view, case.treat);
        self.settle(case)
    }

    /// Nieznana odpowiedź powtarza zwykle polecenie, więc tabela może ją poznać,
    /// nawet gdy nie poznała pytania.
    fn guarded(&self, channel: &Channel, kind: Kind, view: &View, treat: Treat) -> Treat {
        let is_offered = treat == Treat::Offer;
        let mut fits = channel.fits.iter().filter(|_| is_offered);
        let found = fits.find_map(|fit| self.loose(fit, kind, view));
        found.map_or(treat, |ruling| ruling.ask)
    }

    fn received<'a>(&mut self, channel: &Channel, report: &Report<'a>) -> Verdict<'a> {
        let data = report.data;
        // W raporcie bez numeru pierwszy bajt to już treść, np. klawisz Shift.
        let id = match &channel.inputs {
            Inputs::Numbers(_) => data.first().copied(),
            _ => None,
        };
        // Raport od urządzenia przychodzi wtedy, gdy użytkownik coś robi.
        let refuse = |reason| Verdict::Forbidden(Dropped::new(reason, id, report.length).quiet());
        match &channel.inputs {
            _ if report.is_polled => return refuse(Reason::Input),
            Inputs::Unknown => return refuse(Reason::Undescribed),
            Inputs::User => return refuse(Reason::Input),
            Inputs::Numbers(vendor) if !id.is_some_and(|id| vendor.contains(&id)) => {
                return refuse(Reason::Input);
            }
            Inputs::Numbers(_) | Inputs::Vendor => {}
        }
        if data.len() != report.length {
            return refuse(Reason::Cut);
        }
        // Numeru nie widać w danych, więc mówi o nim pytanie.
        let view = |question: u8| View {
            data,
            has_id: id.is_some() || question != 0,
            is_whole: true,
        };
        let mut found: Option<(usize, Treat)> = None;
        // Wszystkie pasujące pytania i to, czy któreś jest niepewne albo pewne.
        let mut matching = 0u64;
        let mut is_doubtful = self.is_doubtful || self.is_crowded(report.at);
        let mut is_prompted = false;
        for (n, question) in self.asked.iter().enumerate() {
            if question.is_answered
                || question.interface != channel.interface
                || report.at.saturating_sub(question.at) > question.window()
            {
                continue;
            }
            let treat = question.answered_by(&self.hasher, Kind::Read, &view(question.id));
            if let Some(treat) = treat {
                matching |= 1 << n;
                is_doubtful |= question.is_doubtful;
                is_prompted |= !question.is_doubtful;
                // Gdy pasuje do kilku pytań, obowiązuje najostrzejsza reguła.
                found = Some(match found {
                    None => (n, treat),
                    Some((first, other)) => (first, stricter(other, treat)),
                });
            }
        }
        let Some((n, treat)) = found else {
            let retracts = self.unprompted(channel.interface, report, id.is_some(), !is_doubtful);
            return Verdict::Forbidden(Dropped {
                retracts,
                ..Dropped::new(Reason::NoRequest, id, report.length)
            });
        };
        if is_doubtful {
            // Nie wiadomo, na które odpowiada i czy w ogóle.
            for (n, question) in self.asked.iter_mut().enumerate() {
                if matching & 1 << n == 0 {
                    continue;
                }
                self.is_lost |= question.lookup.is_some();
                if !question.is_doubtful {
                    (question.is_doubtful, question.doubted) = (true, Some(report.at));
                }
            }
        }
        let head = self.asked[n].id;
        let treat = self.guarded(channel, Kind::Read, &view(head), treat);
        let question = &mut self.asked[n];
        question.is_answered = !is_doubtful;
        self.answered = Some(question.at);
        let (signature, streak) = (question.signature, question.streak);
        let case = Case {
            report,
            view: view(head),
            treat,
            sum: question.protocol.and_then(|protocol| protocol.sum),
            is_sure: question.is_sure,
            is_live: report.is_live || question.is_live,
            may_react: question.may_react,
            what: question.what,
            signature,
            key: question.key,
        };
        if is_doubtful {
            // Przepada, ale liczy się do serii, a gdy żadne pytanie nie jest
            // pewne, mogło być też zdarzeniem.
            let (reason, stream) = match self.settle(case) {
                Verdict::Forbidden(dropped) => (dropped.reason, dropped.retracts[0]),
                _ => (Reason::NoRequest, 0),
            };
            let mut retracts = Tags::default();
            if !is_prompted {
                retracts = self.unprompted(channel.interface, report, id.is_some(), false);
            }
            if let Some(free) = retracts.iter_mut().find(|tag| **tag == 0) {
                *free = stream;
            }
            return Verdict::Forbidden(Dropped {
                retracts,
                ..Dropped::new(reason, id, report.length).quiet()
            });
        }
        self.learn(n, &case.view);
        if signature != 0 {
            let mut signatures = self.signatures.iter_mut();
            if let Some(known) = signatures.find(|known| known.number == signature) {
                known.replied = Some(report.at);
            }
            // Rozmowa to nie animacja.
            if let Some(streak) = self.streaks.iter_mut().find(|known| known.key == streak) {
                streak.count = streak.count.saturating_sub(1);
            }
        }
        self.settle(case)
    }

    fn is_crowded(&self, at: Moment) -> bool {
        self.crowded
            .is_some_and(|last| at.saturating_sub(last) <= KNOWN_REPLY)
    }

    /// Niepewne raporty zajmują miejsce, a zapomnieć o czymś to pokazać więcej.
    fn room(&self, usual: usize) -> usize {
        if self.has_doubts { usual * 8 } else { usual }
    }

    /// Pytanie bez odpowiedzi nie ma treści, ale jego chwila też może być reakcją
    /// na klawisz.
    pub(crate) fn unanswered(&mut self, at: Moment) -> Option<Verdict<'static>> {
        let is_reaction = self.typing.refuses(at);
        is_reaction.then(|| refuse(Reason::Typing, None, 0))
    }

    /// Czy nasz raport mógł być reakcją na klawisz, który właśnie naciśnięto.
    fn is_reaction(&mut self, case: &Case) -> bool {
        // Liczniki bez chwili niczego nie zdradzają, a ich powód jest ważniejszy.
        let is_quiet = matches!(case.treat, Treat::Drop(reason) if reason.follows_the_user());
        case.may_react && !is_quiet && self.typing.refuses(case.report.at)
    }

    /// Wspólne zakończenie: co zostaje z bajtów i w jakiej klasie.
    fn settle<'a>(&mut self, case: Case<'a, '_>) -> Verdict<'a> {
        let Case { report, view, .. } = case;
        let data = view.data;
        let id = view.has_id.then(|| data.first().copied()).flatten();
        // Powolna odpowiedź mogła powstać już po klawiszu, a jej pytanie przed nim.
        if self.is_reaction(&case) {
            return refuse(Reason::Typing, None, 0);
        }
        if let Treat::Drop(reason) = case.treat {
            return refuse(reason, id, report.length);
        }
        let extent = case.treat.extent(case.sum, &view);
        let place = |at| view.place(at);
        let mut visible = Visible {
            raw: data,
            shown: place(extent.shown),
            cut: extent.cut,
            masked: extent.masked,
            mask: extent.mask,
        };
        for range in &mut visible.masked {
            *range = place(range.start)..place(range.end);
        }
        if case.is_live {
            // Tędy idzie każda klatka, więc bez szukania tekstu i bez alokacji.
            let head = match case.treat {
                Treat::Cut(..) => data.len(),
                Treat::Offer => LIVE_UNKNOWN,
                _ => LIVE_KNOWN,
            };
            if place(head) < visible.shown {
                visible.shown = place(head);
                visible.cut = Some(Reason::Lights);
            }
            if let Some((from, to)) = case.sum
                && place(from) < visible.shown
                && visible.shown < data.len()
            {
                visible.masked.push(place(from)..place(to));
            }
            for range in &mut visible.masked {
                range.end = range.end.min(visible.shown);
            }
            visible.masked.retain(|range| !range.is_empty());
            return Verdict::Safe(Kept {
                visible,
                may_react: true,
            });
        }
        let is_offered = case.treat == Treat::Offer || !case.is_sure;
        let is_sent = matches!(report.kind, Kind::Write | Kind::SetFeature);
        let serials = known(data, &self.secrets);
        // Znane polecenie pisze program, więc numeru egzemplarza tam nie zgadujemy.
        let similar = match is_sent && !is_offered {
            true => Vec::new(),
            false => lookalikes(data),
        };
        for (found, reason) in [
            (serials, Reason::Serial),
            (similar, Reason::LooksLikeSerial),
        ] {
            for range in found {
                let range = range.start..range.end.min(visible.shown);
                if !range.is_empty() {
                    visible.masked.push(range);
                    visible.mask = visible.mask.or(Some(reason));
                }
            }
        }
        if let Some((from, to)) = case.sum
            && !visible.masked.is_empty()
        {
            // Suma zdradza to, czego brakuje.
            let range = place(from)..place(to).min(visible.shown);
            visible
                .masked
                .extend(Some(range).filter(|range| !range.is_empty()));
        }
        visible.masked = merged(visible.masked);
        if !is_offered {
            return Verdict::Safe(Kept {
                visible,
                may_react: case.may_react,
            });
        }
        let (number, is_stream) = self.streak(case.key, report.at);
        if is_stream {
            return Verdict::Forbidden(Dropped {
                retracts: [number, 0, 0],
                ..Dropped::new(Reason::Stream, id, report.length)
            });
        }
        let place = view.place(1);
        let is_shown =
            place < visible.shown && !visible.masked.iter().any(|range| range.contains(&place));
        Verdict::Conditional(Withheld {
            kind: report.kind,
            id,
            command: view.get(1).filter(|_| is_shown),
            what: case.what,
            tags: [number, case.signature, 0],
            visible,
        })
    }

    fn number(&mut self) -> u32 {
        self.numbers += 1;
        self.numbers
    }

    /// Numer serii i to, czy jest za długa na zwykłe ustawianie.
    fn streak(&mut self, key: u64, at: Moment) -> (u32, bool) {
        let second = at / 1_000_000;
        let new = Streak {
            key,
            number: self.number(),
            second,
            count: 1,
            busy: 0,
        };
        let Some(streak) = self.streaks.iter_mut().find(|streak| streak.key == key) else {
            if self.streaks.len() >= self.room(STREAKS) {
                let oldest = (0..self.streaks.len()).min_by_key(|&n| self.streaks[n].second);
                self.streaks.swap_remove(oldest.unwrap_or_default());
            }
            let number = new.number;
            self.streaks.push(new);
            return (number, false);
        };
        if second == streak.second + 1 && streak.count >= BUSY {
            streak.busy += 1;
            (streak.second, streak.count) = (second, 1);
        } else if second > streak.second {
            *streak = new;
        } else {
            streak.count += 1;
        }
        (streak.number, streak.busy >= BUSY_SECONDS)
    }

    /// Numer początku pytania i to, czy odpowiedzi są zablokowane. `None`, gdy
    /// odpowiedzi nie da się poznać.
    fn signature(&mut self, interface: Option<u8>, data: &[u8], at: Moment) -> Option<(u32, bool)> {
        let command = Command::new(&self.hasher, data)?;
        let known = self
            .signatures
            .iter_mut()
            .find(|known| known.interface == interface && known.command == command);
        if let Some(known) = known {
            known.used = at;
            return Some((known.number, known.is_blocked));
        }
        // Zablokowanych nie zapominamy. Gdy jest ich za dużo, nic nowego nie
        // dostanie odpowiedzi.
        let blocked = self.signatures.iter().filter(|known| known.is_blocked);
        if blocked.count() >= SIGNATURES {
            return None;
        }
        if self.signatures.len() >= self.room(SIGNATURES) {
            let open = (0..self.signatures.len()).filter(|&n| !self.signatures[n].is_blocked);
            let oldest = open.min_by_key(|&n| self.signatures[n].used)?;
            self.signatures.swap_remove(oldest);
        }
        let number = self.number();
        self.signatures.push(Signature {
            number,
            interface,
            command,
            used: at,
            replied: None,
            is_blocked: false,
        });
        Some((number, false))
    }

    /// Raport, o który nikt nie pytał. Jeśli wygląda jak odpowiedź na znane
    /// pytanie, to wcześniejsze „odpowiedzi” też mogły być zdarzeniami.
    fn unprompted(
        &mut self,
        interface: Option<u8>,
        report: &Report,
        has_id: bool,
        is_certain: bool,
    ) -> Tags {
        let mut retracts = Tags::default();
        let mut free = retracts.iter_mut();
        for known in &mut self.signatures {
            let view = View {
                data: report.data,
                has_id: has_id || known.command.numbered,
                is_whole: true,
            };
            if known.interface != interface || !known.command.matches(&self.hasher, &view) {
                continue;
            }
            // Dalsza część tej samej odpowiedzi.
            if let Some(last) = &mut known.replied
                && report.at.saturating_sub(*last) <= BURST
            {
                // Raport cudzy albo z własnym pytaniem nie przedłuża tego czasu.
                if is_certain {
                    *last = report.at;
                }
                continue;
            }
            // Pytanie mogło już dostać odpowiedź albo dopiero teraz ją dostaje.
            let is_near = |at: Moment| report.at.saturating_sub(at) <= BURST;
            if self.asked.iter().any(|question| {
                question.signature == known.number
                    && question.doubted.is_some_and(is_near)
                    && report.at.saturating_sub(question.at) <= question.window()
            }) {
                continue;
            }
            known.is_blocked = true;
            if let Some(place) = free.next() {
                *place = known.number;
            }
            if self.has_doubts {
                // Z pełnym opisem to pytanie mogłoby jeszcze czekać.
                for question in &mut self.asked {
                    question.is_doubtful |= question.signature == known.number;
                }
                continue;
            }
            self.asked
                .retain(|question| question.signature != known.number);
        }
        retracts
    }

    fn function(&self, index: Option<&Index>, view: &View) -> Function {
        let Some(index) = index else {
            return Function::None;
        };
        if self.is_lost {
            return Function::Unmapped;
        }
        let place = (view.get(index.unit), view.get(index.slot));
        let mut slots = self.slots.iter();
        let found = slots.find(|(unit, slot, _)| (Some(*unit), Some(*slot)) == place);
        found.map_or(Function::Unmapped, |(_, _, feature)| {
            Function::Known(*feature)
        })
    }

    /// Zapamiętuje miejsce funkcji z odpowiedzi na pytanie o nią.
    fn learn(&mut self, question: usize, reply: &View) {
        let question = &self.asked[question];
        let Some(index) = question.protocol.and_then(|protocol| protocol.index) else {
            return;
        };
        let Some(lookup) = question.lookup else {
            return;
        };
        if reply.get(index.slot) != Some(lookup.slot) || self.ambiguous.contains(&lookup.call) {
            return;
        }
        let Some(slot) = reply.get(index.answered) else {
            return;
        };
        let (unit, feature) = (lookup.unit, lookup.feature);
        if slot == 0 || feature == 0 || self.slots.contains(&(unit, slot, feature)) {
            return;
        }
        // Inne miejsce niż dotąd: za odbiornikiem jest już inne urządzenie.
        let is_moved =
            |known: &(u8, u8, u16)| known.0 == unit && (known.1 == slot || known.2 == feature);
        if self.slots.iter().any(is_moved) {
            self.slots.retain(|known| known.0 != unit);
        }
        if self.slots.len() < SLOTS {
            self.slots.push((unit, slot, feature));
        }
    }
}

fn refuse<'a>(reason: Reason, id: Option<u8>, length: usize) -> Verdict<'a> {
    Verdict::Forbidden(Dropped::new(reason, id, length))
}

/// Wspólna reguła dla raportu, który pasuje do dwóch pytań.
fn stricter(a: Treat, b: Treat) -> Treat {
    let refused = [a, b]
        .into_iter()
        .find(|treat| matches!(treat, Treat::Drop(_)));
    match a.private().or(b.private()) {
        _ if a == b => a,
        _ if refused.is_some() => refused.unwrap_or(a),
        Some(reason) => Treat::Drop(reason),
        None => Treat::Offer,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::privacy::Class;

    #[test]
    fn a_private_question_keeps_no_payload_and_still_protects_the_reply() {
        assert!(
            TABLE
                .iter()
                .all(|protocol| protocol.answers.len() <= ANSWERS)
        );
        let mut judge = Judge::new((0x3434, 0x0110), []);
        let channel = judge.channel(Spot {
            interface: Some(1),
            usages: vec![(0xff60, 0x61)],
            inputs: Inputs::Vendor,
            keys: Some(BTreeSet::new()),
        });
        let mut data = [0; 33];
        data[..5].copy_from_slice(&[0, 0x0f, 0, 0, 14]);
        data[5..19].copy_from_slice(b"hunter2secret1");
        let ask = Report {
            at: 1,
            kind: Kind::Write,
            data: &data,
            length: 33,
            is_live: false,
            is_polled: false,
        };
        assert_eq!(judge.judge(&channel, &ask).class(), Class::Forbidden);
        let pending = judge.asked.front().unwrap();
        assert_eq!(pending.id, 0);
        assert!(pending.lookup.is_none() && pending.command.is_none());
        assert!(pending.echoes[0].is_some() && judge.signatures.is_empty());
        let reply = Report {
            at: 2,
            kind: Kind::Read,
            data: &data[1..],
            length: 32,
            ..ask
        };
        assert_eq!(judge.judge(&channel, &reply).class(), Class::Forbidden);
        assert_eq!(judge.answered(), Some(1));
        judge.judge(&channel, &Report { at: 3, ..ask });
        judge.clear_history();
        assert!(judge.asked.is_empty() && judge.answered().is_none());
        assert_eq!(judge.judge(&channel, &reply).class(), Class::Forbidden);
    }
}
