//! Obraz głównego monitora tylko na żądanie aktywnego efektu.
//! Wszystkie programy NGine korzystają z jednej ramki. Brak zapisu na dysk.
//!
//! Zwykłą drogą jest powielanie pulpitu na karcie graficznej. Gdy Windows go
//! odmawia powielania na dostępnym pulpicie, czyta GDI, a powielanie wraca
//! samo po coraz dłuższych przerwach.
use super::ImageFrame;
use shared::Channel;
use std::sync::{Arc, Mutex, MutexGuard};
use std::time::{Duration, Instant};

mod color;
mod duplication;
mod gdi;
mod gpu;
mod monitor;
mod shared;
#[cfg(test)]
mod tests;

/// Najszybciej 120 obrazów na sekundę. Zwykle rzadziej, bo o tempie decydują
/// pytania, a nieruchomy pulpit nie daje nowych obrazów.
const PERIOD: Duration = Duration::from_nanos(1_000_000_000 / 120);
/// GDI kosztuje wielokrotnie więcej, więc zostaje przy 12 obrazach.
const GDI_PERIOD: Duration = Duration::from_millis(84);
/// Tyle wątek śpi w oczekiwaniu na zmianę pulpitu.
const STILL: Duration = Duration::from_millis(200);
/// Tyle po ostatnim pytaniu trzymamy urządzenie. Najwolniejsze integracje
/// pytają co kilkaset milisekund.
const IDLE: Duration = Duration::from_secs(3);

/// Tak często program, który nie czyta sam, sprawdza, czy jeszcze ktoś go pyta.
/// Prawo do odczytu po innym programie przejmuje od razu.
const WATCH: Duration = Duration::from_millis(500);
/// Po tylu sprawdzeniach bez znaku życia program z prawem do odczytu uznajemy
/// za zawieszony i czytamy sami.
const DEAF: u32 = 10;

/// Pytania jednego programu, jego kopia obrazu i wątek.
struct Program {
    name: &'static str,
    open: &'static (dyn Fn() -> Box<dyn Eye> + Sync),
    idle: Duration,
    watch: Duration,
    state: Mutex<State>,
}

static THIS: Program = Program::new("NGineHub.Screen", &|| Box::<Source>::default());

struct State {
    feeds: usize,
    asked: Option<Instant>,
    is_running: bool,
    /// Otwarty tylko wtedy, gdy ktoś pyta.
    channel: Option<Arc<Channel>>,
    /// Numer obrazu, który mamy.
    seen: u64,
    picture: Option<ImageFrame>,
}

impl State {
    const fn new() -> Self {
        Self {
            feeds: 0,
            asked: None,
            is_running: false,
            channel: None,
            seen: 0,
            picture: None,
        }
    }

    fn join(&mut self, channel: Option<Channel>) {
        self.channel = channel.map(Arc::new);
        self.seen = 0;
    }

    fn stop(&mut self) {
        *self = Self {
            feeds: self.feeds,
            ..Self::new()
        };
    }

    /// Sprawdzenie i zgaszenie dzieją się pod jedną blokadą, więc pytanie
    /// zadane w trakcie sprzątania nie zostanie bez odpowiedzi.
    fn finish(&mut self, idle: Duration) -> bool {
        let is_wanted = self.feeds > 0 && self.asked.is_some_and(|at| at.elapsed() < idle);
        if !is_wanted {
            self.stop();
        }
        !is_wanted
    }
}

impl Program {
    const fn new(name: &'static str, open: &'static (dyn Fn() -> Box<dyn Eye> + Sync)) -> Self {
        Self {
            name,
            open,
            idle: IDLE,
            watch: WATCH,
            state: Mutex::new(State::new()),
        }
    }

    fn state(&self) -> MutexGuard<'_, State> {
        self.state.lock().unwrap_or_else(|error| error.into_inner())
    }

    fn latest(&'static self) -> Option<ImageFrame> {
        let mut state = self.state();
        state.asked = Some(Instant::now());
        if state.channel.is_none() {
            state.join(self.connect());
        }
        let channel = state.channel.as_ref()?;
        let news = channel.read(state.seen);
        channel.ask();
        if let Some((seen, picture)) = news {
            state.seen = seen;
            state.picture = picture;
        }
        let picture = state.picture.clone();
        if !std::mem::replace(&mut state.is_running, true) {
            drop(state);
            let worker = std::thread::Builder::new().name("rgb-screen".into());
            if worker.spawn(|| self.run()).is_err() {
                self.state().stop();
            }
        }
        picture
    }

    /// Bez wspólnego odczytu program czyta sam, tak jak przed jego dodaniem.
    fn connect(&self) -> Option<Channel> {
        let shared = Channel::shared(self.name).inspect_err(|error| {
            let why = error.code();
            crate::trace::error("screen", format_args!("no shared capture: {why}"));
        });
        shared.or_else(|_| Channel::private()).ok()
    }

    fn run(&self) {
        let _crashed = Crashed(self);
        monitor::use_real_pixels();
        let mut heard = Heard::default();
        while let Some(channel) = self.current() {
            if let Some(owner) = channel.own(self.watch) {
                self.capture(&channel, &owner);
            } else if heard.is_deaf(&channel) {
                crate::trace::error("screen", "the capturing program hangs, capturing here");
                self.state().join(Channel::private().ok());
            }
            if self.state().finish(self.idle) {
                return;
            }
        }
        self.state().stop();
    }

    fn current(&self) -> Option<Arc<Channel>> {
        self.state().channel.clone()
    }

    /// Czyta, dopóki pyta ktokolwiek, także gdy ten program już nie pyta.
    /// Oddanie prawa kosztowałoby drugi program nowe urządzenie i przerwę.
    fn capture(&self, channel: &Channel, owner: &shared::Owner) {
        let mut eye = (self.open)();
        let mut pace = Pace::default();
        let show = |step, eye: &dyn Eye| {
            if let Step::New(picture) = step {
                owner.publish(picture.as_ref(), &eye.path());
            }
        };
        let mut is_asked = channel.is_asked(self.idle);
        while is_asked {
            let deadline = Instant::now() + self.idle;
            std::thread::sleep(pace.wait(Instant::now()));
            let step = eye.look();
            show(step, &*eye);
            owner.beat();
            pace.mark(Instant::now());
            is_asked = false;
            // Wynik zajętej karty odbieramy od razu, a nie przy następnym
            // pytaniu, które u wolnych integracji przychodzi dużo później.
            while !is_asked && eye.is_busy() && Instant::now() < deadline {
                let step = eye.collect();
                show(step, &*eye);
                is_asked = channel.is_asked(Duration::ZERO);
            }
            is_asked =
                is_asked || channel.is_asked(deadline.saturating_duration_since(Instant::now()));
        }
        // Stary obraz nie wraca po dłuższej przerwie.
        owner.publish(None, "");
        // Najpierw zwalniamy kartę, a dopiero potem prawo do odczytu.
        drop(eye);
    }
}

/// Co słychać od programu, który czyta za nas.
#[derive(Default)]
struct Heard {
    beat: u64,
    silence: u32,
    path: String,
}

impl Heard {
    fn is_deaf(&mut self, channel: &Channel) -> bool {
        if let Some(path) = channel.path().filter(|path| *path != self.path) {
            crate::trace::note("screen", format_args!("from another program: {path}"));
            self.path = path;
        }
        let beat = channel.beat();
        self.silence = if beat == self.beat {
            self.silence + 1
        } else {
            0
        };
        self.beat = beat;
        self.silence >= DEAF
    }
}

pub(super) struct Feed(&'static Program);

impl Feed {
    fn of(program: &'static Program) -> Self {
        program.state().feeds += 1;
        Self(program)
    }

    /// Nigdy nie czeka: oddaje ostatni obraz i zamawia następny.
    pub(super) fn latest(&self) -> Option<ImageFrame> {
        self.0.latest()
    }
}

impl Default for Feed {
    fn default() -> Self {
        Self::of(&THIS)
    }
}

impl Drop for Feed {
    fn drop(&mut self) {
        self.0.state().feeds -= 1;
    }
}

/// Po awarii wątku następne pytanie ma prawo uruchomić nowy.
struct Crashed<'a>(&'a Program);

impl Drop for Crashed<'_> {
    fn drop(&mut self) {
        if std::thread::panicking() {
            self.0.state().stop();
        }
    }
}

/// Równe tempo mimo tego, że `sleep` budzi się trochę za późno.
#[derive(Default)]
struct Pace {
    next: Option<Instant>,
}

impl Pace {
    fn wait(&self, now: Instant) -> Duration {
        self.next
            .map_or(Duration::ZERO, |next| next.saturating_duration_since(now))
    }

    fn mark(&mut self, now: Instant) {
        // Spóźnienie nadrabiamy najwyżej do bieżącej chwili, bez serii odczytów.
        self.next = Some(
            self.next
                .map_or(now + PERIOD, |next| (next + PERIOD).max(now)),
        );
    }
}

/// Coraz dłuższe przerwy między próbami, żeby odmowa Windows nic nie kosztowała.
#[derive(Default)]
struct Retry {
    failures: u32,
    due: Option<Instant>,
}

impl Retry {
    const FIRST: Duration = Duration::from_millis(250);
    const LONGEST: Duration = Duration::from_secs(30);
    /// Sesja, która trwała tyle, nie jest serią awarii.
    const STABLE: Duration = Duration::from_secs(10);

    fn pause(failures: u32) -> Duration {
        let doubled = 1 << failures.saturating_sub(1).min(10);
        (Self::FIRST * doubled).min(Self::LONGEST)
    }

    fn is_due(&self, now: Instant) -> bool {
        self.due.is_none_or(|due| now >= due)
    }

    fn failed(&mut self, now: Instant) {
        self.failures = self.failures.saturating_add(1);
        self.due = Some(now + Self::pause(self.failures));
    }

    /// Zmiana trybu ekranu zrywa każdą sesję, więc po dłuższej pracy pierwsza
    /// próba jest od razu.
    fn lost(&mut self, now: Instant, lived: Duration) {
        if lived >= Self::STABLE {
            *self = Self::default();
        } else {
            self.failed(now);
        }
    }

    /// Przerwa bez winy karty nie wydłuża następnych.
    fn wait(&mut self, now: Instant) {
        self.due = Some(now + Self::FIRST);
    }
}

enum Step {
    /// Nic nowego, zostaje poprzedni obraz.
    Same,
    /// `None`, gdy obrazu nie da się odczytać.
    New(Option<ImageFrame>),
}

/// Sposób na obraz pulpitu. Testy podstawiają własny.
trait Eye {
    /// Czeka na zmianę pulpitu najwyżej `STILL`.
    fn look(&mut self) -> Step;
    /// Czy karta ma jeszcze zleconą pracę.
    fn is_busy(&self) -> bool;
    fn collect(&mut self) -> Step;
    /// Opis dla innych programów, które korzystają z tego obrazu.
    fn path(&self) -> String;
}

/// Droga, którą przychodzi obraz. Do dziennika trafiają tylko jej zmiany.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
enum Path {
    #[default]
    Unknown,
    Duplication(String),
    Gdi,
    /// Ekran blokady albo UAC.
    Secure,
    Blind,
}

#[derive(Default)]
struct Source {
    session: Option<duplication::Session>,
    retry: Retry,
    path: Path,
    /// Ostatni powód, dla którego nie ma powielania.
    refusal: Option<windows::core::Error>,
    gdi_due: Option<Instant>,
}

impl Eye for Source {
    fn look(&mut self) -> Step {
        self.look_with(
            Instant::now(),
            monitor::is_readable,
            duplication::Session::open,
            gdi::sample,
        )
    }

    fn is_busy(&self) -> bool {
        self.session
            .as_ref()
            .is_some_and(duplication::Session::is_busy)
    }

    fn collect(&mut self) -> Step {
        let Some(session) = &mut self.session else {
            return Step::Same;
        };
        match session.collect(PERIOD) {
            Ok(None) => Step::Same,
            Ok(picture) => {
                if let Some(text) = session.describe() {
                    self.follow(Path::Duplication(text));
                }
                Step::New(picture)
            }
            Err(error) => self.lose(error, monitor::is_readable()),
        }
    }

    fn path(&self) -> String {
        match &self.path {
            Path::Unknown => String::new(),
            Path::Duplication(text) => text.clone(),
            Path::Gdi => "GDI".into(),
            Path::Secure => "secure desktop".into(),
            Path::Blind => "no picture".into(),
        }
    }
}

impl Source {
    fn secure(&mut self, now: Instant) -> Step {
        self.retry.wait(now);
        self.gdi_due = None;
        self.follow(Path::Secure);
        Step::New(None)
    }

    fn denied(error: &windows::core::Error) -> bool {
        use windows::Win32::Foundation::E_ACCESSDENIED;
        use windows::Win32::Graphics::Dxgi::DXGI_ERROR_ACCESS_DENIED;
        matches!(error.code(), E_ACCESSDENIED | DXGI_ERROR_ACCESS_DENIED)
    }

    fn look_with(
        &mut self,
        now: Instant,
        readable: impl Fn() -> bool,
        open: impl FnOnce() -> windows::core::Result<duplication::Session>,
        sample: impl FnOnce() -> Option<ImageFrame>,
    ) -> Step {
        if self.session.is_none() && self.retry.is_due(now) {
            if !readable() {
                return self.secure(now);
            }
            if self.path == Path::Secure {
                self.path = Path::Unknown;
            }
            match open() {
                Ok(session) => {
                    self.session = Some(session);
                    self.refusal = None;
                }
                Err(error) if Self::denied(&error) => return self.secure(now),
                Err(error) => {
                    self.refusal = Some(error);
                    self.retry.failed(now);
                }
            }
        }
        if let Some(session) = &mut self.session {
            return match session.send(STILL) {
                Ok(()) => self.collect(),
                Err(error) => self.lose(error, readable()),
            };
        }
        if self.path == Path::Secure || self.gdi_due.is_some_and(|due| now < due) {
            return Step::Same;
        }
        // Sprawdzamy także w przerwie między próbami DXGI. Pulpit może
        // się zmienić w trakcie czytania, wtedy odrzucamy cały wynik.
        if !readable() {
            return self.secure(now);
        }
        self.gdi_due = Some(now + GDI_PERIOD);
        let picture = sample();
        if !readable() {
            return self.secure(now);
        }
        self.follow(if picture.is_some() {
            Path::Gdi
        } else {
            Path::Blind
        });
        Step::New(picture)
    }

    /// Poprzedni obraz zostaje do czasu, aż odpowie nowa sesja albo GDI.
    fn lose(&mut self, error: windows::core::Error, readable: bool) -> Step {
        if let Some(session) = self.session.take() {
            self.retry.lost(Instant::now(), session.opened.elapsed());
        }
        if !readable || Self::denied(&error) {
            return self.secure(Instant::now());
        }
        self.refusal = Some(error);
        Step::Same
    }

    fn follow(&mut self, path: Path) {
        if self.path == path {
            return;
        }
        match &path {
            Path::Unknown => {}
            Path::Duplication(text) => crate::trace::note("screen", text),
            Path::Gdi => {
                // Sam kod, bo opis Windows podaje w języku użytkownika.
                let why = self.refusal.as_ref().map(|error| error.code().to_string());
                let why = why.unwrap_or_else(|| "the desktop is not readable".into());
                crate::trace::error("screen", format_args!("no duplication, using GDI: {why}"));
            }
            Path::Secure => crate::trace::note("screen", "secure desktop, no picture"),
            Path::Blind => crate::trace::error("screen", "no picture from GDI either"),
        }
        self.path = path;
    }
}
