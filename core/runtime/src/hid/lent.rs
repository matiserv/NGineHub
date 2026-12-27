//! Urządzenie oddane programowi producenta. Dopóki trwa nagranie, żaden program
//! NGine go nie otwiera ani niczego do niego nie wysyła, bo nasze raporty
//! wymieszałyby się z cudzymi. Silniki widzą to samo, co po odłączeniu.
//!
//! Znak jest wspólny dla sesji Windows albo procesów tego samego użytkownika
//! Linuksa ze wspólnym /tmp. Znika razem z programem, który go postawił.
//!
//! W drugą stronę działają dwa znaki. `Saving` stoi przez cały zapis ustawień,
//! bo przerwany w połowie zostawiłby w pamięci urządzenia pół profilu. `Busy`
//! stoi, dopóki trwa jedna wymiana. Oddanie czeka na koniec obu.

use std::io;
use std::sync::{Mutex, PoisonError};
use std::time::{Duration, Instant};

use hidapi::{HidError, HidResult};

/// Pytanie systemu przed każdym raportem byłoby widać przy animacjach.
const FRESH: Duration = Duration::from_millis(50);
/// Tyle mają światła na pożegnanie, zanim urządzenie przestanie nas słuchać.
const FAREWELL: Duration = Duration::from_millis(400);
/// Zamknięcie własnego serwera OpenRGB trwa kilka sekund.
const PATIENCE: Duration = Duration::from_secs(15);

/// Urządzenie wraca, gdy ta wartość zniknie.
#[must_use]
pub struct Lent {
    key: String,
    marks: Vec<Mark>,
    // Zwalniany na końcu, także po błędzie podczas oddawania.
    _owner: Mark,
}

/// Oddaje cały egzemplarz USB, a z odbiornikiem wszystko, co się z nim łączy.
/// Czeka, aż skończymy wszystkie rozmowy, więc nie wołaj z wątku okna. Po
/// powrocie żaden program NGine nic już do urządzenia nie wyśle. `ResourceBusy`,
/// gdy któryś nie skończył na czas: wtedy nie wolno nagrywać.
pub fn lend(instance: &str) -> io::Result<Lent> {
    lend_within(instance, PATIENCE)
}

fn lend_within(instance: &str, patience: Duration) -> io::Result<Lent> {
    let key = usb_key(instance).ok_or(io::ErrorKind::InvalidInput)?;
    let owner = Mark::exclusive(&format!("owner-{key}"))?;
    // Znak ogólny pozwala pozostałym nie pytać o każde urządzenie z osobna.
    let mut marks = vec![Mark::set(ANY)?, Mark::set(&leaving(key))?];
    crate::lights::watch::changed();
    std::thread::sleep(FAREWELL);
    let end = Instant::now() + patience;
    // Nowy zapis już się nie zacznie, a trwający musi dojść do końca, zanim
    // urządzenie zamilknie.
    wait_until(end, || !Mark::is_set(&saving_mark(key)))?;
    marks.push(Mark::set(key)?);
    let lent = Lent {
        key: key.to_owned(),
        marks,
        _owner: owner,
    };
    // Tyle może jeszcze obowiązywać odpowiedź sprzed oddania.
    std::thread::sleep(FRESH * 2);
    let end = end.max(Instant::now() + patience / 4);
    wait_until(end, || {
        !Mark::is_set(&busy(key)) && !Mark::is_set(&busy(ANY))
    })?;
    crate::trace::note("device", format_args!("{key} lent to another program"));
    Ok(lent)
}

fn wait_until(end: Instant, is_free: impl Fn() -> bool) -> io::Result<()> {
    while !is_free() {
        if Instant::now() >= end {
            return Err(io::ErrorKind::ResourceBusy.into());
        }
        std::thread::sleep(Duration::from_millis(20));
    }
    Ok(())
}

impl Drop for Lent {
    fn drop(&mut self) {
        self.marks.clear();
        crate::trace::note("device", format_args!("{} is ours again", self.key));
        // Światła mogą wrócić od razu.
        crate::lights::watch::changed();
    }
}

const ANY: &str = "any";

fn leaving(key: &str) -> String {
    format!("leaving-{key}")
}

fn busy(key: &str) -> String {
    format!("busy-{key}")
}

fn saving_mark(key: &str) -> String {
    format!("saving-{key}")
}

/// Zapis ustawień od pierwszego odczytu po sprawdzenie albo cofnięcie zmian.
#[must_use]
#[derive(Debug)]
pub struct Saving(#[allow(dead_code)] Option<Mark>);

/// Zgoda na cały zapis. Odmowa przychodzi, zanim cokolwiek się zmieni, a raz
/// zaczęty zapis dochodzi do końca. Trzymaj wynik także przy cofaniu zmian.
pub fn saving(instance: &str) -> HidResult<Saving> {
    // Najpierw znak, potem pytanie, tak samo jak w `enter`.
    let mark = usb_key(instance)
        .map(|key| Mark::set(&saving_mark(key)))
        .transpose()
        .map_err(|_| refusal())?;
    if is_leaving(instance) {
        Err(refusal())
    } else {
        Ok(Saving(mark))
    }
}

/// Rozmowa z urządzeniem poza `HidDevice`. Oddanie czeka na jej koniec.
#[must_use]
pub struct Busy(#[allow(dead_code)] Mark);

impl Busy {
    /// `None`, gdy to nie jest urządzenie USB. Nie sprawdza, czy jest oddane.
    pub fn with(instance: &str) -> io::Result<Option<Self>> {
        usb_key(instance)
            .map(|key| Mark::set(&busy(key)).map(Self))
            .transpose()
    }

    /// Rozmowa, która może trafić do dowolnego urządzenia.
    pub fn with_any() -> io::Result<Self> {
        Mark::set(&busy(ANY)).map(Self)
    }
}

/// Zgoda na jedną rozmowę poza `HidDevice`, np. przez WinUSB. Trzymaj wynik do
/// jej końca.
pub fn enter(instance: &str) -> HidResult<Option<Busy>> {
    // Najpierw znak, potem pytanie. Odwrotnie oddanie mogłoby nas nie zauważyć.
    let busy = Busy::with(instance).map_err(|_| refusal())?;
    if is_leaving(instance) {
        Err(refusal())
    } else {
        Ok(busy)
    }
}

/// Zgoda na wykrywanie, które pyta o coś każde podłączone urządzenie.
pub fn enter_any() -> HidResult<Busy> {
    let busy = Busy::with_any().map_err(|_| refusal())?;
    if is_any() { Err(refusal()) } else { Ok(busy) }
}

/// Czy oddane jest cokolwiek.
pub fn is_any() -> bool {
    Mark::is_set(ANY)
}

/// Klucz trafia do nazwy obiektu systemowego, więc przyjmujemy tylko skrót USB.
fn usb_key(instance: &str) -> Option<&str> {
    // Dynamic Lighting uses a separate settings namespace for the same USB device.
    let physical = instance.strip_prefix("lamp-array/").unwrap_or(instance);
    let key = physical.split(':').next()?;
    let is_hash = key.len() == 32 && key.bytes().all(|byte| byte.is_ascii_hexdigit());
    is_hash.then_some(key)
}

/// Czy urządzenie oddał którykolwiek program NGine.
pub fn is_lent(instance: &str) -> bool {
    usb_key(instance).is_some_and(|key| blocked(|| Mark::is_set(key)))
}

fn blocked(check: impl FnOnce() -> bool) -> bool {
    match Mark::check(ANY) {
        Ok(false) => false,
        Ok(true) => check(),
        Err(_) => true,
    }
}

/// Czy światła mają oddać urządzenie i więcej do niego nie pisać. Prawda także
/// przez cały czas po oddaniu.
pub fn is_leaving(instance: &str) -> bool {
    usb_key(instance).is_some_and(|key| blocked(|| Mark::is_set(&leaving(key))))
}

/// `is_leaving` dla ścieżki dowolnego interfejsu urządzenia.
pub fn is_path_leaving(path: &str) -> bool {
    // Zwykle nic nie jest oddane i nie trzeba szukać urządzenia dla ścieżki.
    blocked(|| super::usb_instance_for_hid(path).is_none_or(|id| is_leaving(&id)))
}

fn refusal() -> HidError {
    HidError::HidApiError {
        message: "lent to another program".into(),
    }
}

/// Strażnik otwartej kolekcji. Uchwyt sprzed oddania też milknie.
pub(super) struct Watched {
    instance: Option<String>,
    last: Mutex<Option<(Instant, bool)>>,
    slot: Option<Slot>,
    /// Po sekundzie hidapi w Windows wraca z błędem, ale zapis dalej czeka
    /// w systemie i może wyjść później. Kolejka uchwytu jest po kolei, więc
    /// dopiero następny udany zapis dowodzi, że tamtego już nie ma. Zamknięcie
    /// uchwytu też go odwołuje, dlatego strażnik znika po nim.
    #[cfg(windows)]
    unfinished: Mutex<Option<Mark>>,
}

impl Watched {
    pub fn new(path: &str, expected: Option<&str>) -> HidResult<Self> {
        let found = super::usb_instance_for_hid(path);
        if let (Some(first), Some(id)) = (&found, expected)
            && !first.eq_ignore_ascii_case(id)
        {
            return Err(refusal());
        }
        Ok(Self::of(found))
    }

    fn of(instance: Option<String>) -> Self {
        let instance = instance.filter(|id| usb_key(id).is_some());
        let key = instance.as_deref().and_then(usb_key).unwrap_or(ANY);
        Self {
            slot: Slot::new(&busy(key)),
            instance,
            last: Mutex::new(None),
            #[cfg(windows)]
            unfinished: Mutex::new(None),
        }
    }

    /// Otwarta ścieżka mogła między odczytami zmienić właściciela.
    /// Brak pierwszego wyniku oznacza szerszą ochronę przez cały czas życia
    /// uchwytu, nawet jeśli później udało się rozpoznać egzemplarz.
    pub fn confirm(&self, found: Option<&str>, expected: Option<&str>) -> HidResult<()> {
        for id in [self.instance.as_deref(), expected].into_iter().flatten() {
            if !found.is_some_and(|now| now.eq_ignore_ascii_case(id)) {
                return Err(refusal());
            }
        }
        Ok(())
    }

    /// Zgoda na jeden raport. Trzymaj wynik, aż wyjdzie.
    pub fn enter(&self) -> HidResult<Held<'_>> {
        let held = self
            .slot
            .as_ref()
            .and_then(Slot::hold)
            .ok_or_else(refusal)?;
        self.check()?;
        Ok(held)
    }

    /// Wynik zapisu, który trzymał wynik `enter`.
    #[cfg(windows)]
    pub fn written(&self, held: Held<'_>, error: Option<&HidError>) {
        let mut unfinished = self
            .unfinished
            .lock()
            .unwrap_or_else(PoisonError::into_inner);
        match error {
            Some(HidError::HidApiError { message })
                if message == "WinError: WaitTimedOut"
                    || message.contains("WaitForSingleObject") =>
            {
                *unfinished = Some(held.0);
            }
            None => *unfinished = None,
            _ => {}
        }
    }

    pub fn check(&self) -> HidResult<()> {
        let mut last = self.last.lock().unwrap_or_else(PoisonError::into_inner);
        let lent = match *last {
            Some((at, lent)) if at.elapsed() < FRESH => lent,
            _ => {
                // Czas sprzed pytania, bo między nimi system może zatrzymać wątek.
                let at = Instant::now();
                let lent = self.instance.as_deref().map_or_else(is_any, is_lent);
                *last = Some((at, lent));
                lent
            }
        };
        if lent { Err(refusal()) } else { Ok(()) }
    }
}

impl Mark {
    fn is_set(key: &str) -> bool {
        Self::check(key).unwrap_or(true)
    }
}

#[cfg(windows)]
#[derive(Debug)]
struct Mark(windows::Win32::Foundation::HANDLE);

// SAFETY: uchwyt zdarzenia można zamknąć z dowolnego wątku.
#[cfg(windows)]
unsafe impl Send for Mark {}

#[cfg(test)]
fn test_scope() -> u32 {
    // Multi-process tests share their parent's marks; unrelated test runs
    // and the production hub always use different names.
    std::env::var("NGINEHUB_TEST_LENT_SCOPE")
        .ok()
        .and_then(|id| id.parse().ok())
        .unwrap_or_else(std::process::id)
}

#[cfg(windows)]
impl Mark {
    fn name(key: &str) -> windows::core::HSTRING {
        #[cfg(test)]
        return format!(
            "Local\\ngine-lent-test-{}-{}",
            test_scope(),
            key.to_lowercase()
        )
        .into();
        #[cfg(not(test))]
        format!("Local\\ngine-lent-{}", key.to_lowercase()).into()
    }

    fn set(key: &str) -> io::Result<Self> {
        Self::named(&Self::name(key))
    }

    fn named(name: &windows::core::HSTRING) -> io::Result<Self> {
        Self::create(name).map(|(mark, _)| mark)
    }

    fn exclusive(key: &str) -> io::Result<Self> {
        match Self::create(&Self::name(key))? {
            (_, true) => Err(io::ErrorKind::ResourceBusy.into()),
            (mark, false) => Ok(mark),
        }
    }

    fn create(name: &windows::core::HSTRING) -> io::Result<(Self, bool)> {
        use windows::Win32::Foundation::{ERROR_ALREADY_EXISTS, GetLastError};
        use windows::Win32::System::Threading::{
            CREATE_EVENT_MANUAL_RESET, CreateEventExW, SYNCHRONIZATION_SYNCHRONIZE,
        };
        // Więcej praw nie dostalibyśmy do znaku, który postawił program
        // z uprawnieniami administratora.
        let access = SYNCHRONIZATION_SYNCHRONIZE.0;
        // SAFETY: nazwa żyje do końca wywołania, a uchwyt zamyka `Drop`.
        let (event, existed) = unsafe {
            let event = CreateEventExW(None, name, CREATE_EVENT_MANUAL_RESET, access);
            (event, GetLastError() == ERROR_ALREADY_EXISTS)
        };
        event
            .map(|handle| (Self(handle), existed))
            .map_err(io::Error::other)
    }

    fn check(key: &str) -> io::Result<bool> {
        use windows::Win32::Foundation::{CloseHandle, ERROR_FILE_NOT_FOUND};
        use windows::Win32::System::Threading::{OpenEventW, SYNCHRONIZATION_SYNCHRONIZE};
        // SAFETY: nazwa żyje do końca wywołania, a uchwyt zamykamy od razu.
        unsafe {
            match OpenEventW(SYNCHRONIZATION_SYNCHRONIZE, false, &Self::name(key)) {
                Ok(event) => {
                    let _ = CloseHandle(event);
                    Ok(true)
                }
                Err(error) if error.code() == ERROR_FILE_NOT_FOUND.to_hresult() => Ok(false),
                Err(error) => Err(io::Error::other(error)),
            }
        }
    }
}

#[cfg(windows)]
impl Drop for Mark {
    fn drop(&mut self) {
        // SAFETY: uchwyt należy tylko do tej wartości.
        let _ = unsafe { windows::Win32::Foundation::CloseHandle(self.0) };
    }
}

/// `Busy` jednego uchwytu. Stawiamy go przy każdym raporcie, więc nazwę liczymy
/// raz.
#[cfg(windows)]
struct Slot(windows::core::HSTRING);

#[cfg(windows)]
pub(super) struct Held<'a>(#[allow(dead_code)] Mark, std::marker::PhantomData<&'a ()>);

#[cfg(windows)]
impl Slot {
    fn new(key: &str) -> Option<Self> {
        Some(Self(Mark::name(key)))
    }

    fn hold(&self) -> Option<Held<'_>> {
        let mark = Mark::named(&self.0).ok()?;
        Some(Held(mark, std::marker::PhantomData))
    }
}

/// Plik zostaje otwarty razem z urządzeniem, a raport zajmuje go na chwilę.
#[cfg(not(windows))]
struct Slot(Mutex<std::fs::File>);

#[cfg(not(windows))]
pub(super) struct Held<'a>(std::sync::MutexGuard<'a, std::fs::File>);

#[cfg(not(windows))]
impl Slot {
    fn new(key: &str) -> Option<Self> {
        Mark::file(key).ok().map(|file| Self(Mutex::new(file)))
    }

    fn hold(&self) -> Option<Held<'_>> {
        // Pytający zajmuje plik tylko na chwilę, więc można poczekać.
        // Dwie równoległe wymiany na tym samym deskryptorze używałyby
        // wspólnej blokady, którą pierwsza zwolniłaby za obie.
        let file = self.0.lock().unwrap_or_else(PoisonError::into_inner);
        file.lock_shared().ok()?;
        Some(Held(file))
    }
}

#[cfg(not(windows))]
impl Drop for Held<'_> {
    fn drop(&mut self) {
        let _ = self.0.unlock();
    }
}

/// Blokadę pliku system zdejmuje razem z procesem, a sam plik może zostać.
#[cfg(not(windows))]
#[derive(Debug)]
struct Mark(#[allow(dead_code)] std::fs::File);

#[cfg(not(windows))]
impl Mark {
    fn path(key: &str) -> io::Result<std::path::PathBuf> {
        #[cfg(test)]
        let name = format!("lent-test-{}-{}.lock", test_scope(), key.to_lowercase());
        #[cfg(not(test))]
        let name = format!("lent-{}.lock", key.to_lowercase());
        Ok(ngine_platform::coordination_dir()?.join(name))
    }

    fn file(key: &str) -> io::Result<std::fs::File> {
        let path = Self::path(key)?;
        let file = std::fs::File::options()
            .create(true)
            .read(true)
            .write(true)
            .truncate(false)
            .open(path)?;
        if !file.metadata()?.is_file() {
            return Err(io::ErrorKind::InvalidData.into());
        }
        Ok(file)
    }

    fn exclusive(key: &str) -> io::Result<Self> {
        let file = Self::file(key)?;
        match file.try_lock() {
            Ok(()) => Ok(Self(file)),
            Err(std::fs::TryLockError::WouldBlock) => Err(io::ErrorKind::ResourceBusy.into()),
            Err(std::fs::TryLockError::Error(err)) => Err(err),
        }
    }

    fn set(key: &str) -> io::Result<Self> {
        let file = Self::file(key)?;
        // Pytający też na chwilę zajmuje plik.
        for _ in 0..50 {
            match file.try_lock_shared() {
                Ok(()) => return Ok(Self(file)),
                Err(std::fs::TryLockError::WouldBlock) => {
                    std::thread::sleep(Duration::from_millis(1));
                }
                Err(std::fs::TryLockError::Error(error)) => return Err(error),
            }
        }
        Err(io::ErrorKind::ResourceBusy.into())
    }

    /// Plik zajmuje na chwilę także inny pytający, więc jedna odmowa nie znaczy
    /// jeszcze, że ktoś trzyma znak. Wątki tego samego procesu pytają po kolei.
    fn check(key: &str) -> io::Result<bool> {
        static ASKING: Mutex<()> = Mutex::new(());
        let file = match std::fs::File::open(Self::path(key)?) {
            Ok(file) if file.metadata()?.is_file() => file,
            Ok(_) => return Err(io::ErrorKind::InvalidData.into()),
            Err(err) if err.kind() == io::ErrorKind::NotFound => return Ok(false),
            Err(err) => return Err(err),
        };
        for turn in 0..3 {
            if turn > 0 {
                std::thread::sleep(Duration::from_micros(200));
            }
            let _turn = ASKING.lock().unwrap_or_else(PoisonError::into_inner);
            match file.try_lock() {
                Ok(()) => {
                    // Zanim zapyta następny wątek, a nie dopiero z zamknięciem.
                    file.unlock()?;
                    return Ok(false);
                }
                Err(std::fs::TryLockError::WouldBlock) => {}
                Err(std::fs::TryLockError::Error(error)) => return Err(error),
            }
        }
        Ok(true)
    }
}

#[cfg(test)]
mod processes;

#[cfg(test)]
mod tests {
    use super::*;

    /// Klucz urządzenia, którego nie ma. Znaki widzi cały komputer, więc
    /// równoległe testy z innego procesu muszą mieć własne.
    pub fn usb(number: u32) -> &'static str {
        Box::leak(format!("{number:024x}{:08x}", std::process::id()).into())
    }

    #[test]
    fn even_global_marks_are_private_to_the_test_process() {
        let own = format!("lent-test-{}-", std::process::id());
        #[cfg(windows)]
        let name = Mark::name("busy-any").to_string_lossy();
        #[cfg(not(windows))]
        let name = Mark::path("busy-any").unwrap().display().to_string();
        assert!(name.contains(&own));
    }

    #[cfg(windows)]
    #[test]
    fn a_write_that_timed_out_blocks_lending_until_a_later_one_gets_through() {
        let key = usb(0xa18);
        let watched = Watched::of(Some(key.into()));
        let error = |message: &str| HidError::HidApiError {
            message: message.into(),
        };
        let patience = Duration::from_millis(50);
        // Odmowa od razu niczego nie zostawia w systemie.
        let write = |error: Option<&HidError>| watched.written(watched.enter().unwrap(), error);
        write(Some(&error("WriteFile: (0x00000001) Incorrect function")));
        drop(lend_within(key, patience).unwrap());
        let late = error("hid_write/WaitForSingleObject: (0x000003E5) Overlapped I/O");
        write(Some(&late));
        let refused = lend_within(key, patience).err().unwrap();
        assert_eq!(refused.kind(), io::ErrorKind::ResourceBusy);
        write(None);
        drop(lend_within(key, patience).unwrap());
        // windows-native zgłasza timeout z GetOverlappedResultEx inaczej.
        // Światła mogły zgasnąć i nic już nie wyślą, ale uchwyt się zamyka.
        write(Some(&error("WinError: WaitTimedOut")));
        assert!(lend_within(key, patience).is_err());
        drop(watched);
        drop(lend_within(key, patience).unwrap());
    }

    #[cfg(windows)]
    #[test]
    fn a_mark_nobody_may_open_still_counts() {
        use windows::Win32::Foundation::{HLOCAL, LocalFree};
        use windows::Win32::Security::Authorization::{
            ConvertStringSecurityDescriptorToSecurityDescriptorW, SDDL_REVISION_1,
        };
        use windows::Win32::Security::{PSECURITY_DESCRIPTOR, SECURITY_ATTRIBUTES};
        use windows::Win32::System::Threading::CreateEventW;
        let key = usb(0xa1c);
        assert!(!Mark::is_set(key));
        // Tak wygląda znak programu, który działa na prawach systemu.
        let only_system = windows::core::w!("D:P(A;;GA;;;SY)");
        let deny = |name: &str| {
            let mut rules = PSECURITY_DESCRIPTOR::default();
            // SAFETY: opis praw i nazwa żyją do końca wywołań, opis zwalniamy raz,
            // a uchwyt zamyka `Mark`.
            unsafe {
                ConvertStringSecurityDescriptorToSecurityDescriptorW(
                    only_system,
                    SDDL_REVISION_1,
                    &mut rules,
                    None,
                )
                .unwrap();
                let attributes = SECURITY_ATTRIBUTES {
                    nLength: size_of::<SECURITY_ATTRIBUTES>() as u32,
                    lpSecurityDescriptor: rules.0,
                    bInheritHandle: false.into(),
                };
                let event = CreateEventW(Some(&attributes), true, false, &Mark::name(name));
                LocalFree(Some(HLOCAL(rules.0)));
                Mark(event.unwrap())
            }
        };
        let mark = deny(key);
        assert!(Mark::set(key).is_err() && Mark::is_set(key));
        drop(mark);
        assert!(!Mark::is_set(key));
        let _busy = deny(&busy(key));
        assert!(Watched::of(Some(key.into())).enter().is_err());
        assert!(enter(key).is_err());
        assert!(Busy::with(key).is_err());
        let _saving = deny(&saving_mark(key));
        assert!(saving(key).is_err());
    }

    #[test]
    fn a_save_with_many_reports_is_never_cut_in_half() {
        let key = usb(0xa1a);
        let watched = Watched::of(Some(key.into()));
        let saving_now = saving(&format!("{key}:1")).unwrap();
        std::thread::scope(|scope| {
            let lending = scope.spawn(|| lend(key).map(|lent| (lent, Instant::now())));
            while !is_leaving(key) {
                std::thread::yield_now();
            }
            // Następny zapis nie zmienia niczego, ani jednym raportem.
            assert!(saving(key).is_err());
            // Zapis trwa dłużej niż pożegnanie świateł i pamięć odpowiedzi.
            let end = Instant::now() + FAREWELL + FRESH * 4;
            while Instant::now() < end {
                assert!(watched.enter().is_ok());
                std::thread::sleep(Duration::from_millis(5));
            }
            assert!(!lending.is_finished() && !is_lent(key));
            let ended = Instant::now();
            drop(saving_now);
            let (lent, at) = lending.join().unwrap().unwrap();
            assert!(at >= ended && watched.enter().is_err() && saving(key).is_err());
            drop(lent);
        });
        let _endless = saving(key).unwrap();
        let refused = lend_within(key, Duration::from_millis(100)).err().unwrap();
        assert_eq!(refused.kind(), io::ErrorKind::ResourceBusy);
        assert!(!is_lent(key) && !is_leaving(key));
        // Urządzenie sieciowe nie ma czego oddawać.
        assert!(saving("wled:aabbccddeeff").is_ok());
    }

    #[test]
    fn a_lent_device_is_refused_until_it_comes_back() {
        // Klucze z tego testu nie należą do żadnego sprzętu.
        let ours = usb(0xa11);
        let other = usb(0xa12);
        let watched = Watched::of(Some(ours.into()));
        assert!(!is_lent(ours) && !is_leaving(ours) && watched.check().is_ok());
        let first = lend(&format!("{ours}:2")).unwrap();
        let second = lend(ours).err().unwrap();
        assert_eq!(second.kind(), io::ErrorKind::ResourceBusy);
        // Razem z odbiornikiem oddajemy wszystko, co się z nim łączy.
        assert!(is_lent(ours) && is_lent(&format!("{ours}:1")));
        let lamp = format!("lamp-array/{ours}");
        assert!(is_leaving(&lamp) && is_lent(&lamp) && enter(&lamp).is_err());
        assert!(!is_lent(&format!("lamp-array/{other}")));
        assert!(usb_key("lamp-array/virtual").is_none());
        // Klucze świateł mają małe litery.
        assert!(is_leaving(&format!("{}:1", ours.to_uppercase())));
        assert!(!is_lent(other) && !is_leaving(other));
        std::thread::sleep(FRESH);
        assert!(watched.check().is_err());
        drop(first);
        assert!(!is_lent(ours) && !is_leaving(ours));
        std::thread::sleep(FRESH);
        assert!(watched.check().is_ok());
    }

    #[test]
    fn an_unknown_or_changed_owner_never_gets_a_free_pass() {
        let key = usb(0xa27);
        let other = usb(0xa28);
        let unknown = Watched::of(None);
        let known = Watched::of(Some(key.into()));
        assert!(unknown.confirm(Some(key), Some(key)).is_ok());
        assert!(unknown.confirm(None, Some(key)).is_err());
        assert!(known.confirm(Some(other), Some(other)).is_err());
        assert!(known.confirm(None, None).is_err());
        let _lent = lend(key).unwrap();
        let mut writes = 0;
        for handle in [unknown, Watched::of(None), known] {
            if let Ok(_busy) = handle.enter() {
                writes += 1;
            }
        }
        assert_eq!(writes, 0);
    }

    #[test]
    fn lending_waits_for_a_report_in_flight_and_gives_up_when_it_never_ends() {
        let key = usb(0xa16);
        let watched = Watched::of(Some(key.into()));
        let started = Instant::now();
        std::thread::scope(|scope| {
            // Raport, który wisi, bo urządzenie nie odpowiada.
            let held = watched.enter().unwrap();
            let lending = scope.spawn(|| lend(key).map(|lent| (lent, Instant::now())));
            std::thread::sleep(FAREWELL + FRESH * 8);
            assert!(!lending.is_finished() && is_lent(key));
            let ended = Instant::now();
            drop(held);
            let (lent, at) = lending.join().unwrap().unwrap();
            assert!(at >= ended && watched.enter().is_err());
            drop(lent);
        });
        assert!(started.elapsed() < Duration::from_secs(10));
        std::thread::sleep(FRESH);
        let _held = watched.enter().unwrap();
        let refused = lend_within(key, Duration::from_millis(100)).err().unwrap();
        assert_eq!(refused.kind(), io::ErrorKind::ResourceBusy);
        // Nieudane oddanie nie zostawia martwego urządzenia.
        assert!(!is_lent(key) && !is_leaving(key));
    }

    #[test]
    fn other_ways_to_a_device_stop_as_soon_as_it_is_leaving() {
        let key = usb(0xa17);
        let server = Busy::with(key).unwrap();
        assert!(enter(key).is_ok_and(|busy| busy.is_some()));
        assert!(enter("wled:aabbccddeeff").is_ok_and(|busy| busy.is_none()));
        let lending = std::thread::spawn(move || lend(key));
        while !is_leaving(key) {
            std::thread::yield_now();
        }
        assert!(enter(key).is_err() && enter_any().is_err() && is_any());
        std::thread::sleep(FAREWELL + FRESH * 4);
        // Serwer OpenRGB jeszcze się zamyka.
        assert!(!lending.is_finished());
        drop(server);
        drop(lending.join().unwrap().unwrap());
        assert!(enter(key).is_ok());
    }

    #[test]
    fn lights_are_asked_to_leave_before_the_device_goes_silent() {
        let key = usb(0xa13);
        let revision = crate::lights::watch::revision();
        let lending = std::thread::spawn(move || lend(key).unwrap());
        let end = Instant::now() + Duration::from_secs(5);
        while !is_leaving(key) {
            assert!(Instant::now() < end);
            std::thread::yield_now();
        }
        // Tu światła jeszcze mogą wysłać pożegnanie.
        assert!(!is_lent(key));
        let lent = lending.join().unwrap();
        assert!(is_lent(key) && is_leaving(key));
        assert!(crate::lights::watch::revision() > revision);
        drop(lent);
    }

    #[test]
    fn many_questions_at_once_never_invent_or_miss_a_lent_device() {
        let (free, taken) = (usb(0xa14), usb(0xa15));
        // Plik po dawnym nagraniu zostaje.
        drop(lend(free).unwrap());
        let _lent = lend(taken).unwrap();
        std::thread::scope(|scope| {
            for _ in 0..8 {
                scope.spawn(|| {
                    for _ in 0..200 {
                        assert!(!is_lent(free) && is_lent(taken));
                    }
                });
            }
        });
    }

    /// `cargo test --release -p ngine-core --lib lent::tests::the_price -- --ignored --nocapture`
    #[test]
    #[ignore = "pomiar, nie test"]
    fn the_price_of_one_report() {
        const COUNT: u32 = 20_000;
        let watched = Watched::of(Some(usb(0xa19).into()));
        let start = Instant::now();
        for _ in 0..COUNT {
            assert!(watched.enter().is_ok());
        }
        println!("{:?} for each report", start.elapsed() / COUNT);
    }

    #[test]
    fn only_usb_devices_can_be_lent() {
        for instance in ["", "wled:aabbccddeeff", "../../secret", "any"] {
            assert!(lend(instance).is_err(), "{instance}");
            assert!(!is_lent(instance));
        }
    }
}
