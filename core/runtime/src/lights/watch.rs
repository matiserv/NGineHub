//! Zmiany zapisanych ustawień świateł. Wątek, u którego nic się nie rusza,
//! śpi. Zapis z tego procesu budzi go od razu, a o zapisach silników i osobnych
//! okien mówi system, raz dla całego procesu.
use super::{Duration, Instant, Path, SystemTime};
use crate::{
    asleep::Asleep,
    pacing::{Alarm, WeakWaker},
};
use std::{
    sync::{
        Mutex, MutexGuard, PoisonError,
        atomic::{AtomicU64, Ordering::SeqCst},
    },
    thread,
};

const FILES: [&str; 8] = [
    "argb-outputs.json",
    "lights.json",
    "rgb-outputs.json",
    "rgb-channels.json",
    "rgb-rates.json",
    "rgb-wear.json",
    // Profil i mapa wspólnego RGB.
    "desk.json",
    "layout.json",
];
/// Częściej nie zaglądamy do plików.
const LOOK: Duration = super::LooksCache::REFRESH;
/// Tak często sprawdzamy, czy ktoś jeszcze słucha i czy komputer nie spał.
#[cfg(windows)]
const TURN: Duration = Duration::from_secs(1);
/// Kopie profilu, mapy i kolejności kanałów żyją do sekundy, więc po zmianie
/// zaglądamy jeszcze przez chwilę.
const SETTLE: Duration = Duration::from_millis(1250);
/// Potem wystarcza dzwonek. Tak rzadko zaglądamy mimo to, na wypadek
/// przegapionej zmiany.
const REST: Duration = Duration::from_secs(10);

pub(super) type Stamp = Option<(SystemTime, u64)>;

pub(super) fn stamp(path: &Path) -> Stamp {
    let file = path.metadata().ok()?;
    Some((file.modified().ok()?, file.len()))
}

static CHECKS: AtomicU64 = AtomicU64::new(0);

/// Liczba zakończonych oczekiwań obserwatora plików w tym procesie.
/// Obejmuje zarówno powiadomienia systemu, jak i cykliczne sprawdzanie.
pub fn observations() -> u64 {
    CHECKS.load(SeqCst)
}

static RESUMES: AtomicU64 = AtomicU64::new(0);

/// Zmiana oznacza, że sprzęt mógł zapomnieć kolory mimo zachowania uchwytu.
pub fn resume_revision() -> u64 {
    RESUMES.load(SeqCst)
}

/// Resend static frames dropped by a temporary external lighting owner.
pub(crate) fn owner_released() {
    RESUMES.fetch_add(1, SeqCst);
    changed();
}

static REVISION: AtomicU64 = AtomicU64::new(0);

#[derive(Default)]
struct Listeners {
    wakers: Vec<WeakWaker>,
    /// Czy działa wątek, który zagląda do plików.
    watched: bool,
}

static LISTENERS: Mutex<Listeners> = Mutex::new(Listeners {
    wakers: Vec::new(),
    watched: false,
});

fn listeners() -> MutexGuard<'static, Listeners> {
    LISTENERS.lock().unwrap_or_else(PoisonError::into_inner)
}

/// Rośnie po każdej zmianie.
pub fn revision() -> u64 {
    REVISION.load(SeqCst)
}

/// Wołaj po zapisie ustawień, od których zależą światła.
pub fn changed() {
    REVISION.fetch_add(1, SeqCst);
    for waker in &listeners().wakers {
        if let Some(waker) = waker.upgrade() {
            waker.wake();
        }
    }
}

/// Budzi wątek po każdej zmianie, dopóki istnieje jego budzik.
pub fn subscribe(alarm: &Alarm) {
    let mut listeners = listeners();
    listeners.wakers.push(alarm.waker().downgrade());
    if !std::mem::replace(&mut listeners.watched, true) {
        thread::spawn(watch);
    }
}

/// Kiedy wątek silnika ma policzyć nieruchomy obraz od nowa. Budzik wątku musi
/// być zapisany przez `subscribe`.
pub struct Checks {
    revision: u64,
    settled: Instant,
    /// Brak: od razu.
    next: Option<Instant>,
}

impl Checks {
    pub fn new(now: Instant) -> Self {
        Self {
            revision: revision(),
            settled: now + SETTLE,
            next: None,
        }
    }

    /// Zmieniło się coś poza zapisem ustawień, np. wróciło urządzenie.
    pub fn hurry(&mut self) {
        self.next = None;
    }

    /// Czy od poprzedniego sprawdzenia coś mogło się zmienić.
    pub fn is_due(&mut self, now: Instant) -> bool {
        self.is_due_at(now, revision())
    }

    fn is_due_at(&mut self, now: Instant, revision: u64) -> bool {
        if self.revision != revision {
            self.revision = revision;
            self.settled = now + SETTLE;
            self.next = None;
        }
        let is_due = self.next.is_none_or(|at| at <= now);
        if is_due {
            self.next = Some(now + if now < self.settled { LOOK } else { REST });
        }
        is_due
    }

    /// Do kiedy wątek może spać, jeśli nikt nie zadzwoni.
    pub fn next(&self, now: Instant) -> Instant {
        self.next.unwrap_or(now)
    }
}

fn watch() {
    let Ok(folder) = ngine_platform::data_dir() else {
        listeners().watched = false;
        return;
    };
    let changes = Changes::new(&folder);
    let look = || FILES.map(|name| stamp(&folder.join(name)));
    let mut seen = look();
    let mut asleep = Asleep::new(Instant::now());
    loop {
        let touched = changes.wait();
        CHECKS.fetch_add(1, SeqCst);
        // Urządzenia mogły stracić kolory.
        let slept = asleep.passed(Instant::now());
        if slept {
            RESUMES.fetch_add(1, SeqCst);
        }
        {
            let mut listeners = listeners();
            listeners.wakers.retain(|waker| waker.upgrade().is_some());
            if listeners.wakers.is_empty() {
                listeners.watched = false;
                return;
            }
        }
        let now = if touched { look() } else { seen };
        if now != seen || slept {
            seen = now;
            changed();
        }
        if touched {
            // W tym folderze leżą też inne pliki. Zmiany z czasu przerwy
            // zgłosi następne czekanie.
            thread::sleep(LOOK);
        }
    }
}

/// Zmiany w folderze ustawień. Poza Windows sprawdzamy same daty plików, co
/// w Linuksie prawie nic nie kosztuje.
#[cfg(not(windows))]
struct Changes;

#[cfg(not(windows))]
impl Changes {
    fn new(_: &Path) -> Self {
        Self
    }

    /// Przerwę między sprawdzeniami robi wątek, który tu czeka.
    fn wait(&self) -> bool {
        true
    }
}

#[cfg(windows)]
use folder::Changes;

#[cfg(windows)]
mod folder {
    use super::{Path, TURN};
    use windows::{
        Win32::{
            Foundation::{HANDLE, WAIT_OBJECT_0, WAIT_TIMEOUT},
            Storage::FileSystem::{
                FILE_NOTIFY_CHANGE_FILE_NAME, FILE_NOTIFY_CHANGE_LAST_WRITE,
                FindCloseChangeNotification, FindFirstChangeNotificationW,
                FindNextChangeNotification,
            },
            System::Threading::WaitForSingleObject,
        },
        core::HSTRING,
    };

    /// `None`, gdy folderu jeszcze nie ma. Wtedy zostają daty plików.
    pub struct Changes(Option<HANDLE>);

    impl Changes {
        pub fn new(folder: &Path) -> Self {
            let kinds = FILE_NOTIFY_CHANGE_FILE_NAME | FILE_NOTIFY_CHANGE_LAST_WRITE;
            let folder = HSTRING::from(folder);
            // SAFETY: tekst żyje do końca wywołania, a uchwyt zamyka `Drop`.
            Self(unsafe { FindFirstChangeNotificationW(&folder, false, kinds) }.ok())
        }

        /// `false`, gdy przez `TURN` nikt niczego nie zapisał.
        pub fn wait(&self) -> bool {
            let Some(handle) = self.0 else { return true };
            // SAFETY: uchwyt żyje tak długo jak `self`.
            unsafe {
                match WaitForSingleObject(handle, TURN.as_millis() as u32) {
                    WAIT_TIMEOUT => return false,
                    // Od tej chwili liczą się następne zmiany, więc zapis
                    // podczas odczytu dat nie zginie.
                    WAIT_OBJECT_0 => drop(FindNextChangeNotification(handle)),
                    _ => {}
                }
            }
            true
        }
    }

    impl Drop for Changes {
        fn drop(&mut self) {
            if let Some(handle) = self.0 {
                // SAFETY: uchwyt należy tylko do tej wartości.
                let _ = unsafe { FindCloseChangeNotification(handle) };
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_save_in_the_folder_is_noticed_and_silence_costs_nothing() {
        let folder = tempfile::tempdir().unwrap();
        let changes = Changes::new(folder.path());
        for text in ["a", "b"] {
            // Tak samo zapisują ustawienia: nowy plik pod starą nazwą.
            let mut file = tempfile::NamedTempFile::new_in(folder.path()).unwrap();
            std::io::Write::write_all(&mut file, text.as_bytes()).unwrap();
            file.persist(folder.path().join("lights.json")).unwrap();
            assert!(changes.wait());
        }
        if cfg!(windows) {
            // Jeden zapis to kilka zgłoszeń, ale kiedyś się kończą.
            assert!((0..20).any(|_| !changes.wait()));
        }
        assert!(Changes::new(&folder.path().join("missing")).wait());
    }

    #[test]
    fn a_still_picture_is_checked_for_a_while_after_a_change_and_then_rests() {
        let start = Instant::now();
        let mut checks = Checks::new(start);
        let revision = checks.revision;
        // Budzi się dokładnie wtedy, kiedy prosi, i liczy pobudki.
        let run = |checks: &mut Checks, from: Instant, to: Instant, revision| {
            let (mut now, mut count) = (from, 0);
            while now < to {
                assert!(checks.is_due_at(now, revision));
                assert!(!checks.is_due_at(now, revision));
                count += 1;
                now = checks.next(now);
            }
            count
        };
        let minute = start + Duration::from_secs(60);
        assert_eq!(run(&mut checks, start, minute, revision), 5 + 6);
        // Dzwonek działa od razu, a nie w następnym terminie.
        let changed = minute + Duration::from_secs(1);
        assert!(!checks.is_due_at(changed, revision));
        assert!(checks.is_due_at(changed, revision + 1));
        assert_eq!(checks.next(changed), changed + LOOK);
        // Powrót urządzenia nie zmienia plików, więc wystarcza jeden raz.
        let later = changed + Duration::from_secs(3);
        assert!(checks.is_due_at(later, revision + 1));
        checks.hurry();
        assert_eq!(checks.next(later), later);
        assert!(checks.is_due_at(later, revision + 1));
        assert_eq!(checks.next(later), later + REST);
    }

    #[test]
    fn a_change_wakes_a_sleeping_thread_and_a_finished_one_is_forgotten() {
        let alarm = Alarm::default();
        let gone = Alarm::default();
        subscribe(&alarm);
        subscribe(&gone);
        let waker = gone.waker().downgrade();
        drop(gone);
        let before = revision();
        let sleeper = thread::spawn(move || {
            // Inne testy też mogą coś zapisać, więc liczy się tylko wersja.
            while revision() == before {
                alarm.wait(Instant::now() + Duration::from_secs(30));
            }
            alarm
        });
        changed();
        let start = Instant::now();
        let _alarm = sleeper.join().unwrap();
        assert!(start.elapsed() < Duration::from_secs(10));
        assert!(waker.upgrade().is_none());
    }
}
