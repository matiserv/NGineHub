//! Dziennik działania programu: zdarzenia, błędy i rozmowy z urządzeniami.
//! Powstaje z niego raport, z którego da się poprawić błąd bez dopytywania
//! zgłaszającego. Format opisuje `docs/diagnostics.md`.
//!
//! Dziennik zostaje w pamięci procesu. Na dysk trafia dopiero w raporcie, który
//! tworzy użytkownik, albo w opisie awarii. Niczego nie wysyłamy.

use std::cell::Cell;
use std::collections::VecDeque;
use std::fmt::Display;
use std::io;
use std::ops::Range;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Mutex, MutexGuard, OnceLock};
use std::time::{Duration, Instant, SystemTime};

use serde::{Deserialize, Serialize};

mod crash;
mod line;
mod privacy;
pub mod replay;

#[cfg(windows)]
pub(crate) use crash::tolerating;
pub use crash::{Crash, crashes, log_panics};
pub use privacy::scrub;
pub(crate) use privacy::{known, lookalikes, merged, names, replace_word, spellings};

use crate::privacy::{Channel, Judge, Quiet, Reason, Report, Spot};

const EVENTS: usize = 300;
const LINKS: usize = 48;
/// Zapytania i odpowiedzi. Wystarcza na kilka pełnych odczytów ustawień.
const TALK: Limit = Limit {
    ops: 400,
    bytes: 24 << 10,
};
/// Klatki świateł i raporty, które urządzenie wysyła samo. Jest ich dużo i są
/// do siebie podobne, więc nie mogą wypychać rozmów.
const STREAM: Limit = Limit {
    ops: 24,
    bytes: 8 << 10,
};
/// Tyle po zapytaniu odczyt uznajemy za odpowiedź.
const REPLY: Duration = Duration::from_secs(2);
/// Dokładność czasu klatek w raporcie.
pub(crate) const BLUR: Moment = 1_000_000;
/// Dłuższa przerwa między klatkami to postój, a nie tempo.
const STILL: u64 = 1_000_000;

struct Limit {
    ops: usize,
    bytes: usize,
}

/// Mikrosekundy od 1970 roku. Wspólne dla huba i silników, więc ich dzienniki
/// można ułożyć na jednej osi.
pub type Moment = u64;

pub fn now() -> Moment {
    SystemTime::UNIX_EPOCH
        .elapsed()
        .map_or(0, |time| time.as_micros() as u64)
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Event {
    /// Ostatnie wystąpienie.
    pub at: Moment,
    pub area: String,
    pub text: String,
    pub is_error: bool,
    pub repeats: u32,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum Kind {
    Write,
    SetFeature,
    GetFeature,
    Read,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum Outcome {
    Done,
    /// Urządzenie nie odpowiedziało w podanym czasie.
    Silent,
    Failed(String),
}

/// Jeden raport HID. Pierwszy bajt to numer raportu, tak jak w `hidapi`.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Op {
    pub at: Moment,
    /// Mikrosekundy.
    pub took: u32,
    pub kind: Kind,
    /// Bez zer na końcu. Pełną długość podaje `length`.
    #[serde(with = "line::hex")]
    pub data: Vec<u8>,
    /// Miejsca bajtów usuniętych z `data`, bo były prywatne.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub masked: Vec<Range<usize>>,
    pub length: u32,
    /// Tylu dalszych bajtów nie zapisaliśmy.
    #[serde(default)]
    pub hidden: u32,
    /// Dlaczego części bajtów nie ma.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub reason: Option<Reason>,
    pub outcome: Outcome,
    pub repeats: u32,
}

/// Kolekcja HID, z którą rozmawiał program.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Place {
    pub vid: u16,
    pub pid: u16,
    pub interface: i32,
    pub usage_page: u16,
    pub usage: u16,
    /// Klucz egzemplarza z `adapters`. W raporcie zastępuje go kolejny numer.
    pub instance: String,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Stats {
    pub opened: u32,
    pub sent: u64,
    /// Bez raportów z `Link::quiet`.
    pub received: u64,
    /// Zapytania bez odpowiedzi.
    pub silent: u64,
    pub failed: u64,
    /// Najdłuższa operacja wysłania w mikrosekundach.
    pub slowest: u32,
    pub frames: u64,
    /// Czas wysyłania wszystkich klatek i najdłuższej z nich.
    pub frames_took: u64,
    pub slowest_frame: u32,
    /// Czas, w którym klatki szły jedna za drugą, bez postojów.
    pub frames_span: u64,
    /// Tylko odstępy zaliczone do frames_span, bez pierwszej klatki po pauzie.
    #[serde(default)]
    pub frame_gaps: u64,
}

impl Stats {
    /// Klatki na sekundę w czasie animacji.
    pub fn rate(&self) -> Option<f64> {
        (self.frames_span > 0 && self.frame_gaps > 0)
            .then(|| self.frame_gaps as f64 * 1e6 / self.frames_span as f64)
    }
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Link {
    pub place: Place,
    pub stats: Stats,
    pub talk: VecDeque<Op>,
    pub stream: VecDeque<Op>,
    /// Klawisze, ruch i wszystko, o co nikt nie pytał. Same liczniki.
    #[serde(default)]
    pub quiet: Vec<Quiet>,
}

/// Dziennik jednego procesu.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Snapshot {
    pub program: String,
    pub version: String,
    /// Sekundy od startu procesu.
    pub uptime: u64,
    pub events: VecDeque<Event>,
    pub links: Vec<Link>,
    /// Klucze urządzeń trzeba przed pokazaniem zamienić na numery.
    #[serde(default)]
    pub pace: Vec<crate::pacing::Stats>,
}

/// Po czym poznajemy, że pod znaną ścieżką jest nadal to samo. Linux oddaje
/// numer hidraw następnemu urządzeniu, a opis raportów mówi, co jest klawiszem.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub(crate) struct Identity {
    pub model: (u16, u16),
    /// Klucz egzemplarza z `adapters`.
    pub instance: Option<String>,
    pub serial: Option<String>,
    pub spot: Spot,
}

#[derive(Default)]
struct Entry {
    path: String,
    identity: Identity,
    /// Miejsce w `Recorder::devices`.
    device: usize,
    channel: Channel,
    asked: Option<Instant>,
    /// Ostatnie pytanie mogło być reakcją na klawisz.
    is_in_doubt: bool,
    /// Klatka, w której był ostatni zapis, i czas, jaki dotąd zajęła.
    frame: u64,
    frame_took: u32,
    frame_at: Moment,
    /// Chwile ostatnich rozmów, które mogły być reakcją na klawisz.
    reactive: Vec<Moment>,
    link: Link,
}

/// Odpowiedź bywa w innej kolekcji niż pytanie, więc ocenia je razem.
struct Device {
    model: (u16, u16),
    /// `None`, gdy nie wiadomo, które kolekcje są jednym urządzeniem.
    instance: Option<String>,
    judge: Judge,
}

#[derive(Default)]
struct Recorder {
    events: VecDeque<Event>,
    links: Vec<Entry>,
    devices: Vec<Device>,
}

static RECORDER: Mutex<Recorder> = Mutex::new(Recorder {
    events: VecDeque::new(),
    links: Vec::new(),
    devices: Vec::new(),
});

fn recorder() -> MutexGuard<'static, Recorder> {
    RECORDER.lock().unwrap_or_else(|error| error.into_inner())
}

fn started() -> Instant {
    static STARTED: OnceLock<Instant> = OnceLock::new();
    *STARTED.get_or_init(Instant::now)
}

/// Zwykłe zdarzenie, np. zakończony zapis ustawień. Tekst po angielsku, bo
/// czyta go osoba poprawiająca program. Bez nazw plików i treści użytkownika.
pub fn note(area: &str, text: impl Display) {
    recorder().event(area, &text.to_string(), false, now());
}

/// Błąd, którego użytkownik nie widzi albo widzi tylko jego skrót.
pub fn error(area: &str, text: impl Display) {
    let text = text.to_string();
    eprintln!("{area}: {text}");
    recorder().event(area, &text, true, now());
}

/// Urządzenie w dzienniku. `None`, gdy lista jest pełna.
pub(crate) type LinkId = Option<usize>;

thread_local! {
    static FRAME: Cell<u64> = const { Cell::new(0) };
}

/// Do końca życia tej wartości zapisy z bieżącego wątku to jedna klatka świateł.
#[must_use]
pub struct Streaming(u64);

/// Zakładaj wokół wysłania jednej klatki, a nie całej pętli: z niej liczymy
/// tempo i czas klatki.
pub fn streaming() -> Streaming {
    static NEXT: AtomicU64 = AtomicU64::new(1);
    let number = NEXT.fetch_add(1, Ordering::Relaxed);
    Streaming(FRAME.replace(number))
}

impl Drop for Streaming {
    fn drop(&mut self) {
        FRAME.set(self.0);
    }
}

pub(crate) fn find(path: &str, identity: &Identity) -> LinkId {
    recorder().find(path, identity)
}

/// Nowa kolekcja albo ta sama, gdy inny wątek zdążył ją dopisać.
pub(crate) fn add(path: &str, identity: Identity, place: Place, serial: Option<&str>) -> LinkId {
    recorder().add(path, identity, place, serial)
}

pub(crate) fn opened(link: LinkId, problem: Option<&dyn Display>) {
    let mut recorder = recorder();
    let Some(entry) = link.and_then(|link| recorder.links.get_mut(link)) else {
        return;
    };
    entry.link.stats.opened += 1;
    entry.asked = None;
    if let Some(problem) = problem {
        entry.link.stats.failed += 1;
        let Place { vid, pid, .. } = entry.link.place;
        let text = format!("{vid:04X}:{pid:04X} cannot be opened: {problem}");
        recorder.event("hid", &text, true, now());
    }
}

pub(crate) fn record(link: LinkId, kind: Kind, data: &[u8], outcome: Outcome, since: Instant) {
    write(link, kind, data, outcome, since, false);
}

/// Stan kolekcji pobrany przez GET_REPORT(Input). Może być w nim każdy klawisz.
#[cfg(windows)]
pub(crate) fn polled(link: LinkId, data: &[u8], outcome: Outcome, since: Instant) {
    write(link, Kind::Read, data, outcome, since, true);
}

fn write(link: LinkId, kind: Kind, data: &[u8], outcome: Outcome, since: Instant, is_polled: bool) {
    let took = since.elapsed().as_micros() as u32;
    let turn = Turn {
        end: now(),
        took,
        frame: FRAME.get(),
        is_polled,
    };
    recorder().record(link, kind, data, outcome, turn);
}

/// Kiedy i jak odbyła się operacja.
#[derive(Clone, Copy, Default)]
struct Turn {
    end: Moment,
    took: u32,
    /// Zero poza klatką świateł.
    frame: u64,
    is_polled: bool,
}

impl Recorder {
    fn find(&self, path: &str, identity: &Identity) -> LinkId {
        let mut links = self.links.iter();
        links.position(|entry| entry.path == path && entry.identity == *identity)
    }

    fn add(
        &mut self,
        path: &str,
        identity: Identity,
        place: Place,
        serial: Option<&str>,
    ) -> LinkId {
        if let Some(known) = self.find(path, &identity) {
            return Some(known);
        }
        if self.links.len() == LINKS {
            return None;
        }
        let (model, instance) = (identity.model, &identity.instance);
        let same = self.devices.iter().position(|device| {
            instance.is_some() && (device.model, &device.instance) == (model, instance)
        });
        let device = same.unwrap_or_else(|| {
            self.devices.push(Device {
                model,
                instance: instance.clone(),
                judge: Judge::new(model, []),
            });
            self.devices.len() - 1
        });
        let judge = &mut self.devices[device].judge;
        let serials = identity.serial.as_deref().into_iter().chain(serial);
        serials.for_each(|serial| judge.hide(serial));
        self.links.push(Entry {
            path: path.to_owned(),
            device,
            channel: judge.channel(identity.spot.clone()),
            identity,
            link: Link {
                place,
                ..Link::default()
            },
            ..Entry::default()
        });
        Some(self.links.len() - 1)
    }

    fn record(&mut self, link: LinkId, kind: Kind, data: &[u8], outcome: Outcome, turn: Turn) {
        let Some(entry) = link.and_then(|link| self.links.get_mut(link)) else {
            return;
        };
        let device = entry.device;
        let judge = &mut self.devices[device].judge;
        let Some(since) = entry.record(judge, kind, data, outcome, turn) else {
            return;
        };
        // Reakcja na klawisz idzie zwykle inną kolekcją niż on sam.
        for entry in self.links.iter_mut().filter(|entry| entry.device == device) {
            let reactive = std::mem::take(&mut entry.reactive);
            let is_early = |op: &Op| op.at >= since && reactive.contains(&op.at);
            entry.link.talk.retain(|op| !is_early(op));
            // Chwila klatki jest zaokrąglona w dół.
            entry.link.stream.retain(|op| op.at + BLUR <= since);
        }
    }

    fn event(&mut self, area: &str, text: &str, is_error: bool, at: Moment) {
        let text = privacy::scrub(text);
        if let Some(last) = self.events.back_mut()
            && last.area == area
            && last.text == text
            && last.is_error == is_error
        {
            last.at = at;
            last.repeats += 1;
            return;
        }
        if self.events.len() == EVENTS {
            self.events.pop_front();
        }
        self.events.push_back(Event {
            at,
            area: area.to_owned(),
            text,
            is_error,
            repeats: 1,
        });
    }
}

impl Entry {
    /// Zwraca chwilę, od której dziennik urządzenia nie może mieć wierszy, bo
    /// mogły być reakcją na klawisz.
    fn record(
        &mut self,
        judge: &mut Judge,
        kind: Kind,
        data: &[u8],
        mut outcome: Outcome,
        turn: Turn,
    ) -> Option<Moment> {
        let Turn {
            end, took, frame, ..
        } = turn;
        let stats = &mut self.link.stats;
        let outgoing = matches!(kind, Kind::Write | Kind::SetFeature);
        let answers = self.asked.is_some_and(|at| at.elapsed() < REPLY);
        if outcome == Outcome::Silent && !answers {
            // Nasłuch bez pytania. Cisza jest wtedy zwykłym stanem.
            return None;
        }
        if outgoing {
            stats.slowest = stats.slowest.max(took);
            self.asked = Some(Instant::now());
        }
        if frame != 0 {
            if self.frame != frame {
                self.frame = frame;
                self.frame_took = 0;
                stats.frames += 1;
                let gap = end.saturating_sub(self.frame_at);
                if stats.frames > 1 && gap < STILL {
                    stats.frames_span += gap;
                    stats.frame_gaps += 1;
                }
                self.frame_at = end;
            }
            self.frame_took += took;
            stats.frames_took += u64::from(took);
            stats.slowest_frame = stats.slowest_frame.max(self.frame_took);
        }
        if let Outcome::Failed(text) = &mut outcome {
            *text = privacy::scrub(text);
        }
        let at = end.saturating_sub(u64::from(took));
        let has_content = outgoing || outcome == Outcome::Done;
        let is_failed = matches!(outcome, Outcome::Failed(_));
        let mut op = Op::blank(at, took, kind, data.len(), outcome);
        let may_react;
        if has_content {
            let verdict = judge.judge(
                &self.channel,
                &Report {
                    at,
                    kind,
                    data,
                    length: data.len(),
                    is_live: frame != 0,
                    is_polled: turn.is_polled,
                },
            );
            may_react = verdict.may_react();
            if outgoing {
                self.is_in_doubt = may_react;
            }
            match verdict.line(op) {
                Some(line) => op = line,
                None => {
                    // Nawet chwila takiego raportu mówi, że ktoś coś nacisnął.
                    Quiet::add(&mut self.link.quiet, &verdict);
                    if outgoing {
                        // Brak odpowiedzi miałby własny wiersz z chwilą.
                        self.asked = None;
                        stats.failed += u64::from(is_failed);
                    }
                    if verdict.is_retracting() {
                        let is_reply = |op: &Op| {
                            op.kind == Kind::Read && op.reason == Some(Reason::Unrecognised)
                        };
                        self.link.talk.retain(|op| !is_reply(op));
                    }
                    return verdict.recalls();
                }
            }
        } else {
            // Nieudany odczyt ma tu najwyżej numer raportu, o który pytaliśmy.
            op.data = data[..used(data)].to_vec();
            // Cisza po pytaniu mówi, kiedy ono było.
            may_react = answers && self.is_in_doubt;
            if may_react && let Some(verdict) = judge.unanswered(at) {
                Quiet::add(&mut self.link.quiet, &verdict);
                stats.failed += u64::from(is_failed);
                stats.silent += u64::from(!is_failed);
                return None;
            }
        }
        let ops = [&self.link.talk, &self.link.stream];
        match &op.outcome {
            // Pytanie powtarzane do skutku to jeden błąd.
            Outcome::Failed(_) if ops.iter().any(|ops| repeats(ops, kind, &op.outcome)) => {}
            Outcome::Failed(_) => stats.failed += 1,
            Outcome::Silent => stats.silent += 1,
            Outcome::Done if outgoing => stats.sent += 1,
            Outcome::Done => stats.received += 1,
        }
        let is_frame = frame != 0 || (kind == Kind::Read && op.reason == Some(Reason::Lights));
        if is_frame {
            // Efekt reagujący na klawisze wysyła klatkę po każdym naciśnięciu.
            op.at -= op.at % BLUR;
            push(&mut self.link.stream, op, &STREAM);
        } else {
            if may_react {
                self.reactive
                    .retain(|old| at.saturating_sub(*old) <= 2 * BLUR);
                self.reactive.push(at);
            }
            push(&mut self.link.talk, op, &TALK);
        }
        None
    }
}

/// Długość bez zer na końcu.
pub(crate) fn used(data: &[u8]) -> usize {
    let last = data.iter().rposition(|&byte| byte != 0);
    last.map_or(0, |at| at + 1)
}

/// Ta sama cisza albo ten sam błąd odczytu co przed chwilą.
fn repeats(ops: &VecDeque<Op>, kind: Kind, outcome: &Outcome) -> bool {
    kind == Kind::Read
        && *outcome != Outcome::Done
        && ops
            .back()
            .is_some_and(|last| last.kind == kind && last.outcome == *outcome)
}

fn push(ops: &mut VecDeque<Op>, op: Op, limit: &Limit) {
    // Czekanie na odpowiedź bywa podzielone na wiele krótkich odczytów.
    if repeats(ops, op.kind, &op.outcome)
        && let Some(last) = ops.back_mut()
    {
        last.repeats += 1;
        last.took = last.took.saturating_add(op.took);
        return;
    }
    ops.push_back(op);
    let mut bytes: usize = ops.iter().map(|op| op.data.len()).sum();
    while ops.len() > limit.ops || (bytes > limit.bytes && ops.len() > 1) {
        bytes -= ops.pop_front().map_or(0, |op| op.data.len());
    }
}

/// Kopia dziennika tego procesu.
pub fn snapshot(program: &str) -> Snapshot {
    // Osobno, żeby nie trzymać naraz dziennika i pomiarów.
    let pace = crate::pacing::stats();
    Snapshot {
        pace,
        ..recorder().snapshot(program)
    }
}

impl Recorder {
    fn snapshot(&self, program: &str) -> Snapshot {
        Snapshot {
            program: program.to_owned(),
            version: env!("CARGO_PKG_VERSION").to_owned(),
            uptime: started().elapsed().as_secs(),
            events: self.events.clone(),
            links: self.links.iter().map(|entry| entry.link.clone()).collect(),
            pace: Vec::new(),
        }
    }
}

impl Recorder {
    fn clear(&mut self) {
        self.events.clear();
        for device in &mut self.devices {
            device.judge.clear_history();
        }
        for entry in &mut self.links {
            entry.frame = 0;
            entry.frame_at = 0;
            entry.frame_took = 0;
            entry.asked = None;
            entry.is_in_doubt = false;
            entry.reactive.clear();
            let place = std::mem::take(&mut entry.link.place);
            entry.link = Link {
                place,
                ..Link::default()
            };
        }
    }
}

/// Zapomina zdarzenia i rozmowy. Otwarte uchwyty zapisują dalej.
pub fn clear() {
    recorder().clear();
}

fn pipe(program: &str) -> String {
    format!("ngine-trace-{program}")
}

/// Udostępnia dziennik hubowi. Wołane raz na początku procesu: `nginehub`,
/// `logingine`, `steelngine` albo `audiongine`. Wątek śpi, dopóki nikt nie pyta.
pub fn serve(program: &'static str) {
    started();
    let Ok(server) = crate::ipc::Server::bind_to(&pipe(program)) else {
        // Drugi egzemplarz zaraz się zamknie, a pyta się tego pierwszego.
        return;
    };
    let _ = std::thread::Builder::new()
        .name("trace".into())
        .spawn(move || {
            while let Ok((sender, _receiver)) = server.accept() {
                let end = Instant::now() + PATIENCE;
                // Rozłączenie lub bezczynność klienta kończy tylko tę odpowiedź.
                if let Err(error) = snapshot(program).reply(sender, end) {
                    self::error(
                        "IPC",
                        format_args!("Snapshot transfer failed ({})", error.kind()),
                    );
                }
            }
        });
}

/// Dziennik innego działającego programu. `NotFound`, gdy nie działa,
/// i `TimedOut`, gdy nie odpowiada.
pub fn ask(program: &str) -> io::Result<Snapshot> {
    crate::ipc::request_until(&pipe(program), Instant::now() + PATIENCE)
}

const PATIENCE: Duration = Duration::from_secs(3);

impl Snapshot {
    fn reply(mut self, sender: crate::ipc::Sender, end: Instant) -> io::Result<()> {
        let mut omitted = 0;
        loop {
            if Instant::now() >= end {
                return Err(io::ErrorKind::TimedOut.into());
            }
            match crate::ipc::encode(&self) {
                Ok(line) => return sender.reply_until(&line, end),
                Err(e) if e.kind() == io::ErrorKind::InvalidData => {}
                Err(e) => return Err(e),
            }
            // Zostaw ostatnie operacje każdego kanału i pełne liczniki.
            // Limit dotyczy kopii wysyłanej przez IPC, nie samego dziennika.
            let before = omitted;
            for link in &mut self.links {
                for queue in [&mut link.talk, &mut link.stream] {
                    let remove = queue.len() / 2;
                    omitted += remove;
                    queue.drain(..remove);
                }
            }
            if omitted == before {
                return Err(io::ErrorKind::InvalidData.into());
            }
            if before != 0 {
                self.events.pop_back();
            }
            self.events.push_back(Event {
                at: now(),
                area: "IPC".into(),
                text: format!("Snapshot size limit. Omitted {omitted} older HID entries."),
                is_error: false,
                repeats: 1,
            });
        }
    }
}

#[cfg(test)]
pub(crate) mod tests;

#[test]
fn a_large_snapshot_crosses_processes_with_a_loss_count() {
    const CHILD: &str = "NGINE_TEST_TRACE_LARGE";
    if let Ok(name) = std::env::var(CHILD) {
        let snapshot: Snapshot =
            crate::ipc::request_until(&name, Instant::now() + Duration::from_secs(12)).unwrap();
        assert_eq!(snapshot.links.len(), 48);
        let mut removed = 0;
        for link in &snapshot.links {
            assert_eq!(link.talk.back().unwrap().at, 399);
            assert_eq!(link.stream.back().unwrap().at, 23);
            removed += 424 - link.talk.len() - link.stream.len();
        }
        assert!(removed > 0);
        assert!(
            snapshot
                .events
                .back()
                .unwrap()
                .text
                .contains(&format!(" {removed} older"))
        );
        return;
    }
    let op = |at| Op {
        at,
        took: 42,
        kind: Kind::Write,
        data: vec![1; 60],
        masked: vec![],
        length: 60,
        hidden: 0,
        reason: None,
        outcome: Outcome::Done,
        repeats: 1,
    };
    let link = Link {
        talk: (0..400).map(op).collect(),
        stream: (0..24).map(op).collect(),
        ..Default::default()
    };
    let snapshot = Snapshot {
        links: vec![link; 48],
        ..Default::default()
    };
    assert!(serde_json::to_vec(&snapshot).unwrap().len() > crate::ipc::MAX_LINE);
    let name = format!("ngine-large-{}", std::process::id());
    let server = crate::ipc::Server::bind_to(&name).unwrap();
    let mut child = std::process::Command::new(std::env::current_exe().unwrap())
        .args([
            "--exact",
            "trace::a_large_snapshot_crosses_processes_with_a_loss_count",
        ])
        .env(CHILD, &name)
        .spawn()
        .unwrap();
    let (sender, _receiver) = server
        .accept_until(Instant::now() + Duration::from_secs(8))
        .unwrap();
    let reply = snapshot.reply(sender, Instant::now() + Duration::from_secs(10));
    assert!(child.wait().unwrap().success());
    reply.unwrap();
}
