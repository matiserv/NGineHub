//! Wbudowane okno GPUI zachowuje fokus i obsługuje te same klawisze na obu platformach.
use crate::widgets::*;
use gpui::{
    App, Context, EventEmitter, FocusHandle, Focusable, IntoElement, KeyDownEvent, PromptButton,
    PromptHandle, PromptLevel, PromptResponse, Render, RenderablePromptHandle, Window, div,
    prelude::*, px, rgb,
};

struct Dialog {
    title: String,
    detail: Option<String>,
    actions: Vec<PromptButton>,
    selected: usize,
    focus: FocusHandle,
}

pub(super) fn build(
    _: PromptLevel,
    title: &str,
    detail: Option<&str>,
    actions: &[PromptButton],
    handle: PromptHandle,
    window: &mut Window,
    cx: &mut App,
) -> RenderablePromptHandle {
    let view = cx.new(|cx| Dialog {
        title: title.into(),
        detail: detail.map(str::to_owned),
        actions: actions.to_vec(),
        selected: 0,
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
            "left" | "right" | "tab" => {
                let back = key.key == "left" || (key.key == "tab" && key.modifiers.shift);
                self.selected = (self.selected + if back { len - 1 } else { 1 }) % len;
                cx.notify();
            }
            _ => {}
        }
    }
}

impl Render for Dialog {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let actions = self.actions.iter().enumerate().map(|(ix, action)| {
            let weight = if matches!(action, PromptButton::Ok(_)) {
                Weight::Primary
            } else {
                Weight::Plain
            };
            action_style(row().id(ix), None, weight, true)
                .border_1()
                .border_color(if ix == self.selected {
                    rgb(TEXT)
                } else {
                    faded(TEXT, 0.)
                })
                .child(action.label().clone())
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
            .text_color(rgb(TEXT))
            .child(
                panel_box()
                    .w(px(500.))
                    .max_w_full()
                    .p_6()
                    .border_color(rgb(TRACK))
                    .shadow_xl()
                    .child(
                        row()
                            .gap_3()
                            .font_family(DISPLAY)
                            .text_size(px(21.))
                            .child(icon(Icon::Save, 21., ACCENT))
                            .child(self.title.clone()),
                    )
                    .children(
                        self.detail
                            .clone()
                            .map(|text| div().text_color(rgb(TEXT_DIM)).child(text)),
                    )
                    .child(
                        row()
                            .mt_2()
                            .justify_end()
                            .flex_wrap()
                            .gap_2()
                            .children(actions),
                    ),
            )
    }
}
