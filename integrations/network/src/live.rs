//! Wysyłanie klatek w osobnym wątku. Hub podaje każdą klatkę tylko raz, a
//! lampy w sieci gubią pakiety i bez nich wracają do swojego efektu. Wątek
//! powtarza więc ostatnią klatkę i sam łączy się po przerwie w sieci.

use std::{
    sync::{Arc, Mutex, mpsc},
    thread,
    time::{Duration, Instant},
};

use ngine_core::{
    config::Rgb,
    device::Error,
    lights::Output,
    live::Frame,
    mailbox::{self, Mail},
};

/// Połączenie z jedną lampą. Istnieje tylko wtedy, gdy program nią steruje.
pub trait Driver: Send {
    fn send(&mut self, zones: &[Rgb]) -> Result<(), Error>;

    /// Przywraca lampie stan sprzed przejęcia.
    fn release(&mut self) -> Result<(), Error>;

    /// Rzadkie sprawdzenie, czy lampa nadal nas słucha. UDP tego nie powie.
    fn check(&mut self) -> Result<(), Error> {
        Ok(())
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Rhythm {
    /// Przerwa między klatkami, gdy użytkownik nie wybrał własnej.
    pub frame: Duration,
    /// Najkrótsza przerwa, jaką wolno wybrać.
    pub shortest: Duration,
    /// Co ile powtarzać klatkę, która się nie zmienia.
    pub idle: Duration,
}

impl Rhythm {
    pub const fn new(frame: u64, idle: u64) -> Self {
        let frame = Duration::from_millis(frame);
        Self {
            frame,
            shortest: frame,
            idle: Duration::from_millis(idle),
        }
    }

    pub const fn up_to(self, shortest: Duration) -> Self {
        Self { shortest, ..self }
    }
}

/// Tyle razy nowa klatka idzie od razu ponownie, na wypadek zgubionej.
const REPEATS: u8 = 2;
const CHECK: Duration = Duration::from_secs(15);
const RECONNECT: Duration = Duration::from_secs(5);
/// Hub czeka na oddanie wszystkich świateł najwyżej półtorej sekundy.
const RELEASE: Duration = Duration::from_secs(4);

/// Prośba o oddanie świateł i miejsce na wynik.
type Release = mpsc::Sender<Result<(), Error>>;

pub struct Live {
    outbox: mailbox::Sender<Vec<Rgb>, Release>,
    failure: Arc<Mutex<Option<Error>>>,
    rhythm: Rhythm,
    choice: Choice,
}

/// Odróżnia nowy wybór użytkownika od następnej klatki animacji. Nieruchomy
/// wygląd wysyłamy raz, więc o efekcie wybranym w aplikacji producenta hub
/// dowiaduje się dopiero przy następnej zmianie. Ta zmiana jest już późniejsza.
#[derive(Default)]
pub struct Choice(Option<(Instant, Vec<Rgb>)>);

impl Choice {
    /// Animacje nie robią tak długich przerw.
    const SILENCE: Duration = Duration::from_secs(1);

    /// Wołaj dla każdej klatki.
    pub fn is_new(&mut self, zones: &[Rgb]) -> bool {
        self.is_new_at(zones, Instant::now())
    }

    fn is_new_at(&mut self, zones: &[Rgb], now: Instant) -> bool {
        let last = self.0.replace((now, zones.to_vec()));
        last.is_some_and(|(at, before)| now - at >= Self::SILENCE && before != zones)
    }
}

/// Łączy się od nowa według bieżącego zapisu, bo adres mógł się zmienić.
type Connect = Box<dyn FnMut() -> Result<Box<dyn Driver>, Error> + Send>;
/// Czy zapis lampy zmienił się od ostatniego połączenia.
type Stale = Box<dyn FnMut() -> bool + Send>;

impl Live {
    pub fn new(rhythm: Rhythm, connect: Connect, stale: Stale) -> Self {
        let (outbox, inbox) = mailbox::open();
        let failure = Arc::default();
        let worker = Worker {
            inbox,
            failure: Arc::clone(&failure),
            rhythm,
            connect,
            stale,
            driver: None,
            zones: None,
            repeats: 0,
            checked: Instant::now(),
        };
        thread::spawn(move || worker.run());
        Self {
            outbox,
            failure,
            rhythm,
            choice: Choice::default(),
        }
    }
}

impl Output for Live {
    fn send(&mut self, frame: &Frame) -> Result<(), Error> {
        let is_new = self.choice.is_new(&frame.zones);
        if let Some(error) = self.failure.lock().unwrap().take()
            && !(is_new && error == Error::ChangedMeanwhile)
        {
            return Err(error);
        }
        // Gdy lampa nie nadąża, liczy się tylko najnowsza klatka.
        let posted = self.outbox.post(frame.zones.clone());
        posted.map_err(|_| Error::Unavailable)
    }

    fn release(&mut self) -> Result<(), Error> {
        let (reply, done) = mpsc::channel();
        let asked = self.outbox.overrule(reply);
        asked.map_err(|_| Error::Unavailable)?;
        done.recv_timeout(RELEASE)
            .unwrap_or(Err(Error::Unavailable))
    }

    fn pause(&self) -> Duration {
        self.rhythm.shortest
    }

    fn usual_pause(&self) -> Duration {
        self.rhythm.frame
    }

    fn dropped(&self) -> u64 {
        self.outbox.dropped()
    }
}

struct Worker {
    inbox: mailbox::Receiver<Vec<Rgb>, Release>,
    failure: Arc<Mutex<Option<Error>>>,
    rhythm: Rhythm,
    connect: Connect,
    stale: Stale,
    driver: Option<Box<dyn Driver>>,
    zones: Option<Vec<Rgb>>,
    repeats: u8,
    checked: Instant,
}

impl Worker {
    fn run(mut self) {
        loop {
            // Bez klatki nie ma czego powtarzać, więc wątek czeka na polecenie.
            let patience = self.zones.is_some().then(|| self.wait());
            match self.inbox.take(patience) {
                Mail::Frame(zones) => {
                    self.zones = Some(zones);
                    self.repeats = 0;
                }
                Mail::Command(reply) => {
                    let _ = reply.send(self.release());
                    continue;
                }
                Mail::Nothing => self.repeats = self.repeats.saturating_add(1),
                // Światła bez oddania porzuca tylko błąd, po którym hub otworzy
                // lampę od nowa.
                Mail::Closed => return,
            }
            if let Err(error) = self.step() {
                self.driver = None;
                if error == Error::ChangedMeanwhile {
                    // Ktoś wybrał efekt w aplikacji producenta, więc ustępujemy.
                    self.zones = None;
                }
                *self.failure.lock().unwrap() = Some(error);
            }
        }
    }

    fn wait(&self) -> Duration {
        match self.driver {
            None => RECONNECT,
            Some(_) if self.repeats < REPEATS => self.rhythm.frame,
            Some(_) => self.rhythm.idle,
        }
    }

    fn step(&mut self) -> Result<(), Error> {
        let is_stale = (self.stale)() && self.driver.take().is_some();
        if self.driver.is_none() {
            self.driver = Some((self.connect)()?);
            self.checked = Instant::now();
            // Po zmianie adresu albo liczby diod hub otworzy lampę z nowym
            // układem. Zwykła przerwa w sieci właśnie się skończyła.
            *self.failure.lock().unwrap() = is_stale.then_some(Error::Unavailable);
        }
        let (Some(driver), Some(zones)) = (&mut self.driver, &self.zones) else {
            return Ok(());
        };
        if self.checked.elapsed() >= CHECK {
            driver.check()?;
            self.checked = Instant::now();
        }
        driver.send(zones)
    }

    /// Bez połączenia też trzeba oddać światła: przejął je poprzedni wątek.
    fn release(&mut self) -> Result<(), Error> {
        self.zones = None;
        let mut driver = match self.driver.take() {
            Some(driver) => driver,
            None => (self.connect)()?,
        };
        driver.release()
    }
}

/// Pamięć stanu sprzed przejęcia. Musi przetrwać ponowne otwarcie lampy, bo
/// wtedy odczyt pokazuje już nasze kolory.
pub struct Before<T>(Mutex<Vec<(String, T)>>);

impl<T: Clone> Before<T> {
    pub const fn new() -> Self {
        Self(Mutex::new(Vec::new()))
    }

    pub fn get(&self, id: &str) -> Option<T> {
        let all = self.0.lock().unwrap();
        all.iter()
            .find(|(known, _)| known == id)
            .map(|(_, state)| state.clone())
    }

    pub fn set(&self, id: &str, state: T) {
        let mut all = self.0.lock().unwrap();
        all.retain(|(known, _)| known != id);
        all.push((id.to_owned(), state));
    }

    pub fn forget(&self, id: &str) {
        self.0.lock().unwrap().retain(|(known, _)| known != id);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::atomic::{AtomicBool, Ordering::SeqCst};

    #[derive(Clone, Debug, PartialEq)]
    enum Call {
        Connected,
        Sent(Vec<Rgb>),
        Released,
    }

    #[derive(Clone, Default)]
    struct Log {
        calls: Arc<Mutex<Vec<Call>>>,
        broken: Arc<Mutex<Option<Error>>>,
        stale: Arc<AtomicBool>,
    }

    impl Log {
        fn add(&self, call: Call) -> Result<(), Error> {
            if let Some(error) = *self.broken.lock().unwrap() {
                return Err(error);
            }
            self.calls.lock().unwrap().push(call);
            Ok(())
        }

        fn calls(&self) -> Vec<Call> {
            self.calls.lock().unwrap().clone()
        }

        fn live(&self) -> Live {
            let (log, stale) = (self.clone(), self.stale.clone());
            Live::new(
                Rhythm::new(5, 5),
                Box::new(move || {
                    log.add(Call::Connected)?;
                    Ok(Box::new(log.clone()))
                }),
                Box::new(move || stale.swap(false, SeqCst)),
            )
        }

        fn until(&self, done: impl Fn(&[Call]) -> bool) {
            for _ in 0..400 {
                if done(&self.calls()) {
                    return;
                }
                thread::sleep(Duration::from_millis(5));
            }
            panic!("timeout: {:?}", self.calls());
        }
    }

    impl Driver for Log {
        fn send(&mut self, zones: &[Rgb]) -> Result<(), Error> {
            self.add(Call::Sent(zones.to_vec()))
        }

        fn release(&mut self) -> Result<(), Error> {
            self.add(Call::Released)
        }
    }

    fn frame(value: u8) -> Frame {
        Frame {
            zones: vec![Rgb(value, 0, 0)],
            ..Default::default()
        }
    }

    fn wait_for_failure(live: &Live, expected: Error) {
        let deadline = Instant::now() + Duration::from_secs(5);
        loop {
            if let Some(error) = *live.failure.lock().unwrap() {
                assert_eq!(error, expected);
                return;
            }
            assert!(
                Instant::now() < deadline,
                "worker did not report {expected:?}"
            );
            thread::sleep(Duration::from_millis(5));
        }
    }

    #[test]
    fn a_still_picture_is_repeated_until_the_release() {
        let log = Log::default();
        let mut live = log.live();
        live.send(&frame(7)).unwrap();
        log.until(|calls| calls.len() > 5);
        live.release().unwrap();
        let calls = log.calls();
        assert_eq!(calls[0], Call::Connected);
        assert_eq!(calls.last(), Some(&Call::Released));
        let sent = &calls[1..calls.len() - 1];
        assert!(
            sent.iter()
                .all(|call| *call == Call::Sent(vec![Rgb(7, 0, 0)]))
        );
        thread::sleep(Duration::from_millis(40));
        assert_eq!(log.calls().len(), calls.len());
    }

    #[test]
    fn a_blocked_lamp_gets_only_the_newest_frame_and_then_the_release() {
        let (start, blocked) = mpsc::channel::<()>();
        let log = Log::default();
        let driver = log.clone();
        let mut live = Live::new(
            Rhythm::new(1000, 1000),
            Box::new(move || {
                // Łączenie trwa, a hub liczy już następne klatki.
                let _ = blocked.recv();
                driver.add(Call::Connected)?;
                Ok(Box::new(driver.clone()))
            }),
            Box::new(|| false),
        );
        live.send(&frame(0)).unwrap();
        for value in 1..=200 {
            live.send(&frame(value)).unwrap();
        }
        // Pierwszą klatkę wątek mógł zdążyć odebrać.
        assert!((199..=200).contains(&live.dropped()));
        start.send(()).unwrap();
        log.until(|calls| calls.last() == Some(&Call::Sent(vec![Rgb(200, 0, 0)])));
        live.release().unwrap();
        let calls = log.calls();
        assert!(calls.len() <= 4, "{calls:?}");
        assert_eq!(calls.last(), Some(&Call::Released));
    }

    #[test]
    fn a_new_thread_can_give_back_lights_taken_by_the_previous_one() {
        let log = Log::default();
        log.live().release().unwrap();
        assert_eq!(log.calls(), [Call::Connected, Call::Released]);
    }

    #[test]
    fn a_failure_reaches_the_hub_with_the_next_frame() {
        let log = Log::default();
        *log.broken.lock().unwrap() = Some(Error::Unavailable);
        let mut live = log.live();
        live.send(&frame(1)).unwrap();
        wait_for_failure(&live, Error::Unavailable);
        assert_eq!(live.send(&frame(2)), Err(Error::Unavailable));
        assert_eq!(live.release(), Err(Error::Unavailable));
        *log.broken.lock().unwrap() = None;
        assert_eq!(live.release(), Ok(()));
    }

    #[test]
    fn lights_taken_over_by_another_app_are_left_alone() {
        let log = Log::default();
        let mut live = log.live();
        live.send(&frame(1)).unwrap();
        log.until(|calls| calls.len() > 2);
        *log.broken.lock().unwrap() = Some(Error::ChangedMeanwhile);
        wait_for_failure(&live, Error::ChangedMeanwhile);
        *log.broken.lock().unwrap() = None;
        let count = log.calls().len();
        thread::sleep(Duration::from_millis(60));
        assert_eq!(log.calls().len(), count);
        assert_eq!(live.send(&frame(2)), Err(Error::ChangedMeanwhile));
    }

    #[test]
    fn a_look_chosen_after_the_other_app_wins_at_once() {
        let log = Log::default();
        let mut live = log.live();
        live.send(&frame(1)).unwrap();
        log.until(|calls| calls.len() > 2);
        *log.broken.lock().unwrap() = Some(Error::ChangedMeanwhile);
        wait_for_failure(&live, Error::ChangedMeanwhile);
        *log.broken.lock().unwrap() = None;
        thread::sleep(Choice::SILENCE);
        live.send(&frame(2)).unwrap();
        log.until(|calls| calls.last() == Some(&Call::Sent(frame(2).zones)));
    }

    #[test]
    fn a_choice_is_a_different_frame_after_a_silence() {
        let start = Instant::now();
        let mut choice = Choice::default();
        let (red, blue) = ([Rgb(9, 0, 0)], [Rgb(0, 0, 9)]);
        assert!(!choice.is_new_at(&red, start));
        // Animacja.
        assert!(!choice.is_new_at(&blue, start + Duration::from_millis(100)));
        // Ta sama klatka jeszcze raz, np. po uśpieniu komputera.
        assert!(!choice.is_new_at(&blue, start + Duration::from_secs(60)));
        assert!(choice.is_new_at(&red, start + Duration::from_secs(120)));
    }

    #[test]
    fn a_changed_address_reconnects_at_once() {
        let log = Log::default();
        let mut live = log.live();
        live.send(&frame(1)).unwrap();
        log.until(|calls| calls.len() > 2);
        log.stale.store(true, SeqCst);
        let connected = |calls: &[Call]| calls.iter().filter(|c| **c == Call::Connected).count();
        log.until(|calls| connected(calls) == 2);
        wait_for_failure(&live, Error::Unavailable);
        assert_eq!(live.send(&frame(2)), Err(Error::Unavailable));
    }

    #[test]
    fn the_first_state_is_kept_until_it_is_restored() {
        static BEFORE: Before<u8> = Before::new();
        BEFORE.set("a", 1);
        BEFORE.set("b", 2);
        BEFORE.set("a", 3);
        assert_eq!((BEFORE.get("a"), BEFORE.get("b")), (Some(3), Some(2)));
        BEFORE.forget("a");
        assert_eq!((BEFORE.get("a"), BEFORE.get("b")), (None, Some(2)));
    }
}
