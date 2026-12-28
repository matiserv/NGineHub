//! Lista własnych efektów. Pliki czytamy tylko tutaj, a silniki dostają kopię
//! zastosowanego skryptu, tak samo jak przy obrazach.
use super::*;
use desk::script::{Library, MAX_KNOBS, Program, Script, Uses};
use gpui::PathPromptOptions;
use std::path::{Path, PathBuf};

/// Efekt wybrany do edycji. Zostaje, gdy w pliku pojawi się błąd.
struct Chosen {
    script: Script,
    /// Brak pliku oznacza kopię zastosowanego efektu, którego nie ma na liście.
    path: Option<PathBuf>,
    source: String,
    program: Program,
}

impl Chosen {
    fn new(path: Option<PathBuf>, source: String) -> Option<Self> {
        let program = Program::parse(&source).ok()?;
        Some(Self {
            script: program.script(),
            path,
            source,
            program,
        })
    }
}

#[derive(Default)]
pub(super) struct Scripts {
    library: Library,
    checked: Option<Instant>,
    chosen: Option<Chosen>,
    /// Skrypt z profilu, którego nie udało się odnaleźć.
    missing: Option<Script>,
    /// Zaznaczony kafelek, także z błędem.
    picked: Option<PathBuf>,
    removing: bool,
    importing: bool,
    failure: Option<&'static str>,
}

impl Scripts {
    pub fn program(&self, mode: SyncMode) -> Option<&Program> {
        self.selected(mode).map(|chosen| &chosen.program)
    }

    pub fn source(&self, mode: SyncMode) -> Option<&str> {
        self.selected(mode).map(|chosen| chosen.source.as_str())
    }

    pub fn uses(&self, mode: SyncMode) -> Option<Uses> {
        self.program(mode).map(Program::uses)
    }

    fn selected(&self, mode: SyncMode) -> Option<&Chosen> {
        let chosen = self.chosen.as_ref()?;
        (mode == SyncMode::Script(chosen.script)).then_some(chosen)
    }

    pub fn title(&self, mode: SyncMode) -> String {
        let Some(chosen) = self.selected(mode) else {
            return t!("scripts.title").into();
        };
        self.library
            .entries
            .iter()
            .find(|entry| chosen.path.as_ref() == Some(&entry.path))
            .map(|entry| entry.title())
            .or_else(|| chosen.program.name().map(str::to_owned))
            .unwrap_or_else(|| t!("scripts.title").into())
    }
}

/// Nowa wersja pliku zachowuje ustawione suwaki, o ile są nadal te same.
fn keep_knobs(old: &Program, new: &Program, values: [f32; MAX_KNOBS]) -> [f32; MAX_KNOBS] {
    let labels = |program: &Program| -> Vec<_> {
        let knobs = program.knobs().iter();
        knobs.map(|k| (k.label().to_owned(), k.toggle)).collect()
    };
    if labels(old) == labels(new) {
        values
    } else {
        new.defaults()
    }
}

impl Settings {
    /// Pliki sprawdzamy raz na sekundę i tylko na stronie wspólnego RGB.
    pub(super) fn refresh_scripts(&mut self) {
        let scripts = &mut self.scripts;
        if scripts
            .checked
            .is_none_or(|at| at.elapsed() >= Duration::from_secs(1))
        {
            scripts.checked = Some(Instant::now());
            if scripts.library.refresh() {
                scripts.missing = None;
                self.follow_file();
            }
        }
        let mode = self.master().mode;
        let scripts = &mut self.scripts;
        let SyncMode::Script(script) = mode else {
            return;
        };
        if scripts.selected(mode).is_some() || scripts.missing == Some(script) {
            return;
        }
        let listed = scripts.library.entries.iter().find(|entry| {
            let program = entry.program.as_ref();
            program.is_ok_and(|program| program.script() == script)
        });
        let chosen = match listed {
            Some(entry) => Chosen::new(Some(entry.path.clone()), entry.source.clone()),
            None => script
                .load()
                .ok()
                .and_then(|source| Chosen::new(None, source)),
        };
        scripts.missing = chosen.is_none().then_some(script);
        scripts.picked = chosen.as_ref().and_then(|chosen| chosen.path.clone());
        scripts.chosen = chosen;
    }

    /// Zapis pliku podmienia podgląd. Na urządzenia trafia po Zastosuj.
    fn follow_file(&mut self) {
        let mode = self.draft.mode;
        let scripts = &mut self.scripts;
        let Some(chosen) = scripts.selected(mode) else {
            return;
        };
        let updated = scripts
            .library
            .entries
            .iter()
            .find(|entry| chosen.path.as_ref() == Some(&entry.path))
            .filter(|entry| entry.source != chosen.source)
            .and_then(|entry| Chosen::new(Some(entry.path.clone()), entry.source.clone()));
        if let Some(updated) = updated {
            self.draft.knobs = keep_knobs(&chosen.program, &updated.program, self.draft.knobs);
            let next = SyncMode::Script(updated.script);
            self.draft.mode = next;
            scripts.chosen = Some(updated);
            self.gallery.favorites.follow(mode, next);
        }
    }

    /// Kafelek z błędem pokazuje tylko opis, zastosowany efekt się nie zmienia.
    pub(super) fn pick_script(&mut self, path: PathBuf, cx: &mut Context<Self>) {
        let scripts = &mut self.scripts;
        scripts.removing = false;
        scripts.failure = None;
        let entry = scripts.library.entries.iter().find(|e| e.path == path);
        let chosen = entry.and_then(|entry| Chosen::new(Some(path.clone()), entry.source.clone()));
        scripts.picked = Some(path);
        if let Some(chosen) = chosen {
            let mode = SyncMode::Script(chosen.script);
            if self.draft.mode != mode {
                self.draft.knobs = chosen.program.defaults();
            }
            scripts.chosen = Some(chosen);
            self.choose(mode, cx);
        }
    }

    fn import_script(&mut self, cx: &mut Context<Self>) {
        self.scripts.importing = true;
        let answer = cx.prompt_for_paths(PathPromptOptions {
            files: true,
            directories: false,
            multiple: false,
            prompt: None,
        });
        cx.spawn(async move |view, cx| {
            let path = match answer.await {
                Ok(Ok(Some(paths))) => paths.into_iter().next(),
                _ => None,
            };
            let _ = view.update(cx, |view, cx| {
                view.scripts.importing = false;
                if let Some(path) = path {
                    match view.scripts.library.import(&path) {
                        Ok(copy) => view.pick_script(copy, cx),
                        Err(_) => view.scripts.failure = Some(t!("scripts.import_error")),
                    }
                }
                cx.notify();
            });
        })
        .detach();
    }

    fn remove_script(&mut self) {
        let scripts = &mut self.scripts;
        if !std::mem::replace(&mut scripts.removing, true) {
            return;
        }
        scripts.removing = false;
        let Some(path) = scripts.picked.take() else {
            return;
        };
        if scripts.library.remove(&path).is_err() {
            scripts.failure = Some(t!("hub.save_error"));
        } else if let Some(chosen) = &mut scripts.chosen
            && chosen.path.as_ref() == Some(&path)
        {
            // Wybrany efekt nadal działa, znika tylko z listy.
            chosen.path = None;
        }
    }

    pub(super) fn script_titles(&self) -> impl Iterator<Item = (PathBuf, String)> + '_ {
        let entries = self.scripts.library.entries.iter();
        entries.map(|entry| (entry.path.clone(), entry.title()))
    }

    pub(super) fn is_script(&self, path: &Path) -> bool {
        matches!(self.draft.mode, SyncMode::Script(_))
            && self.scripts.picked.as_deref() == Some(path)
    }

    /// Skrypt z błędem nie ma jeszcze efektu, który dałoby się zapamiętać.
    pub(super) fn script_mode(&self, path: &Path) -> Option<SyncMode> {
        let mut entries = self.scripts.library.entries.iter();
        let program = entries.find(|entry| entry.path == path)?.program.as_ref();
        Some(SyncMode::Script(program.ok()?.script()))
    }

    pub(super) fn script_picture(&self, path: &Path) -> gpui::Div {
        let mut entries = self.scripts.library.entries.iter();
        match entries.find(|entry| entry.path == path).map(|e| &e.program) {
            Some(Ok(program)) => self.gallery.reel.script(program),
            Some(Err(error)) => warning(error.to_string()).text_xs().line_clamp(4),
            None => div(),
        }
    }

    /// Dodawanie plików i opis zaznaczonego, nad kafelkami własnych efektów.
    pub(super) fn script_tools(&self, cx: &mut Context<Self>) -> gpui::Div {
        let scripts = &self.scripts;
        let entries = &scripts.library.entries;
        let mut view = panel_box()
            .p_4()
            .gap_3()
            .child(hint(if entries.is_empty() {
                t!("scripts.empty")
            } else {
                t!("scripts.intro")
            }))
            .child(
                row()
                    .gap_2()
                    .flex_wrap()
                    .child(button_with(
                        "script-import",
                        Icon::Plus,
                        t!("scripts.import"),
                        !scripts.importing,
                        cx,
                        Self::import_script,
                    ))
                    .when(!scripts.library.has_examples(), |v| {
                        v.child(button_with(
                            "script-examples",
                            Icon::Download,
                            t!("scripts.examples"),
                            true,
                            cx,
                            |view, _| {
                                let added = view.scripts.library.add_examples();
                                view.scripts.failure = added.is_err().then(|| t!("hub.save_error"));
                            },
                        ))
                    })
                    .child(button_with(
                        "script-folder",
                        Icon::Folder,
                        t!("scripts.folder"),
                        true,
                        cx,
                        |view, cx| match Library::folder() {
                            Ok(folder) => cx.open_with_system(&folder),
                            Err(_) => view.scripts.failure = Some(t!("hub.save_error")),
                        },
                    )),
            );
        let picked = entries
            .iter()
            .find(|entry| scripts.picked.as_ref() == Some(&entry.path));
        if let Some(entry) = picked {
            view = view.child(self.script_details(entry, cx));
        }
        view.children(scripts.failure.map(warning))
    }

    fn script_details(&self, entry: &desk::script::Entry, cx: &mut Context<Self>) -> gpui::Div {
        let path = entry.path.clone();
        let removing = self.scripts.removing;
        let head = row()
            .gap_2()
            .justify_between()
            .child(div().min_w_0().truncate().child(entry.title()))
            .child(
                row()
                    .gap_1()
                    .flex_none()
                    .when(removing, |v| {
                        v.child(hint(t!("scripts.remove_confirm")).text_color(rgb(WARNING)))
                    })
                    .child(icon_button(
                        "script-edit",
                        Icon::External,
                        t!("scripts.edit"),
                        true,
                        cx,
                        move |_, cx| cx.open_with_system(&path),
                    ))
                    .child(icon_button(
                        "script-remove",
                        Icon::Trash,
                        t!("scripts.remove"),
                        true,
                        cx,
                        |view, _| view.remove_script(),
                    )),
            );
        let details = column().gap_1().child(head);
        let Err(error) = &entry.program else {
            return details.child(hint(t!("scripts.live")));
        };
        let chosen = self.scripts.selected(self.draft.mode);
        let running = chosen.is_some_and(|chosen| chosen.path.as_ref() == Some(&entry.path));
        details
            .child(warning(error.to_string()))
            .when(running, |v| v.child(hint(t!("scripts.old_version"))))
    }

    /// Suwaki i przełączniki, które zadeklarował skrypt.
    pub(super) fn script_controls(&self, cx: &mut Context<Self>) -> gpui::Div {
        let mut view = column().gap_3();
        let Some(program) = self.scripts.program(self.draft.mode) else {
            return view.child(warning(t!("scripts.missing")));
        };
        for (i, knob) in program.knobs().iter().enumerate() {
            let value = self.draft.knobs[i];
            let id = format!("script-knob-{i}");
            let label = knob.label().to_owned();
            view = view.child(if knob.toggle {
                switch(id, label, "", value >= 0.5, cx, move |view, _| {
                    let knob = &mut view.draft.knobs[i];
                    *knob = if *knob >= 0.5 { 0. } else { 1. };
                })
            } else {
                let text = ngine_core::i18n::decimal(knob.value(value), 1);
                slider(
                    id,
                    label,
                    value,
                    text,
                    ACCENT,
                    self,
                    cx,
                    move |view, v, _| {
                        view.draft.knobs[i] = v;
                    },
                )
            });
        }
        view
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use ngine_core::layout::{HEIGHT, WIDTH};

    #[test]
    fn a_saved_file_keeps_sliders_until_their_list_changes() {
        let parse = |text: &str| Program::parse(text).unwrap();
        let old = parse("slider a \"A\" = 1 from 0 to 2\ncolor = white * a");
        let same = parse("slider a \"A\" = 2 from 0 to 2\ncolor = black");
        let other = parse("toggle a \"A\" = on\ncolor = white * a");
        let values = [0.8, 0., 0., 0.];
        assert_eq!(keep_knobs(&old, &same, values), values);
        assert_eq!(keep_knobs(&old, &other, values), [1., 0., 0., 0.]);
    }

    #[test]
    fn example_thumbnails_are_bright_enough_to_tell_apart() {
        let mut seen = Vec::new();
        for (name, source) in desk::script::EXAMPLES {
            let frame = super::super::reel::script(&Program::parse(source).unwrap(), 2.5, 192);
            let picture: Vec<_> = (0..448)
                .map(|i| {
                    frame.at(desk::Point {
                        x: (i % 28) as f32 * WIDTH / 27.,
                        y: (i / 28) as f32 * HEIGHT / 15.,
                    })
                })
                .collect();
            let lit = picture.iter().filter(|c| c.0.max(c.1).max(c.2) >= 64);
            assert!(lit.count() > 10, "{name}");
            assert!(!seen.contains(&picture), "{name}");
            seen.push(picture);
        }
    }
}
