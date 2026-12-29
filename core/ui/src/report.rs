//! Raport o problemie: jeden plik, z którego da się poprawić błąd bez dopytywania
//! zgłaszającego. Format opisuje `docs/diagnostics.md`.
//!
//! `gather` zbiera dane poza wątkiem okna, a `text` i `findings` tylko je czytają,
//! dlatego testy sprawdzają cały plik na wymyślonym komputerze.

use std::io::{self, Write};
use std::path::{Path, PathBuf};
use std::process::ExitCode;
use std::sync::{Arc, OnceLock};

use ngine_core::adapters::Adapter;
use ngine_core::trace::{self, Crash, Moment, Snapshot};
use ngine_core::usb_record::Recording;

use crate::Integration;
use crate::host::HUB;

mod devices;
mod findings;
mod gather;
mod live;
mod pace;
mod programs;
/// Nie otwieramy HID, gdy sterownik producenta już zarządza urządzeniem.
/// Z jednej migawki korzystają też wątki wysyłające kolejne klatki.
pub fn synapse_active() -> bool {
    use std::{
        sync::Mutex,
        time::{Duration, Instant},
    };
    static LAST: Mutex<Option<(Instant, bool)>> = Mutex::new(None);
    let previous = LAST.lock().unwrap_or_else(|e| e.into_inner());
    if let Some((at, running)) = *previous
        && at.elapsed() < Duration::from_secs(1)
    {
        return running;
    }
    drop(previous);
    let running = programs::all()
        .into_iter()
        .any(|(_, file)| owns_razer(&file));
    let mut previous = LAST.lock().unwrap_or_else(|e| e.into_inner());
    *previous = Some((Instant::now(), running));
    running
}
// The diagnostics catalogue also lists installed background services. Their
// presence alone does not establish an active owner of the HID session.
fn owns_razer(file: &str) -> bool {
    matches!(
        file.to_ascii_lowercase().as_str(),
        "razerappengine.exe" | "razer synapse 3.exe" | "razer synapse.exe"
    ) || programs::Program::known(file).is_some_and(|p| p.name == "OpenRazer")
}

#[test]
fn background_services_are_not_a_running_synapse() {
    for name in [
        "Razer Synapse Service.exe",
        "RzSDKService.exe",
        "Razer Synapse Service Process.exe",
    ] {
        assert!(!owns_razer(name));
        #[cfg(windows)]
        assert!(programs::Program::known(name).is_some());
    }
    #[cfg(not(windows))]
    assert!(owns_razer("openrazer-daemo"));
    assert!(owns_razer("Razer Synapse.exe"));
    assert!(owns_razer("RazerAppEngine.exe"));
}
mod raw;
mod recording;
#[cfg(test)]
mod tests;
mod text;

/// Te same podłożone dane prywatne co w testach `ngine-core`, razem
/// z nagraniami obu programów.
#[cfg(test)]
#[path = "../../runtime/src/privacy/tests/corpus.rs"]
#[allow(dead_code)]
pub(crate) mod corpus;

pub(crate) use devices::{Unit, address, public_name};
pub(crate) use findings::findings;
pub(crate) use gather::{Place, describe, gather, on_off};
pub(crate) use live::{Loss, Outcome, Session, Stage, Trouble};
pub(crate) use raw::RawCapture;
pub(crate) use recording::included;
pub(crate) use recording::read as read_recording;
pub(crate) use text::{Scope, render};

/// Tyle znaków jednej odpowiedzi trafia do raportu.
const ANSWER_LIMIT: usize = 2000;

/// Co wybiera użytkownik w formularzu.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Problem {
    Missing,
    Settings,
    Lighting,
    Crash,
    Other,
}

impl Problem {
    fn id(self) -> &'static str {
        match self {
            Self::Missing => "missing",
            Self::Settings => "settings",
            Self::Lighting => "lighting",
            Self::Crash => "crash",
            Self::Other => "other",
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct Answers {
    pub problem: Option<Problem>,
    /// `Unit::identity` wybranego urządzenia.
    pub device: Option<String>,
    pub did: String,
    pub happened: String,
    pub expected: String,
    /// Dołącz treść rozmowy z wybranym urządzeniem.
    pub conversation: bool,
    /// Nagranie programu producenta i zmiany, które w nim zrobiono.
    pub recording: Option<Arc<Recording>>,
    /// Klucz trzymamy wyłącznie w pamięci, nigdy w raporcie.
    pub attached: Option<String>,
    pub live: Option<Loss>,
    pub changes: String,
}

impl Default for Answers {
    fn default() -> Self {
        Self {
            problem: None,
            device: None,
            did: String::new(),
            happened: String::new(),
            expected: String::new(),
            conversation: true,
            recording: None,
            attached: None,
            live: None,
            changes: String::new(),
        }
    }
}

/// Strona, która zmienia się po powrocie, nie gubi wpisanych odpowiedzi.
impl gpui::Global for Answers {}

impl Answers {
    pub fn detach(&mut self) {
        self.recording = None;
        self.attached = None;
        self.live = None;
        self.changes.clear();
    }

    pub fn can_export(&self, facts: &Facts) -> bool {
        self.recording.as_ref().is_none_or(|recording| {
            self.device.is_some()
                && self.attached == self.device
                && facts.chosen(self).and_then(Unit::model) == Some(recording.model)
        })
    }
}

/// Dziennik innego naszego programu.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) enum Engine {
    Running { version: String, uptime: u64 },
    Stopped,
    Silent,
}

/// Wszystko, co trafia do raportu, zebrane w jednej chwili.
#[derive(Clone, Debug, Default)]
pub(crate) struct Facts {
    pub now: Moment,
    /// Wersja, rodzaj wydania, system, tryb i język.
    pub app: String,
    pub commit: Option<String>,
    pub system: String,
    pub board: Option<(String, String)>,
    pub gpus: Vec<Adapter>,
    pub units: Vec<Unit>,
    /// Integracje dostępne w tym wydaniu.
    pub integrations: Vec<&'static str>,
    pub programs: Vec<programs::Program>,
    /// Działa OpenRGB, którego nie uruchomił NGineHub.
    pub foreign_openrgb: bool,
    /// Nazwa i wartość.
    pub state: Vec<(String, String)>,
    pub engines: Vec<(&'static str, Engine)>,
    /// Pierwszy należy do programu, którego dotyczy raport.
    pub journals: Vec<Snapshot>,
    pub crashes: Vec<Crash>,
    /// Numery seryjne podłączonych urządzeń. Służą tylko do ich usuwania.
    pub serials: Vec<String>,
}

impl Facts {
    pub fn chosen(&self, answers: &Answers) -> Option<&Unit> {
        let wanted = answers.device.as_ref()?;
        self.units.iter().find(|unit| unit.identity() == *wanted)
    }
}

/// Nazwa okna jednej marki w dzienniku. Sam identyfikator marki SteelSeries
/// zajmuje już jej silnik.
pub(crate) fn window_name(integration: &str) -> String {
    format!("{integration}-window")
}

static COMMIT: OnceLock<&'static str> = OnceLock::new();

/// Zmiana, z której powstał program. Zna ją tylko plik wykonywalny.
pub fn set_commit(id: &'static str) {
    let _ = COMMIT.set(id);
}

/// `nginehub.exe --report`: ten sam plik bez okna, gdy okno się nie otwiera.
pub fn write_report(entries: &'static [Integration]) -> ExitCode {
    crate::link::only_look();
    let facts = gather(entries, Place::CommandLine, gather::saved_state());
    match save(&facts, &Answers::default()) {
        Ok(path) => {
            println!("{}", path.display());
            if let Err(error) = reveal(&path) {
                trace::error("report", format_args!("folder not shown: {error}"));
            }
            ExitCode::SUCCESS
        }
        Err(error) => {
            trace::error("report", format_args!("not saved: {error}"));
            ExitCode::FAILURE
        }
    }
}

/// Zapisuje raport obok opisów awarii.
pub(crate) fn save(facts: &Facts, answers: &Answers) -> io::Result<PathBuf> {
    save_to(facts, answers, || {
        Ok(ngine_platform::data_dir()?.join("reports"))
    })
}

pub(crate) fn save_to(
    facts: &Facts,
    answers: &Answers,
    folder: impl FnOnce() -> io::Result<PathBuf>,
) -> io::Result<PathBuf> {
    if !answers.can_export(facts) {
        return Err(io::ErrorKind::InvalidInput.into());
    }
    let folder = folder()?;
    std::fs::create_dir_all(&folder)?;
    let report = render(facts, answers, Scope::File);
    let path = write_new(&folder, trace::now(), |file| {
        file.write_all(report.text().as_bytes())
    })?;
    // Zgoda była na ten jeden plik.
    if let Some(recording) = &answers.recording {
        recording.receipt.spend();
    }
    Ok(path)
}

fn write_new(
    folder: &Path,
    now: Moment,
    write: impl FnOnce(&mut std::fs::File) -> io::Result<()>,
) -> io::Result<PathBuf> {
    let base = text::file_name(now);
    let stem = base.trim_end_matches(".txt");
    for index in 0u32.. {
        let path = if index == 0 {
            folder.join(&base)
        } else {
            folder.join(format!("{stem}-{index}.txt"))
        };
        let mut file = match std::fs::File::create_new(&path) {
            Ok(file) => file,
            Err(error) if error.kind() == io::ErrorKind::AlreadyExists => continue,
            Err(error) => return Err(error),
        };
        let written = write(&mut file).and_then(|_| file.flush());
        drop(file);
        if let Err(error) = written {
            let _ = std::fs::remove_file(&path);
            return Err(error);
        }
        return Ok(path);
    }
    Err(io::ErrorKind::AlreadyExists.into())
}

/// Okno używa do tego GPUI, którego tu jeszcze nie ma.
#[cfg(windows)]
fn reveal(path: &Path) -> io::Result<()> {
    use std::os::windows::process::CommandExt;
    let root = std::env::var_os("SystemRoot").ok_or(io::ErrorKind::NotFound)?;
    // Eksplorator nie rozumie cudzysłowu wokół całego argumentu.
    std::process::Command::new(Path::new(&root).join("explorer.exe"))
        .raw_arg(format!("/select,\"{}\"", path.display()))
        .spawn()
        .map(drop)
}

#[cfg(not(windows))]
fn reveal(path: &Path) -> io::Result<()> {
    let folder = path.parent().ok_or(io::ErrorKind::NotFound)?;
    let mut command = std::process::Command::new("xdg-open");
    command.arg(folder).spawn().map(drop)
}
