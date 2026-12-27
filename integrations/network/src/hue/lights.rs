//! Światła strefy. Hub podaje klatkę tylko wtedy, gdy się zmieni, a mostek
//! kończy strumień po dziesięciu sekundach ciszy. Ostatnią klatkę powtarza więc
//! osobny wątek, który po zerwaniu połączenia sam łączy się jeszcze raz.

use std::io;
use std::sync::mpsc::{Receiver, RecvTimeoutError, channel};
use std::sync::{Arc, Condvar, Mutex};
use std::thread::{self, JoinHandle};
use std::time::{Duration, Instant};

use ngine_core::{config::Rgb, device::Error, lights::Output, live::Frame};

use super::bridge::{Action, Bridge, Holder};
use super::stream::Stream;
use ngine_core::pacing::Pace;

/// Zgubiona ramka nie wraca, dlatego każdą wysyłamy kilka razy.
const REPEAT: Duration = Duration::from_millis(20);
/// Gdy kolory stoją, wystarczy przypominać o sobie rzadziej.
const KEEP_ALIVE: Duration = Duration::from_millis(250);
const SETTLED: Duration = Duration::from_secs(1);
/// Po takiej przerwie, na przykład po uśpieniu komputera, strumienia już nie ma.
const GAP: Duration = Duration::from_secs(8);
const CHECK: Duration = Duration::from_secs(15);
#[cfg(not(test))]
const RETRY: Duration = Duration::from_secs(10);
#[cfg(test)]
const RETRY: Duration = Duration::from_millis(300);

pub struct Session {
    pub bridge: Bridge,
    pub application: String,
    pub area: String,
    pub channels: Vec<u8>,
}

/// Czemu strumień się skończył.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum End {
    Stopped,
    /// Użytkownik wyłączył strefę w aplikacji Hue albo zajął ją inny program.
    Taken,
    Lost,
}

impl Session {
    fn holder(&self) -> io::Result<Holder> {
        let area = self.bridge.configuration(&self.area)?;
        Ok(area.holder(&self.application))
    }

    fn stop_if_ours(&self) -> io::Result<()> {
        if matches!(self.holder()?, Holder::Us) {
            self.bridge.switch(&self.area, Action::Stop)?;
        }
        Ok(())
    }

    fn start(&self) -> io::Result<Stream> {
        match self.holder()? {
            Holder::Nobody => {}
            // Zostało po awarii. Nowe połączenie wymaga włączenia od początku.
            Holder::Us => self.bridge.switch(&self.area, Action::Stop)?,
            Holder::Other => return Err(io::ErrorKind::ResourceBusy.into()),
        }
        self.bridge.switch(&self.area, Action::Start)?;
        Stream::connect(self.bridge.stream, &self.application, &self.bridge.secret).inspect_err(
            |_| {
                let _ = self.stop_if_ours();
            },
        )
    }

    /// Mostek zerwał rozmowę. Tylko on wie, czy ktoś tego chciał.
    fn why(&self) -> End {
        match self.holder() {
            Ok(Holder::Nobody | Holder::Other) => End::Taken,
            Ok(Holder::Us) | Err(_) => End::Lost,
        }
    }

    /// Ramki UDP przepadają po cichu, więc o strefę pytamy też osobno.
    fn watch(&self, every: Duration, quit: &Receiver<()>, end: &Mutex<Option<End>>) {
        let mut doubt = false;
        while quit.recv_timeout(every) == Err(RecvTimeoutError::Timeout) {
            let why = match self.holder() {
                Ok(Holder::Us) => {
                    doubt = false;
                    continue;
                }
                Ok(Holder::Other) => End::Taken,
                // Po kłopotach z siecią mostek sam wyłącza strefę.
                Ok(Holder::Nobody) if !doubt => End::Taken,
                Err(_) if !doubt => {
                    doubt = true;
                    continue;
                }
                Ok(Holder::Nobody) | Err(_) => End::Lost,
            };
            *end.lock().unwrap() = Some(why);
            return;
        }
    }
}

#[derive(Default)]
struct State {
    colours: Vec<Rgb>,
    fresh: bool,
    dropped: u64,
    stop: bool,
    trouble: Option<Error>,
}

#[derive(Default)]
struct Shared {
    state: Mutex<State>,
    changed: Condvar,
}

impl Shared {
    /// Nowa klatka od razu, a stara po czasie `wait`. `None` to koniec pracy.
    fn next(&self, wait: Duration) -> Option<(Vec<Rgb>, bool)> {
        let state = self.state.lock().unwrap();
        let waiting = |state: &mut State| !state.fresh && !state.stop;
        let waited = self.changed.wait_timeout_while(state, wait, waiting);
        let mut state = waited.unwrap().0;
        let fresh = std::mem::take(&mut state.fresh);
        (!state.stop).then(|| (state.colours.clone(), fresh))
    }

    fn stopped_within(&self, wait: Duration) -> bool {
        let state = self.state.lock().unwrap();
        let waiting = |state: &mut State| !state.stop;
        let waited = self.changed.wait_timeout_while(state, wait, waiting);
        waited.unwrap().0.stop
    }

    fn set_trouble(&self, trouble: Option<Error>) {
        self.state.lock().unwrap().trouble = trouble;
    }
}

fn play(
    session: &Arc<Session>,
    shared: &Shared,
    mut stream: Stream,
    pace: &mut Option<Pace>,
) -> End {
    let end = Arc::new(Mutex::new(None));
    // Zamknięcie kanału kończy też wątek, który pyta o strefę.
    let (_quit, quitting) = channel::<()>();
    let watcher = {
        let (session, end) = (session.clone(), end.clone());
        move || session.watch(CHECK, &quitting, &end)
    };
    if thread::Builder::new().spawn(watcher).is_err() {
        return End::Lost;
    }
    let mut changed = Instant::now();
    let mut sent = Instant::now() - REPEAT;
    let mut lights = Vec::with_capacity(session.channels.len());
    loop {
        if let Some(wait) = REPEAT.checked_sub(sent.elapsed())
            && shared.stopped_within(wait)
        {
            stream.close();
            return End::Stopped;
        }
        let still = changed.elapsed() > SETTLED;
        let Some((colours, fresh)) =
            shared.next((if still { KEEP_ALIVE } else { REPEAT }).saturating_sub(sent.elapsed()))
        else {
            stream.close();
            return End::Stopped;
        };
        if sent.elapsed() > GAP {
            return End::Lost;
        }
        if let Some(end) = end.lock().unwrap().take() {
            stream.close();
            return end;
        }
        lights.clear();
        lights.extend(session.channels.iter().copied().zip(colours));
        sent = Instant::now();
        if fresh {
            changed = sent;
        }
        if stream.send(&session.area, &lights).is_err() {
            return session.why();
        }
        if let Some(pace) = pace {
            if fresh {
                pace.sent(sent, Instant::now());
            } else {
                pace.repeated(sent, Instant::now());
            }
        }
    }
}

fn run(session: &Arc<Session>, shared: &Shared, first: Stream, mut pace: Option<Pace>) {
    let mut stream = Ok(first);
    loop {
        let end = match stream {
            Ok(stream) => play(session, shared, stream, &mut pace),
            Err(error) if io::Error::kind(&error) == io::ErrorKind::ResourceBusy => End::Taken,
            Err(_) => End::Lost,
        };
        match end {
            End::Stopped => return,
            End::Taken => return shared.set_trouble(Some(Error::ChangedMeanwhile)),
            End::Lost => shared.set_trouble(Some(Error::Unavailable)),
        }
        if shared.stopped_within(RETRY) {
            return;
        }
        stream = session.start();
        if stream.is_ok() {
            shared.set_trouble(None);
        }
    }
}

struct Worker {
    shared: Arc<Shared>,
    thread: JoinHandle<()>,
}

pub struct Lights {
    session: Arc<Session>,
    worker: Option<Worker>,
    /// Strefa jest włączona przez nas, więc trzeba ją wyłączyć.
    held: bool,
    key: Option<String>,
    dropped: u64,
}

impl Lights {
    pub fn new(session: Session, held: bool) -> Self {
        Self {
            session: Arc::new(session),
            worker: None,
            held,
            key: None,
            dropped: 0,
        }
    }

    fn start(&mut self, colours: &[Rgb]) -> Result<(), Error> {
        let stream = self.session.start().map_err(|_| Error::Unavailable)?;
        self.held = true;
        let shared = Arc::new(Shared::default());
        {
            let mut state = shared.state.lock().unwrap();
            state.colours = colours.to_vec();
            state.fresh = true;
        }
        let pace = self.key.as_deref().map(Pace::new);
        let (session, ours) = (self.session.clone(), shared.clone());
        let thread = thread::Builder::new()
            .name("hue".into())
            .spawn(move || run(&session, &ours, stream, pace))
            .map_err(|_| Error::Unavailable)?;
        self.worker = Some(Worker { shared, thread });
        Ok(())
    }
}

impl Output for Lights {
    fn track_queue(&mut self, device: &str) -> bool {
        self.key = Some(device.to_owned());
        true
    }

    fn pause(&self) -> Duration {
        REPEAT
    }
    fn usual_pause(&self) -> Duration {
        Duration::from_millis(40)
    }

    fn dropped(&self) -> u64 {
        self.dropped
            + self
                .worker
                .as_ref()
                .map_or(0, |worker| worker.shared.state.lock().unwrap().dropped)
    }

    fn status(&self) -> Result<(), Error> {
        self.worker
            .as_ref()
            .and_then(|worker| worker.shared.state.lock().unwrap().trouble)
            .map_or(Ok(()), Err)
    }

    fn selected(&mut self) {
        if self.status() == Err(Error::ChangedMeanwhile) {
            self.dropped = self.dropped();
            self.worker = None;
            self.held = false;
        }
    }

    fn send(&mut self, frame: &Frame) -> Result<(), Error> {
        let Some(worker) = &self.worker else {
            return self.start(&frame.zones);
        };
        let mut state = worker.shared.state.lock().unwrap();
        if let Some(error) = state.trouble {
            return Err(error);
        }
        state.dropped += u64::from(state.fresh);
        state.colours.clone_from(&frame.zones);
        state.fresh = true;
        drop(state);
        worker.shared.changed.notify_one();
        Ok(())
    }

    /// Po wyłączeniu strefy mostek sam przywraca lampom poprzedni stan.
    fn release(&mut self) -> Result<(), Error> {
        if let Some(worker) = self.worker.take() {
            worker.shared.state.lock().unwrap().stop = true;
            worker.shared.changed.notify_one();
            let _ = worker.thread.join();
            let state = worker.shared.state.lock().unwrap();
            self.dropped += state.dropped;
            let trouble = state.trouble;
            self.held &= trouble != Some(Error::ChangedMeanwhile);
        }
        if self.held {
            self.session
                .stop_if_ours()
                .map_err(|_| Error::Unavailable)?;
            self.held = false;
        }
        Ok(())
    }
}

/// Po błędzie hub porzuca uchwyt bez oddawania świateł.
impl Drop for Lights {
    fn drop(&mut self) {
        let _ = self.release();
    }
}

#[cfg(test)]
mod tests {
    use super::super::fake::{self, Fake};
    use super::super::stream::tests::{Heard, bridge};
    use super::*;

    const PATIENCE: Duration = Duration::from_secs(5);

    fn frame(colour: Rgb) -> Frame {
        Frame {
            keys: vec![],
            zones: vec![colour; 2],
        }
    }

    fn lights(fake: &Fake, stream: std::net::SocketAddr) -> Lights {
        super::super::open_on(fake.bridge(stream), fake::AREA)
            .unwrap()
            .1
    }

    /// Kolory pierwszego kanału z następnej ramki.
    fn next_frame(heard: &Receiver<Heard>) -> [u8; 7] {
        loop {
            if let Heard::Frame(frame) = heard.recv_timeout(PATIENCE).unwrap() {
                return frame[52..59].try_into().unwrap();
            }
        }
    }

    fn until(mut done: impl FnMut() -> bool) {
        let end = Instant::now() + PATIENCE;
        while !done() {
            assert!(Instant::now() < end, "timeout");
            thread::sleep(Duration::from_millis(10));
        }
    }

    #[test]
    fn one_frame_is_repeated_until_the_lights_are_given_back() {
        let fake = Fake::start();
        let (stream, heard) = bridge(usize::MAX);
        let mut lights = lights(&fake, stream);
        assert!(
            fake.actions().is_empty(),
            "opening must not take the lights"
        );
        lights.send(&frame(Rgb(1, 2, 3))).unwrap();
        let hello = heard.recv_timeout(PATIENCE).unwrap();
        assert_eq!(hello, Heard::Hello(fake::APPLICATION.into()));
        for _ in 0..5 {
            assert_eq!(next_frame(&heard), [0, 1, 1, 2, 2, 3, 3]);
        }
        lights.send(&frame(Rgb(9, 0, 0))).unwrap();
        until(|| next_frame(&heard) == [0, 9, 9, 0, 0, 0, 0]);
        lights.release().unwrap();
        until(|| heard.recv_timeout(PATIENCE).unwrap() == Heard::Closed);
        assert_eq!(fake.actions(), ["start", "stop"]);
        // Drugie oddanie i porzucenie uchwytu niczego już nie wysyła.
        lights.release().unwrap();
        drop(lights);
        assert_eq!(fake.actions(), ["start", "stop"]);
    }

    #[test]
    fn an_area_used_by_another_program_is_left_alone() {
        let fake = Fake::start();
        let (stream, _heard) = bridge(usize::MAX);
        let mut ours = lights(&fake, stream);
        fake.taken_by(Some("sync"));
        let refused = super::super::open_on(fake.bridge(stream), fake::AREA);
        assert_eq!(refused.err().unwrap().kind(), io::ErrorKind::ResourceBusy);
        assert_eq!(ours.send(&frame(Rgb(1, 1, 1))), Err(Error::Unavailable));
        ours.release().unwrap();
        drop(ours);
        assert!(fake.actions().is_empty());
    }

    #[test]
    fn release_checks_the_holder_before_the_next_watch() {
        let fake = Fake::start();
        let (stream, heard) = bridge(usize::MAX);
        let mut lights = lights(&fake, stream);
        lights.send(&frame(Rgb(1, 1, 1))).unwrap();
        assert!(matches!(
            heard.recv_timeout(PATIENCE).unwrap(),
            Heard::Hello(_)
        ));
        fake.taken_by(Some("sync"));
        lights.release().unwrap();
        assert_eq!(fake.actions(), ["start"]);
    }

    #[test]
    fn losing_the_area_to_someone_else_is_not_fought_over() {
        let fake = Fake::start();
        let (stream, heard) = bridge(3);
        let mut lights = lights(&fake, stream);
        lights.send(&frame(Rgb(1, 1, 1))).unwrap();
        fake.taken_by(Some("sync"));
        until(|| {
            heard
                .recv_timeout(PATIENCE)
                .is_ok_and(|it| it != Heard::Closed)
        });
        until(|| lights.send(&frame(Rgb(2, 2, 2))) == Err(Error::ChangedMeanwhile));
        assert_eq!(lights.status(), Err(Error::ChangedMeanwhile));
        assert_eq!(
            lights.send(&frame(Rgb(3, 3, 3))),
            Err(Error::ChangedMeanwhile)
        );
        lights.release().unwrap();
        drop(lights);
        assert_eq!(fake.actions(), ["start"]);
    }

    #[test]
    fn a_broken_stream_comes_back_without_a_new_frame() {
        let fake = Fake::start();
        let (stream, heard) = bridge(3);
        let mut lights = lights(&fake, stream);
        lights.send(&frame(Rgb(4, 4, 4))).unwrap();
        let hello = |heard: &Receiver<Heard>| {
            until(|| matches!(heard.recv_timeout(PATIENCE).unwrap(), Heard::Hello(_)));
        };
        hello(&heard);
        hello(&heard);
        assert_eq!(next_frame(&heard), [0, 4, 4, 4, 4, 4, 4]);
        lights.release().unwrap();
        assert_eq!(fake.actions(), ["start", "stop", "start", "stop"]);
    }

    #[test]
    fn an_area_left_on_after_a_crash_is_turned_off() {
        let fake = Fake::start();
        fake.taken_by(Some(fake::APPLICATION));
        let (stream, _heard) = bridge(usize::MAX);
        let mut lights = lights(&fake, stream);
        lights.release().unwrap();
        assert_eq!(fake.actions(), ["stop"]);
    }

    #[test]
    fn the_watcher_tells_a_choice_from_a_failure() {
        let watch = |fake: &Fake, change: &dyn Fn()| {
            let session = Session {
                bridge: fake.bridge(([127, 0, 0, 1], 9).into()),
                application: fake::APPLICATION.into(),
                area: fake::AREA.into(),
                channels: vec![0],
            };
            let end = Mutex::new(None);
            let (_quit, quitting) = channel();
            thread::scope(|scope| {
                let (session, end) = (&session, &end);
                let often = Duration::from_millis(20);
                scope.spawn(move || session.watch(often, &quitting, end));
                thread::sleep(Duration::from_millis(200));
                assert_eq!(*end.lock().unwrap(), None);
                change();
            });
            end.into_inner().unwrap()
        };
        let fake = Fake::start();
        fake.taken_by(Some(fake::APPLICATION));
        assert_eq!(watch(&fake, &|| fake.taken_by(None)), Some(End::Taken));
        fake.taken_by(Some(fake::APPLICATION));
        assert_eq!(watch(&fake, &|| fake.fail()), Some(End::Lost));
    }
}
