//! Nagrywanie programu producenta na żywo, dla jednego raportu. Jeden wątek
//! oddaje urządzenie, nagrywa, czyści dane i zabiera urządzenie z powrotem.
//! Nic tu nie trafia na dysk ani do dziennika, a porzucenie `Session` kończy
//! nagranie razem z danymi. Surową kopię może zapisać tylko sam użytkownik.

use std::io::{self, Read};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};

use ngine_core::adapters;
use ngine_core::hid::lent::{self, Lent};
use ngine_core::usb_capture::{self as usb, Availability, Finish, Moment, Phase, Progress};
use ngine_core::usb_record::{self, Capture, Problem, Wanted};

use super::{
    Unit,
    raw::{Copier, RawCapture},
};

/// Tyle kroków może zaznaczyć zgłaszający.
const STEPS: usize = 50;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct Loss {
    pub finish: Finish,
    pub dropped: u64,
    pub lost: Option<u64>,
}

/// Co się teraz dzieje, po kolei.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Stage {
    /// Nasze programy kończą rozmowę z urządzeniem.
    Releasing,
    /// System pyta o zgodę albo uruchamia przechwytywanie.
    Asking,
    Recording,
    /// Urządzenie już wróciło, trwa czytanie reszty danych.
    Reading,
}

/// Dlaczego nagrania nie ma.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) enum Trouble {
    /// Któryś nasz program nie skończył na czas rozmowy z urządzeniem.
    StillInUse,
    Unavailable(Availability),
    /// Urządzenie odłączono.
    Gone,
    /// Przechwytywanie nie obejmuje tego portu USB.
    NotCovered,
    /// Trwa poprzednie nagranie.
    Another,
    Refused,
    NoAnswer,
    NoPrompt,
    /// Najczęściej ten sam port nagrywa już inny program.
    Driver,
    Stranger,
    System,
    /// Nagranie jest, ale nie ma w nim niczego przydatnego.
    Useless(Problem),
}

impl From<usb::Error> for Trouble {
    fn from(error: usb::Error) -> Self {
        match error {
            usb::Error::Unavailable(why) => Self::Unavailable(why),
            usb::Error::Moved => Self::Gone,
            usb::Error::NotCovered => Self::NotCovered,
            usb::Error::Busy => Self::Another,
            usb::Error::System(_) => Self::System,
        }
    }
}

/// Nagranie, o którym użytkownik jeszcze decyduje.
#[derive(Debug)]
pub(crate) struct Outcome {
    pub capture: Capture,
    pub finish: Finish,
    pub dropped: u64,
    pub lost: Option<u64>,
    /// Czynności użytkownika na zegarze pakietów.
    pub steps: Vec<(Moment, String)>,
}

/// Trwające nagrywanie w systemie.
trait Recorder: Send {
    fn wait_closed(&mut self);
    fn stop(&self);
    fn cancel(&self);
    fn progress(&self) -> Progress;
}

impl Recorder for usb::Capture {
    fn wait_closed(&mut self) {
        self.wait_closed();
    }
    fn stop(&self) {
        self.stop();
    }
    fn cancel(&self) {
        self.cancel();
    }
    fn progress(&self) -> Progress {
        self.progress()
    }
}

type Stream = Box<dyn Read>;

/// Kolejne kroki rozmowy z systemem. Osobno, żeby testy nie potrzebowały
/// sterownika ani urządzenia.
trait Device {
    /// Urządzenie wraca do nas, gdy ta wartość zniknie.
    type Loan;
    fn lend(&mut self) -> io::Result<Self::Loan>;
    fn start(&mut self) -> Result<(Box<dyn Recorder>, Stream), Trouble>;
    fn read(&mut self, stream: Stream) -> Result<Capture, Problem>;
}

struct Real {
    model: (u16, u16),
    place: usb::Place,
    serials: Vec<String>,
}

impl Real {
    /// Wszystko, o co trzeba zapytać urządzenie, dzieje się tutaj, zanim je
    /// oddamy.
    fn prepare(unit: &Unit) -> Result<Self, Trouble> {
        let mut place = usb::find(&unit.key).ok_or(Trouble::Gone)?;
        usb::describe(&mut place);
        let model = unit.model().unwrap_or_default();
        let same = adapters::usb_descriptions().into_iter();
        let same = same.filter(|other| (other.usb.vid, other.usb.pid) == model);
        let serials = same.map(|other| other.serial).collect();
        Ok(Self {
            model,
            place,
            serials,
        })
    }
}

impl Device for Real {
    type Loan = Lent;

    fn lend(&mut self) -> io::Result<Lent> {
        lent::lend(&self.place.instance)
    }

    fn start(&mut self) -> Result<(Box<dyn Recorder>, Stream), Trouble> {
        let (recorder, stream) = usb::start(&self.place, usb::Limits::default())?;
        Ok((Box::new(recorder), Box::new(stream)))
    }

    fn read(&mut self, stream: Stream) -> Result<Capture, Problem> {
        let wanted = Wanted {
            model: self.model,
            // Opisy są na początku strumienia. Tych, których tam nie ma, system
            // nie był pewny, więc nie wolno ich uzupełniać.
            connected: &[],
            serials: &self.serials,
        };
        usb_record::read(stream, &wanted)
    }
}

struct State {
    stage: Stage,
    recorder: Option<Box<dyn Recorder>>,
    steps: Vec<(Moment, String)>,
    result: Option<Result<Outcome, Trouble>>,
    /// Także wtedy, gdy parser nie znalazł nic przydatnego.
    raw: Option<RawCapture>,
}

struct Shared {
    state: Mutex<State>,
    cancelled: AtomicBool,
}

impl Shared {
    fn lock(&self) -> MutexGuard<'_, State> {
        self.state.lock().unwrap_or_else(PoisonError::into_inner)
    }

    fn enter(&self, stage: Stage) {
        self.lock().stage = stage;
    }

    fn is_cancelled(&self) -> bool {
        self.cancelled.load(Ordering::SeqCst)
    }
}

/// Po błędzie programu okno czekałoby na wynik bez końca.
struct Ending(Arc<Shared>);

impl Drop for Ending {
    fn drop(&mut self) {
        if std::thread::panicking() {
            self.0.lock().result = Some(Err(Trouble::System));
        }
    }
}

/// Jedno nagranie. Porzucenie anuluje je i usuwa dane.
pub(crate) struct Session(Arc<Shared>);

impl Session {
    pub fn start(unit: Unit) -> io::Result<Self> {
        Self::with(move || Real::prepare(&unit))
    }

    fn with<D: Device>(
        prepare: impl FnOnce() -> Result<D, Trouble> + Send + 'static,
    ) -> io::Result<Self> {
        let shared = Arc::new(Shared {
            state: Mutex::new(State {
                stage: Stage::Releasing,
                recorder: None,
                steps: Vec::new(),
                result: None,
                raw: None,
            }),
            cancelled: AtomicBool::new(false),
        });
        let worker = shared.clone();
        std::thread::Builder::new()
            .name("usb-wizard".into())
            .spawn(move || {
                let worker = Ending(worker);
                let worker = &worker.0;
                let result = prepare().and_then(|device| run(worker, device));
                // Po anulowaniu wynik i tak zniknąłby dopiero z oknem.
                if let Some(result) = result.transpose().filter(|_| !worker.is_cancelled()) {
                    worker.lock().result = Some(result);
                }
            })?;
        Ok(Self(shared))
    }

    pub fn stage(&self) -> Stage {
        let state = self.0.lock();
        // Zgody nie ogłasza nikt poza samym przechwytywaniem.
        match (state.stage, &state.recorder) {
            (Stage::Asking, Some(recorder)) if recorder.progress().phase == Phase::Recording => {
                Stage::Recording
            }
            (stage, _) => stage,
        }
    }

    pub fn progress(&self) -> Option<Progress> {
        self.0.lock().recorder.as_ref().map(|one| one.progress())
    }

    /// Zaznacza, że użytkownik robi właśnie to. `false`, gdy nie ma już miejsca.
    pub fn step(&self, what: &str) -> bool {
        let mut state = self.0.lock();
        let has_room = state.steps.len() < STEPS;
        if has_room {
            let what = what.trim();
            let step = if what.len() > super::ANSWER_LIMIT {
                let keep = what.floor_char_boundary(super::ANSWER_LIMIT - '…'.len_utf8());
                format!("{}…", &what[..keep])
            } else {
                what.to_owned()
            };
            state.steps.push((usb::now(), step));
        }
        has_room
    }

    pub fn steps(&self) -> Vec<String> {
        let state = self.0.lock();
        state.steps.iter().map(|(_, what)| what.clone()).collect()
    }

    pub fn step_limit(&self) -> bool {
        self.0.lock().steps.len() >= STEPS
    }

    /// Kończy i zostawia to, co już nagrane.
    pub fn stop(&self) {
        if let Some(recorder) = &self.0.lock().recorder {
            recorder.stop();
        }
    }

    /// Wynik, gdy już jest. Oddaje go raz.
    pub fn take(&self) -> Option<Result<Outcome, Trouble>> {
        self.0.lock().result.take()
    }

    /// Surowa kopia tego, co nagrano. Oddaje ją raz, razem z wynikiem.
    pub fn take_raw(&self) -> Option<RawCapture> {
        self.0.lock().raw.take()
    }
}

impl Drop for Session {
    fn drop(&mut self) {
        self.0.cancelled.store(true, Ordering::SeqCst);
        let mut state = self.0.lock();
        state.result = None;
        state.raw = None;
        if let Some(recorder) = &state.recorder {
            recorder.cancel();
        }
    }
}

/// Oczekiwanie bez blokowania okna. Również przy panice parsera strażnik
/// kończy przechwytywanie przed oddaniem pożyczonego urządzenia.
struct Reading<'a>(&'a Shared);

impl Drop for Reading<'_> {
    fn drop(&mut self) {
        let recorder = self.0.lock().recorder.take();
        if let Some(mut recorder) = recorder {
            recorder.cancel();
            recorder.wait_closed();
        }
    }
}

/// `None` po anulowaniu. Urządzenie wraca przy każdym wyjściu stąd, także po
/// błędzie programu, bo `loan` jest zwykłą zmienną tej funkcji.
fn run<D: Device>(shared: &Shared, mut device: D) -> Result<Option<Outcome>, Trouble> {
    let loan = device.lend().map_err(|error| match error.kind() {
        io::ErrorKind::ResourceBusy => Trouble::StillInUse,
        _ => Trouble::System,
    })?;
    if shared.is_cancelled() {
        return Ok(None);
    }
    shared.enter(Stage::Asking);
    let (recorder, stream) = device.start()?;
    {
        let mut state = shared.lock();
        // Okno mogło zniknąć, zanim było co anulować.
        if shared.is_cancelled() {
            recorder.cancel();
        }
        state.recorder = Some(recorder);
    }
    let guard = Reading(shared);
    let copy = Copier::default();
    let read = device.read(Box::new(copy.follow(stream)));
    let (recorder, steps) = {
        let mut state = shared.lock();
        state.stage = Stage::Reading;
        (state.recorder.take(), std::mem::take(&mut state.steps))
    };
    let mut recorder = recorder.ok_or(Trouble::System)?;
    recorder.wait_closed();
    let progress = recorder.progress();
    drop(recorder);
    drop(guard);
    drop(loan);
    if shared.is_cancelled() {
        return Ok(None);
    };
    shared.lock().raw = copy.finish();
    let Phase::Finished(finish) = progress.phase else {
        // Parser skończył wcześniej, bo nagranie jest za długie albo zepsute.
        return finished(read, Finish::SizeLimit, &progress, steps);
    };
    match finish {
        Finish::Cancelled => finished(read, Finish::SizeLimit, &progress, steps),
        Finish::Refused => Err(Trouble::Refused),
        Finish::NoAnswer => Err(Trouble::NoAnswer),
        Finish::NoPrompt => Err(Trouble::NoPrompt),
        Finish::Driver => Err(Trouble::Driver),
        Finish::Stranger => Err(Trouble::Stranger),
        usable => finished(read, usable, &progress, steps),
    }
}

fn finished(
    read: Result<Capture, Problem>,
    finish: Finish,
    progress: &Progress,
    steps: Vec<(Moment, String)>,
) -> Result<Option<Outcome>, Trouble> {
    let capture = read.map_err(Trouble::Useless)?;
    Ok(Some(Outcome {
        capture,
        finish,
        dropped: progress.dropped,
        lost: progress.lost,
        steps,
    }))
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::mpsc;
    use std::time::{Duration, Instant};

    /// Co robił wątek, w kolejności.
    type Log = Arc<Mutex<Vec<&'static str>>>;

    struct Loan(Log);

    impl Drop for Loan {
        fn drop(&mut self) {
            self.0.lock().unwrap().push("returned");
        }
    }

    #[derive(Clone)]
    struct FakeRecorder {
        delayed: Option<Log>,
        phase: Arc<Mutex<Phase>>,
        /// Zamknięcie kończy strumień.
        end: mpsc::Sender<Finish>,
    }

    impl Recorder for FakeRecorder {
        fn wait_closed(&mut self) {
            if let Some(log) = &self.delayed {
                std::thread::sleep(Duration::from_millis(20));
                *self.phase.lock().unwrap() = Phase::Finished(Finish::Cancelled);
                log.lock().unwrap().push("closed");
            }
        }
        fn stop(&self) {
            let _ = self.end.send(Finish::Stopped);
        }
        fn cancel(&self) {
            let _ = self.end.send(Finish::Cancelled);
        }
        fn progress(&self) -> Progress {
            Progress {
                phase: *self.phase.lock().unwrap(),
                since: Some(1),
                elapsed: Duration::from_secs(1),
                packets: 3,
                bytes: 300,
                dropped: 1,
                lost: Some(2),
                sound: 0,
            }
        }
    }

    struct FakeStream {
        phase: Arc<Mutex<Phase>>,
        end: mpsc::Receiver<Finish>,
        /// Co oddaje przed końcem.
        data: io::Cursor<Vec<u8>>,
    }

    impl Read for FakeStream {
        fn read(&mut self, buffer: &mut [u8]) -> io::Result<usize> {
            let count = self.data.read(buffer)?;
            if count > 0 {
                return Ok(count);
            }
            let finish = self.end.recv().unwrap_or(Finish::Interrupted);
            *self.phase.lock().unwrap() = Phase::Finished(finish);
            Ok(0)
        }
    }

    struct Fake {
        early: bool,
        log: Log,
        /// Od razu po starcie, bez udziału użytkownika.
        ends: Option<Finish>,
        lend: Result<(), io::ErrorKind>,
        start: Result<(), Trouble>,
        panics: bool,
        data: Vec<u8>,
    }

    impl Fake {
        fn new(log: &Log) -> Self {
            Self {
                early: false,
                log: log.clone(),
                ends: None,
                lend: Ok(()),
                start: Ok(()),
                panics: false,
                data: Vec::new(),
            }
        }
    }

    impl Device for Fake {
        type Loan = Loan;

        fn lend(&mut self) -> io::Result<Loan> {
            self.lend?;
            self.log.lock().unwrap().push("lent");
            Ok(Loan(self.log.clone()))
        }

        fn start(&mut self) -> Result<(Box<dyn Recorder>, Stream), Trouble> {
            self.start.clone()?;
            self.log.lock().unwrap().push("started");
            let phase = Arc::new(Mutex::new(Phase::Recording));
            let (end, ended) = mpsc::channel();
            if let Some(finish) = self.ends {
                end.send(finish).unwrap();
            }
            let recorder = FakeRecorder {
                delayed: self.early.then(|| self.log.clone()),
                phase: phase.clone(),
                end,
            };
            let stream = FakeStream {
                phase,
                end: ended,
                data: io::Cursor::new(self.data.clone()),
            };
            Ok((Box::new(recorder), Box::new(stream)))
        }

        fn read(&mut self, mut stream: Stream) -> Result<Capture, Problem> {
            if !self.early {
                let _ = stream.read_to_end(&mut Vec::new());
            }
            self.log.lock().unwrap().push("read");
            assert!(!self.panics, "the parser failed");
            Err(Problem::NoRequests)
        }
    }

    fn until(what: &str, mut done: impl FnMut() -> bool) {
        let end = Instant::now() + Duration::from_secs(5);
        while !done() {
            assert!(Instant::now() < end, "{what}");
            std::thread::sleep(Duration::from_millis(2));
        }
    }

    fn result(session: &Session) -> Trouble {
        let mut result = None;
        until("no result", || {
            result = session.take();
            result.is_some()
        });
        result.unwrap().unwrap_err()
    }

    #[test]
    fn an_early_parser_waits_for_the_writer_and_publishes_once() {
        for panic in [false, true] {
            let log = Log::default();
            let mut fake = Fake::new(&log);
            fake.early = true;
            fake.panics = panic;
            let session = Session::with(move || Ok(fake)).unwrap();
            let cause = if panic {
                Trouble::System
            } else {
                Trouble::Useless(Problem::NoRequests)
            };
            assert_eq!(result(&session), cause);
            assert!(session.take().is_none());
            assert_eq!(
                *log.lock().unwrap(),
                ["lent", "started", "read", "closed", "returned"]
            );
        }
    }

    #[test]
    fn the_device_is_lent_before_the_start_and_returned_after_the_end() {
        let log = Log::default();
        let fake = Fake::new(&log);
        let session = Session::with(move || Ok(fake)).unwrap();
        until("not recording", || session.stage() == Stage::Recording);
        assert!(session.step(" DPI 800 -> 1600 "));
        assert_eq!(session.steps(), ["DPI 800 -> 1600"]);
        assert_eq!(session.progress().unwrap().packets, 3);
        session.stop();
        assert_eq!(result(&session), Trouble::Useless(Problem::NoRequests));
        assert_eq!(
            *log.lock().unwrap(),
            ["lent", "started", "read", "returned"]
        );
    }

    #[test]
    fn a_recording_without_a_result_can_still_be_saved() {
        let log = Log::default();
        let mut fake = Fake::new(&log);
        fake.ends = Some(Finish::Stopped);
        // Nagłówek pliku i jeden pusty pakiet.
        fake.data = vec![0; 24 + 16];
        let session = Session::with(move || Ok(fake)).unwrap();
        assert_eq!(result(&session), Trouble::Useless(Problem::NoRequests));
        assert_eq!(session.take_raw().unwrap().len(), 40);
        assert!(session.take_raw().is_none());
    }

    #[test]
    fn without_a_confirmation_nothing_is_recorded() {
        let log = Log::default();
        let mut fake = Fake::new(&log);
        fake.lend = Err(io::ErrorKind::ResourceBusy);
        let session = Session::with(move || Ok(fake)).unwrap();
        assert_eq!(result(&session), Trouble::StillInUse);
        assert!(log.lock().unwrap().is_empty());
    }

    #[test]
    fn every_failure_returns_the_device() {
        let ends = [
            (Finish::Refused, Trouble::Refused),
            (Finish::NoAnswer, Trouble::NoAnswer),
            (Finish::NoPrompt, Trouble::NoPrompt),
            (Finish::Driver, Trouble::Driver),
            (Finish::Stranger, Trouble::Stranger),
            (Finish::Unplugged, Trouble::Useless(Problem::NoRequests)),
        ];
        for (finish, trouble) in ends {
            let log = Log::default();
            let mut fake = Fake::new(&log);
            fake.ends = Some(finish);
            let session = Session::with(move || Ok(fake)).unwrap();
            assert_eq!(result(&session), trouble);
            assert_eq!(log.lock().unwrap().last(), Some(&"returned"));
        }
        let log = Log::default();
        let mut fake = Fake::new(&log);
        fake.start = Err(Trouble::Another);
        let session = Session::with(move || Ok(fake)).unwrap();
        assert_eq!(result(&session), Trouble::Another);
        assert_eq!(*log.lock().unwrap(), ["lent", "returned"]);
    }

    #[test]
    fn closing_the_window_cancels_and_returns_the_device() {
        let log = Log::default();
        let fake = Fake::new(&log);
        let session = Session::with(move || Ok(fake)).unwrap();
        until("not recording", || session.stage() == Stage::Recording);
        let shared = session.0.clone();
        drop(session);
        until("not returned", || {
            log.lock().unwrap().last() == Some(&"returned")
        });
        until("the worker is still there", || {
            Arc::strong_count(&shared) == 1
        });
        assert!(shared.lock().result.is_none() && shared.lock().raw.is_none());
    }

    #[test]
    fn an_error_in_the_parser_also_returns_the_device() {
        let log = Log::default();
        let mut fake = Fake::new(&log);
        (fake.panics, fake.ends) = (true, Some(Finish::Stopped));
        let session = Session::with(move || Ok(fake)).unwrap();
        assert_eq!(result(&session), Trouble::System);
        assert_eq!(log.lock().unwrap().last(), Some(&"returned"));
    }

    #[test]
    fn steps_have_a_limit() {
        let log = Log::default();
        let fake = Fake::new(&log);
        let session = Session::with(move || Ok(fake)).unwrap();
        assert!(session.step(&"🟡".repeat(20_000)));
        let limit = super::super::ANSWER_LIMIT;
        assert_eq!(
            session.steps()[0],
            format!("{}…", "🟡".repeat((limit - 3) / 4))
        );
        assert!(session.steps()[0].len() <= limit);
        assert!(session.step(&"a".repeat(limit)));
        assert_eq!(session.steps()[1], "a".repeat(limit));
        for _ in 2..STEPS {
            assert!(!session.step_limit());
            assert!(session.step("next"));
        }
        assert!(session.step_limit());
        assert!(!session.step("one too many"));
        assert_eq!(session.steps().len(), STEPS);
    }
}
