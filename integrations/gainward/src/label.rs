//! Etykieta karty ze zmienionym BIOS-em. Zmienia tylko nazwę na stronie,
//! nigdy wybór kontrolera.
use std::{collections::BTreeSet, io, path::PathBuf, sync::Mutex};

use gpui::{App, AppContext, Context, IntoElement, Render, Window, prelude::*};
use ngine_core::t;
use ngine_ui::{device_panel::Editor, hardware, widgets::*};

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

pub(crate) fn load() -> BTreeSet<String> {
    let text = path().and_then(std::fs::read_to_string);
    text.unwrap_or_default().lines().map(String::from).collect()
}

fn save(labels: &BTreeSet<String>) -> io::Result<()> {
    let lines: Vec<_> = labels.iter().map(String::as_str).collect();
    let path = path()?;
    if let Some(parent) = path.parent() {
        std::fs::create_dir_all(parent)?;
    }
    std::fs::write(path, lines.join("\n"))
}

pub(crate) fn editor(cx: &mut App) -> Option<Editor> {
    let cards = CARDS.lock().unwrap_or_else(|e| e.into_inner()).clone();
    (!cards.is_empty()).then(|| Editor {
        id: "label",
        title: t!("hub.gpu.alias_tab"),
        icon: Icon::Bars,
        kinds: &[ngine_ui::DeviceKind::Gpu],
        joins: None,
        view: cx
            .new(|_| Labels {
                cards,
                chosen: load(),
                failed: false,
            })
            .into(),
    })
}

struct Labels {
    cards: Vec<(String, String)>,
    chosen: BTreeSet<String>,
    failed: bool,
}

impl Labels {
    fn toggle(&mut self, id: &str, cx: &mut Context<Self>) {
        let mut chosen = self.chosen.clone();
        if !chosen.remove(id) {
            chosen.insert(id.to_owned());
        }
        self.failed = save(&chosen).is_err();
        if !self.failed {
            self.chosen = chosen;
            hardware::refresh(DEVICES, cx);
        }
    }
}

impl Render for Labels {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let cards = self.cards.clone().into_iter().map(|(id, name)| {
            let on = self.chosen.contains(&id);
            let key = id.clone();
            card(name).child(switch(
                id,
                t!("hub.gpu.alias"),
                t!("hub.gpu.help"),
                on,
                cx,
                move |view, cx| view.toggle(&key, cx),
            ))
        });
        let cards: Vec<_> = cards.collect();
        column()
            .gap_4()
            .children(cards)
            .when(self.failed, |v| v.child(warning(t!("hub.save_error"))))
    }
}
