//! Pole tekstowe w jednym wierszu. Naraz edytuje się najwyżej jedno.

use std::ops::Range;
use std::rc::Rc;

use gpui::{
    AnyElement, App, Bounds, ClipboardItem, Context, Entity, InputHandler, InteractiveElement,
    IntoElement, KeyDownEvent, ParentElement, Pixels, Point, SharedString,
    StatefulInteractiveElement, Styled, UTF16Selection, Window, canvas, div,
    prelude::FluentBuilder, px, rgb,
};

use crate::widgets::*;

type Changed<P> = Rc<dyn Fn(&mut P, String, &mut Context<P>)>;

pub struct Field<P> {
    pub id: SharedString,
    text: Vec<char>,
    /// Zaznaczenie w znakach. Kursor stoi na końcu, `anchor` na początku.
    anchor: usize,
    cursor: usize,
    marked: Option<Range<usize>>,
    changed: Changed<P>,
}

impl<P: 'static> Field<P> {
    fn selection(&self) -> Range<usize> {
        self.anchor.min(self.cursor)..self.anchor.max(self.cursor)
    }

    fn put(&mut self, range: Range<usize>, new: &str) {
        let range = range.start.min(self.text.len())..range.end.min(self.text.len());
        let new: Vec<char> = new.chars().filter(|c| !c.is_control()).collect();
        self.cursor = range.start + new.len();
        self.anchor = self.cursor;
        self.text.splice(range, new);
    }

    fn move_to(&mut self, at: usize, select: bool) {
        self.cursor = at.min(self.text.len());
        if !select {
            self.anchor = self.cursor;
        }
    }

    fn slice(&self, range: Range<usize>) -> String {
        self.text[range].iter().collect()
    }

    /// Windows liczy znaki po swojemu (UTF-16).
    fn from_utf16(&self, at: usize) -> usize {
        let mut units = 0;
        let fits = |c: &&char| {
            units += c.len_utf16();
            units <= at
        };
        self.text.iter().take_while(fits).count()
    }

    fn to_utf16(&self, at: usize) -> usize {
        self.text[..at].iter().map(|c| c.len_utf16()).sum()
    }

    /// `true`, gdy tekst się zmienił.
    fn key(&mut self, event: &KeyDownEvent, cx: &mut Context<P>) -> Option<bool> {
        let key = &event.keystroke;
        let (ctrl, shift) = (
            key.modifiers.control && !key.modifiers.alt,
            key.modifiers.shift,
        );
        let selected = self.selection();
        match key.key.as_str() {
            "backspace" | "delete" => {
                let mut range = selected;
                if range.is_empty() && key.key == "backspace" {
                    range.start = range.start.saturating_sub(1);
                } else if range.is_empty() {
                    range.end = (range.end + 1).min(self.text.len());
                }
                self.put(range, "");
                return Some(true);
            }
            "left" => self.move_to(self.cursor.saturating_sub(1), shift),
            "right" => self.move_to(self.cursor + 1, shift),
            "home" => self.move_to(0, shift),
            "end" => self.move_to(self.text.len(), shift),
            "a" if ctrl => {
                self.anchor = 0;
                self.cursor = self.text.len();
            }
            "c" | "x" if ctrl => {
                let copied = self.slice(selected.clone());
                if !copied.is_empty() {
                    cx.write_to_clipboard(ClipboardItem::new_string(copied));
                    if key.key == "x" {
                        self.put(selected, "");
                        return Some(true);
                    }
                }
            }
            "v" if ctrl => {
                let text = cx.read_from_clipboard().and_then(|item| item.text());
                if let Some(text) = text {
                    self.put(selected, &text);
                    return Some(true);
                }
            }
            _ => return None,
        }
        Some(false)
    }
}

pub trait FieldEditor: WidgetHost {
    /// Klawisz dla edytowanego pola. `false`, gdy pole go nie chce.
    fn field_key(&mut self, event: &KeyDownEvent, cx: &mut Context<Self>) -> bool {
        let Some(field) = &mut self.field else {
            if event.keystroke.key == "escape" && self.menu.take().is_some() {
                cx.notify();
                return true;
            }
            return false;
        };
        if matches!(event.keystroke.key.as_str(), "enter" | "escape" | "tab") {
            self.field = None;
            cx.notify();
            return true;
        }
        match field.key(event, cx) {
            Some(true) => self.field_changed(cx),
            Some(false) => cx.notify(),
            None => return false,
        }
        true
    }

    fn field_changed(&mut self, cx: &mut Context<Self>) {
        if let Some(field) = &self.field {
            let (changed, text) = (field.changed.clone(), field.slice(0..field.text.len()));
            changed(self, text, cx);
        }
        cx.notify();
    }
}

impl<P: WidgetHost> FieldEditor for P {}

struct Input<P> {
    entity: Entity<P>,
    bounds: Bounds<Pixels>,
}

impl<P: WidgetHost> InputHandler for Input<P> {
    fn text_for_range(
        &mut self,
        range: Range<usize>,
        _: &mut Option<Range<usize>>,
        _: &mut Window,
        cx: &mut App,
    ) -> Option<String> {
        let field = self.entity.read(cx).field.as_ref()?;
        Some(field.slice(field.from_utf16(range.start)..field.from_utf16(range.end)))
    }

    fn selected_text_range(
        &mut self,
        _: bool,
        _: &mut Window,
        cx: &mut App,
    ) -> Option<UTF16Selection> {
        let field = self.entity.read(cx).field.as_ref()?;
        let range = field.selection();
        Some(UTF16Selection {
            range: field.to_utf16(range.start)..field.to_utf16(range.end),
            reversed: field.cursor < field.anchor,
        })
    }

    fn marked_text_range(&mut self, _: &mut Window, cx: &mut App) -> Option<Range<usize>> {
        let field = self.entity.read(cx).field.as_ref()?;
        let range = field.marked.clone()?;
        Some(field.to_utf16(range.start)..field.to_utf16(range.end))
    }

    fn unmark_text(&mut self, _: &mut Window, cx: &mut App) {
        self.entity.update(cx, |panel, _| {
            if let Some(field) = &mut panel.field {
                field.marked = None;
            }
        });
    }

    fn replace_text_in_range(
        &mut self,
        range: Option<Range<usize>>,
        text: &str,
        _: &mut Window,
        cx: &mut App,
    ) {
        self.entity.update(cx, |panel, cx| {
            let Some(field) = &mut panel.field else {
                return;
            };
            let range = range
                .map(|r| field.from_utf16(r.start)..field.from_utf16(r.end))
                .or(field.marked.take())
                .unwrap_or(field.selection());
            field.put(range, text);
            panel.field_changed(cx);
        });
    }

    fn replace_and_mark_text_in_range(
        &mut self,
        range: Option<Range<usize>>,
        text: &str,
        _: Option<Range<usize>>,
        window: &mut Window,
        cx: &mut App,
    ) {
        self.replace_text_in_range(range, text, window, cx);
        self.entity.update(cx, |panel, _| {
            if let Some(field) = &mut panel.field {
                let end = field.cursor;
                let start = end.saturating_sub(text.chars().filter(|c| !c.is_control()).count());
                field.marked = (start < end).then_some(start..end);
            }
        });
    }

    fn bounds_for_range(
        &mut self,
        _: Range<usize>,
        _: &mut Window,
        _: &mut App,
    ) -> Option<Bounds<Pixels>> {
        Some(self.bounds)
    }

    fn character_index_for_point(
        &mut self,
        _: Point<Pixels>,
        _: &mut Window,
        _: &mut App,
    ) -> Option<usize> {
        None
    }
}

pub fn text_field<P: WidgetHost>(
    id: impl Into<SharedString>,
    value: &str,
    placeholder: &'static str,
    panel: &P,
    cx: &mut Context<P>,
    changed: impl Fn(&mut P, String, &mut Context<P>) + 'static,
) -> AnyElement {
    let id: SharedString = id.into();
    let changed: Changed<P> = Rc::new(changed);
    let editing = panel.field.as_ref().filter(|field| field.id == id);
    let value = value.to_string();
    let content = match editing {
        Some(field) => {
            let selected = field.selection();
            let caret = div().flex_none().w(px(1.5)).h(px(17.0)).bg(rgb(TEXT));
            let part = |range| {
                div()
                    .flex_none()
                    .child(SharedString::from(field.slice(range)))
            };
            row()
                .whitespace_nowrap()
                .child(part(0..selected.start))
                .when(selected.is_empty(), |this| this.child(caret))
                .when(!selected.is_empty(), |this| {
                    this.child(part(selected.clone()).bg(rgb(0x5a3421)))
                })
                .child(part(selected.end..field.text.len()))
        }
        None if value.is_empty() => row().text_color(rgb(TEXT_FAINT)).child(placeholder),
        None => row().child(div().truncate().child(SharedString::from(value.clone()))),
    };
    let active = editing.is_some();
    let handler = active.then(|| {
        let (entity, focus) = (cx.entity(), panel.focus.clone());
        canvas(
            |_, _, _| (),
            move |bounds, _, window, cx| {
                window.handle_input(&focus, Input { bounds, entity }, cx);
            },
        )
        .absolute()
        .size_full()
    });
    use crate::spatial::Spatial;
    row()
        .spatial_id(id.clone(), cx)
        .relative()
        .min_w_0()
        .overflow_hidden()
        .h(px(34.0))
        .px_3()
        .rounded_md()
        .border_1()
        .border_color(rgb(if active { ACCENT } else { LINE }))
        .bg(rgb(BACKGROUND))
        .cursor_text()
        .on_mouse_down_out(cx.listener({
            let id = id.clone();
            move |panel, _, _, cx| {
                if panel.field.as_ref().is_some_and(|field| field.id == id) {
                    panel.field = None;
                    cx.notify();
                }
            }
        }))
        .on_click(cx.listener(move |panel, _, window, cx| {
            window.focus(&panel.focus, cx);
            if panel.field.as_ref().is_none_or(|field| field.id != id) {
                let text: Vec<char> = value.chars().collect();
                panel.field = Some(Field {
                    id: id.clone(),
                    anchor: 0,
                    cursor: text.len(),
                    text,
                    marked: None,
                    changed: changed.clone(),
                });
            }
            cx.notify();
        }))
        .child(content)
        .children(handler)
        .into_any_element()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn field(text: &str) -> Field<()> {
        Field {
            id: "próba".into(),
            text: text.chars().collect(),
            anchor: 0,
            cursor: 0,
            marked: None,
            changed: Rc::new(|_, _, _| ()),
        }
    }

    #[test]
    fn typing_replaces_the_selection() {
        let mut field = field("Zażółć");
        field.move_to(6, true);
        field.put(field.selection(), "gęślą\n");
        assert_eq!((field.slice(0..5), field.cursor), ("gęślą".into(), 5));
        field.move_to(2, false);
        field.put(field.selection(), "X");
        assert_eq!(field.slice(0..6), "gęXślą");
    }

    #[test]
    fn utf16_offsets_match_windows() {
        let field = field("a🎧ż");
        assert_eq!([0, 1, 2, 3].map(|n| field.to_utf16(n)), [0, 1, 3, 4]);
        assert_eq!(
            [0, 1, 3, 4, 9].map(|n| field.from_utf16(n)),
            [0, 1, 2, 3, 3]
        );
    }
}
