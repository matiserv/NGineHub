//! Zbiera dane do raportu. Trwa od kilkuset milisekund do kilku sekund, gdy
//! któryś silnik się zawiesił, więc nigdy w wątku okna. Niczego nie wysyła do
//! urządzeń.

use std::thread;

use ngine_core::adapters::{self, HardwareSnapshot};
use ngine_core::desk::SyncProfile;
use ngine_core::i18n::language;
use ngine_core::openrgb::{self, Running};
use ngine_core::{hid, trace};

use super::devices::{Claim, Owner, arrange, public_name};
use super::{COMMIT, Engine, Facts, Unit, programs, window_name};
use crate::{Integration, Inventory, catalogue::Support, host::HUB};

const ENGINES: [&str; 3] = ["logingine", "steelngine", "audiongine"];

/// Skąd powstaje raport.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Place {
    Hub,
    /// Okno jednej marki.
    Brand,
    CommandLine,
}

/// `state` opisuje to, co wie tylko wątek okna.
pub(crate) fn gather(
    entries: &'static [Integration],
    place: Place,
    state: Vec<(String, String)>,
) -> Facts {
    // Podgląd i testy nie zaglądają do działających programów użytkownika.
    let isolated = entries.iter().all(|entry| (entry.isolated)());
    let processes = programs::all();
    // Najpierw silniki, bo samo wykrywanie potrafi uruchomić LogiNGine.
    let (engines, mut journals) = if isolated {
        Default::default()
    } else {
        ask_others(entries, place, &processes)
    };
    let own = trace::snapshot(&match place {
        Place::Hub => HUB.to_owned(),
        Place::Brand => window_name(entries[0].id),
        Place::CommandLine => "report".to_owned(),
    });
    // Z wiersza poleceń raport dotyczy otwartego okna, o ile jeszcze działa.
    let is_engine = |journal: &trace::Snapshot| ENGINES.contains(&journal.program.as_str());
    let windows = journals.iter().take_while(|journal| !is_engine(journal));
    let windows = windows.count();
    journals.insert(windows, own);

    let hardware = HardwareSnapshot::default();
    let places: Vec<_> = journals
        .iter()
        .flat_map(|journal| &journal.links)
        .map(|link| link.place.clone())
        .collect();
    let mut units = arrange(
        hid::survey(),
        hardware.usb_descriptions(),
        claims(entries, &hardware),
        &places,
    );
    name_parts(entries, &mut units);
    if !isolated {
        // Nieznanego modelu nie da się dodać bez opisu jego raportów. Opis
        // wybranego urządzenia dochodzi po wyborze.
        let unknown = units.iter_mut().filter(|unit| unit.owners.is_empty());
        unknown.for_each(describe);
    }
    #[cfg(windows)]
    let state = [state, vec![("extensions".into(), extensions())]].concat();
    let mut found: Vec<_> = processes
        .iter()
        .filter_map(|(_, file)| programs::Program::known(file))
        .collect();
    found.sort_by_key(|program| (program.name, program.file.to_ascii_lowercase()));
    found.dedup();
    let foreign = openrgb::running() != Running::Nobody;
    if !foreign {
        // Zostaje tylko nasza własna, dołączona kopia.
        found.retain(|program| program.name != programs::OPENRGB);
    }
    let board = hardware.base_board();
    let serials = hardware.usb_descriptions().iter();
    let serials = serials.map(|device| device.serial.clone());
    Facts {
        app: app(place),
        commit: COMMIT.get().map(|id| (*id).to_owned()),
        system: adapters::system(),
        board: board.map(|(maker, model)| (maker.to_owned(), model.to_owned())),
        gpus: hardware
            .gpus()
            .iter()
            // Programowa karta Microsoftu jest w każdym Windows.
            .filter(|card| card.vendor != 0x1414)
            .cloned()
            .collect(),
        units,
        integrations: entries.iter().map(|entry| entry.id).collect(),
        programs: found,
        foreign_openrgb: foreign,
        state,
        engines,
        journals,
        crashes: scrubbed_crashes(),
        serials: serials.filter(|serial| !serial.is_empty()).collect(),
        now: trace::now(),
    }
}

/// Nazywa urządzenia, które umiemy tylko nazwać i które nie mają karty.
fn name_parts(entries: &'static [Integration], units: &mut [Unit]) {
    let mut unnamed: Vec<_> = units
        .iter_mut()
        .filter(|unit| unit.owners.is_empty() && unit.connected)
        .collect();
    if unnamed.is_empty() {
        return;
    }
    for entry in entries {
        for listed in (entry.catalogue)() {
            // Model z obsługą, którego skan nie rozpoznał, to nadal kłopot.
            if listed.usb.is_none() || listed.support != Support::Recognised {
                continue;
            }
            let same = unnamed.iter_mut().filter(|unit| unit.model() == listed.usb);
            for unit in same {
                let name = || format!("{}: {}", entry.id, listed.name);
                unit.known.get_or_insert_with(name);
            }
        }
    }
}

/// Dopisuje opisy raportów HID. Otwiera urządzenie, ale niczego nie wysyła.
pub(crate) fn describe(unit: &mut Unit) {
    if unit.connected {
        hid::describe(&mut unit.interfaces);
    }
}

fn app(place: Place) -> String {
    let build = if cfg!(debug_assertions) {
        "debug"
    } else {
        "release"
    };
    let mode = match place {
        Place::Hub => "hub",
        Place::Brand => "standalone",
        Place::CommandLine => "command",
    };
    format!(
        "{} {build} {}-{} {mode} {}",
        env!("CARGO_PKG_VERSION"),
        std::env::consts::OS,
        std::env::consts::ARCH,
        language().code(),
    )
}

type Others = (Vec<(&'static str, Engine)>, Vec<trace::Snapshot>);

/// Zawieszony program zajmuje 3 sekundy, więc pytamy wszystkie naraz.
fn ask_all(programs: &[String]) -> Vec<Option<std::io::Result<trace::Snapshot>>> {
    thread::scope(|scope| {
        let threads: Vec<_> = programs
            .iter()
            .map(|program| scope.spawn(move || trace::ask(program)))
            .collect();
        let answers = threads.into_iter().map(|thread| thread.join().ok());
        answers.collect()
    })
}

fn ask_others(
    entries: &'static [Integration],
    place: Place,
    processes: &[(u32, String)],
) -> Others {
    let mut asked = ENGINES.to_vec();
    let mut names: Vec<_> = ENGINES.map(str::to_owned).into();
    if place == Place::CommandLine {
        asked.insert(0, HUB);
        names.insert(0, HUB.to_owned());
        names.extend(entries.iter().map(|entry| window_name(entry.id)));
    }
    let mut answers = ask_all(&names);
    // Okna pojedynczych marek zwykle nie działają, więc brak odpowiedzi nic
    // nie znaczy.
    let windows = answers.split_off(asked.len()).into_iter();
    let windows: Vec<_> = windows.flatten().filter_map(Result::ok).collect();

    let mut engines = Vec::new();
    let mut journals = Vec::new();
    for (program, answer) in asked.into_iter().zip(answers) {
        let engine = match answer {
            Some(Ok(journal)) => {
                let running = Engine::Running {
                    version: journal.version.clone(),
                    uptime: journal.uptime,
                };
                journals.push(journal);
                running
            }
            Some(Err(error)) if error.kind() == std::io::ErrorKind::NotFound => {
                if is_running(program, processes) {
                    Engine::Silent
                } else {
                    Engine::Stopped
                }
            }
            _ => Engine::Silent,
        };
        engines.push((program, engine));
        if program == HUB {
            journals.extend(windows.iter().cloned());
        }
    }
    (engines, journals)
}

/// Program, który działa, ale nie otworzył dziennika, zawiesił się na starcie.
fn is_running(program: &str, processes: &[(u32, String)]) -> bool {
    let files = [
        program.to_owned(),
        format!("{program}.exe"),
        format!("{program}-engine.exe"),
    ];
    let files = if program == HUB {
        &files[..2]
    } else {
        &files[2..]
    };
    processes.iter().any(|(number, file)| {
        *number != std::process::id() && files.iter().any(|name| file.eq_ignore_ascii_case(name))
    })
}

fn claims(entries: &'static [Integration], hardware: &HardwareSnapshot) -> Vec<Claim> {
    let all = Inventory::detect(entries, hardware);
    let mut shown = all.clone();
    Inventory::organize(&mut shown);
    all.into_iter()
        .map(|report| {
            let visible = shown.iter().any(|other| {
                other.entry.id == report.entry.id
                    && other.device.kind == report.device.kind
                    && other.device.instance == report.device.instance
            });
            Claim {
                owner: Owner {
                    id: report.entry.id,
                    kind: report.device.kind,
                    name: public_name(report.entry.id, &report.device),
                    shown: visible,
                },
                instance: report.device.instance,
            }
        })
        .collect()
}

#[cfg(windows)]
fn extensions() -> String {
    let catalog = ngine_core::extensions::catalog();
    let enabled = catalog.packages.iter().filter(|p| p.enabled).count();
    let failed = catalog.packages.iter().filter(|p| p.failed).count();
    let invalid = catalog.invalid;
    format!("{enabled} enabled, {failed} failed, {invalid} invalid")
}

/// Wierszami, bo całego opisu nie warto przeszukiwać po każdej zamianie od nowa.
fn scrubbed_crashes() -> Vec<trace::Crash> {
    let mut crashes = trace::crashes();
    for crash in &mut crashes {
        let lines: Vec<_> = crash.text.lines().map(trace::scrub).collect();
        crash.text = lines.join("\n");
    }
    crashes
}

pub(crate) fn on_off(on: bool) -> String {
    if on { "on" } else { "off" }.into()
}

/// Stan z plików, gdy nie ma okna, które by go znało.
pub(super) fn saved_state() -> Vec<(String, String)> {
    let profile = SyncProfile::load().unwrap_or_default();
    let package = if openrgb::package_ready() {
        "ready"
    } else {
        "missing"
    };
    vec![
        ("shared rgb".into(), on_off(profile.enabled)),
        ("computer lights".into(), on_off(profile.pc)),
        ("openrgb".into(), package.into()),
    ]
}
