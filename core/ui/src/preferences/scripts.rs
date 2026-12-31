//! Wybrany skrypt Studio. Śledzimy jego plik, ale do silników wysyłamy
//! dopiero zastosowaną wersję. Przeglądanie i import należą do galerii.
use super::*;
use desk::script::{Library, MAX_KNOBS, Program, Script, Uses};
use std::path::PathBuf;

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
    pub(super) fn refresh_scripts(&mut self, cx: &mut App) {
        if !matches!(self.master().mode, SyncMode::Script(_)) {
            return;
        }
        let scripts = &mut self.scripts;
        if scripts
            .checked
            .is_none_or(|at| at.elapsed() >= Duration::from_secs(1))
        {
            scripts.checked = Some(Instant::now());
            if scripts.library.refresh() {
                scripts.missing = None;
                self.follow_file(cx);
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
        scripts.chosen = chosen;
    }

    /// Zapis pliku podmienia podgląd. Na urządzenia trafia po Zastosuj.
    fn follow_file(&mut self, cx: &mut App) {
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
            crate::lighting::gallery::follow(mode, next, cx);
        }
    }

    pub(super) fn pick_script(&mut self, entry: &desk::script::Entry, cx: &mut Context<Self>) {
        if let Some(chosen) = Chosen::new(Some(entry.path.clone()), entry.source.clone()) {
            let mode = SyncMode::Script(chosen.script);
            if self.draft.mode != mode {
                self.draft.knobs = chosen.program.defaults();
            }
            self.scripts.chosen = Some(chosen);
            self.choose(mode, cx);
        }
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
            let frame = crate::lighting::reel::script(&Program::parse(source).unwrap(), 2.5, 192);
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
