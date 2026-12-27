//! Zostawia z ruchu USB rozmowę z jednym modelem. Pakiety przychodzą po kolei,
//! a każdy raport od razu ocenia `privacy::Judge`: cudze i prywatne dane nie są
//! nigdzie zapisywane, nawet na chwilę.

use std::collections::{BTreeMap, BTreeSet, HashMap, HashSet};
use std::hash::{BuildHasher, RandomState};
use std::sync::Arc;

use super::descriptors::{self, Identity};
use super::endpoints::{Endpoints, Owner};
use super::frames::Frame;
use super::packet::{self, Address, Fault, Packet, Transfer};
use super::{Description, Entry, Known, Place, Problem, Route, Wanted};
use crate::privacy::{
    self, Channel, Collection, Inputs, Judge, Limits, Quiet, Reason, Report, Store, Verdict,
};
use crate::trace::{Kind, Moment, Op, Outcome, known, spellings, used};

/// Dłuższy raport to zwykle obraz albo oprogramowanie urządzenia.
const LONGEST: usize = 4096;
const MAX_OPS: usize = 200_000;
const MAX_BYTES: usize = 32 << 20;
/// Zlecenia bez zakończenia i adresy. Prawdziwe nagranie ma ich kilkadziesiąt.
const MAX_OPEN: usize = 4096;
/// Podłączenia, numery seryjne i odpowiedzi z opisami. Każde z nich mnoży koszt
/// pozostałych, więc przy większej liczbie czytanie się kończy.
const MAX_SESSIONS: usize = 64;
const MAX_SERIALS: usize = 16;
const MAX_DESCRIPTIONS: usize = 512;

/// Zlecenie, które czeka na zakończenie.
struct Pending {
    at: Moment,
    endpoint: u8,
    transfer: Transfer,
    setup: Option<[u8; 8]>,
    /// Miejsce w `sessions`. `None` tylko dla pytań o opis cudzego urządzenia.
    session: Option<usize>,
    /// Wysłany raport, już po ocenie. W środku `None`, gdy nie został po nim
    /// nawet wiersz.
    entry: Option<Option<Entry>>,
    /// Początek danych, które starszy USBPcap podaje osobno.
    part: Vec<u8>,
}

/// Jedno podłączenie urządzenia: od opisu do zmiany adresu.
pub(super) struct Session {
    pub first: Moment,
    pub last: Moment,
    /// USBPcap opisał je na początku, więc było już wtedy podłączone.
    pub is_injected: bool,
    serial: u8,
    release: u16,
    /// Numery seryjne z nagrania. Rozstrzygają, czy to ten sam egzemplarz.
    pub serials: Vec<String>,
    interfaces: Vec<descriptors::Interface>,
    /// Opisy raportów z nagrania.
    pub reports: BTreeMap<u8, (Vec<u8>, Vec<Collection>)>,
    /// Czyje są punkty końcowe, których nie wymienia opis konfiguracji.
    pub endpoints: Endpoints,
    judge: Judge,
    /// Zasady dla interfejsów, bo mysz potrafi wysłać 8000 raportów na sekundę.
    /// Puste po każdej zmianie opisów.
    channels: BTreeMap<Option<u8>, Arc<Channel>>,
    descriptions: usize,
    /// Interfejsy w trybie BIOS: raport nie pasuje już do swojego opisu.
    booted: BTreeSet<u8>,
    /// Pierwszy klawisz po każdej przerwie i chwila, od której cofa raporty.
    bursts: Vec<(Moment, Moment)>,
    pub entries: Vec<Entry>,
    pub quiet: BTreeMap<Place, Vec<Quiet>>,
}

pub(super) struct Filter {
    model: (u16, u16),
    connected: Option<Known>,
    /// Czyj jest teraz adres. Bez opisu urządzenia nie wiadomo, więc wszystko
    /// przed nim pomijamy.
    owners: HashMap<Address, Option<usize>>,
    pub sessions: Vec<Session>,
    pub models: BTreeSet<(u16, u16)>,
    open: HashMap<(Address, u64), Pending>,
    /// Znane dotąd numery seryjne i wszystkie ich zapisy, wspólne dla podłączeń.
    serials: Vec<String>,
    secrets: Arc<Vec<Vec<u8>>>,
    /// Tyle z nich jest z nagrania.
    learned: usize,
    pub store: Store,
    hasher: RandomState,
    ops: usize,
    bytes: usize,
    pub start: Option<Moment>,
    pub end: Moment,
    pub is_full: bool,
}

/// Raport zaczyna się od numeru tak jak w `hidapi`: bez numeru stoi tam zero.
/// Zwraca go razem z prawdziwą długością.
fn with_number(id: u8, data: &[u8], length: usize) -> (Vec<u8>, usize) {
    match data.first() {
        // Zostaje numer, chociaż nagranie nie ma treści.
        None if id != 0 && length > 0 => (vec![id], length),
        Some(first) if id != 0 && *first == id => (data.to_vec(), length),
        _ => ([&[id], data].concat(), length + 1),
    }
}

impl Session {
    fn interface_of(&self, endpoint: u8) -> Option<&descriptors::Interface> {
        let number = self.endpoints.owner(endpoint);
        let mut all = self.interfaces.iter();
        all.find(|one| one.endpoints.contains(&endpoint) || Some(one.number) == number)
    }

    /// Opis raportów z nagrania, a bez niego z podłączonego urządzenia.
    fn collections<'a>(&'a self, number: u8, known: Option<&'a Known>) -> Option<&'a [Collection]> {
        if let Some((_, collections)) = self.reports.get(&number) {
            return Some(collections);
        }
        let known = known.filter(|known| known.release == self.release)?;
        known.interfaces.get(&number)?.as_deref()
    }

    fn channel(&mut self, number: Option<u8>, known: Option<&Known>) -> Arc<Channel> {
        if let Some(channel) = self.channels.get(&number) {
            return channel.clone();
        }
        let collections = number.and_then(|number| self.collections(number, known));
        let mut spot = privacy::spot(number, collections);
        let mut interfaces = self.interfaces.iter();
        if let Some(one) = interfaces.find(|one| Some(one.number) == number) {
            if !one.is_hid() || one.is_boot_keyboard {
                spot.inputs = Inputs::User;
            }
            if one.is_boot_keyboard && self.booted.contains(&one.number) {
                spot.keys = None;
            }
            // Bez opisu wystarcza, że to na pewno nie klawiatura.
            if !one.is_hid() || one.is_boot_mouse {
                spot.keys.get_or_insert_default();
            }
        }
        let channel = Arc::new(self.judge.channel(spot));
        self.channels.insert(number, channel.clone());
        channel
    }

    /// Nowy opis. `false`, gdy jest ich zbyt dużo na prawdziwe nagranie.
    fn described(&mut self) -> bool {
        self.channels.clear();
        self.descriptions += 1;
        self.descriptions < MAX_DESCRIPTIONS
    }

    /// Raport wysłany przez interrupt. Zero na początku dostaje tylko wtedy, gdy
    /// na pewno nie ma numeru: mówi o tym opis albo tabela protokołów.
    fn numbered(
        &mut self,
        number: Option<u8>,
        known: Option<&Known>,
        data: &[u8],
        length: usize,
    ) -> (Vec<u8>, usize) {
        let collections = number.and_then(|number| self.collections(number, known));
        let is_bare = match collections {
            Some(all) => !privacy::are_numbered(all),
            None => {
                let channel = self.channel(number, known);
                self.judge.lacks_number(&channel, Kind::Write, data)
            }
        };
        match is_bare {
            true => with_number(0, data, length),
            false => (data.to_vec(), length),
        }
    }

    /// Pierwszy klawisz po przerwie cofa to, co wysłano tuż przed nim.
    fn note(&mut self, verdict: &Verdict, at: Moment) {
        self.bursts
            .extend(verdict.recalls().map(|since| (since, at)));
    }

    /// Usuwa raporty, które okazały się reakcją na klawisz.
    fn recall(&mut self, store: &mut Store) {
        self.bursts.sort_unstable();
        // Do którego miejsca sięga najdalszy z dotychczasowych.
        let mut end = 0;
        for burst in &mut self.bursts {
            end = burst.1.max(end);
            burst.1 = end;
        }
        let bursts = std::mem::take(&mut self.bursts);
        let mut items = HashSet::new();
        let mut entries = Vec::with_capacity(self.entries.len());
        for entry in self.entries.drain(..) {
            let at = entry.op.at;
            let before = bursts.partition_point(|(since, _)| *since <= at);
            let is_early = before > 0 && at <= bursts[before - 1].1;
            if !(entry.may_react && is_early) {
                entries.push(entry);
                continue;
            }
            items.extend(entry.item);
            let gone = Verdict::outside(Reason::Typing, 0);
            match entry.class {
                Some(class) => store.forbid(class, entry.op.reason, Reason::Typing),
                None => store.count(&gone),
            }
            Quiet::add(self.quiet.entry(entry.place).or_default(), &gone);
        }
        self.entries = entries;
        store.recall(&items);
    }
}

impl Filter {
    pub fn new(wanted: &Wanted) -> Self {
        Self {
            model: wanted.model,
            connected: Known::new(wanted.connected),
            owners: HashMap::new(),
            sessions: Vec::new(),
            models: BTreeSet::new(),
            open: HashMap::new(),
            serials: wanted.serials.to_vec(),
            secrets: Arc::new(
                wanted
                    .serials
                    .iter()
                    .flat_map(|one| spellings(one))
                    .collect(),
            ),
            learned: 0,
            store: Store::new(Limits::WIZARD),
            hasher: RandomState::new(),
            ops: 0,
            bytes: 0,
            start: None,
            end: 0,
            is_full: false,
        }
    }

    /// Pakiet, po którym zostaje tylko licznik.
    fn leave_out(&mut self, reason: Reason, length: usize) {
        self.store.count(&Verdict::outside(reason, length));
    }

    pub fn push(&mut self, frame: &Frame) {
        let Some(packet) = packet::parse(frame) else {
            return;
        };
        self.start.get_or_insert(packet.at);
        self.end = self.end.max(packet.at);
        let owner = self.owners.get(&packet.address).copied().flatten();
        match owner {
            Some(session) => {
                let last = &mut self.sessions[session].last;
                *last = packet.at.max(*last);
            }
            None => self.leave_out(Reason::OtherDevice, packet.length),
        }
        match packet.transfer {
            Transfer::Isochronous if owner.is_some() => {
                self.leave_out(Reason::Sound, packet.length);
            }
            Transfer::Isochronous => {}
            Transfer::Control => self.control(packet, owner),
            Transfer::Interrupt | Transfer::Bulk => {
                if let Some(session) = owner {
                    self.report(packet, session);
                }
            }
        }
    }

    fn control(&mut self, packet: Packet, owner: Option<usize>) {
        let key = (packet.address, packet.id);
        if packet.is_end {
            if let Some(pending) = self.open.remove(&key) {
                self.finish(packet.address, pending, Some(&packet));
            }
            return;
        }
        let Some(setup) = packet.setup else {
            self.continued(key, &packet);
            return;
        };
        // Cudze urządzenie pytamy tylko o to, czym jest.
        if owner.is_none() && setup[..4] != [0x80, 6, 0, 1] {
            return;
        }
        self.begin(key, &packet, owner);
        // Bez danych dostaniemy je w następnym pakiecie albo wcale.
        if packet.length > 0
            && let Some(pending) = self.open.get(&key)
            && let (Some(session), Some([0x21, 9, id, kind @ (2 | 3), number, ..])) =
                (pending.session, pending.setup)
        {
            let entry = self.set_report(session, &packet, (id, kind, number), packet.data);
            if let Some(pending) = self.open.get_mut(&key) {
                pending.entry = Some(entry);
            }
        }
    }

    /// Starszy USBPcap podaje dane polecenia osobno.
    fn continued(&mut self, key: (Address, u64), packet: &Packet) {
        let Some(pending) = self.open.get_mut(&key) else {
            return;
        };
        let (Some(session), Some([0x21, 9, id, kind @ (2 | 3), number, _, low, high])) =
            (pending.session, pending.setup)
        else {
            return;
        };
        if pending.entry.is_some() || pending.part.len() + packet.data.len() > LONGEST {
            return;
        }
        pending.part.extend_from_slice(packet.data);
        if pending.part.len() < u16::from_le_bytes([low, high]).into() {
            return;
        }
        let data = std::mem::take(&mut pending.part);
        let at = pending.at;
        let whole = Packet {
            at,
            length: data.len(),
            ..*packet
        };
        let entry = self.set_report(session, &whole, (id, kind, number), &data);
        if let Some(pending) = self.open.get_mut(&key) {
            pending.entry = Some(entry);
        }
    }

    /// SET_REPORT: numer raportu, rodzaj i interfejs stoją w nagłówku.
    fn set_report(
        &mut self,
        session: usize,
        packet: &Packet,
        (id, kind, number): (u8, u8, u8),
        data: &[u8],
    ) -> Option<Entry> {
        let kind = match kind {
            3 => Kind::SetFeature,
            _ => Kind::Write,
        };
        let (report, length) = with_number(id, data, packet.length);
        let route = Route {
            transfer: packet.transfer,
            endpoint: packet.endpoint,
        };
        let op = Op::blank(packet.at, 0, kind, length, Outcome::Done);
        self.judge(session, Some(number), route, &report, op, false)
    }

    fn begin(&mut self, key: (Address, u64), packet: &Packet, session: Option<usize>) {
        if self.open.len() == MAX_OPEN && !self.open.contains_key(&key) {
            self.is_full = true;
            return;
        }
        let pending = Pending {
            at: packet.at,
            endpoint: packet.endpoint,
            transfer: packet.transfer,
            setup: packet.setup,
            session,
            entry: None,
            part: Vec::new(),
        };
        // Ten sam numer zlecenia bez zakończenia poprzedniego.
        if let Some(old) = self.open.insert(key, pending) {
            self.finish(key.0, old, None);
        }
    }

    /// Raport z punktu końcowego interrupt albo bulk.
    fn report(&mut self, packet: Packet, session: usize) {
        if packet.endpoint & 0x80 == 0 {
            self.sent(packet, session);
            return;
        }
        // Przerwane oczekiwanie na raport nie ma treści.
        if !packet.is_end || packet.length == 0 || packet.error.is_some() {
            return;
        }
        if self.is_of_unknown_owner(&packet, session) {
            return;
        }
        let owner = &self.sessions[session];
        let number = owner.interface_of(packet.endpoint).map(|one| one.number);
        let data = &packet.data[..packet.data.len().min(LONGEST)];
        let route = Route {
            transfer: packet.transfer,
            endpoint: packet.endpoint,
        };
        let op = Op::blank(packet.at, 0, Kind::Read, packet.length, Outcome::Done);
        if let Some(entry) = self.judge(session, number, route, data, op, false) {
            self.keep(session, entry);
        }
    }

    /// Pakiet z punktu, którego nie ma w opisie konfiguracji, i kilka możliwych
    /// interfejsów. Treść przepada, ale ocena pamięta go u każdego z nich, więc
    /// następne raporty ocenia tak samo jak z pełnym opisem.
    fn is_of_unknown_owner(&mut self, packet: &Packet, session: usize) -> bool {
        let owner = &mut self.sessions[session];
        let mut placed = owner.interfaces.iter().flat_map(|one| &one.endpoints);
        if packet.transfer != Transfer::Interrupt
            || owner.interfaces.is_empty()
            || placed.any(|endpoint| *endpoint == packet.endpoint)
        {
            return false;
        }
        let whole = (packet.data.len() == packet.length).then_some(packet.data);
        let Owner::Unsure(possible) = owner.endpoints.see(packet.endpoint, whole) else {
            return false;
        };
        let known = self.connected.as_ref();
        let data = &packet.data[..packet.data.len().min(LONGEST)];
        for number in possible {
            let (kind, (report, length)) = match packet.endpoint & 0x80 {
                0 => (
                    Kind::Write,
                    owner.numbered(Some(number), known, data, packet.length),
                ),
                _ => (Kind::Read, (data.to_vec(), packet.length)),
            };
            let channel = owner.channel(Some(number), known);
            let verdict = owner.judge.overhear(
                &channel,
                &Report {
                    at: packet.at,
                    kind,
                    data: &report,
                    length,
                    is_live: false,
                    is_polled: false,
                },
            );
            self.store.withdraw(&verdict);
            owner.note(&verdict, packet.at);
        }
        self.leave_out(Reason::Undescribed, packet.length);
        true
    }

    fn sent(&mut self, packet: Packet, session: usize) {
        let key = (packet.address, packet.id);
        if packet.is_end {
            if let Some(pending) = self.open.remove(&key) {
                self.finish(packet.address, pending, Some(&packet));
            }
            return;
        }
        if packet.length == 0 || self.is_of_unknown_owner(&packet, session) {
            return;
        }
        let owner = &mut self.sessions[session];
        let interface = owner.interface_of(packet.endpoint);
        let is_foreign = match interface {
            Some(interface) => !interface.may_be_kept(),
            // Bez opisu bulk mógłby być zapisem pliku.
            None => packet.transfer == Transfer::Bulk,
        };
        if is_foreign {
            self.leave_out(Reason::Transfer, packet.length);
            return;
        }
        let number = interface.map(|one| one.number);
        let known = self.connected.as_ref();
        let data = &packet.data[..packet.data.len().min(LONGEST)];
        let (report, length) = owner.numbered(number, known, data, packet.length);
        let route = Route {
            transfer: packet.transfer,
            endpoint: packet.endpoint,
        };
        let op = Op::blank(packet.at, 0, Kind::Write, length, Outcome::Done);
        let entry = self.judge(session, number, route, &report, op, false);
        self.begin(key, &packet, Some(session));
        if let Some(pending) = self.open.get_mut(&key) {
            pending.entry = Some(entry);
        }
    }

    /// Zakończone zlecenie. `end` to `None`, gdy nagranie nie ma zakończenia.
    fn finish(&mut self, address: Address, mut pending: Pending, end: Option<&Packet>) {
        let took = end.map_or(0, |end| end.at.saturating_sub(pending.at));
        if let (Some(session), Some(entry)) = (pending.session, pending.entry.take()) {
            let Some(mut entry) = entry else {
                return;
            };
            entry.op.took = u32::try_from(took).unwrap_or(u32::MAX);
            if let Some(fault) = end.and_then(|end| end.error) {
                entry.op.outcome = failed(fault);
            }
            self.keep(session, entry);
            return;
        }
        let Some(setup) = pending.setup else {
            return;
        };
        let answer = end.map_or(&[][..], |end| end.data);
        let [request_type, request, low, high, interface, _, _, _] = setup;
        match (request_type, request, high) {
            (0x80, 6, 1) => {
                if let (Some(end), Some(found)) = (end, descriptors::identity(answer)) {
                    self.identify(address, end, found);
                }
            }
            (0x80, 6, 2) => {
                if let (Some(session), Some(found)) =
                    (pending.session, descriptors::interfaces(answer))
                {
                    let owner = &mut self.sessions[session];
                    owner.endpoints.configure(answer, &found);
                    owner.interfaces = found;
                    self.is_full |= !owner.described();
                }
            }
            (0x80, 6, 3) => {
                let Some(session) = pending.session else {
                    return;
                };
                self.leave_out(Reason::Name, answer.len());
                let owner = &mut self.sessions[session];
                if owner.serial != 0 && owner.serial == low && answer.len() > 2 {
                    let units = answer[2..].as_chunks().0.iter();
                    let units: Vec<_> = units.map(|pair| u16::from_le_bytes(*pair)).collect();
                    let serial = String::from_utf16_lossy(&units);
                    if !owner.serials.contains(&serial) {
                        owner.serials.push(serial.clone());
                        self.hide(serial);
                    }
                }
            }
            (0x81, 6, 0x22) if answer.len() <= LONGEST => {
                if let (Some(session), Some(found)) =
                    (pending.session, privacy::collections(answer))
                {
                    let owner = &mut self.sessions[session];
                    // Odpowiedź tak długa jak pytanie mogła mieć dalszy ciąg.
                    let asked = u16::from_le_bytes([setup[6], setup[7]]);
                    let is_whole = end.is_some_and(|end| {
                        let is_short = end.length < usize::from(asked) || end.is_injected;
                        is_short && answer.len() == end.length
                    });
                    owner.endpoints.describe(interface, answer, is_whole);
                    owner.reports.insert(interface, (answer.to_vec(), found));
                    self.is_full |= !owner.described();
                }
            }
            (0xa1, 1, 1 | 3) => {
                if let Some(session) = pending.session {
                    self.fetched(session, &pending, setup, took, end);
                }
            }
            // Polecenie bez treści albo z samym początkiem.
            (0x21, 9, 2 | 3) if pending.session.is_some() => {
                let length = u16::from_le_bytes([setup[6], setup[7]]);
                self.leave_out(Reason::Cut, length.into());
            }
            // SET_PROTOCOL: raporty w trybie BIOS nie pasują do swojego opisu.
            (0x21, 0x0b, _) if low == 0 => {
                if let Some(session) = pending.session {
                    let owner = &mut self.sessions[session];
                    owner.endpoints.give_up();
                    owner.booted.insert(interface);
                    self.is_full |= !owner.described();
                }
            }
            // SET_IDLE, SET_PROTOCOL i zwykłe zapytania systemu nic nie mówią
            // o ustawieniach.
            (0x21 | 0xa1, 2 | 3 | 0x0a | 0x0b, _) => {}
            _ if request_type & 0x60 != 0 && pending.session.is_some() => {
                self.leave_out(Reason::Transfer, answer.len());
            }
            _ => {}
        }
    }

    /// GET_REPORT: pytanie i odpowiedź w jednym zleceniu.
    fn fetched(
        &mut self,
        session: usize,
        pending: &Pending,
        [_, _, id, kind, number, ..]: [u8; 8],
        took: Moment,
        end: Option<&Packet>,
    ) {
        let kind = match kind {
            1 => Kind::Read,
            _ => Kind::GetFeature,
        };
        let took = u32::try_from(took).unwrap_or(u32::MAX);
        let route = Route {
            transfer: pending.transfer,
            endpoint: pending.endpoint,
        };
        let blank = |length, outcome| Op::blank(pending.at, took, kind, length, outcome);
        let without_answer = |data: Vec<u8>, outcome| Entry {
            place: Place::Interface(number),
            route,
            op: Op {
                data: data[..used(&data)].to_vec(),
                ..blank(data.len(), outcome)
            },
            answers: None,
            item: None,
            print: 0,
            class: None,
            may_react: true,
        };
        let has_answer = end.is_some_and(|end| end.error.is_none());
        if !has_answer {
            let owner = &mut self.sessions[session];
            if let Some(verdict) = owner.judge.unanswered(pending.at) {
                self.store.count(&verdict);
                let place = Place::Interface(number);
                Quiet::add(owner.quiet.entry(place).or_default(), &verdict);
                return;
            }
        }
        let entry = match end {
            None => Some(without_answer(Vec::new(), Outcome::Silent)),
            Some(Packet {
                error: Some(fault), ..
            }) => Some(without_answer(vec![id], failed(*fault))),
            Some(end) => {
                let data = &end.data[..end.data.len().min(LONGEST)];
                let (report, length) = with_number(id, data, end.length);
                let op = blank(length, Outcome::Done);
                let is_polled = kind == Kind::Read;
                self.judge(session, Some(number), route, &report, op, is_polled)
            }
        };
        if let Some(entry) = entry {
            self.keep(session, entry);
        }
    }

    /// Numer seryjny znany dopiero od tej chwili zasłania także wcześniej.
    fn hide(&mut self, serial: String) {
        if self.serials.contains(&serial) {
            return;
        }
        let secrets = spellings(&serial);
        Arc::make_mut(&mut self.secrets).extend_from_slice(&secrets);
        self.learned += 1;
        // Następnego numeru już byśmy nie zapamiętali, więc nie wolno czytać dalej.
        self.is_full |= self.learned == MAX_SERIALS;
        self.store.hide(&secrets);
        for session in &mut self.sessions {
            session.judge.share(&self.secrets);
            for entry in &mut session.entries {
                entry.op.mask(&known(&entry.op.data, &secrets));
            }
        }
        for pending in self.open.values_mut() {
            if let Some(Some(entry)) = &mut pending.entry {
                entry.op.mask(&known(&entry.op.data, &secrets));
            }
        }
        self.serials.push(serial);
    }

    /// Opis urządzenia mówi, do kogo od tej chwili należy adres.
    fn identify(&mut self, address: Address, end: &Packet, found: Identity) {
        // Pod adresem zero odpowiada każde urządzenie, zanim dostanie własny.
        if address.1 == 0 {
            return;
        }
        self.models.insert(found.model);
        if self.models.len() > 256 {
            self.models.pop_last();
        }
        if self.owners.len() == MAX_OPEN && !self.owners.contains_key(&address) {
            self.is_full = true;
            return;
        }
        let owner = self.owners.entry(address).or_default();
        if found.model != self.model {
            *owner = None;
            return;
        }
        if owner.is_some() {
            return;
        }
        if self.sessions.len() == MAX_SESSIONS {
            self.is_full = true;
            return;
        }
        *owner = Some(self.sessions.len());
        let mut judge = Judge::new(self.model, []);
        judge.share(&self.secrets);
        self.sessions.push(Session {
            first: end.at,
            last: end.at,
            is_injected: end.is_injected,
            serial: found.serial,
            release: found.release,
            serials: Vec::new(),
            interfaces: Vec::new(),
            reports: BTreeMap::new(),
            endpoints: Endpoints::default(),
            judge,
            channels: BTreeMap::new(),
            descriptions: 0,
            booted: BTreeSet::new(),
            bursts: Vec::new(),
            entries: Vec::new(),
            quiet: BTreeMap::new(),
        });
    }

    /// Ocenia raport i zwraca jego wiersz bez tego, czego nie wolno zapisać.
    fn judge(
        &mut self,
        session: usize,
        number: Option<u8>,
        route: Route,
        data: &[u8],
        op: Op,
        is_polled: bool,
    ) -> Option<Entry> {
        let place = number.map_or(Place::Endpoint(route.endpoint), Place::Interface);
        let owner = &mut self.sessions[session];
        let channel = owner.channel(number, self.connected.as_ref());
        let verdict = owner.judge.judge(
            &channel,
            &Report {
                at: op.at,
                kind: op.kind,
                data,
                length: op.length as usize,
                is_live: false,
                is_polled,
            },
        );
        owner.note(&verdict, op.at);
        let answers = owner.judge.answered();
        let print = match verdict {
            Verdict::Forbidden(_) => 0,
            _ => self.hasher.hash_one(data),
        };
        let Some((op, item)) = self.store.accept(&place.name(), &verdict, op) else {
            Quiet::add(owner.quiet.entry(place).or_default(), &verdict);
            return None;
        };
        Some(Entry {
            place,
            route,
            op,
            answers,
            item,
            print,
            class: Some(verdict.class()),
            may_react: verdict.may_react(),
        })
    }

    fn keep(&mut self, session: usize, entry: Entry) {
        let length = entry.op.data.len();
        if self.ops == MAX_OPS || self.bytes + length > MAX_BYTES {
            self.is_full = true;
            return;
        }
        self.ops += 1;
        self.bytes += length;
        self.sessions[session].entries.push(entry);
    }

    pub fn description(&self, session: usize, place: Place) -> Description {
        let Place::Interface(number) = place else {
            return Description::Missing;
        };
        let session = &self.sessions[session];
        if session.reports.contains_key(&number) {
            Description::Recording
        } else if session
            .collections(number, self.connected.as_ref())
            .is_some()
        {
            Description::Connected
        } else {
            Description::Missing
        }
    }

    /// Zlecenia, których zakończenia nagranie już nie ma.
    pub fn close(&mut self) -> Result<(), Problem> {
        let mut open: Vec<_> = self.open.drain().collect();
        open.sort_by_key(|(key, pending)| (pending.at, *key));
        for ((address, _), pending) in open {
            self.finish(address, pending, None);
        }
        let start = self.start.unwrap_or_default();
        for session in &mut self.sessions {
            // Wcześniejsze części serii, która okazała się animacją.
            let entries = &mut session.entries;
            entries.retain(|entry| !entry.item.is_some_and(|item| self.store.is_retracted(item)));
            session.recall(&mut self.store);
            for entry in &mut session.entries {
                entry.op.at = entry.op.at.saturating_sub(start);
                entry.answers = entry.answers.map(|at| at.saturating_sub(start));
            }
            // Kolejność zakończeń nie jest kolejnością wysłania.
            session.entries.sort_by_key(|entry| entry.op.at);
        }
        if self.start.is_none() {
            return Err(Problem::NoUsb);
        }
        if self.sessions.is_empty() {
            return Err(Problem::NoDevice(self.models.iter().copied().collect()));
        }
        Ok(())
    }
}

fn failed(fault: Fault) -> Outcome {
    Outcome::Failed(fault.to_string())
}
