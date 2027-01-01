use super::*;
use crate::device_panel::recovery::{State, reported};

const COLLAPSED: usize = 6;

fn display_value(settings: &Settings, key: Setting, reading: bool) -> String {
    let value = if reading {
        reported(settings, key)
            .then(|| settings.stored_value(key))
            .flatten()
    } else {
        settings.value(key)
    };
    match value {
        None => "—".into(),
        Some(Value::Toggle(true)) => t!("device.on").into(),
        Some(Value::Toggle(false)) => t!("device.off").into(),
        Some(Value::Colour(colour)) => format!("#{:06X}", hex(colour)),
        Some(Value::Number(value)) => {
            let input = settings
                .topics()
                .into_iter()
                .flat_map(|(_, controls)| controls)
                .find(|(setting, _)| *setting == key);
            match input {
                Some((_, Input::Range { unit, .. })) => unit.format(value),
                Some((_, Input::Choice { options, .. })) => options
                    .iter()
                    .find(|option| option.value == value)
                    .map_or_else(
                        || t!("device.other").to_owned(),
                        |option| option.caption().to_owned(),
                    ),
                _ => value.to_string(),
            }
        }
    }
}

impl Panel {
    pub(super) fn comparison(&self, cx: &mut Context<Self>) -> Option<gpui::Div> {
        let review = self.review.as_ref()?;
        let note = match review.state {
            State::Waiting => t!("device.review.wait"),
            State::DifferentTarget => t!("device.review.different"),
            State::CannotApply => t!("device.review.unavailable"),
            State::Ready(_) => t!("device.review.ready"),
        };
        let mut card = panel_box()
            .gap_3()
            .child(card_title(t!("device.review.title")))
            .child(hint(self.operation.unwrap_or(note)));
        if !matches!(review.state, State::DifferentTarget) {
            let count = review.changed.len();
            let shown = if review.expanded { count } else { COLLAPSED };
            let cell = |text: String| div().min_w_0().flex_1().child(text);
            let labels = row()
                .gap_3()
                .child(cell(String::new()))
                .child(cell(t!("device.review.before").into()))
                .child(cell(t!("device.review.now").into()))
                .child(cell(t!("device.review.proposed").into()))
                .text_xs()
                .text_color(rgb(TEXT_DIM));
            let rows = review.changed.iter().take(shown).map(|&key| {
                let before = display_value(&review.proposal.before, key, false);
                let now = self
                    .draft
                    .as_ref()
                    .filter(|_| !self.busy())
                    .map_or_else(|| "—".into(), |d| display_value(&d.stored, key, true));
                let proposed = display_value(&review.proposal.edited, key, false);
                row()
                    .gap_3()
                    .child(cell(self.full_label(key)))
                    .child(cell(before).text_color(rgb(TEXT_DIM)))
                    .child(cell(now))
                    .child(cell(proposed).text_color(rgb(ACCENT)))
            });
            card = card.child(
                column()
                    .gap_2()
                    .child(labels)
                    .child(divider())
                    .children(rows),
            );
            if count > COLLAPSED {
                let label = if review.expanded {
                    t!("device.review.collapse").to_owned()
                } else {
                    t!("device.review.expand", count)
                };
                card = card.child(row().child(button(
                    "review-expand",
                    label,
                    true,
                    cx,
                    |panel, _| {
                        if let Some(review) = &mut panel.review {
                            review.expanded = !review.expanded;
                        }
                    },
                )));
            }
        }
        let enabled = !self.busy() && self.cache.current(self.request_id);
        let actions = row()
            .gap_2()
            .flex_wrap()
            .justify_end()
            .child(button(
                "review-discard",
                t!("device.review.discard"),
                enabled,
                cx,
                |panel, _| panel.resolve_review(false),
            ))
            .when(self.device.connection.is_some(), |v| {
                v.child(self.reload_button(cx))
            })
            .when(matches!(review.state, State::Ready(_)), |v| {
                v.child(button_with(
                    "review-load",
                    Icon::Undo,
                    t!("device.review.load"),
                    enabled,
                    cx,
                    |panel, _| panel.resolve_review(true),
                ))
            });
        Some(card.child(actions))
    }
}
