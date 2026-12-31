use super::*;
use gpui::PathPromptOptions;
use std::path::Path;

#[derive(Default)]
pub(super) struct Files {
    pub(super) library: Library,
    checked: Option<Instant>,
    picked: Option<PathBuf>,
    removing: bool,
    importing: bool,
    failure: Option<&'static str>,
}

impl Files {
    pub(super) fn refresh(&mut self) -> bool {
        if self
            .checked
            .is_some_and(|at| at.elapsed() < Duration::from_secs(1))
        {
            return false;
        }
        self.checked = Some(Instant::now());
        self.library.refresh()
    }
}

impl Browser {
    pub(super) fn sync_script(&mut self) {
        self.scripts.removing = false;
        self.scripts.picked = self
            .scripts
            .library
            .entries
            .iter()
            .find(|e| {
                e.program
                    .as_ref()
                    .is_ok_and(|p| self.mode == SyncMode::Script(p.script()))
            })
            .map(|e| e.path.clone());
    }

    pub(super) fn pick_script(&mut self, path: PathBuf, cx: &mut Context<Self>) {
        self.scripts.removing = false;
        self.scripts.failure = None;
        self.scripts.picked = Some(path.clone());
        if let Some(entry) = self.scripts.library.entries.iter().find(|e| e.path == path)
            && let Ok(program) = &entry.program
        {
            let mode = SyncMode::Script(program.script());
            if !catalogue::available(mode, self.scope.target()) {
                self.scripts.failure = Some(t!("hub.linux.unsupported"));
                return;
            }
            (self.pick)(Choice::Script(entry), cx);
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
        }
    }

    pub(super) fn script_titles(&self) -> impl Iterator<Item = (PathBuf, String)> + '_ {
        let entries = self.scripts.library.entries.iter();
        entries.map(|entry| (entry.path.clone(), entry.title()))
    }

    pub(super) fn is_script(&self, path: &Path) -> bool {
        matches!(self.mode, SyncMode::Script(_)) && self.scripts.picked.as_deref() == Some(path)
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
            Some(Ok(program)) => self.reel.script(program),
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

    fn script_details(&self, entry: &Entry, cx: &mut Context<Self>) -> gpui::Div {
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
        let running = matches!(self.mode, SyncMode::Script(_));
        details
            .child(warning(error.to_string()))
            .when(running, |v| v.child(hint(t!("scripts.old_version"))))
    }
}
