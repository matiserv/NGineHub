//! Wbudowane okno GPUI zachowuje fokus i obsługuje te same klawisze na obu platformach.
use crate::widgets::*;
use gpui::{
    App, Context, EventEmitter, FocusHandle, Focusable, IntoElement, KeyDownEvent, PromptButton,
    PromptHandle, PromptLevel, PromptResponse, Render, RenderablePromptHandle, Window, div,
    prelude::*, px, rgb,
};

struct Dialog {
    level: PromptLevel,
    title: String,
    detail: Option<String>,
    actions: Vec<PromptButton>,
    selected: usize,
    focus: FocusHandle,
}

fn initial_action(actions: &[PromptButton]) -> usize {
    actions
        .iter()
        .position(|a| matches!(a, PromptButton::Ok(_)))
        .or_else(|| actions.iter().position(PromptButton::is_cancel))
        .unwrap_or(0)
}

pub(super) fn build(
    level: PromptLevel,
    title: &str,
    detail: Option<&str>,
    actions: &[PromptButton],
    handle: PromptHandle,
    window: &mut Window,
    cx: &mut App,
) -> RenderablePromptHandle {
    let view = cx.new(|cx| Dialog {
        level,
        title: title.into(),
        detail: detail.map(str::to_owned),
        actions: actions.to_vec(),
        selected: initial_action(actions),
        focus: cx.focus_handle(),
    });
    handle.with_view(view, window, cx)
}

impl EventEmitter<PromptResponse> for Dialog {}

impl Focusable for Dialog {
    fn focus_handle(&self, _: &App) -> FocusHandle {
        self.focus.clone()
    }
}

impl Dialog {
    fn key(&mut self, event: &KeyDownEvent, window: &mut Window, cx: &mut Context<Self>) {
        cx.stop_propagation();
        window.prevent_default();
        if self.actions.is_empty() || event.is_held {
            return;
        }
        let key = &event.keystroke;
        let len = self.actions.len();
        match key.key.as_str() {
            "escape" => {
                if let Some(ix) = self.actions.iter().position(PromptButton::is_cancel) {
                    cx.emit(PromptResponse(ix));
                }
            }
            "enter" | "space" => cx.emit(PromptResponse(self.selected)),
            "left" | "right" | "up" | "down" | "tab" => {
                let back = matches!(key.key.as_str(), "left" | "up")
                    || (key.key == "tab" && key.modifiers.shift);
                self.selected = (self.selected + if back { len - 1 } else { 1 }) % len;
                cx.notify();
            }
            _ => {}
        }
    }
}

impl Render for Dialog {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let viewport = window.viewport_size();
        let width = (f32::from(viewport.width) - 32.).clamp(1., 520.);
        let narrow = width < 400.;
        let symbol = match self.level {
            PromptLevel::Info => Icon::Info,
            PromptLevel::Warning | PromptLevel::Critical => Icon::Warning,
        };
        let actions = self.actions.iter().enumerate().map(|(ix, action)| {
            let weight = if matches!(action, PromptButton::Ok(_)) {
                Weight::Primary
            } else {
                Weight::Plain
            };
            action_style(row().id(ix), None, weight, true)
                .max_w_full()
                .h_auto()
                .min_h(px(36.))
                .py_2()
                .whitespace_normal()
                .when(narrow, |this| this.w_full())
                .border_1()
                .border_color(if ix == self.selected {
                    rgb(TEXT)
                } else {
                    faded(TEXT, 0.)
                })
                .child(div().min_w_0().max_w_full().child(action.label().clone()))
                .on_click(cx.listener(move |_, _, _, cx| {
                    cx.stop_propagation();
                    cx.emit(PromptResponse(ix));
                }))
        });
        row()
            .track_focus(&self.focus)
            .on_key_down(cx.listener(Self::key))
            .occlude()
            .size_full()
            .justify_center()
            .bg(faded(0, 0.62))
            .font_family(BODY_FONT)
            .text_size(px(14.))
            .whitespace_normal()
            .text_color(rgb(TEXT))
            .child(
                panel_box()
                    .id("confirmation-dialog")
                    .w(px(width))
                    .max_w_full()
                    .max_h(px((f32::from(viewport.height) - 32.).max(1.)))
                    .overflow_y_scroll()
                    .p(px(if narrow { 16. } else { 24. }))
                    .border_color(rgb(TRACK))
                    .shadow_xl()
                    .child(
                        row()
                            .flex_none()
                            .w_full()
                            .items_start()
                            .gap_3()
                            .child(
                                row()
                                    .flex_none()
                                    .h(px(26.))
                                    .child(icon(symbol, 21., ACCENT)),
                            )
                            .child(
                                column()
                                    .flex_1()
                                    .min_w_0()
                                    .gap_2()
                                    .child(
                                        div()
                                            .w_full()
                                            .font_family(DISPLAY)
                                            .text_size(px(if narrow { 18. } else { 20. }))
                                            .line_height(px(26.))
                                            .child(self.title.clone()),
                                    )
                                    .children(self.detail.clone().map(|text| {
                                        div()
                                            .w_full()
                                            .line_height(px(21.))
                                            .text_color(rgb(TEXT_DIM))
                                            .child(text)
                                    })),
                            ),
                    )
                    .child(
                        row()
                            .flex_none()
                            .w_full()
                            .mt_2()
                            .justify_end()
                            .flex_wrap()
                            .gap_2()
                            .children(actions),
                    ),
            )
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn enter_does_not_discard_unsaved_work_by_default() {
        let discard = PromptButton::new("Discard");
        let cancel = PromptButton::cancel("Cancel");
        assert_eq!(initial_action(&[discard.clone(), cancel.clone()]), 1);
        assert_eq!(
            initial_action(&[discard, PromptButton::ok("Save"), cancel]),
            1
        );
    }
}
