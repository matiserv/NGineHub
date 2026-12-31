//! Przyczyny, które widać w samych danych. W pliku mają stały kod i opis po
//! angielsku, a w oknie wyjaśnienie z następnym krokiem, bo wiele problemów
//! użytkownik rozwiąże bez zgłoszenia.

use ngine_core::privacy::Reason;
use ngine_core::t;
use ngine_core::trace::{Event, Outcome};

use super::{Answers, Engine, Facts, HUB, Unit, programs};

/// Tyle różnych nieudanych zapisów wystarczy. Reszta jest w zdarzeniach.
const UNCONFIRMED: usize = 3;

#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) enum Finding {
    VendorApp {
        name: &'static str,
        files: String,
        /// Obsługuje wybrane urządzenie, a nie tylko inny sprzęt tej marki.
        same: bool,
    },
    UnknownModel {
        device: String,
        brand: Option<&'static str>,
    },
    CannotOpen {
        device: String,
        why: String,
        times: u32,
    },
    NoReply {
        device: String,
        sent: u64,
    },
    NotConfirmed(String),
    EngineStopped(&'static str),
    EngineSilent(&'static str),
    Crash {
        program: String,
        /// Czas przed raportem, np. `5 h`.
        ago: String,
        cause: String,
    },
    OtherOpenRgb,
    TwoOwners {
        device: String,
        names: String,
    },
}

/// Nazwa programu, którą użytkownik zna z okien i Menedżera zadań.
fn program_name(program: &str) -> String {
    match program {
        HUB => "NGineHub".into(),
        "logingine" => "LogiNGine".into(),
        "steelngine" => "SteelNGine".into(),
        "audiongine" => "Audio".into(),
        other => other.into(),
    }
}

impl Finding {
    pub fn code(&self) -> &'static str {
        match self {
            Self::VendorApp { .. } => "vendor-app",
            Self::UnknownModel { brand: Some(_), .. } => "unknown-model",
            Self::UnknownModel { brand: None, .. } => "unknown-device",
            Self::CannotOpen { .. } => "cannot-open",
            Self::NoReply { .. } => "no-reply",
            Self::NotConfirmed(_) => "not-confirmed",
            Self::EngineStopped(_) => "engine-stopped",
            Self::EngineSilent(_) => "engine-silent",
            Self::Crash { .. } => "crash",
            Self::OtherOpenRgb => "other-openrgb",
            Self::TwoOwners { .. } => "two-integrations",
        }
    }

    /// Do pliku.
    pub fn text(&self) -> String {
        match self {
            Self::VendorApp { name, files, same } => {
                let what = if *same {
                    "the same device"
                } else {
                    "other connected devices"
                };
                format!("{name} is running and uses {what} ({files})")
            }
            Self::UnknownModel { device, brand } => match brand {
                Some(brand) => format!("{device} is a {brand} device that is not on our list"),
                None => format!("{device} is not on any of our lists"),
            },
            Self::CannotOpen { device, why, times } => {
                format!("{device} could not be opened, tried {times} times: {why}")
            }
            Self::NoReply { device, sent } => {
                format!("{device} did not answer any of {sent} reports")
            }
            Self::NotConfirmed(what) => what.clone(),
            Self::EngineStopped(program) => {
                format!("{program} is not running although its devices are connected")
            }
            Self::EngineSilent(program) => {
                format!("{program} is running but does not respond, or it is an older version")
            }
            Self::Crash {
                program,
                ago,
                cause,
            } => format!("{program} crashed {ago} before this report: {cause}"),
            Self::OtherOpenRgb => {
                "another copy of OpenRGB is running, so ours does not start".into()
            }
            Self::TwoOwners { device, names } => format!("{device} is claimed by {names}"),
        }
    }

    /// Do okna: co się stało i co zrobić.
    pub fn advice(&self) -> String {
        match self {
            Self::VendorApp { name, .. } => t!("diagnostics.find.vendor_app", name),
            Self::UnknownModel { device, brand } => match brand {
                Some(brand) => t!("diagnostics.find.unknown_model", device, brand),
                None => t!("diagnostics.find.unknown_device", device),
            },
            Self::CannotOpen { device, .. } => t!("diagnostics.find.cannot_open", device),
            Self::NoReply { device, .. } => t!("diagnostics.find.no_reply", device),
            Self::NotConfirmed(_) => t!("diagnostics.find.not_confirmed").into(),
            Self::EngineStopped(program) => {
                t!("diagnostics.find.engine_stopped", program_name(program))
            }
            Self::EngineSilent(program) => {
                t!("diagnostics.find.engine_silent", program_name(program))
            }
            Self::Crash { program, .. } => t!("diagnostics.find.crash", program_name(program)),
            Self::OtherOpenRgb => t!("diagnostics.find.other_openrgb").into(),
            Self::TwoOwners { device, names } => {
                t!("diagnostics.find.two_integrations", device, names)
            }
        }
    }
}

pub(crate) fn findings(facts: &Facts, answers: &Answers) -> Vec<Finding> {
    let chosen = facts.chosen(answers);
    let mut found = vendor_apps(facts, chosen);
    if facts.foreign_openrgb {
        found.push(Finding::OtherOpenRgb);
    }
    found.extend(engines(facts));
    found.extend(cannot_open(facts));
    found.extend(no_reply(facts));
    found.extend(not_confirmed(facts));
    found.extend(two_owners(facts));
    found.extend(unknown_models(facts, chosen));
    found.extend(recent_crashes(facts));
    found
}

fn vendor_apps(facts: &Facts, chosen: Option<&Unit>) -> Vec<Finding> {
    let uses = |program: &programs::Program, unit: &Unit| {
        let model = unit.model();
        // Nieznany model tej marki też może należeć do jej programu.
        let brand = model.and_then(|(vid, _)| programs::brand_of(vid, &unit.product));
        let brand = brand.filter(|_| unit.owners.is_empty());
        let owners = unit.owners.iter().map(|owner| owner.id);
        let mut ids = owners.chain(brand.map(|(id, _)| id));
        ids.any(|id| program.uses(id))
    };
    let mut found: Vec<Finding> = Vec::new();
    // OpenRGB użytkownika ma własny opis.
    let others = facts
        .programs
        .iter()
        .filter(|p| p.name != programs::OPENRGB);
    for program in others {
        let same = chosen.is_some_and(|unit| uses(program, unit));
        let connected = facts.units.iter().filter(|unit| unit.connected);
        if !same && !connected.clone().any(|unit| uses(program, unit)) {
            continue;
        }
        let known = found.iter_mut().find_map(|finding| match finding {
            Finding::VendorApp { name, files, .. } if *name == program.name => Some(files),
            _ => None,
        });
        match known {
            Some(files) => *files += &format!(", {}", program.file),
            None => found.push(Finding::VendorApp {
                name: program.name,
                files: program.file.clone(),
                same,
            }),
        }
    }
    found.sort_by_key(|finding| !matches!(finding, Finding::VendorApp { same: true, .. }));
    found
}

fn engines(facts: &Facts) -> Vec<Finding> {
    // AudioNGine nie ma własnych urządzeń, więc bez niego nic nie musi brakować.
    let has_devices = |program: &str| {
        let integration = match program {
            "logingine" => "lifengine",
            "steelngine" => "steelngine",
            _ => return false,
        };
        let mut units = facts.units.iter().filter(|unit| unit.connected);
        units.any(|unit| unit.owners.iter().any(|owner| owner.id == integration))
    };
    let find = |(program, engine): &(&'static str, Engine)| match engine {
        Engine::Running { .. } => None,
        Engine::Stopped if has_devices(program) => Some(Finding::EngineStopped(program)),
        Engine::Stopped => None,
        Engine::Silent => Some(Finding::EngineSilent(program)),
    };
    facts.engines.iter().filter_map(find).collect()
}

fn errors<'a>(facts: &'a Facts, area: &'a str) -> impl Iterator<Item = &'a Event> {
    let events = facts.journals.iter().flat_map(|journal| &journal.events);
    events.filter(move |event| event.is_error && event.area == area)
}

/// Dziennik podaje przy otwieraniu sam model. Numer dodajemy, gdy jest jeden.
fn mark_of(facts: &Facts, model: (u16, u16)) -> String {
    let mut units = facts.units.iter().filter(|u| u.model() == Some(model));
    match (units.next(), units.next()) {
        (Some(unit), None) => unit.title(),
        _ => format!("{:04X}:{:04X}", model.0, model.1),
    }
}

fn cannot_open(facts: &Facts) -> Vec<Finding> {
    let mut found: Vec<((u16, u16), String, u32)> = Vec::new();
    for event in errors(facts, "hid") {
        let Some((model, why)) = event.text.split_once(" cannot be opened: ") else {
            continue;
        };
        let number = |text: &str| u16::from_str_radix(text, 16).ok();
        let model = model.split_once(':');
        let model = model.and_then(|(vid, pid)| Some((number(vid)?, number(pid)?)));
        let Some(model) = model else { continue };
        // Po późniejszej udanej rozmowie to już nie jest przyczyna.
        let links = facts.journals.iter().flat_map(|journal| &journal.links);
        let talked = links
            .filter(|link| (link.place.vid, link.place.pid) == model)
            .flat_map(|link| link.talk.iter().chain(&link.stream))
            .any(|op| op.at > event.at && op.outcome == Outcome::Done);
        if talked {
            continue;
        }
        match found.iter_mut().find(|(known, ..)| *known == model) {
            Some((_, last, times)) => {
                why.clone_into(last);
                *times += event.repeats;
            }
            None => found.push((model, why.to_owned(), event.repeats)),
        }
    }
    let found = found.into_iter();
    found
        .map(|(model, why, times)| Finding::CannotOpen {
            device: mark_of(facts, model),
            why,
            times,
        })
        .collect()
}

/// Liczymy całe urządzenie, bo sama jego jedna kolekcja często milczy.
fn no_reply(facts: &Facts) -> Vec<Finding> {
    let find = |unit: &Unit| {
        let links = facts.journals.iter().flat_map(|journal| &journal.links);
        let links = links.filter(|link| unit.is_at(&link.place));
        let (mut sent, mut received, mut silent) = (0, 0, 0);
        for link in links {
            sent += link.stats.sent;
            // Odpowiedź, której nie umiemy połączyć z pytaniem, też jest znakiem
            // życia, ale ruch i klawisze nie.
            let quiet = link.quiet.iter();
            let quiet = quiet.filter(|quiet| quiet.reason == Reason::NoRequest);
            let quiet = quiet.map(|quiet| quiet.count);
            received += link.stats.received + quiet.sum::<u64>();
            silent += link.stats.silent;
        }
        // Dziennik nie pokazuje odpowiedzi z kolekcji, w której mogłyby być
        // klawisze. O rozmowie świadczy wtedy udany odczyt albo zapis.
        let is_success = |event: &Event| {
            let rest = event.text.strip_prefix(&unit.key);
            let rest = rest.filter(|_| event.area == "device" && !unit.key.is_empty());
            rest.is_some_and(|rest| {
                rest.starts_with(" read ok in ") || rest.starts_with(" save ok in ")
            })
        };
        let mut events = facts.journals.iter().flat_map(|journal| &journal.events);
        let has_talked = events.any(is_success);
        (sent > 0 && silent > 0 && received == 0 && !has_talked).then(|| Finding::NoReply {
            device: unit.title(),
            sent,
        })
    };
    facts.units.iter().filter_map(find).collect()
}

/// Sama różnica nie zna urządzenia. Podaje je wynik całego zapisu, który
/// trafia do tego samego dziennika zaraz po niej.
fn not_confirmed(facts: &Facts) -> Vec<Finding> {
    let mut found: Vec<(ngine_core::trace::Moment, String)> = Vec::new();
    for journal in &facts.journals {
        let of_devices = |event: &&Event| event.area == "device";
        let events: Vec<_> = journal.events.iter().filter(of_devices).collect();
        for (n, event) in events.iter().enumerate() {
            if !event.text.contains(" not confirmed: asked ") {
                continue;
            }
            let later = &events[n + 1..];
            let failed = later
                .iter()
                .find(|event| event.text.contains(" failed in "));
            let address = failed.and_then(|event| event.text.split(' ').next());
            // Udane ponowienie zapisu to już nie jest problem.
            let is_saved = address.is_some_and(|address| {
                let saved = format!("{address} save ok in ");
                later.iter().any(|event| event.text.starts_with(&saved))
            });
            if !is_saved {
                let device = address.map(|address| format!("{address} "));
                found.push((event.at, device.unwrap_or_default() + &event.text));
            }
        }
    }
    found.sort_by_key(|(at, _)| std::cmp::Reverse(*at));
    let mut texts: Vec<String> = Vec::new();
    for (_, text) in found {
        if !texts.contains(&text) {
            texts.push(text);
        }
    }
    texts.truncate(UNCONFIRMED);
    texts.into_iter().map(Finding::NotConfirmed).collect()
}

fn two_owners(facts: &Facts) -> Vec<Finding> {
    let find = |unit: &Unit| {
        let shown = unit.owners.iter().filter(|owner| owner.shown);
        let mut names: Vec<_> = shown.map(|owner| owner.id).collect();
        names.sort_unstable();
        names.dedup();
        (names.len() > 1).then(|| Finding::TwoOwners {
            device: unit.title(),
            names: names.join(", "),
        })
    };
    facts.units.iter().filter_map(find).collect()
}

fn unknown_models(facts: &Facts, chosen: Option<&Unit>) -> Vec<Finding> {
    let find = |unit: &Unit| {
        let (vid, _) = unit.model()?;
        if !unit.owners.is_empty() || !unit.connected || unit.known.is_some() {
            return None;
        }
        let is_chosen = chosen == Some(unit);
        let brand = programs::brand_of(vid, &unit.product);
        // Na Linuksie część marek nie ma integracji, więc model nic nie zmienia.
        let brand = brand.filter(|(id, _)| facts.integrations.contains(id));
        let ours = brand.is_some()
            && !unit.interfaces.is_empty()
            && !lights_only(unit)
            && !programs::VIRTUAL.contains(&unit.model()?)
            && whole(facts, unit).is_none();
        (ours || is_chosen).then(|| Finding::UnknownModel {
            device: unit.title(),
            brand: brand.map(|(_, name)| name),
        })
    };
    let mut found: Vec<_> = facts.units.iter().filter_map(find).collect();
    let chosen = chosen.map(Unit::title);
    let is_chosen = |finding: &Finding| match finding {
        Finding::UnknownModel { device, .. } => Some(device) == chosen.as_ref(),
        _ => false,
    };
    found.sort_by_key(|finding| !is_chosen(finding));
    found
}

/// `HyperX QuadCast 2 Controller` to osobne urządzenie USB w rozpoznanym
/// `HyperX QuadCast 2`. Zwraca to rozpoznane.
pub(super) fn whole<'a>(facts: &'a Facts, part: &Unit) -> Option<&'a Unit> {
    facts.units.iter().find(|unit| {
        let (Some((vid, ..)), Some((other, ..))) = (unit.usb, part.usb) else {
            return false;
        };
        let known = !unit.owners.is_empty() && !unit.product.is_empty();
        known && vid == other && part.product.starts_with(&format!("{} ", unit.product))
    })
}

/// Światła płyty głównej mają numer jej producenta, ale rozpoznajemy je po
/// samej płycie, a steruje nimi OpenRGB.
fn lights_only(unit: &Unit) -> bool {
    let product = unit.product.to_ascii_lowercase();
    ["aura", "mystic light", "led controller"]
        .iter()
        .any(|name| product.contains(name))
}

fn recent_crashes(facts: &Facts) -> Vec<Finding> {
    let now = std::time::UNIX_EPOCH + std::time::Duration::from_micros(facts.now);
    let crashes = facts.crashes.iter().map(|crash| {
        let age = now.duration_since(crash.when).unwrap_or_default();
        // Pierwszy wiersz to wersja, drugi adres programu, a dalej jest przyczyna.
        let cause: Vec<_> = crash.text.lines().skip(2).take(2).map(str::trim).collect();
        Finding::Crash {
            program: crash.program.clone(),
            ago: match age.as_secs() / 60 {
                minutes @ ..60 => format!("{minutes} min"),
                minutes => format!("{} h", minutes / 60),
            },
            cause: cause.join(" ").chars().take(300).collect(),
        }
    });
    crashes.collect()
}
