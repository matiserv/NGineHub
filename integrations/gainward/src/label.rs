//! Etykieta karty ze zmienionym BIOS-em. Zmienia tylko nazwę na stronie,
//! nigdy wybór kontrolera.
use std::{collections::BTreeSet, io, path::PathBuf, sync::Mutex};

use ngine_core::t;
use ngine_ui::{
    DeviceKind,
    extras::{Flag, LocalSwitches},
};
use std::io::Write;

use crate::{DEVICES, detect::Gpu};

/// Karty z ostatniego odczytu, którym można nadać etykietę.
static CARDS: Mutex<Vec<(String, String)>> = Mutex::new(Vec::new());

/// DXGI nie podaje adresu magistrali. Bez niego dwie jednakowe karty mogłyby
/// odziedziczyć tę samą etykietę.
pub(crate) fn id(card: &Gpu) -> Option<String> {
    let bus = card.pci_bus_id.as_deref()?;
    (card.vendor == "Palit").then(|| format!("{bus}-{}-{}", card.vendor, card.adapter.name))
}

/// "Gainward / Palit · RTX 5070 Ti" i "Palit · RTX 5070 Ti" to ta sama karta.
pub(crate) fn apply(name: &str) -> String {
    let model = name.split_once(" · ").map_or(name, |(_, model)| model);
    format!("Gainward · {model}")
}

pub(crate) fn remember(cards: &[Gpu]) {
    let known = cards
        .iter()
        .filter_map(|card| Some((id(card)?, crate::card_name(card))));
    *CARDS.lock().unwrap_or_else(|e| e.into_inner()) = known.collect();
}

fn path() -> io::Result<PathBuf> {
    #[cfg(windows)]
    let path = std::env::current_exe()?.with_file_name("device-labels.txt");
    #[cfg(target_os = "linux")]
    let path = ngine_platform::data_dir()?.join("device-labels.txt");
    Ok(path)
}

pub(crate) fn load() -> io::Result<BTreeSet<String>> {
    match std::fs::read_to_string(path()?) {
        Ok(text) => Ok(text.lines().map(String::from).collect()),
        Err(error) if error.kind() == io::ErrorKind::NotFound => Ok(BTreeSet::new()),
        Err(error) => Err(error),
    }
}

fn save(id: &str, on: bool) -> io::Result<()> {
    // Modyfikujemy tylko wskazany klucz i nie zapisujemy pustego zestawu
    // po nieudanym odczycie. Karta mogła zniknąć od otwarcia strony.
    let cards = CARDS.lock().unwrap_or_else(|e| e.into_inner());
    if cards
        .iter()
        .filter(|(candidate, _)| candidate == id)
        .count()
        != 1
    {
        return Err(io::ErrorKind::NotFound.into());
    }
    let mut labels = load()?;
    if on {
        labels.insert(id.to_owned());
    } else {
        labels.remove(id);
    }
    let lines: Vec<_> = labels.iter().map(String::as_str).collect();
    let path = path()?;
    let folder = path.parent().ok_or(io::ErrorKind::InvalidInput)?;
    std::fs::create_dir_all(folder)?;
    let mut file = tempfile::NamedTempFile::new_in(folder)?;
    file.write_all(lines.join("\n").as_bytes())?;
    file.as_file().sync_all()?;
    file.persist(path).map_err(|error| error.error)?;
    Ok(())
}

pub(crate) fn switches() -> LocalSwitches {
    LocalSwitches {
        title: t!("hub.gpu.alias_tab"),
        kind: &DeviceKind::Gpu,
        label: t!("hub.gpu.alias"),
        help: t!("hub.gpu.help"),
        hardware: DEVICES,
        load: || {
            let cards = CARDS.lock().unwrap_or_else(|e| e.into_inner());
            if cards.is_empty() {
                return Ok(Vec::new());
            }
            let labels = load()?;
            Ok(cards
                .iter()
                .map(|(id, name)| Flag {
                    id: id.clone(),
                    name: if cards.len() > 1 {
                        format!("{name} · {}", id.split('-').next().unwrap_or_default())
                    } else {
                        name.clone()
                    },
                    on: labels.contains(id),
                })
                .collect())
        },
        save,
    }
}
