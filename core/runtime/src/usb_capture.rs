//! Podsłuch rozmowy jednego urządzenia USB z programem producenta, na żywo
//! i bez Wiresharka. Wynikiem jest zwykły strumień pcap dla tego samego
//! parsera, który czyta gotowe nagrania. Rodzaj pakietów (249 albo 220) podaje
//! nagłówek strumienia.
//!
//! Tylko słuchamy: sterownika nie instalujemy ani nie ustawiamy, a do
//! urządzenia nic nie wysyłamy. Surowe dane zostają w pamięci. Poza czasem
//! nagrywania nie ma tu żadnego wątku, procesu ani potoku.
//!
//! `Capture` można używać w wątku okna. Pozostałe wywołania mogą potrwać, więc
//! należą do wątku roboczego.
//!
//! Moduł systemu (`win`, `linux`) dostarcza:
//! - `availability() -> Availability` i `WEBSITE: Option<&str>`,
//! - `find(&str) -> Option<Place>` oraz własny typ `Seat` w polu `Place`,
//! - `Watch::new(&Place) -> Option<Watch>` i `is_here(&self) -> bool`,
//! - `describe(&mut Place)`, gdy `find` nie zna jeszcze opisów raportów,
//! - `writer(&Place, bus) -> io::Result<impl Writer>`,
//! - `prompt() -> Prompt` i `advice(Option<&Place>) -> Option<String>`.
//!
//! Limity, liczniki, kolejka, wybór pakietów po adresie, zatrzymanie
//! i reakcja na odłączenie są wspólne i nie zależą od systemu.

use std::io;
use std::sync::atomic::{AtomicBool, AtomicU8, AtomicU64, Ordering};
use std::sync::{Arc, OnceLock};
use std::time::{Duration, Instant};

use crate::trace;
/// Zegar znaczników czynności. Ten sam zegar systemowy stempluje pakiety.
pub use crate::trace::{Moment, now};

#[cfg(target_os = "linux")]
mod linux;
mod pcap;
mod queue;
mod sieve;
#[cfg(test)]
mod tests;
#[cfg(windows)]
mod win;

#[cfg(target_os = "linux")]
use linux as system;
use queue::Queue;
pub use queue::Stream;
use sieve::{Piece, Sieve};
#[cfg(windows)]
use win as system;

const CHUNK: usize = 64 << 10;
/// Co tyle najrzadziej sprawdzamy polecenia, limity i obecność urządzenia.
const TICK: Duration = Duration::from_millis(100);
/// Tyle zbieramy jedną porcję, żeby nie sprawdzać adresu przy każdym pakiecie.
const GATHER: Duration = Duration::from_millis(10);
/// Pakiety ostatniej czynności są jeszcze w drodze, gdy użytkownik kończy.
const TAIL: Duration = Duration::from_millis(300);
/// Dłużej nie czekamy na zgodę. Windows sam zamyka to pytanie po dwóch minutach.
const PATIENCE: Duration = Duration::from_secs(180);

/// Czy ten komputer potrafi nagrywać.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Availability {
    Ready,
    /// Brakuje sterownika albo modułu przechwytywania.
    Missing,
    /// Zainstalowany, ale jeszcze nie działa.
    Inactive,
    /// Nie zainstalowano pomocnika, który dostaje uprawnienia zamiast nas.
    HelperMissing,
    /// Działa, ale to konto nie może dostać potrzebnych uprawnień albo system
    /// nie ma jak o nie zapytać.
    NotPermitted,
    /// Program przechwytujący może podmienić każdy, więc nie prosimy dla niego
    /// o uprawnienia.
    Untrusted,
    /// Tutaj się nie da, np. w piaskownicy bez dostępu do USB.
    Unavailable,
}

/// Co okno może zaproponować. Niczego nie robimy za użytkownika.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Offer {
    Record,
    /// Oficjalna strona, z której użytkownik sam instaluje składnik.
    Website(&'static str),
    /// Ponowne uruchomienie komputera.
    Restart,
    /// Zostaje import gotowego nagrania.
    Import,
}

impl Availability {
    pub fn offer(self) -> Offer {
        match (self, system::WEBSITE) {
            (Self::Ready, _) => Offer::Record,
            (Self::Inactive, _) => Offer::Restart,
            (Self::Missing | Self::Untrusted, Some(website)) => Offer::Website(website),
            _ => Offer::Import,
        }
    }
}

/// Tylko odczyt stanu systemu, bez uruchamiania czegokolwiek i bez pytania
/// użytkownika.
pub fn availability() -> Availability {
    availability_for(None)
}

/// Dostęp do usbmon jest osobny dla każdej magistrali.
pub fn availability_for(place: Option<&Place>) -> Availability {
    #[cfg(target_os = "linux")]
    {
        system::availability(place.and_then(|place| place.bus))
    }
    #[cfg(windows)]
    {
        let _ = place;
        system::availability()
    }
}

/// O co zapyta system po naciśnięciu nagrywania. Okno mówi to wcześniej.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Prompt {
    None,
    /// Zgoda albo hasło administratora.
    Permission,
    /// Jak wyżej, a na czas nagrywania system doładuje swój moduł.
    PermissionAndModule,
}

pub fn prompt() -> Prompt {
    prompt_for(None)
}

pub fn prompt_for(place: Option<&Place>) -> Prompt {
    #[cfg(target_os = "linux")]
    {
        system::prompt(place.and_then(|place| place.bus))
    }
    #[cfg(windows)]
    {
        let _ = place;
        system::prompt()
    }
}

/// Polecenie do skopiowania do terminala, które usuwa obecną przeszkodę. Sami
/// go nie uruchamiamy. `None`, gdy takiego nie ma.
pub fn advice(place: Option<&Place>) -> Option<String> {
    system::advice(place)
}

/// Interfejs USB według systemu. Klasa 3 to HID, 1 dźwięk, 255 producent.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub struct Interface {
    pub number: u8,
    pub class: u8,
    pub subclass: u8,
    pub protocol: u8,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Endpoint {
    pub interface: u8,
    /// Najstarszy bit oznacza kierunek do komputera.
    pub address: u8,
    /// 0 sterujący, 1 izochroniczny, 2 zbiorczy, 3 przerwaniowy, jak w opisie
    /// USB.
    pub transfer: u8,
}

/// To, co system wie o urządzeniu bez pytania go. Puste pole oznacza, że nie
/// wie.
#[derive(Clone, Debug, Default)]
pub struct Details {
    pub revision: Option<u16>,
    /// Droga przez huby, np. `1-3.2`.
    pub topology: String,
    /// Tylko te, o których wiadomo, do którego interfejsu należą.
    pub endpoints: Vec<Endpoint>,
    /// Numer interfejsu i jego opis raportów HID. W Windows dopiero po
    /// `describe`. Interfejsu, którego opis nie jest pewny, tu nie ma.
    pub report_descriptors: Vec<(u8, Vec<u8>)>,
    /// Urządzenia, które obsługuje odbiornik bezprzewodowy.
    pub behind: Vec<String>,
}

/// Miejsce urządzenia na magistrali. Po ponownym podłączeniu traci ważność.
#[derive(Clone, Debug)]
pub struct Place {
    /// Klucz egzemplarza z `adapters`.
    pub instance: String,
    pub vid: u16,
    pub pid: u16,
    /// Numer magistrali zapisywany w pakietach. `None`, gdy przechwytywanie nie
    /// działa albo nie obejmuje tego kontrolera.
    pub bus: Option<u16>,
    pub address: u16,
    pub interfaces: Vec<Interface>,
    pub details: Details,
    seat: system::Seat,
}

/// Szuka podłączonego urządzenia USB, także nieznanego programowi. Pyta tylko
/// system, nigdy samo urządzenie.
pub fn find(instance: &str) -> Option<Place> {
    system::find(instance)
}

/// Uzupełnia opisy raportów HID. Wołaj raz, po `find`, a przed oddaniem
/// urządzenia i `start`: Windows otwiera przy tym kolekcje, więc urządzenie
/// może dostać pytanie o swoją nazwę. Nagrywanie o nic już nie pyta.
///
/// Bez tego kroku nagranie powstanie, ale parser ukryje odpowiedzi urządzenia.
pub fn describe(place: &mut Place) {
    #[cfg(windows)]
    system::describe(place);
    // Linux ma opisy w sysfs i `find` już je wczytało.
    #[cfg(not(windows))]
    let _ = place;
}

#[derive(Clone, Copy, Debug)]
pub struct Limits {
    pub time: Duration,
    /// Dane przekazane do parsera, a nie zajęta pamięć.
    pub bytes: u64,
    /// Najwięcej pamięci na dane, których parser jeszcze nie odebrał.
    pub queue: usize,
}

impl Default for Limits {
    fn default() -> Self {
        Self {
            time: Duration::from_secs(600),
            bytes: 256 << 20,
            queue: 4 << 20,
        }
    }
}

/// Dlaczego nagrywanie się nie zaczęło. Użytkownik o nic nie został zapytany.
#[derive(Debug)]
pub enum Error {
    Unavailable(Availability),
    /// Urządzenie odłączono albo dostało nowy adres. Trzeba wywołać `find`.
    Moved,
    /// Przechwytywanie nie obejmuje tego kontrolera. Zwykle pomaga ponowne
    /// uruchomienie komputera.
    NotCovered,
    /// Trwa inne nagranie.
    Busy,
    System(io::Error),
}

impl From<io::Error> for Error {
    fn from(error: io::Error) -> Self {
        Self::System(error)
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Finish {
    /// Zatrzymane przez użytkownika.
    Stopped,
    /// Odrzucone. Strumień kończy się bez reszty danych.
    Cancelled,
    TimeLimit,
    SizeLimit,
    /// Urządzenie odłączono albo dostało nowy adres. Nigdy nie idziemy za
    /// nowym adresem sami.
    Unplugged,
    /// Brak zgody na uprawnienia administratora.
    Refused,
    /// Nikt nie odpowiedział na pytanie o zgodę.
    NoAnswer,
    /// System nie miał jak pokazać pytania o zgodę.
    NoPrompt,
    /// Zgoda była, ale system nie zaczął przechwytywać. Najczęściej ten sam
    /// kontroler nagrywa już inny program.
    Driver,
    /// Program przechwytujący zakończył się sam. Wcześniejsze dane są dobre.
    Interrupted,
    /// Przyszło coś, co nie jest nagraniem. Wcześniejsze dane są dobre.
    Damaged,
    /// Zamiast programu przechwytującego zgłosił się obcy. Nic od niego nie
    /// przyjęto.
    Stranger,
}

impl Finish {
    /// Czy zebrane dane nadają się do raportu.
    pub fn is_usable(self) -> bool {
        matches!(
            self,
            Self::Stopped
                | Self::TimeLimit
                | Self::SizeLimit
                | Self::Unplugged
                | Self::Interrupted
                | Self::Damaged
        )
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Phase {
    /// System pyta o zgodę albo przechwytywanie się uruchamia.
    Waiting,
    Recording,
    Finished(Finish),
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Progress {
    pub phase: Phase,
    /// Początek nagrywania na zegarze pakietów.
    pub since: Option<Moment>,
    pub elapsed: Duration,
    /// Pakiety i bajty przekazane do parsera.
    pub packets: u64,
    pub bytes: u64,
    /// Pakiety, na które zabrakło miejsca, bo parser nie nadążał.
    pub dropped: u64,
    /// Pakiety zgubione przez system. `None`, gdy system ich nie liczy, więc
    /// nie wiadomo, czy czegoś brakuje.
    pub lost: Option<u64>,
    /// Pakiety dźwięku lub obrazu. Liczymy je, ale nie zatrzymujemy treści.
    pub sound: u64,
}

const STOP: u8 = 1;
const CANCEL: u8 = 2;

struct Shared {
    queue: Queue,
    /// Cofnąć polecenia nie można, a anulowanie wygrywa z zatrzymaniem.
    wish: AtomicU8,
    started: OnceLock<(Instant, Moment)>,
    ended: OnceLock<(Finish, Duration)>,
    packets: AtomicU64,
    bytes: AtomicU64,
    dropped: AtomicU64,
    /// `UNKNOWN`, dopóki system nie poda liczby.
    lost: AtomicU64,
    sound: AtomicU64,
}

const UNKNOWN: u64 = u64::MAX;

impl Shared {
    fn new(limit: usize) -> Self {
        Self {
            queue: Queue::new(limit),
            wish: AtomicU8::new(0),
            started: OnceLock::new(),
            ended: OnceLock::new(),
            packets: AtomicU64::new(0),
            bytes: AtomicU64::new(0),
            dropped: AtomicU64::new(0),
            lost: AtomicU64::new(UNKNOWN),
            sound: AtomicU64::new(0),
        }
    }

    fn is_cancelled(&self) -> bool {
        self.wish.load(Ordering::Relaxed) == CANCEL
    }

    fn elapsed(&self) -> Duration {
        self.started
            .get()
            .map_or(Duration::ZERO, |(at, _)| at.elapsed())
    }

    fn progress(&self) -> Progress {
        let ended = self.ended.get().copied();
        let count = |counter: &AtomicU64| counter.load(Ordering::Relaxed);
        Progress {
            phase: match (ended, self.started.get()) {
                (Some((finish, _)), _) => Phase::Finished(finish),
                (None, Some(_)) => Phase::Recording,
                (None, None) => Phase::Waiting,
            },
            since: self.started.get().map(|(_, moment)| *moment),
            elapsed: ended.map_or_else(|| self.elapsed(), |(_, elapsed)| elapsed),
            packets: count(&self.packets),
            bytes: count(&self.bytes),
            dropped: count(&self.dropped),
            lost: Some(count(&self.lost)).filter(|&lost| lost != UNKNOWN),
            sound: count(&self.sound),
        }
    }
}

/// Trwające nagrywanie. Tylko `wait_closed` czeka na zakończenie pracy i wymaga
/// wątku roboczego. Porzucenie trwającego nagrania bez `stop` anuluje je.
pub struct Capture(Arc<Shared>, Option<std::thread::JoinHandle<()>>);

impl Capture {
    /// Kończy nagranie. Strumień odda jeszcze zebrane dane, a potem koniec.
    pub fn stop(&self) {
        self.0.wish.fetch_max(STOP, Ordering::Relaxed);
    }

    /// Odrzuca nagranie razem z danymi, których parser jeszcze nie odebrał.
    pub fn cancel(&self) {
        self.0.wish.fetch_max(CANCEL, Ordering::Relaxed);
    }

    pub fn progress(&self) -> Progress {
        self.0.progress()
    }

    /// Po wyjściu parsera. Tylko dla wątku roboczego, nigdy w obsłudze okna.
    pub fn wait_closed(&mut self) {
        if let Some(worker) = self.1.take() {
            if self.0.ended.get().is_none() {
                self.cancel();
            }
            let _ = worker.join();
        }
    }
}

impl Drop for Capture {
    fn drop(&mut self) {
        // Po limicie albo odłączeniu parser może jeszcze odbierać resztę.
        if self.0.ended.get().is_none() {
            let wish = &self.0.wish;
            let _ = wish.compare_exchange(0, CANCEL, Ordering::Relaxed, Ordering::Relaxed);
        }
    }
}

/// Zaczyna nagrywanie. W tym miejscu system pyta użytkownika o uprawnienia
/// administratora dla samego programu przechwytującego.
pub fn start(place: &Place, limits: Limits) -> Result<(Capture, Stream), Error> {
    let turn = Turn::take().ok_or(Error::Busy)?;
    match availability_for(Some(place)) {
        Availability::Ready => {}
        other => return Err(Error::Unavailable(other)),
    }
    let mut current = find(&place.instance).ok_or(Error::Moved)?;
    let bus = current.bus.ok_or(Error::NotCovered)?;
    let is_same = (current.address, Some(bus)) == (place.address, place.bus)
        && current.details.revision == place.details.revision
        && current.interfaces == place.interfaces;
    if !is_same {
        return Err(Error::Moved);
    }
    // Opisy z `describe`. Teraz urządzenia nie wolno już o nie pytać.
    if current.details.report_descriptors.is_empty() {
        let known = &place.details.report_descriptors;
        current.details.report_descriptors.clone_from(known);
    }
    let watch = system::Watch::new(&current).ok_or(Error::Moved)?;
    let sieve = Sieve::new(bus, current.address);
    let writer = system::writer(&current, bus)?;
    let model = format!("{:04X}:{:04X}", current.vid, current.pid);
    trace::note("usb-capture", format_args!("{model} waiting"));
    let here = move || watch.is_here();
    Ok(launch(writer, sieve, here, limits, move |shared| {
        let end = shared.progress();
        let (packets, bytes) = (end.packets, end.bytes);
        let lost = end
            .lost
            .map_or_else(|| "unknown".to_owned(), |n| n.to_string());
        let text = format!(
            "{packets} packets, {bytes} bytes, {} dropped, {lost} system loss",
            end.dropped
        );
        trace::note(
            "usb-capture",
            format_args!("{model} {:?}: {text}", end.phase),
        );
        drop(turn);
    })?)
}

/// Jedno nagranie naraz, także zanim zniknie poprzedni proces.
struct Turn;

static TAKEN: AtomicBool = AtomicBool::new(false);

impl Turn {
    fn take() -> Option<Self> {
        TAKEN
            .compare_exchange(false, true, Ordering::Acquire, Ordering::Relaxed)
            .ok()
            .map(|_| Self)
    }
}

impl Drop for Turn {
    fn drop(&mut self) {
        TAKEN.store(false, Ordering::Release);
    }
}

#[derive(Debug, PartialEq, Eq)]
enum Got {
    Data(usize),
    /// Nic nie przyszło w podanym czasie.
    Idle,
    /// Druga strona skończyła i niczego więcej nie przyśle.
    End,
}

/// Źródło systemu. Porzucenie tej wartości kończy jego procesy i zamyka
/// uchwyty, więc nie może czekać bez końca. Wszystkie metody i porzucenie
/// dzieją się w jednym wątku nagrywania, więc proces można uruchomić dopiero
/// w pierwszym `read`.
trait Writer: Send + 'static {
    /// Kolejne bajty strumienia pcap, pocięte dowolnie. Nagłówek pliku ma
    /// przyjść od razu po rozpoczęciu przechwytywania, bo po nim poznajemy, że
    /// nagrywanie trwa. Wraca najpóźniej po czasie `wait`.
    fn read(&mut self, buffer: &mut [u8], wait: Duration) -> io::Result<Got>;
    /// Dlaczego skończył sam. `recording`, gdy zdążył podać nagłówek.
    fn excuse(&mut self, recording: bool) -> Finish;
    /// Ostatnia statystyka jest dostępna dopiero po zamknięciu pomocnika.
    fn shutdown(&mut self) -> io::Result<()> {
        Ok(())
    }
    /// Ile zdarzeń zgubił system od początku nagrania. `None`, gdy tego nie
    /// mówi.
    fn lost(&mut self) -> Option<u64> {
        None
    }
    /// Opisy urządzenia, zapisane jak pakiety z chwili `at`. Trafiają do
    /// strumienia raz, zaraz za nagłówkiem. Puste, gdy źródło podaje je samo.
    fn introduce(&mut self, _at: Moment) -> Vec<u8> {
        Vec::new()
    }
}

fn launch<W: Writer>(
    mut writer: W,
    sieve: Sieve,
    mut here: impl FnMut() -> bool + Send + 'static,
    limits: Limits,
    done: impl FnOnce(&Shared) + Send + 'static,
) -> io::Result<(Capture, Stream)> {
    let shared = Arc::new(Shared::new(limits.queue));
    let ending = Ending(shared.clone());
    let worker = std::thread::Builder::new()
        .name("usb-capture".into())
        .spawn(move || {
            let shared = ending.0.clone();
            let mut introduced = false;
            let finish = pump(
                &mut writer,
                sieve,
                &mut here,
                &shared,
                &limits,
                &mut introduced,
            );
            // Nic się nie działo, ale parser ma wiedzieć, czyje to nagranie.
            if let (false, Some((_, since))) = (introduced, shared.started.get()) {
                shared.queue.open().push(&writer.introduce(*since));
            }
            let elapsed = shared.elapsed();
            // Najpierw znikają procesy i uchwyty, a dopiero potem mówimy, że
            // to koniec. Następne nagranie może wtedy ruszyć od razu.
            let finish = match writer.shutdown() {
                Ok(()) => finish,
                Err(error) => {
                    trace::error("usb-capture", format!("shutdown: {error}"));
                    Finish::Driver
                }
            };
            if let Some(lost) = writer.lost() {
                shared.lost.store(lost, Ordering::Relaxed);
            }
            drop(writer);
            drop(here);
            let _ = shared.ended.set((finish, elapsed));
            done(&shared);
        })?;
    Ok((Capture(shared.clone(), Some(worker)), Stream(shared)))
}

/// Zamyka kolejkę również po błędzie programu. Inaczej parser czekałby wiecznie.
struct Ending(Arc<Shared>);

impl Drop for Ending {
    fn drop(&mut self) {
        let elapsed = self.0.elapsed();
        let (finish, _) = *self.0.ended.get_or_init(|| (Finish::Interrupted, elapsed));
        self.0.queue.close(finish == Finish::Cancelled);
    }
}

fn pump(
    writer: &mut impl Writer,
    mut sieve: Sieve,
    here: &mut impl FnMut() -> bool,
    shared: &Shared,
    limits: &Limits,
    introduced: &mut bool,
) -> Finish {
    let mut buffer = vec![0; CHUNK];
    let opened = Instant::now();
    let mut stopping = None;
    loop {
        let recording = shared.started.get().is_some();
        match shared.wish.load(Ordering::Relaxed) {
            CANCEL => return Finish::Cancelled,
            STOP if !recording => return Finish::Stopped,
            STOP if stopping.get_or_insert_with(Instant::now).elapsed() >= TAIL => {
                return Finish::Stopped;
            }
            _ if shared.queue.abandoned() => return Finish::Cancelled,
            _ => {}
        }
        let (filled, over) = gather(writer, &mut buffer);
        if let Some(lost) = writer.lost() {
            shared.lost.store(lost, Ordering::Relaxed);
        }
        // Adres zwolniony przez odłączone urządzenie może dostać inne, a filtr
        // systemu zna tylko adres. Dlatego porcja przechodzi dalej dopiero,
        // gdy po jej odebraniu pod adresem nadal jest to samo urządzenie.
        if !here() {
            return Finish::Unplugged;
        }
        let data = &buffer[..filled];
        if let Some(finish) = pass(writer, introduced, &mut sieve, data, shared, limits) {
            return finish;
        }
        let recording = shared.started.get().is_some();
        if over {
            return match stopping {
                Some(_) => Finish::Stopped,
                None => writer.excuse(recording),
            };
        }
        if recording && shared.elapsed() >= limits.time {
            return Finish::TimeLimit;
        }
        if !recording && opened.elapsed() >= PATIENCE {
            return Finish::NoAnswer;
        }
    }
}

/// Jedna porcja: wszystko, co przyszło krótko po pierwszych danych.
fn gather(writer: &mut impl Writer, buffer: &mut [u8]) -> (usize, bool) {
    let mut filled = 0;
    let mut until = Instant::now() + TICK;
    while filled < buffer.len() {
        let wait = until.saturating_duration_since(Instant::now());
        match writer.read(&mut buffer[filled..], wait) {
            Ok(Got::Data(length)) => {
                if filled == 0 {
                    until = Instant::now() + GATHER;
                }
                filled += length;
            }
            Ok(Got::Idle) => break,
            Ok(Got::End) => return (filled, true),
            Err(error) => {
                trace::error("usb-capture", format_args!("read failed: {error}"));
                return (filled, true);
            }
        }
        if wait.is_zero() {
            break;
        }
    }
    (filled, false)
}

fn pass(
    writer: &mut impl Writer,
    introduced: &mut bool,
    sieve: &mut Sieve,
    data: &[u8],
    shared: &Shared,
    limits: &Limits,
) -> Option<Finish> {
    if data.is_empty() {
        return None;
    }
    let mut gate = shared.queue.open();
    let mut bytes = shared.bytes.load(Ordering::Relaxed);
    let mut full = false;
    let result = sieve.push(data, &mut |piece| match piece {
        Piece::Header(header) => {
            gate.push(header);
            let _ = shared.started.set((Instant::now(), now()));
        }
        Piece::Sound => {
            shared.sound.fetch_add(1, Ordering::Relaxed);
        }
        Piece::Packet(packet) => {
            let length = packet.len() as u64;
            full |= bytes + length > limits.bytes;
            if full {
                return;
            }
            // Dopiero tu wiadomo, jaka chwila jest wcześniejsza od wszystkich
            // pakietów: pierwszy mógł powstać, zanim dotarł do nas nagłówek.
            if !*introduced {
                let since = shared.started.get().map(|(_, since)| *since);
                let at = since.into_iter().chain(pcap::moment(packet)).min();
                *introduced = gate.push(&writer.introduce(at.unwrap_or_default()));
            }
            if gate.push(packet) {
                bytes += length;
                shared.bytes.store(bytes, Ordering::Relaxed);
                shared.packets.fetch_add(1, Ordering::Relaxed);
            } else {
                shared.dropped.fetch_add(1, Ordering::Relaxed);
            }
        }
    });
    if result.is_err() {
        return Some(Finish::Damaged);
    }
    full.then_some(Finish::SizeLimit)
}
