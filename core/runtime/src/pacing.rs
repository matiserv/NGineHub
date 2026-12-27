//! Rytm klatek. Każde urządzenie ma własne terminy liczone od poprzedniego
//! terminu, a nie od końca pracy, więc wolne wysyłanie nie rozciąga
//! harmonogramu. Przegapione terminy przepadają, a między terminami i podczas
//! postoju wątek śpi, dopóki nie obudzi go czas albo `Waker`.

use std::{
    collections::BTreeMap,
    sync::{Arc, Condvar, Mutex, MutexGuard, PoisonError, Weak},
    time::{Duration, Instant},
};

use serde::{Deserialize, Serialize};

/// 120 klatek na sekundę. Szybszych zmian nie widać, a zajmują łącze i procesor.
pub const FASTEST: Duration = Duration::from_nanos(1_000_000_000 / 120);
/// Efekt, który tylko czeka na klawisz albo dźwięk, wystarczy liczyć w tym
/// tempie. Pierwsza zmiana przywraca pełne.
const RELAXED: Duration = Duration::from_millis(40);
const QUIET: Duration = Duration::from_secs(1);
/// Dłuższa przerwa między klatkami to postój, a nie tempo. Tak samo liczy `trace`.
/// Zegar biegnie też w uśpionym komputerze, więc dłuższa praca albo spóźnienie
/// to zwykle właśnie sen.
const STILL: Duration = Duration::from_secs(1);

fn lock<T>(mutex: &Mutex<T>) -> MutexGuard<'_, T> {
    mutex.lock().unwrap_or_else(PoisonError::into_inner)
}

/// Terminy klatek jednego urządzenia. Czas podaje wołający, więc testy mają
/// własny zegar.
pub struct Pace {
    interval: Duration,
    /// Wygładzony czas pracy nad klatką.
    cost: Duration,
    next: Option<Instant>,
    /// Poprzednia klatka była częścią animacji, więc `next` to jej ciąg dalszy.
    moving: bool,
    sent: Option<Instant>,
    shortest: Duration,
    previous_drops: u64,
    gauge: Arc<Mutex<Gauge>>,
}

impl Pace {
    /// `device` to klucz z `lights::key`. Ponownie otwarte urządzenie dopisuje
    /// się do tych samych pomiarów.
    pub fn new(device: &str) -> Self {
        let mut gauges = lock(&GAUGES);
        let expired = |gauge: &&Arc<Mutex<Gauge>>| {
            Arc::strong_count(gauge) == 1
                && lock(gauge)
                    .closed
                    .is_some_and(|at| at.elapsed() >= RETENTION)
        };
        let gauge = if let Some(gauge) = gauges.get(device).filter(|g| !expired(g)) {
            gauge.clone()
        } else {
            prune(&mut gauges);
            gauges.entry(device.to_owned()).or_default().clone()
        };
        Self {
            interval: RELAXED,
            cost: Duration::ZERO,
            next: None,
            moving: false,
            sent: None,
            shortest: FASTEST,
            previous_drops: 0,
            gauge,
        }
    }

    /// `interval` to przerwa wybrana dla urządzenia, a `shortest` najkrótsza,
    /// jaką znosi. Zmiana działa od następnego terminu.
    pub fn tune(&mut self, interval: Duration, shortest: Duration) {
        self.shortest = shortest.max(FASTEST);
        self.interval = interval.max(self.shortest);
        let mut gauge = lock(&self.gauge);
        (gauge.interval, gauge.shortest) = (self.interval, shortest.max(FASTEST));
    }

    /// Przed tym terminem urządzenie nie dostaje następnej klatki. `None`: można
    /// od razu.
    pub fn next(&self) -> Option<Instant> {
        self.next
    }

    pub fn is_due(&self, now: Instant) -> bool {
        self.next.is_none_or(|at| at <= now)
    }

    /// Przyjęcie do kolejki utrzymuje tempo efektu, ale nie jest transmisją.
    pub fn posted(&mut self, start: Instant) {
        lock(&self.gauge).posted += 1;
        self.sent = Some(start);
    }

    /// Zakończone powodzeniem wywołanie sterownika, także po drugiej stronie kolejki.
    pub fn sent(&mut self, start: Instant, end: Instant) {
        lock(&self.gauge).sent(start, end - start);
        self.sent = Some(start);
    }

    pub fn repeated(&mut self, start: Instant, end: Instant) {
        let mut gauge = lock(&self.gauge);
        gauge.sent(start, end - start);
        gauge.repeated += 1;
        self.sent = Some(start);
    }

    /// Klatki zastąpione nowszą, zanim zdążyły wyjść, od otwarcia urządzenia.
    pub fn dropped(&mut self, total: u64) {
        let delta = total.checked_sub(self.previous_drops).unwrap_or(total);
        lock(&self.gauge).dropped += delta;
        self.previous_drops = total;
    }

    /// Zapomina terminy i pomiary sprzed uśpienia komputera. Następna klatka
    /// może iść od razu.
    pub fn restart(&mut self) {
        (self.next, self.sent) = (None, None);
        lock(&self.gauge).previous = None;
        (self.cost, self.moving) = (Duration::ZERO, false);
    }

    /// Kończy pracę rozpoczętą o `start` i wyznacza następny termin. `moving`
    /// oznacza, że obraz sam się zmienia.
    pub fn finish(&mut self, start: Instant, end: Instant, moving: bool) {
        let is_ours = |at: &Instant| self.moving && *at <= start && start - *at < STILL;
        let planned = self.next.filter(is_ours);
        // Pojedyncze zawieszenie ledwie zmienia średnią, a stale wolne łącze
        // obniża tempo na tyle, żeby zostało trochę ciszy.
        let work = end - start;
        self.cost = (self.cost * 7 + work.min(STILL)) / 8;
        let interval = self.pace(start).max(self.cost * 4 / 3);
        let since = planned.unwrap_or(start);
        // Spóźniona albo długo wysyłana klatka przesuwa następną. Sprzęt nigdy
        // nie dostaje dwóch jedna za drugą.
        let ready = (end + interval / 4).max(start + interval * 7 / 8);
        // Tylko cel wolno nadrobić. Granica sprzętowa liczy się od chwili
        // przekazania konkretnej klatki, również przy kilku wyjściach w partii.
        let mut next = (since + interval).max(ready);
        if let Some(at) = self.sent {
            next = next.max(at + self.shortest);
        }
        if moving && work < STILL {
            let missed = (next - since).as_nanos() / interval.as_nanos() - 1;
            lock(&self.gauge).skipped += missed as u64;
        }
        if let Some(planned) = planned {
            lock(&self.gauge).late(start - planned);
        }
        self.next = Some(next);
        self.moving = moving;
    }

    fn pace(&self, now: Instant) -> Duration {
        match self.sent {
            Some(at) if now.saturating_duration_since(at) < QUIET => self.interval,
            _ => self.interval.max(RELAXED),
        }
    }
}

/// Tyle ostatnich spóźnień wystarcza na p99.
const LATENESS: usize = 256;

#[derive(Default)]
struct Gauge {
    interval: Duration,
    shortest: Duration,
    frames: u64,
    posted: u64,
    repeated: u64,
    previous: Option<Instant>,
    closed: Option<Instant>,
    /// Czas, w którym klatki szły jedna za drugą, i liczba tych przerw.
    span: Duration,
    gaps: u64,
    skipped: u64,
    dropped: u64,
    took: Duration,
    slowest: Duration,
    late: Vec<u32>,
    latest: usize,
    late_max: u32,
}

impl Gauge {
    fn sent(&mut self, start: Instant, took: Duration) {
        let previous = self.previous.replace(start);
        let took = took.min(STILL);
        self.frames += 1;
        self.took += took;
        self.slowest = self.slowest.max(took);
        let gap = previous.map(|at| start.saturating_duration_since(at));
        if let Some(gap) = gap.filter(|gap| *gap < STILL) {
            self.span += gap;
            self.gaps += 1;
        }
    }

    fn late(&mut self, by: Duration) {
        let by = micros(by);
        self.late_max = self.late_max.max(by);
        if self.late.len() < LATENESS {
            self.late.push(by);
        } else {
            self.late[self.latest] = by;
            self.latest = (self.latest + 1) % LATENESS;
        }
    }

    fn stats(&self, device: &str) -> Stats {
        let mut late = self.late.clone();
        late.sort_unstable();
        let place = (late.len() * 99).div_ceil(100).saturating_sub(1);
        let mean = |total: Duration| micros(total / self.frames.clamp(1, u32::MAX.into()) as u32);
        Stats {
            device: device.to_owned(),
            interval: micros(self.interval),
            shortest: micros(self.shortest),
            frames: self.frames,
            posted: self.posted,
            repeated: self.repeated,
            inactive: false,
            rate: (!self.span.is_zero()).then(|| self.gaps as f64 / self.span.as_secs_f64()),
            skipped: self.skipped,
            dropped: self.dropped,
            late_p99: late.get(place).copied().unwrap_or_default(),
            late_max: self.late_max,
            took: mean(self.took),
            slowest: micros(self.slowest),
        }
    }
}

fn micros(time: Duration) -> u32 {
    time.as_micros().try_into().unwrap_or(u32::MAX)
}

static GAUGES: Mutex<BTreeMap<String, Arc<Mutex<Gauge>>>> = Mutex::new(BTreeMap::new());

impl Drop for Pace {
    fn drop(&mut self) {
        // Tylko nieaktywny licznik korzysta z tej daty. Ustawiaj także przy
        // równoczesnym zamykaniu dwóch użytkowników tego samego urządzenia.
        lock(&self.gauge).closed = Some(Instant::now());
    }
}

const HISTORY: usize = 64;
const RETENTION: Duration = Duration::from_secs(300);

/// Wywoływane przy rejestracji i odczycie, nigdy podczas wysyłania klatki.
fn prune(gauges: &mut BTreeMap<String, Arc<Mutex<Gauge>>>) {
    let mut inactive = Vec::new();
    gauges.retain(|key, gauge| {
        if Arc::strong_count(gauge) == 1 {
            let at = lock(gauge).closed.unwrap_or_else(Instant::now);
            if at.elapsed() >= RETENTION {
                return false;
            }
            inactive.push((at, key.clone()));
        }
        true
    });
    if inactive.len() > HISTORY {
        inactive.sort_unstable();
        let excess = inactive.len() - HISTORY;
        for (_, key) in inactive.into_iter().take(excess) {
            gauges.remove(&key);
        }
    }
}

/// Pomiary urządzenia w okresie przechowywania. Czasy w mikrosekundach.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct Stats {
    /// Klucz z `lights::key`. Zawiera numer egzemplarza, a w lampach WLED adres
    /// MAC, więc w raporcie musi go zastąpić kolejny numer.
    pub device: String,
    /// Przerwa, do której dążymy, i najkrótsza, jaką znosi urządzenie.
    pub interval: u32,
    pub shortest: u32,
    pub frames: u64,
    /// Przyjęcia do kolejki, bez utożsamiania ich z wysłaniem klatki.
    #[serde(default)]
    pub posted: u64,
    /// Powtórki są częścią frames.
    #[serde(default)]
    pub repeated: u64,
    #[serde(default)]
    pub inactive: bool,
    /// Klatki na sekundę w czasie animacji.
    pub rate: Option<f64>,
    /// Terminy, które przepadły, bo poprzednia klatka trwała za długo. Postój
    /// dłuższy niż sekunda się nie liczy.
    pub skipped: u64,
    /// Klatki, które wątek sieciowy zastąpił nowszymi.
    pub dropped: u64,
    /// Spóźnienie wobec terminu: p99 z ostatnich klatek i największe.
    pub late_p99: u32,
    pub late_max: u32,
    /// Czas wysyłania klatki: średni i najdłuższy. Sekunda znaczy też więcej.
    pub took: u32,
    pub slowest: u32,
}

/// Tempo dzielimy przez niezerowy czas, więc nigdy nie jest NaN.
impl Eq for Stats {}

/// Rytm wszystkich urządzeń, którym świeci ten proces.
pub fn stats() -> Vec<Stats> {
    let mut gauges = lock(&GAUGES);
    prune(&mut gauges);
    gauges
        .iter()
        .map(|(key, gauge)| {
            let mut stats = lock(gauge).stats(key);
            stats.inactive = Arc::strong_count(gauge) == 1;
            stats
        })
        .collect()
}

struct Bell {
    rung: Mutex<bool>,
    changed: Condvar,
    /// Bez tych uchwytów, np. w starym Windows, budzi zwykły zegar systemu.
    #[cfg(windows)]
    precise: Option<win::Precise>,
}

/// Budzik jednego wątku. Dzwonek sprzed zaśnięcia nie przepada.
pub struct Alarm(Arc<Bell>);

#[derive(Clone)]
pub struct Waker(Arc<Bell>);

/// Nie trzyma budzika wątku, który już się skończył.
#[derive(Clone)]
pub(crate) struct WeakWaker(Weak<Bell>);

impl WeakWaker {
    pub fn upgrade(&self) -> Option<Waker> {
        self.0.upgrade().map(Waker)
    }
}

impl Waker {
    pub fn wake(&self) {
        #[cfg(windows)]
        if let Some(precise) = &self.0.precise {
            return precise.ring();
        }
        *lock(&self.0.rung) = true;
        self.0.changed.notify_one();
    }

    pub(crate) fn downgrade(&self) -> WeakWaker {
        WeakWaker(Arc::downgrade(&self.0))
    }
}

impl Default for Alarm {
    fn default() -> Self {
        Self(Arc::new(Bell {
            rung: Mutex::new(false),
            changed: Condvar::new(),
            #[cfg(windows)]
            precise: win::Precise::new(),
        }))
    }
}

impl Alarm {
    pub fn waker(&self) -> Waker {
        Waker(self.0.clone())
    }

    /// Śpi do terminu albo do dzwonka. `true`, gdy obudził dzwonek.
    pub fn wait(&self, until: Instant) -> bool {
        #[cfg(windows)]
        if let Some(precise) = &self.0.precise {
            return precise.wait(until);
        }
        let mut rung = lock(&self.0.rung);
        while !*rung {
            let left = until.saturating_duration_since(Instant::now());
            if left.is_zero() {
                return false;
            }
            let waited = self.0.changed.wait_timeout(rung, left);
            rung = waited.unwrap_or_else(PoisonError::into_inner).0;
        }
        std::mem::take(&mut *rung)
    }
}

/// Zwykłe czekanie w Windows kończy się dopiero z tyknięciem zegara, czyli co
/// 15,6 ms. `timeBeginPeriod` przyspieszyłby go całemu systemowi, a ten rodzaj
/// zegara dotyczy tylko jednego wątku.
#[cfg(windows)]
mod win {
    use super::*;
    use std::os::windows::io::{AsRawHandle, FromRawHandle, OwnedHandle};
    use windows::Win32::{
        Foundation::{HANDLE, WAIT_FAILED, WAIT_OBJECT_0},
        System::Threading::{
            CREATE_WAITABLE_TIMER_HIGH_RESOLUTION, CreateEventW, CreateWaitableTimerExW, INFINITE,
            SetEvent, SetWaitableTimer, TIMER_ALL_ACCESS, WaitForMultipleObjects,
        },
    };

    pub(super) struct Precise {
        bell: OwnedHandle,
        timer: OwnedHandle,
    }

    fn raw(handle: &OwnedHandle) -> HANDLE {
        HANDLE(handle.as_raw_handle())
    }

    impl Precise {
        /// `None` przed Windows 10 1803.
        pub fn new() -> Option<Self> {
            let precise = CREATE_WAITABLE_TIMER_HIGH_RESOLUTION;
            // SAFETY: oba uchwyty są nowe i od razu należą do OwnedHandle.
            unsafe {
                let bell = CreateEventW(None, false, false, None).ok()?;
                let bell = OwnedHandle::from_raw_handle(bell.0);
                let timer = CreateWaitableTimerExW(None, None, precise, TIMER_ALL_ACCESS.0).ok()?;
                let timer = OwnedHandle::from_raw_handle(timer.0);
                Some(Self { bell, timer })
            }
        }

        pub fn ring(&self) {
            // SAFETY: uchwyt żyje tak długo jak `self`.
            let _ = unsafe { SetEvent(raw(&self.bell)) };
        }

        pub fn wait(&self, until: Instant) -> bool {
            let left = until.saturating_duration_since(Instant::now());
            // Ujemna wartość to czas od teraz, w setkach nanosekund. Zero budzi
            // od razu, ale najpierw liczy się dzwonek.
            let ticks = i64::try_from(left.as_nanos().div_ceil(100)).unwrap_or(i64::MAX);
            let handles = [raw(&self.bell), raw(&self.timer)];
            // SAFETY: wartość żyje do końca wywołania, a uchwyt tak długo jak `self`.
            if unsafe { SetWaitableTimer(handles[1], &-ticks, 0, None, None, false) }.is_err() {
                std::thread::sleep(left.min(RELAXED));
                return false;
            }
            // SAFETY: oba uchwyty żyją do końca czekania.
            let woken = unsafe { WaitForMultipleObjects(&handles, false, INFINITE) };
            if woken == WAIT_FAILED {
                // Pętla bez przerwy zajęłaby cały rdzeń.
                std::thread::sleep(RELAXED);
            }
            woken == WAIT_OBJECT_0
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::thread;

    const MS: Duration = Duration::from_millis(1);

    /// Udawany czas i urządzenie, którego klatka trwa `cost`.
    struct Fake {
        pace: Pace,
        name: String,
        now: Instant,
        starts: Vec<Instant>,
    }

    impl Fake {
        fn new(name: &str, interval: Duration) -> Self {
            let name = format!("test/pacing/{name}");
            let mut pace = Pace::new(&name);
            pace.tune(interval, Duration::ZERO);
            Self {
                pace,
                name,
                now: Instant::now(),
                starts: Vec::new(),
            }
        }

        /// Budzi się w terminie z opóźnieniem `late` i wysyła klatkę.
        fn frame(&mut self, late: Duration, cost: Duration) {
            self.now = self.pace.next().map_or(self.now, |at| at.max(self.now)) + late;
            assert!(self.pace.is_due(self.now));
            let end = self.now + cost;
            self.starts.push(self.now);
            self.pace.sent(self.now, end);
            self.pace.finish(self.now, end, true);
            self.now = end;
        }

        fn gaps(&self) -> Vec<Duration> {
            self.starts.windows(2).map(|w| w[1] - w[0]).collect()
        }

        fn stats(&self) -> Stats {
            let all = stats();
            all.into_iter().find(|one| one.device == self.name).unwrap()
        }
    }

    #[test]
    fn deadlines_count_from_the_previous_deadline_and_not_from_the_end_of_work() {
        let mut fake = Fake::new("grid", 40 * MS);
        fake.frame(Duration::ZERO, 10 * MS);
        let first = fake.starts[0];
        for n in 1..=100 {
            // Każda pobudka spóźnia się trochę, a błędy się nie dodają.
            fake.frame(MS, 10 * MS);
            assert_eq!(fake.starts[n], first + 40 * MS * n as u32 + MS);
        }
        let stats = fake.stats();
        assert_eq!((stats.frames, stats.skipped), (101, 0));
        assert_eq!((stats.late_p99, stats.late_max), (1000, 1000));
        assert_eq!((stats.took, stats.slowest), (10_000, 10_000));
        assert!((24.9..25.1).contains(&stats.rate.unwrap()));
    }

    #[test]
    fn missed_deadlines_are_skipped_and_never_replayed() {
        let mut fake = Fake::new("skip", 40 * MS);
        fake.frame(Duration::ZERO, MS);
        // Wątek nie dostał procesora przez pół sekundy.
        fake.frame(500 * MS, MS);
        let late = fake.now - MS;
        for _ in 0..20 {
            fake.frame(Duration::ZERO, MS);
        }
        let gaps = fake.gaps();
        assert!(gaps[1..].iter().all(|gap| *gap >= 35 * MS), "{gaps:?}");
        assert_eq!(fake.starts[20] - fake.starts[2], 40 * MS * 18);
        assert_eq!(fake.starts[1], late);
        assert_eq!(fake.stats().skipped, 12);
    }

    #[test]
    fn a_slow_device_lowers_its_rate_smoothly_and_recovers() {
        let mut fake = Fake::new("slow", 20 * MS);
        for _ in 0..20 {
            fake.frame(Duration::ZERO, 5 * MS);
        }
        assert_eq!(fake.gaps()[18], 20 * MS);
        for _ in 0..60 {
            fake.frame(Duration::ZERO, 45 * MS);
        }
        let slow = fake.gaps();
        // Zawsze zostaje chwila ciszy, a przerwy rosną po trochu.
        assert!(slow[20..].iter().all(|gap| *gap >= 50 * MS), "{slow:?}");
        assert!(slow[20..].iter().all(|gap| *gap <= 61 * MS), "{slow:?}");
        assert!(slow[21..].windows(2).all(|w| w[1] >= w[0]), "{slow:?}");
        for _ in 0..60 {
            fake.frame(Duration::ZERO, 5 * MS);
        }
        let back = &fake.gaps()[80..];
        assert!(back.windows(2).all(|w| w[1] <= w[0]), "{back:?}");
        assert_eq!(back.last(), Some(&(20 * MS)));
    }

    #[test]
    fn one_long_pause_does_not_slow_the_device_down_for_long() {
        let mut fake = Fake::new("hiccup", 40 * MS);
        for _ in 0..10 {
            fake.frame(Duration::ZERO, 5 * MS);
        }
        fake.frame(Duration::ZERO, 300 * MS);
        for _ in 0..10 {
            fake.frame(Duration::ZERO, 5 * MS);
        }
        let gaps = fake.gaps();
        assert!(gaps[15..].iter().all(|gap| *gap == 40 * MS), "{gaps:?}");
    }

    /// Drzemka, noc i urządzenie, które na długo przestało odpowiadać.
    const PAUSES: [Duration; 3] = [
        Duration::from_secs(10),
        Duration::from_secs(5 * 60),
        Duration::from_secs(8 * 60 * 60),
    ];

    #[test]
    fn a_long_pause_during_a_frame_does_not_hold_the_next_ones_back() {
        for pause in PAUSES {
            let mut fake = Fake::new(&format!("asleep/{pause:?}"), 40 * MS);
            for _ in 0..10 {
                fake.frame(Duration::ZERO, 5 * MS);
            }
            fake.frame(Duration::ZERO, pause);
            let woken = fake.now;
            assert!(fake.pace.next().unwrap() <= woken + 50 * MS);
            while fake.now < woken + 1500 * MS {
                fake.frame(Duration::ZERO, 5 * MS);
            }
            fake.frame(Duration::ZERO, 5 * MS);
            assert_eq!(fake.gaps().last(), Some(&(40 * MS)));
            let stats = fake.stats();
            assert_eq!((stats.late_max, stats.slowest), (0, 1_000_000));
            // Tylko zwykłe wychodzenie z wolniejszego tempa.
            assert!(stats.skipped < 10, "{}", stats.skipped);
            assert!(stats.rate.unwrap() > 15., "{:?}", stats.rate);
        }
    }

    #[test]
    fn a_long_pause_between_frames_is_neither_late_nor_skipped() {
        for pause in PAUSES {
            let mut fake = Fake::new(&format!("waiting/{pause:?}"), 40 * MS);
            for _ in 0..10 {
                fake.frame(Duration::ZERO, 5 * MS);
            }
            fake.frame(pause, 5 * MS);
            for _ in 0..10 {
                fake.frame(Duration::ZERO, 5 * MS);
            }
            assert!(fake.gaps()[10..].iter().all(|gap| *gap == 40 * MS));
            let stats = fake.stats();
            assert_eq!((stats.skipped, stats.late_max), (0, 0));
            assert!((24.9..25.1).contains(&stats.rate.unwrap()));
        }
    }

    #[test]
    fn a_restarted_device_gets_its_frame_at_once_and_at_full_pace() {
        let mut fake = Fake::new("restart", 40 * MS);
        for _ in 0..40 {
            fake.frame(Duration::ZERO, 200 * MS);
        }
        assert!(!fake.pace.is_due(fake.now));
        fake.pace.restart();
        assert!(fake.pace.is_due(fake.now));
        let now = fake.now;
        fake.frame(Duration::ZERO, 5 * MS);
        assert_eq!(fake.pace.next(), Some(now + 40 * MS));
    }

    #[test]
    fn an_effect_that_waits_for_a_key_is_checked_less_often() {
        let mut pace = Pace::new("test/pacing/quiet");
        pace.tune(FASTEST, Duration::ZERO);
        let start = Instant::now();
        pace.finish(start, start, true);
        assert_eq!(pace.next(), Some(start + RELAXED));
        let pressed = start + RELAXED;
        pace.sent(pressed, pressed);
        pace.finish(pressed, pressed, true);
        assert_eq!(pace.next(), Some(pressed + FASTEST));
        // Po sekundzie bez zmian wraca spokojne tempo.
        let mut at = pressed;
        while at < pressed + QUIET {
            at = pace.next().unwrap();
            pace.finish(at, at, true);
        }
        assert_eq!(pace.next(), Some(at + RELAXED));
    }

    #[test]
    fn the_device_limit_and_the_common_ceiling_cannot_be_exceeded() {
        let now = Instant::now();
        for (interval, shortest, expected) in [
            (FASTEST, 40 * MS, 40 * MS),
            (MS, Duration::ZERO, FASTEST),
            (33 * MS, FASTEST, 33 * MS),
        ] {
            let mut pace = Pace::new("test/pacing/limit");
            pace.tune(interval, shortest);
            pace.sent(now, now);
            pace.finish(now, now, false);
            assert_eq!(pace.next(), Some(now + expected));
        }
    }

    #[test]
    fn a_late_frame_never_shortens_the_hardware_interval_even_in_a_batch() {
        for ms in [25, 40, 60] {
            let period = ms * MS;
            let mut pace = Pace::new(&format!("test/min/{ms}"));
            pace.tune(period, period);
            let start = Instant::now();
            pace.sent(start, start + MS);
            pace.finish(start, start + MS, true);
            let late = start + period + 5 * MS;
            pace.sent(late + 3 * MS, late + 4 * MS);
            pace.finish(late, late + 4 * MS, true);
            assert!(pace.next().unwrap() >= late + 3 * MS + period);
        }
    }

    #[test]
    fn queue_and_transport_share_counts_across_reopens_without_counting_posts_as_sends() {
        let key = "test/shared/queued";
        let mut tx = Pace::new(key);
        let start = Instant::now();
        {
            let mut queue = Pace::new(key);
            queue.posted(start);
            queue.dropped(3);
            queue.dropped(4);
            assert_eq!(lock(&tx.gauge).frames, 0);
        }
        let mut queue = Pace::new(key);
        queue.dropped(2);
        tx.sent(start, start + MS);
        tx.repeated(start + 40 * MS, start + 41 * MS);
        let value = lock(&tx.gauge).stats(key);
        assert_eq!(
            (value.posted, value.frames, value.repeated, value.dropped),
            (1, 2, 1, 6)
        );
        assert_eq!(value.rate, Some(25.0));
    }

    #[test]
    fn gone_devices_do_not_evict_active_gauges_or_fill_the_registry() {
        let mut gauges = BTreeMap::new();
        let active = Arc::new(Mutex::new(Gauge::default()));
        gauges.insert("active".to_string(), active.clone());
        for i in 0..1000 {
            gauges.insert(i.to_string(), Arc::new(Mutex::new(Gauge::default())));
        }
        prune(&mut gauges);
        assert_eq!(gauges.len(), HISTORY + 1);
        assert!(Arc::ptr_eq(&active, &gauges["active"]));
        drop(active);
        for gauge in gauges.values() {
            lock(gauge).closed = Some(Instant::now() - RETENTION);
        }
        prune(&mut gauges);
        assert!(gauges.is_empty());
    }

    /// Budzik tego systemu i zapasowy, którego używa też Linux.
    fn alarms() -> [Alarm; 2] {
        let plain = Bell {
            rung: Mutex::new(false),
            changed: Condvar::new(),
            #[cfg(windows)]
            precise: None,
        };
        [Alarm::default(), Alarm(Arc::new(plain))]
    }

    #[test]
    fn a_bell_interrupts_the_wait_and_is_not_lost_when_it_rings_early() {
        for alarm in alarms() {
            let waker = alarm.waker();
            waker.wake();
            assert!(alarm.wait(Instant::now() + Duration::from_secs(60)));
            // Jeden dzwonek budzi raz.
            assert!(!alarm.wait(Instant::now() + 5 * MS));
            let start = Instant::now();
            let ringer = thread::spawn(move || {
                thread::sleep(20 * MS);
                waker.wake();
            });
            assert!(alarm.wait(start + Duration::from_secs(60)));
            assert!(start.elapsed() < Duration::from_secs(10));
            ringer.join().unwrap();
            // Termin z przeszłości nie zatrzymuje wątku.
            assert!(!alarm.wait(start));
        }
    }

    #[test]
    fn an_alarm_never_wakes_before_its_deadline() {
        for alarm in alarms() {
            for _ in 0..20 {
                let until = Instant::now() + 3 * MS;
                assert!(!alarm.wait(until));
                assert!(Instant::now() >= until);
            }
        }
    }
}
