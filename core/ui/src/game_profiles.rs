//! Zestawienie zapisanych profili. Nie otwiera sterowników, nie uruchamia
//! silników i nie utożsamia profilu programu z numerem w pamięci urządzenia.
use crate::{
    DeviceKind, Integration, Inventory, Navigation, Report, bindings, device_panel, widgets::*,
};
use gpui::{AnyView, App, Context, IntoElement, Render, Window, div, prelude::*, rgb};
use ngine_core::{
    bindings::Deck,
    i18n::{Language, language},
    t,
};
use std::{collections::BTreeMap, io, path::Path, rc::Rc, sync::OnceLock};

pub(crate) const PAGE: &str = "hub-game-profiles";

/// Integracja sama interpretuje konfigurację silnika i wskazuje zakładkę edycji.
#[derive(Clone, Copy)]
pub struct Source {
    pub id: &'static str,
    pub kind: DeviceKind,
    /// Stała etykieta paska kart. Tłumaczenie wybiera dopiero widżet.
    pub section: &'static str,
    pub read: fn() -> io::Result<Vec<Game>>,
}

pub struct Game {
    pub exe: String,
    pub name: String,
    pub enabled: bool,
    pub summary: String,
    pub audio: bool,
}

static SOURCES: OnceLock<&'static [Source]> = OnceLock::new();

pub fn register(sources: &'static [Source]) {
    let _ = SOURCES.set(sources);
}

/// Wyłącznie odczyt. Pełne uruchomienie silnika może naprawiać lub przenosić
/// pliki, czego nie wolno robić z poziomu podsumowania.
pub fn read_config<T: serde::de::DeserializeOwned>(path: &Path) -> io::Result<Option<T>> {
    use std::{fs::File, io::Read};
    let file = match File::open(path) {
        Ok(file) => file,
        Err(e) if e.kind() == io::ErrorKind::NotFound => return Ok(None),
        Err(e) => return Err(e),
    };
    const MAX: u64 = 16 * 1024 * 1024;
    if !file.metadata()?.is_file() {
        return Err(io::ErrorKind::InvalidInput.into());
    }
    let mut bytes = Vec::new();
    file.take(MAX + 1).read_to_end(&mut bytes)?;
    if bytes.len() as u64 > MAX {
        return Err(io::ErrorKind::InvalidData.into());
    }
    Ok(Some(serde_json::from_slice(&bytes)?))
}

fn assignments(deck: Deck) -> Vec<Game> {
    deck.profiles
        .into_iter()
        .enumerate()
        .map(|(i, p)| {
            let mut summary = t!("game_profiles.counts", p.bindings.len(), p.macros.len());
            if deck.selected == i {
                summary.push_str(" · ");
                summary.push_str(t!("game_profiles.default"));
            }
            Game {
                exe: p.app,
                name: p.name,
                enabled: deck.enabled,
                summary,
                audio: false,
            }
        })
        .collect()
}

#[derive(Clone)]
enum Editor {
    General,
    Device(Report),
    Brand(&'static Integration, Source),
}

impl Editor {
    fn title(&self) -> &str {
        match self {
            Self::General => t!("global.games"),
            Self::Device(r) => &r.device.name,
            Self::Brand(entry, _) => entry.name,
        }
    }

    fn symbol(&self) -> Icon {
        match self {
            Self::General => Icon::Record,
            Self::Device(r) => r.device.kind.icon(),
            Self::Brand(entry, _) => entry.symbol(),
        }
    }

    fn open(&self, nav: &Navigation, app: String, cx: &mut App) {
        match self {
            Self::General => crate::macro_page::open_general(app, cx),
            Self::Device(r) => nav.manage_section(r, bindings::SECTION),
            Self::Brand(entry, source) if entry.sound.is_some() => {
                nav.show_section(crate::sound::PAGE, source.section)
            }
            Self::Brand(entry, source) => nav.device_section(source.kind, entry.id, source.section),
        }
    }

    fn read(&self) -> io::Result<Vec<Game>> {
        match self {
            Self::General => {
                let config = ngine_core::bindings::general::General::load()?;
                Ok(config
                    .profiles
                    .iter()
                    .filter(|p| !p.bindings.is_empty() || !p.app.is_empty())
                    .map(|p| Game {
                        exe: p.app.clone(),
                        name: if p.app.is_empty() {
                            t!("global.everywhere").into()
                        } else {
                            String::new()
                        },
                        summary: t!("global.count", p.bindings.len()),
                        enabled: config.enabled,
                        audio: false,
                    })
                    .collect())
            }
            Self::Device(r) => {
                let Some(device) = bindings::device(r) else {
                    return Ok(Vec::new());
                };
                Ok(device.load_saved()?.map(assignments).unwrap_or_default())
            }
            Self::Brand(_, source) => (source.read)(),
        }
    }
}

#[derive(Default)]
struct List {
    rows: Vec<(usize, Game)>,
    failed: Vec<String>,
}

impl List {
    fn read(editors: Vec<Editor>) -> Self {
        let mut list = Self::default();
        for (i, editor) in editors.into_iter().enumerate() {
            match editor.read() {
                Ok(games) => list.rows.extend(games.into_iter().map(|g| (i, g))),
                Err(_) => list.failed.push(editor.title().to_string()),
            }
        }
        list
    }
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Sort {
    Game,
    Device,
}

fn groups<'a>(rows: impl Iterator<Item = (&'a str, usize)>, sort: Sort) -> Vec<Vec<usize>> {
    // Programy o tej samej nazwie (różny zapis wielkości liter) są obsługiwane
    // tak samo przez silnik. Nie łączymy różnych egzemplarzy urządzeń po modelu.
    let mut groups = BTreeMap::<_, Vec<_>>::new();
    for (i, (exe, device)) in rows.enumerate() {
        let key = match sort {
            Sort::Game => (exe.is_empty(), exe.to_lowercase(), 0),
            Sort::Device => (false, String::new(), device),
        };
        groups.entry(key).or_default().push(i);
    }
    groups.into_values().collect()
}

struct Overview {
    entries: &'static [Integration],
    nav: Navigation,
    sort: Sort,
    editors: Vec<Editor>,
    list: Rc<List>,
    pending: Option<gpui::Task<()>>,
}

// Zachowujemy tylko ostatnie podsumowanie i odnośniki. Powrót z edytora
// od razu pokazuje listę, a odczyt plików w tle uwzględnia świeży zapis.
struct Preview {
    generation: u64,
    language: Language,
    editors: Vec<Editor>,
    list: Rc<List>,
    sort: Sort,
}
impl gpui::Global for Preview {}

pub(crate) fn mount(entries: &'static [Integration], nav: Navigation, cx: &mut App) -> AnyView {
    cx.new(|cx: &mut Context<Overview>| {
        let cached = cx.try_global::<Preview>().filter(|p| {
            p.generation == cx.global::<Inventory>().generation && p.language == language()
        });
        let mut view = Overview {
            entries,
            nav,
            sort: cached.map_or(Sort::Game, |p| p.sort),
            editors: cached.map(|p| p.editors.clone()).unwrap_or_default(),
            list: cached.map(|p| p.list.clone()).unwrap_or_default(),
            pending: None,
        };
        cx.observe_global::<Inventory>(|view, cx| {
            if !cx.global::<Inventory>().scanning {
                view.reload(cx);
            }
        })
        .detach();
        cx.observe_global::<crate::host::Refresh>(Overview::reload)
            .detach();
        view.reload(cx);
        view
    })
    .into()
}

impl Overview {
    fn reload(&mut self, cx: &mut Context<Self>) {
        let inventory = cx.global::<Inventory>();
        let generation = inventory.generation;
        let language = language();
        let reports = &inventory.reports;
        let mut editors: Vec<_> = reports
            .iter()
            .filter(|r| bindings::device(r).is_some())
            .cloned()
            .map(Editor::Device)
            .collect();
        editors.insert(0, Editor::General);
        for &source in SOURCES.get().copied().unwrap_or_default() {
            if let Some(entry) = self
                .entries
                .iter()
                .chain(crate::sound::owner(self.entries))
                .find(|entry| {
                    entry.id == source.id
                        && !(entry.isolated)()
                        && (entry.sound.is_some() || inventory.has_brand(entry.id))
                })
            {
                editors.push(Editor::Brand(entry, source));
            }
        }
        // Podmiana zadania odłącza poprzedni wynik, np. po zmianie języka.
        let read = cx.background_executor().spawn({
            let editors = editors.clone();
            async move { List::read(editors) }
        });
        self.pending = Some(cx.spawn(async move |view, cx| {
            let list = read.await;
            let _ = view.update(cx, |view, cx| {
                view.editors = editors;
                view.list = Rc::new(list);
                view.pending = None;
                cx.set_global(Preview {
                    generation,
                    language,
                    editors: view.editors.clone(),
                    list: view.list.clone(),
                    sort: view.sort,
                });
                cx.notify();
            });
        }));
        cx.notify();
    }

    fn memory(&self, cx: &mut Context<Self>) -> gpui::Div {
        let mut card = card(t!("game_profiles.onboard")).child(hint(t!("game_profiles.note")));
        let mut count = 0;
        for report in cx.global::<Inventory>().reports.clone() {
            let last = device_panel::cached_profiles(cx, report.entry.id, &report.device);
            if last.is_none()
                && !matches!(report.device.kind, DeviceKind::Mouse | DeviceKind::Keyboard)
            {
                continue;
            }
            let state = match last {
                Some(p) => {
                    hint(t!("game_profiles.memory", p.active, p.count)).text_color(rgb(GOOD))
                }
                None => hint(t!("game_profiles.unknown")),
            };
            let open = button_with(
                format!("memory-{count}"),
                Icon::Gear,
                t!("hub.settings"),
                true,
                cx,
                {
                    let report = report.clone();
                    move |view, _| view.nav.manage(&report)
                },
            );
            if count != 0 {
                card = card.child(divider());
            }
            count += 1;
            card = card.child(
                row()
                    .gap_3()
                    .child(icon(report.device.kind.icon(), 22., report.entry.accent))
                    .child(
                        column()
                            .flex_1()
                            .min_w_0()
                            .child(card_title(report.device.name))
                            .child(state),
                    )
                    .child(open),
            );
        }
        if count == 0 {
            card = card.child(hint(t!("game_profiles.no_devices")));
        }
        card
    }

    fn row(&self, i: usize, cx: &mut Context<Self>) -> gpui::Div {
        let (owner, game) = &self.list.rows[i];
        let editor = &self.editors[*owner];
        let title = if self.sort == Sort::Game {
            editor.title()
        } else if game.exe.is_empty() {
            t!("game_profiles.unlinked")
        } else {
            &game.exe
        };
        let title = if game.name.is_empty() {
            title.to_owned()
        } else {
            format!("{title} · {}", game.name)
        };
        let status = if game.enabled {
            hint(t!("game_profiles.enabled")).text_color(rgb(GOOD))
        } else {
            hint(t!("game_profiles.off"))
        };
        let line = row()
            .gap_3()
            .child(icon(editor.symbol(), 22., TEXT_DIM))
            .child(
                column()
                    .flex_1()
                    .min_w_0()
                    .child(div().truncate().child(title))
                    .child(hint(game.summary.clone())),
            )
            .child(status);
        let editor = editor.clone();
        let app = game.exe.clone();
        line.child(button_with(
            format!("game-open-{i}"),
            Icon::Gear,
            t!("hub.settings"),
            true,
            cx,
            move |view, cx| editor.open(&view.nav, app.clone(), cx),
        ))
    }
}

impl Render for Overview {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let mut page = panel_page().child(
            heading(t!("game_profiles.title"), t!("game_profiles.intro")).child(button_with(
                "reload-games",
                Icon::Refresh,
                t!("hub.nav.refresh"),
                self.pending.is_none(),
                cx,
                Self::reload,
            )),
        );
        let rows = &self.list.rows;
        let groups = groups(rows.iter().map(|(e, g)| (g.exe.as_str(), *e)), self.sort);
        let mut tools = row().flex_wrap().gap_2();
        for (i, editor) in self.editors.iter().cloned().enumerate() {
            tools = tools.child(button_with(
                format!("open-editor-{i}"),
                editor.symbol(),
                editor.title().to_owned(),
                true,
                cx,
                move |view, cx| editor.open(&view.nav, String::new(), cx),
            ));
        }
        tools = tools.child(button_with(
            "game-rgb",
            Icon::Lamp,
            t!("studio.title"),
            true,
            cx,
            |view, _| view.nav.shared_rgb(),
        ));
        let mut top = card_with(
            format!("{} · {}", t!("game_profiles.in_app"), rows.len()),
            local_tabs(
                "profile-grouping",
                self.sort,
                [
                    (Sort::Game, t!("game_profiles.by_game"), Icon::Gamepad),
                    (Sort::Device, t!("game_profiles.by_device"), Icon::Mouse),
                ],
                cx,
                |view, sort, cx| {
                    view.sort = sort;
                    if cx.has_global::<Preview>() {
                        cx.global_mut::<Preview>().sort = sort;
                    }
                },
            ),
        )
        .child(tools);
        if rows.is_empty() {
            top = top.child(hint(if self.pending.is_some() {
                t!("game_profiles.loading")
            } else {
                t!("game_profiles.empty")
            }));
        }
        for name in &self.list.failed {
            top = top.child(warning(t!("game_profiles.read_error", name)));
        }
        page = page.child(top);
        if self.sort == Sort::Device {
            page = page.child(self.memory(cx));
        }
        for group in groups {
            let (owner, game) = &rows[group[0]];
            let editor = &self.editors[*owner];
            let title = match self.sort {
                Sort::Device => editor.title(),
                Sort::Game if game.exe.is_empty() => t!("game_profiles.unlinked"),
                Sort::Game => &game.exe,
            };
            let mut list = panel_box().child(
                row()
                    .gap_2()
                    .child(icon(
                        if self.sort == Sort::Game {
                            Icon::Gamepad
                        } else {
                            editor.symbol()
                        },
                        20.,
                        ACCENT,
                    ))
                    .child(card_title(title.to_string())),
            );
            for (n, i) in group.into_iter().enumerate() {
                if n > 0 {
                    list = list.child(divider());
                }
                list = list.child(self.row(i, cx));
            }
            page = page.child(list);
        }
        if self.sort == Sort::Game {
            page = page.child(self.memory(cx));
        }
        device_page(PAGE, page)
    }
}

/// Explicit read-only grant. Never include full executable paths, commands or
/// the user's macro contents.
pub(crate) fn summary(reports: &[Report]) -> io::Result<serde_json::Value> {
    let mut list = Vec::new();
    let mut append = |provider: &str, games: Vec<Game>| {
        for g in games.into_iter().take(128) {
            let file = g.exe.rsplit(['/', '\\']).next().unwrap_or_default();
            if !file.is_empty() && file.len() <= 255 && list.len() < 256 {
                list.push(serde_json::json!({"provider":provider,"executable":file,"enabled":g.enabled,"audio":g.audio}));
            }
        }
    };
    append("general", Editor::General.read()?);
    for r in reports.iter().filter(|r| bindings::device(r).is_some()) {
        append(
            &format!("device/{}", r.entry.id),
            Editor::Device(r.clone()).read()?,
        );
    }
    for src in SOURCES.get().copied().unwrap_or_default() {
        append(src.id, (src.read)()?);
    }
    Ok(serde_json::json!({"profiles":list}))
}

#[cfg(test)]
mod tests {
    use super::*;
    use ngine_core::bindings::Profile;

    #[test]
    fn game_profiles_group_by_executable_and_keep_device_identity() {
        let data = [
            ("racer.exe", 0),
            ("RACER.EXE", 1),
            ("", 0),
            ("alpha.exe", 1),
            ("", 1),
        ];
        assert_eq!(
            groups(data.into_iter(), Sort::Game),
            vec![vec![3], vec![0, 1], vec![2, 4]]
        );
        assert_eq!(
            groups(data.into_iter(), Sort::Device),
            vec![vec![0, 2], vec![1, 3, 4]]
        );
    }

    #[test]
    fn game_profiles_keep_unlinked_and_disabled_profiles() {
        let mut deck = Deck::default();
        deck.profiles.push(Profile {
            name: "A".into(),
            app: "game.exe".into(),
            ..Profile::default()
        });
        deck.selected = 1;
        let games = assignments(deck);
        assert_eq!(games.len(), 2);
        assert_eq!(games[0].exe, "");
        assert_eq!(games[1].exe, "game.exe");
        assert_eq!(games[1].name, "A");
        assert!(games[1].summary.contains(t!("game_profiles.default")));
        assert!(!games[0].summary.contains(t!("game_profiles.default")));
        assert!(!games.iter().any(|g| g.enabled || g.audio));
    }

    #[test]
    fn game_profiles_reader_never_repairs_files() {
        let temp = tempfile::tempdir().unwrap();
        let path = temp.path().join("settings.json");
        assert!(read_config::<Deck>(&path).unwrap().is_none());
        std::fs::write(&path, "broken").unwrap();
        assert!(read_config::<Deck>(&path).is_err());
        assert_eq!(std::fs::read_to_string(&path).unwrap(), "broken");
        let deck = Deck::default();
        std::fs::write(&path, serde_json::to_vec(&deck).unwrap()).unwrap();
        assert_eq!(read_config(&path).unwrap(), Some(deck));
    }
}
