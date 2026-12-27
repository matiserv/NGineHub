//! Opis awarii w pliku. Programy nie mają konsoli, a po ponownym uruchomieniu
//! dziennik z pamięci już nie istnieje.

use std::cell::Cell;
use std::fmt::Write as _;
use std::io::Write as _;
use std::path::PathBuf;
use std::time::{Duration, SystemTime};

use super::{RECORDER, Recorder, now, privacy};

/// Starsza awaria dotyczy zwykle poprzedniej wersji.
const FRESH: Duration = Duration::from_secs(14 * 24 * 3600);
/// Tyle ostatnich operacji każdego urządzenia trafia do pliku.
const LAST: usize = 24;

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Crash {
    pub program: String,
    pub when: SystemTime,
    pub text: String,
}

thread_local! {
    static TOLERATED: Cell<bool> = const { Cell::new(false) };
}

/// Wynik cudzego kodu, który dla nietypowego sprzętu mógłby przerwać wątek.
/// Taka przerwa daje `None` i nie jest awarią programu.
#[cfg(windows)]
pub(crate) fn tolerating<T>(action: impl FnOnce() -> Option<T>) -> Option<T> {
    TOLERATED.set(true);
    let result = std::panic::catch_unwind(std::panic::AssertUnwindSafe(action));
    TOLERATED.set(false);
    result.ok().flatten()
}

/// Stałe części komunikatów biblioteki standardowej, które stoją między `.
const FIXED: [&str; 7] = [
    "Option::unwrap()",
    "Result::unwrap()",
    "Result::unwrap_err()",
    "None",
    "Err",
    "left == right",
    "left != right",
];

/// Komunikat awarii bez cytatów i list. Biblioteka standardowa wkleja w nie dane,
/// np. tekst, którego nie dało się podzielić, a to mogły być bajty z urządzenia.
/// Niedomknięty cytat ukrywa resztę komunikatu.
pub(super) fn without_quotes(text: &str) -> String {
    const HIDDEN: &str = "\"…\"";
    let mut result = String::with_capacity(text.len());
    let mut rest = text;
    while let Some(start) = rest.find(['`', '"', '[', '\'']) {
        result += &rest[..start];
        let (mark, inside) = rest[start..].split_at(1);
        let is_fixed = |word: &str| {
            let end = inside.strip_prefix(word);
            mark == "`" && end.is_some_and(|end| end.starts_with('`'))
        };
        if let Some(word) = FIXED.into_iter().find(|word| is_fixed(word)) {
            result += &format!("`{word}`");
            rest = &inside[word.len() + 1..];
            continue;
        }
        // W środku może stać taki sam znak, więc liczy się ostatni.
        let end = match mark {
            "`" => inside.rfind('`'),
            "[" => inside.rfind(']'),
            "\"" => inside.rfind('"'),
            // Apostrof w słowie, np. didn't, nie otwiera cytatu.
            _ if rest[..start].ends_with(char::is_alphanumeric)
                && inside.starts_with(char::is_alphanumeric) =>
            {
                result += mark;
                rest = inside;
                continue;
            }
            _ => inside
                .rmatch_indices('\'')
                .find(|(at, _)| !inside[at + 1..].starts_with(char::is_alphanumeric))
                .map(|(at, _)| at),
        };
        result += HIDDEN;
        let Some(end) = end else {
            return result;
        };
        rest = &inside[end + 1..];
    }
    result + rest
}

fn message(info: &std::panic::PanicHookInfo) -> String {
    let place = info.location().map(ToString::to_string);
    let place = place.as_deref().unwrap_or("an unknown place");
    let text = info.payload_as_str().unwrap_or("no message");
    format!("panicked at {place}:\n{}", without_quotes(text))
}

fn folder() -> Option<PathBuf> {
    Some(ngine_platform::data_dir().ok()?.join("reports"))
}

/// Zapisuje przyczynę awarii razem z ostatnimi zdarzeniami tego procesu.
pub fn log_panics(program: &'static str) {
    super::started();
    std::panic::set_hook(Box::new(move |info| {
        if TOLERATED.get() {
            return;
        }
        let trace = std::backtrace::Backtrace::force_capture();
        let message = privacy::scrub(&message(info));
        let mut text = format!(
            "{program} {} {}-{}\nbase {:#x}\n{message}\n{trace}\n",
            env!("CARGO_PKG_VERSION"),
            std::env::consts::OS,
            std::env::consts::ARCH,
            base(),
        );
        text = privacy::scrub(&text);
        // Awaria mogła nastąpić z zajętym dziennikiem, więc na niego nie czekamy.
        if let Ok(recorder) = RECORDER.try_lock() {
            append_journal(&mut text, &recorder);
        }
        if let Some(folder) = folder()
            && std::fs::create_dir_all(&folder).is_ok()
        {
            let _ = std::fs::write(folder.join(format!("crash-{program}.txt")), text);
        }
        // Zwykły opis na stderr miałby cały komunikat, a w Linuksie trafia do
        // dziennika systemu.
        let _ = writeln!(std::io::stderr(), "{program} {message}");
    }));
}

pub(super) fn append_journal(text: &mut String, recorder: &Recorder) {
    let now = now();
    let _ = writeln!(text, "\nevents");
    for event in &recorder.events {
        let _ = writeln!(text, "{}", event.line(now));
    }
    for entry in &recorder.links {
        let place = &entry.link.place;
        let _ = writeln!(text, "\ntraffic {:04X}:{:04X}", place.vid, place.pid);
        let skipped = entry.link.talk.len().saturating_sub(LAST);
        for op in entry.link.talk.iter().skip(skipped) {
            let _ = writeln!(text, "{}", op.line(now));
        }
        for quiet in &entry.link.quiet {
            let _ = writeln!(text, "{}", quiet.line());
        }
    }
}

/// Bez symboli w wydaniu adres funkcji daje się odczytać tylko względem początku
/// programu w pamięci.
#[cfg(windows)]
fn base() -> usize {
    use windows::Win32::System::LibraryLoader::GetModuleHandleW;
    // SAFETY: brak nazwy oznacza uchwyt własnego programu, którego nie zwalniamy.
    unsafe { GetModuleHandleW(None) }.map_or(0, |module| module.0 as usize)
}

#[cfg(not(windows))]
fn base() -> usize {
    0
}

/// Awarie z ostatnich dwóch tygodni, od najnowszej.
pub fn crashes() -> Vec<Crash> {
    let Some(entries) = folder().and_then(|folder| std::fs::read_dir(folder).ok()) else {
        return Vec::new();
    };
    let mut found: Vec<Crash> = entries
        .flatten()
        .filter_map(|entry| {
            let name = entry.file_name().into_string().ok()?;
            let program = name.strip_prefix("crash-")?.strip_suffix(".txt")?;
            let when = entry.metadata().ok()?.modified().ok()?;
            // Zegar mógł się cofnąć: taka awaria jest świeża.
            when.elapsed()
                .map_or(true, |age| age < FRESH)
                .then_some(())?;
            Some(Crash {
                program: program.to_owned(),
                when,
                text: std::fs::read_to_string(entry.path()).ok()?,
            })
        })
        .collect();
    found.sort_by_key(|crash| std::cmp::Reverse(crash.when));
    found
}
