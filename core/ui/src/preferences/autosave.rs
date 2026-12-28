//! Zmiany w studiu działają od razu. Po krótkiej chwili bez ruchu szkic trafia
//! do biblioteki, a przy włączonym wspólnym RGB także na urządzenia. Zamiast
//! przycisku „Zastosuj” jest cofanie kolejnych zmian.
use super::*;
use ngine_core::desk::studio::{Group, Library, Profile};

/// Tyle czekamy po ostatniej zmianie, żeby seria kliknięć była jednym zapisem.
const PAUSE: Duration = Duration::from_millis(220);
const STEPS: usize = 40;

#[derive(Default)]
pub(super) struct Changes {
    seen: Option<Seen>,
    undo: Vec<Step>,
    /// Powrót do starszego stanu nie jest nową zmianą do cofnięcia.
    is_undoing: bool,
}

struct Seen {
    draft: SyncProfile,
    layout: Layout,
    library: Library,
    since: Instant,
    tried: bool,
}

/// To, co widać i co można cofnąć, bez numerów wersji pliku.
#[derive(Clone, PartialEq)]
struct Step {
    active: u32,
    groups: Vec<Group>,
    profiles: Vec<Profile>,
}

impl Step {
    fn of(library: &Library) -> Self {
        Self {
            active: library.active,
            groups: library.groups.clone(),
            profiles: library.profiles.clone(),
        }
    }

    fn restore(self, library: &mut Library) {
        library.active = self.active;
        library.groups = self.groups;
        library.profiles = self.profiles;
    }
}

impl Settings {
    /// Obraz bez wybranego pliku i skrypt bez treści jeszcze czekają.
    fn is_complete(&self) -> bool {
        let master = self.master();
        match master.mode {
            SyncMode::Image if !master.screen => self.media.ready_clip(&master).is_some(),
            SyncMode::Script(_) => self.scripts.source(master.mode).is_some(),
            _ => true,
        }
    }

    /// Wywoływane przy każdym rysowaniu strony. Przeciągany suwak lub element
    /// mapy zapisuje się dopiero po puszczeniu.
    pub(super) fn settle(&mut self, cx: &mut Context<Self>) {
        if !self.dirty() {
            self.changes.seen = None;
            return;
        }
        if self.library.failed || self.dragging.is_some() || self.map.is_dragging() {
            return;
        }
        let known = self.changes.seen.as_ref().filter(|seen| {
            seen.draft == self.draft
                && seen.layout == self.map.layout
                && seen.library == self.library.edit
        });
        match known {
            None => {
                self.changes.seen = Some(Seen {
                    draft: self.draft,
                    layout: self.map.layout.clone(),
                    library: self.library.edit.clone(),
                    since: Instant::now(),
                    tried: false,
                });
                cx.spawn(async move |view, cx| {
                    let pause = PAUSE + Duration::from_millis(15);
                    cx.background_executor().timer(pause).await;
                    let _ = view.update(cx, |_, cx| cx.notify());
                })
                .detach();
            }
            // Po nieudanym zapisie czekamy na następną zmianę.
            Some(seen) if seen.tried || seen.since.elapsed() < PAUSE => {}
            Some(_) if self.is_complete() => {
                self.keep();
            }
            Some(_) => {}
        }
    }

    fn keep(&mut self) -> bool {
        let before = Step::of(&self.library.saved);
        let notice = self.notice;
        if !self.commit_rgb(self.current.enabled) {
            if let Some(seen) = &mut self.changes.seen {
                seen.tried = true;
            }
            return false;
        }
        self.notice = notice;
        self.changes.seen = None;
        let is_undoing = std::mem::take(&mut self.changes.is_undoing);
        if !is_undoing && before != Step::of(&self.library.saved) {
            if self.changes.undo.len() == STEPS {
                self.changes.undo.remove(0);
            }
            self.changes.undo.push(before);
        }
        true
    }

    /// Zapisuje to, co jeszcze czeka. Zwraca, czy można opuścić stronę.
    /// Niedokończony wybór pliku nie jest zmianą, o którą warto pytać.
    pub(crate) fn finish(&mut self) -> bool {
        self.map.finish_drag();
        self.collect_effect();
        !self.dirty() || !self.is_complete() || self.keep()
    }

    pub(super) fn can_undo(&self) -> bool {
        !self.changes.undo.is_empty() || self.dirty()
    }

    pub(super) fn undo_change(&mut self, cx: &mut Context<Self>) {
        let mut next = self.library.saved.clone();
        if self.dirty() {
            // Zmiana jeszcze niezapisana cofa się pierwsza.
        } else if let Some(step) = self.changes.undo.pop() {
            step.restore(&mut next);
            self.changes.is_undoing = true;
        } else {
            return;
        }
        self.library.edit = next;
        self.restore_profile(cx);
    }
}
