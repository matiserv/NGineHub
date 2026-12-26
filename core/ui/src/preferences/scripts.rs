//! Lista własnych efektów. Pliki czytamy tylko tutaj, a silniki dostają kopię
//! zastosowanego skryptu, tak samo jak przy obrazach.
use super::*;
use desk::script::{Library, MAX_KNOBS, Program, Script, Uses};
use gpui::PathPromptOptions;
use ngine_core::config::Rgb;
use ngine_core::layout::{HEIGHT, WIDTH};
use std::cell::RefCell;
use std::path::PathBuf;

const COLUMNS: usize = 28;
const ROWS: usize = 9;
type Picture = [[u32; COLUMNS]; ROWS];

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
    pictures: RefCell<Pictures>,
}

#[derive(Default)]
struct Pictures {
    ready: Vec<(Script, Picture)>,
    next: usize,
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

fn picture(program: &Program, seconds: f32) -> Picture {
    let profile = SyncProfile {
        mode: SyncMode::Script(program.script()),
        knobs: program.defaults(),
        brightness: 1.,
        accent: Rgb(80, 148, 255),
        ..Default::default()
    };
    let press = desk::Impulse {
        origin: desk::Point {
            x: WIDTH * 0.4,
            y: HEIGHT * 0.5,
        },
        age: seconds % 2.4,
    };
    let millis = (seconds * 1000.) as u64;
    let frame = SyncFrame::from_impulses(profile, Layout::default(), vec![press], millis)
        .with_script(Some(program));
    std::array::from_fn(|y| {
        std::array::from_fn(|x| {
            hex(frame.at(desk::Point {
                x: (x as f32 + 0.5) * WIDTH / COLUMNS as f32,
                y: (y as f32 + 0.5) * HEIGHT / ROWS as f32,
            }))
        })
    })
}

fn draw(picture: Picture) -> gpui::Div {
    let dots = gpui::canvas(
        |_, _, _| (),
        move |bounds, _, window, _| {
            let width = bounds.size.width / COLUMNS as f32;
            let height = bounds.size.height / ROWS as f32;
            for (y, row) in picture.iter().enumerate() {
                for (x, color) in row.iter().enumerate() {
                    let at = gpui::point(
                        bounds.left() + width * x as f32,
                        bounds.top() + height * y as f32,
                    );
                    let size = gpui::size(width - px(1.), height - px(1.));
                    window.paint_quad(gpui::fill(gpui::Bounds::new(at, size), rgb(*color)));
                }
            }
        },
    );
    div()
        .h(px(ROWS as f32 * 5.))
        .rounded_sm()
        .overflow_hidden()
        .child(dots.size_full())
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
            self.draft.mode = SyncMode::Script(updated.script);
            scripts.chosen = Some(updated);
        }
    }

    /// Kafelek z błędem pokazuje tylko opis, zastosowany efekt się nie zmienia.
    fn pick_script(&mut self, path: PathBuf, cx: &mut Context<Self>) {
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

    /// Każdy kafelek ma ruchomy podgląd. W jednej klatce odświeżamy najwyżej
    /// dwa, dzięki czemu długa lista nie spowalnia okna.
    fn draw_pictures(&self) {
        let seconds = studio::preview_seconds(self.started.elapsed()) + 2.;
        let programs: Vec<_> = self
            .scripts
            .library
            .entries
            .iter()
            .filter_map(|entry| entry.program.as_ref().ok())
            .collect();
        let mut pictures = self.scripts.pictures.borrow_mut();
        pictures
            .ready
            .retain(|(script, _)| programs.iter().any(|p| p.script() == *script));
        for program in &programs {
            let script = program.script();
            if !pictures.ready.iter().any(|(known, _)| *known == script) {
                pictures.ready.push((script, picture(program, seconds)));
            }
        }
        for _ in 0..programs.len().min(2) {
            let program = programs[pictures.next % programs.len()];
            pictures.next = (pictures.next + 1) % programs.len();
            let script = program.script();
            if let Some(slot) = pictures.ready.iter_mut().find(|(id, _)| *id == script) {
                slot.1 = picture(program, seconds);
            }
        }
    }

    pub(super) fn script_gallery(&self, columns: usize, cx: &mut Context<Self>) -> gpui::Div {
        self.draw_pictures();
        let scripts = &self.scripts;
        let entries = &scripts.library.entries;
        let mut view = column().gap_3().child(hint(if entries.is_empty() {
            t!("scripts.empty")
        } else {
            t!("scripts.intro")
        }));
        let pictures = scripts.pictures.borrow();
        let mut gallery = column().gap_2();
        for (n, line) in entries.chunks(columns).enumerate() {
            let mut items = row().gap_2().items_stretch();
            for (j, entry) in line.iter().enumerate() {
                let sample = match &entry.program {
                    Ok(program) => {
                        let script = program.script();
                        let ready = pictures.ready.iter().find(|(id, _)| *id == script);
                        draw(ready.map_or([[TRACK; COLUMNS]; ROWS], |(_, picture)| *picture))
                    }
                    Err(error) => warning(error.to_string()).text_xs().line_clamp(3),
                };
                let path = entry.path.clone();
                items = items.child(gallery::mode_tile(
                    format!("rgb-script-{}", n * columns + j),
                    entry.title(),
                    scripts.picked.as_ref() == Some(&entry.path),
                    sample,
                    cx,
                    move |view, cx| view.pick_script(path.clone(), cx),
                ));
            }
            for _ in line.len()..columns {
                items = items.child(gallery::empty_tile());
            }
            gallery = gallery.child(items);
        }
        view = view.child(gallery).child(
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
            let picture = picture(&Program::parse(source).unwrap(), 2.5);
            let lit = picture.iter().flatten().filter(|c| **c & 0xc0_c0c0 != 0);
            assert!(lit.count() > 10, "{name}");
            assert!(!seen.contains(&picture), "{name}");
            seen.push(picture);
        }
    }
}
