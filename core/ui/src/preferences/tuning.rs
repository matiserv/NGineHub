//! Ustawienia efektu i tła pod nim, obok podglądu.
use super::*;
use crate::lighting;
use ngine_core::desk::catalogue::{self, Parameters};

/// Części panelu bocznego, które można zwinąć.
#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) enum Section {
    Background,
    Route,
    Looks,
    GameStats,
}

impl Settings {
    fn effect_title(&self) -> String {
        match self.draft.mode {
            SyncMode::Script(_) => self.scripts.title(self.draft.mode),
            SyncMode::Image if self.draft.screen => t!("studio.screen").to_owned(),
            mode => gallery::effect_name(mode).to_owned(),
        }
    }

    /// Zwinięta część pokazuje tylko swój stan. Otwarta jest najwyżej jedna.
    pub(super) fn section(
        &self,
        section: Section,
        title: &'static str,
        state: impl Into<gpui::SharedString>,
        content: impl FnOnce(&Self, &mut Context<Self>) -> gpui::Div,
        cx: &mut Context<Self>,
    ) -> gpui::Div {
        let open = self.open == Some(section);
        fold(
            format!("studio-section-{}", section as u8),
            title,
            state,
            open,
            cx,
            move |view, _| {
                view.menu = None;
                view.field = None;
                view.open = (!open).then_some(section);
            },
        )
        .when(open, |v| v.child(content(self, cx)))
    }

    pub(super) fn backdrop_name(&self) -> &'static str {
        lighting::backdrop_name(self.draft.backdrop)
    }

    fn parameters(&self) -> Parameters {
        catalogue::parameters(
            &self.draft,
            self.scripts.uses(self.draft.mode),
            self.media.animated(),
            false,
            false,
        )
    }

    pub(super) fn has_background(&self) -> bool {
        self.parameters().animated_background
    }

    /// Ustawienia wybranego efektu. Pokazujemy tylko te, które coś w nim zmieniają.
    pub(super) fn tuning(&self, live: Option<&SyncFrame>, cx: &mut Context<Self>) -> gpui::Div {
        let mode = self.draft.mode;
        let mut card = card_with(self.effect_title(), self.star(mode, "chosen", cx));
        if mode == SyncMode::Image {
            card = card.child(self.image_controls(cx));
        }
        let mut stats = None;
        if mode == SyncMode::Game && self.game_available() {
            use lighting::game::{self, stats::Panel};
            // Read a single snapshot for the source indicators and counters.
            let current = live
                .filter(|_| self.game_test.is_none())
                .map(|frame| (frame, ngine_core::game::diagnostics()));
            let preview = game::stats::preview(cx).cloned();
            let data = current.as_ref().map(|(_, d)| d).or(preview.as_ref());
            let panel = Panel::new(self.draft.game_title, data, preview.is_some());
            stats = Some(self.section(
                Section::GameStats,
                t!("hub.sync.stats_title"),
                panel.summary(),
                |_, _| panel.details(),
                cx,
            ));
            card = card.child(match current {
                Some((frame, state)) => game::status(&self.draft, frame.game_sample(), &state),
                None if self.game_test.is_some() => hint(t!("hub.sync.game_simulated")),
                None => hint(t!("hub.sync.game_help")),
            });
        }

        let card = card.children(lighting::studio_options(
            &self.draft,
            &self.parameters(),
            self.scripts.program(mode),
            self,
            cx,
            |view| &mut view.draft,
        ));
        if let Some(stats) = stats {
            column().gap_3().child(stats).child(card)
        } else {
            card
        }
    }

    pub(super) fn background(&self, cx: &mut Context<Self>) -> gpui::Div {
        lighting::background(&self.draft, self, cx, |view| &mut view.draft)
    }
}
