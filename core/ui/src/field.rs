//! Pole tekstowe, w jednym wierszu albo w kilku. Naraz edytuje się najwyżej jedno.

use std::cell::RefCell;
use std::ops::Range;
use std::rc::Rc;

use gpui::{
    AnyElement, App, Bounds, ClipboardItem, ContentMask, Context, Entity, InputHandler,
    InteractiveElement, IntoElement, KeyDownEvent, MouseButton, MouseDownEvent, MouseMoveEvent,
    ParentElement, Pixels, Point, SharedString, StatefulInteractiveElement, Styled, StyledText,
    TextAlign, TextRun, UTF16Selection, Window, WrappedLine, canvas, div, fill, point,
    prelude::FluentBuilder, px, rgb, size,
};

use crate::widgets::*;

type Changed<P> = Rc<dyn Fn(&mut P, String, &mut Context<P>)>;

const CARET: Pixels = px(1.5);
/// Dalej na prawo niż jakikolwiek tekst.
const FAR: Pixels = px(1e6);
/// Wysokość wiersza w polu na kilka wierszy oraz ile ich widać najmniej i najwięcej.
const LINE_HEIGHT: Pixels = px(20.0);
const LINES: (f32, f32) = (3.0, 8.0);

/// Tekst tak, jak go ostatnio narysowano.
#[derive(Default)]
struct Shown {
    /// Odległość od lewej i wiersz każdego znaku, a na koniec miejsca za ostatnim.
    spots: Vec<(Pixels, usize)>,
    line: Pixels,
    /// Początek tekstu w oknie, już po przesunięciu.
    origin: Point<Pixels>,
    offset: Point<Pixels>,
}

impl Shown {
    fn spot(&self, at: usize) -> Point<Pixels> {
        let spot = self.spots.get(at).or(self.spots.last());
        let (x, row) = spot.copied().unwrap_or_default();
        point(x, self.line * row as f32)
    }

    /// Znak najbliżej miejsca w oknie.
    fn nearest(&self, place: Point<Pixels>) -> usize {
        let place = place - self.origin;
        let last = self.spots.last().map_or(0, |spot| spot.1);
        let row = ((place.y / self.line) as usize).min(last);
        let away = |spot: &(Pixels, usize)| f32::from(spot.0 - place.x).abs();
        let spots = self.spots.iter().enumerate().filter(|spot| spot.1.1 == row);
        spots
            .min_by(|a, b| away(a.1).total_cmp(&away(b.1)))
            .map_or(0, |spot| spot.0)
    }

    /// Znak o tyle wierszy niżej, w miejscu `x` od lewej.
    fn beside(&self, at: usize, rows: f32, x: Option<Pixels>) -> usize {
        let from = self.spot(at);
        let y = from.y + self.line * (rows + 0.5);
        self.nearest(self.origin + point(x.unwrap_or(from.x), y))
    }
}

/// Miejsca znaków. Znak, od którego zaczyna się nowy wiersz, stoi już w nim.
fn spots(lines: &[WrappedLine]) -> Vec<(Pixels, usize)> {
    let (mut spots, mut row) = (Vec::new(), 0);
    for line in lines {
        let layout = &line.unwrapped_layout;
        let breaks = line.wrap_boundaries.iter();
        let mut breaks = breaks
            .map(|end| layout.runs[end.run_ix].glyphs[end.glyph_ix].index)
            .peekable();
        let mut glyphs = layout.runs.iter().flat_map(|run| &run.glyphs).peekable();
        let mut left = px(0.0);
        let ends = [line.text.len()];
        for at in line.text.char_indices().map(|char| char.0).chain(ends) {
            while glyphs.next_if(|glyph| glyph.index < at).is_some() {}
            let x = glyphs.peek().map_or(layout.width, |glyph| glyph.position.x);
            if breaks.next_if(|start| *start <= at).is_some() {
                (left, row) = (x, row + 1);
            }
            spots.push((x - left, row));
        }
        row += 1;
    }
    spots
}

/// Przesunięcie, przy którym widać `length` od `at`, a za tekstem nie zostaje pusto.
fn follow(offset: Pixels, at: Pixels, length: Pixels, view: Pixels, whole: Pixels) -> Pixels {
    let offset = offset.min(whole - view).max(px(0.0));
    offset.max(at + length - view).min(at)
}

pub struct Field<P> {
    pub id: SharedString,
    text: Vec<char>,
    /// Zaznaczenie w znakach. Kursor stoi na końcu, `anchor` na początku.
    anchor: usize,
    cursor: usize,
    marked: Option<Range<usize>>,
    /// Kilka wierszy: Enter zaczyna nowy.
    tall: bool,
    shown: Rc<RefCell<Shown>>,
    changed: Changed<P>,
}

impl<P: 'static> Field<P> {
    fn selection(&self) -> Range<usize> {
        self.anchor.min(self.cursor)..self.anchor.max(self.cursor)
    }

    fn clean(&self, new: &str) -> Vec<char> {
        let fits = |c: &char| !c.is_control() || self.tall && *c == '\n';
        new.chars().filter(fits).collect()
    }

    fn put(&mut self, range: Range<usize>, new: &str) {
        let range = range.start.min(self.text.len())..range.end.min(self.text.len());
        let new = self.clean(new);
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

    fn point_at(&mut self, place: Point<Pixels>, select: bool) {
        let at = self.shown.borrow().nearest(place);
        self.marked = None;
        self.move_to(at, select);
    }

    fn slice(&self, range: Range<usize>) -> String {
        self.text[range].iter().collect()
    }

    /// Windows liczy znaki po swojemu (UTF-16).
    fn byte_at_utf16(&self, at: usize) -> usize {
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
            "enter" if self.tall => {
                self.put(selected, "\n");
                return Some(true);
            }
            "up" | "down" | "home" | "end" if self.tall && !ctrl => {
                let (rows, x) = match key.key.as_str() {
                    "up" => (-1.0, None),
                    "down" => (1.0, None),
                    "home" => (0.0, Some(px(0.0))),
                    _ => (0.0, Some(FAR)),
                };
                let at = self.shown.borrow().beside(self.cursor, rows, x);
                self.move_to(at, shift);
            }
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
        let key = event.keystroke.key.as_str();
        if matches!(key, "escape" | "tab") || key == "enter" && !field.tall {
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
        Some(field.slice(field.byte_at_utf16(range.start)..field.byte_at_utf16(range.end)))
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
                .map(|r| field.byte_at_utf16(r.start)..field.byte_at_utf16(r.end))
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
                let start = end.saturating_sub(field.clean(text).len());
                field.marked = (start < end).then_some(start..end);
            }
        });
    }

    fn bounds_for_range(
        &mut self,
        range: Range<usize>,
        _: &mut Window,
        cx: &mut App,
    ) -> Option<Bounds<Pixels>> {
        let field = self.entity.read(cx).field.as_ref()?;
        let shown = field.shown.borrow();
        let [start, end] = [range.start, range.end].map(|at| shown.spot(field.byte_at_utf16(at)));
        let width = if start.y == end.y {
            end.x - start.x
        } else {
            px(0.0)
        };
        let size = size(width.max(CARET), shown.line);
        Some(Bounds::new(shown.origin + start, size))
    }

    fn character_index_for_point(
        &mut self,
        place: Point<Pixels>,
        _: &mut Window,
        cx: &mut App,
    ) -> Option<usize> {
        let field = self.entity.read(cx).field.as_ref()?;
        let at = field.shown.borrow().nearest(place);
        Some(field.to_utf16(at.min(field.text.len())))
    }
}

/// Edytowany tekst z zaznaczeniem i kursorem, przesunięty tak, by kursor było widać.
fn editor<P: WidgetHost>(field: &Field<P>, entity: Entity<P>, panel: &P) -> impl IntoElement {
    let text = field.slice(0..field.text.len());
    let selected = field.selection();
    let runs = [
        (0..selected.start, false),
        (selected.clone(), true),
        (selected.end..field.text.len(), false),
    ]
    .map(|(range, selected)| (field.slice(range).len(), selected));
    let (cursor, tall, shown) = (field.cursor, field.tall, field.shown.clone());
    let (caret, focus) = (selected.is_empty(), panel.focus.clone());
    canvas(
        move |bounds, window, _| {
            let style = window.text_style();
            let runs = runs.map(|(len, selected)| TextRun {
                len,
                font: style.font(),
                color: style.color,
                background_color: selected.then(|| rgb(0x5a3421).into()),
                underline: None,
                strikethrough: None,
            });
            let font = style.font_size.to_pixels(window.rem_size());
            let wrap = tall.then_some(bounds.size.width);
            let text_system = window.text_system();
            let lines = text_system.shape_text(text.into(), font, &runs, wrap, None);
            let lines = lines.unwrap_or_default();
            let mut now = shown.borrow_mut();
            now.spots = spots(&lines);
            now.line = window.line_height();
            let (at, view, line) = (now.spot(cursor), bounds.size, now.line);
            now.origin = bounds.origin;
            if tall {
                let whole = now.spot(usize::MAX).y + line;
                now.offset.y = follow(now.offset.y, at.y, line, view.height, whole);
            } else {
                let whole = now.spot(usize::MAX).x + CARET;
                now.offset.x = follow(now.offset.x, at.x, CARET, view.width, whole);
                now.origin.y += (view.height - line) / 2.0;
            }
            now.origin = now.origin - now.offset;
            (lines, now.origin, now.origin + at, line)
        },
        move |bounds, (lines, mut origin, at, line), window, cx| {
            let mask = ContentMask { bounds };
            window.with_content_mask(Some(mask), |window| {
                for text in lines {
                    let left = TextAlign::Left;
                    let _ = text.paint_background(origin, line, left, None, window, cx);
                    let _ = text.paint(origin, line, left, None, window, cx);
                    origin.y += text.size(line).height;
                }
                if caret {
                    let at = at + point(px(0.0), (line - px(17.0)) / 2.0);
                    let caret = Bounds::new(at, size(CARET, px(17.0)));
                    window.paint_quad(fill(caret, rgb(TEXT)));
                }
            });
            window.handle_input(&focus, Input { entity }, cx);
        },
    )
    .absolute()
    .top_0()
    .left_0()
    .size_full()
}

pub fn text_field<P: WidgetHost>(
    id: impl Into<SharedString>,
    value: &str,
    placeholder: &'static str,
    panel: &P,
    cx: &mut Context<P>,
    changed: impl Fn(&mut P, String, &mut Context<P>) + 'static,
) -> AnyElement {
    any_field(id.into(), value, placeholder, false, panel, cx, changed)
}

/// Pole na kilka zdań: zawija tekst i rośnie razem z nim.
pub fn text_area<P: WidgetHost>(
    id: impl Into<SharedString>,
    value: &str,
    placeholder: &'static str,
    panel: &P,
    cx: &mut Context<P>,
    changed: impl Fn(&mut P, String, &mut Context<P>) + 'static,
) -> AnyElement {
    any_field(id.into(), value, placeholder, true, panel, cx, changed)
}

fn any_field<P: WidgetHost>(
    id: SharedString,
    value: &str,
    placeholder: &'static str,
    tall: bool,
    panel: &P,
    cx: &mut Context<P>,
    changed: impl Fn(&mut P, String, &mut Context<P>) + 'static,
) -> AnyElement {
    let changed: Changed<P> = Rc::new(changed);
    let editing = panel.field.as_ref().filter(|field| field.id == id);
    let value = value.to_string();
    let text = match editing {
        Some(field) => field.slice(0..field.text.len()),
        None => value.clone(),
    };
    let empty = editing.is_none() && value.is_empty();
    let text = StyledText::new(if empty { placeholder.into() } else { text });
    let layout = text.layout().clone();
    // Edytowany tekst rysuje `editor`, a ten tutaj tylko trzyma mu miejsce.
    let content = div()
        .relative()
        .flex_grow(1.0)
        .min_w_0()
        .when(tall, |this| {
            this.max_h(LINE_HEIGHT * LINES.1).overflow_hidden()
        })
        .when(empty, |this| this.text_color(rgb(TEXT_FAINT)))
        .child(
            div()
                .when(!tall, |this| this.truncate())
                .when(editing.is_some(), |this| this.invisible().pr(CARET))
                .child(text),
        )
        .children(editing.map(|field| editor(field, cx.entity(), panel)));
    let active = editing.is_some();
    use crate::spatial::Spatial;
    row()
        .spatial_id(id.clone(), cx)
        .relative()
        .min_w_0()
        .overflow_hidden()
        .map(|this| match tall {
            false => this.h(px(34.0)),
            true => this
                .items_start()
                .py_2()
                .line_height(LINE_HEIGHT)
                .min_h(LINE_HEIGHT * LINES.0 + px(18.0)),
        })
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
        .when(active, |this| {
            this.on_mouse_down(
                MouseButton::Left,
                cx.listener(|panel, event: &MouseDownEvent, _, cx| {
                    if let Some(field) = &mut panel.field {
                        field.point_at(event.position, event.modifiers.shift);
                        cx.notify();
                    }
                }),
            )
            .on_mouse_move(cx.listener(|panel, event: &MouseMoveEvent, _, cx| {
                if let Some(field) = panel.field.as_mut().filter(|_| event.dragging()) {
                    field.point_at(event.position, true);
                    cx.notify();
                }
            }))
        })
        .on_click(
            cx.listener(move |panel, event: &gpui::ClickEvent, window, cx| {
                window.focus(&panel.focus, cx);
                if panel.field.as_ref().is_none_or(|field| field.id != id) {
                    let text: Vec<char> = value.chars().collect();
                    // Krótki tekst zaznacza się cały. W długim kursor staje tam, gdzie kliknięto.
                    let place = event.mouse_position().filter(|_| tall && !text.is_empty());
                    let cursor = place.map_or(text.len(), |place| {
                        let (Ok(at) | Err(at)) = layout.index_for_position(place);
                        value
                            .get(..at)
                            .map_or(text.len(), |text| text.chars().count())
                    });
                    panel.field = Some(Field {
                        id: id.clone(),
                        anchor: if tall { cursor } else { 0 },
                        cursor,
                        text,
                        marked: None,
                        tall,
                        shown: Rc::default(),
                        changed: changed.clone(),
                    });
                }
                cx.notify();
            }),
        )
        .child(content)
        .into_any_element()
}

#[cfg(test)]
mod tests {
    use std::sync::Arc;

    use gpui::{
        FontId, GlyphId, LineLayout, ShapedGlyph, ShapedGlyphs, ShapedRun, WrapBoundary,
        WrappedLineLayout,
    };

    use super::*;

    fn field(text: &str) -> Field<()> {
        Field {
            id: "próba".into(),
            text: text.chars().collect(),
            anchor: 0,
            cursor: 0,
            marked: None,
            tall: false,
            shown: Rc::default(),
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
            [0, 1, 3, 4, 9].map(|n| field.byte_at_utf16(n)),
            [0, 1, 2, 3, 3]
        );
    }

    /// Wiersz o znakach szerokich na 10, złamany przed podanymi znakami.
    fn line(text: &'static str, breaks: &[usize]) -> WrappedLine {
        let glyphs = text
            .char_indices()
            .enumerate()
            .map(|(n, (index, _))| ShapedGlyph {
                id: GlyphId(0),
                position: point(px(10.0) * n as f32, px(0.0)),
                index,
                is_emoji: false,
            });
        let layout = LineLayout {
            width: px(10.0) * text.chars().count() as f32,
            len: text.len(),
            runs: vec![ShapedRun {
                font_id: FontId(0),
                glyphs: ShapedGlyphs::from_vec(glyphs.collect()),
            }],
            ..LineLayout::default()
        };
        let mut line = WrappedLine::default();
        line.text = text.into();
        *line = Arc::new(WrappedLineLayout {
            unwrapped_layout: Arc::new(layout),
            wrap_boundaries: breaks
                .iter()
                .map(|&glyph_ix| WrapBoundary {
                    run_ix: 0,
                    glyph_ix,
                })
                .collect(),
            wrap_width: None,
        });
        line
    }

    fn shown(lines: &[WrappedLine]) -> Shown {
        Shown {
            spots: spots(lines),
            line: px(20.0),
            origin: point(px(100.0), px(50.0)),
            offset: Point::default(),
        }
    }

    #[test]
    fn long_text_follows_the_cursor() {
        let follow = |offset, at, whole| {
            let [offset, at, whole] = [offset, at, whole].map(px);
            f32::from(follow(offset, at, px(2.0), px(100.0), whole))
        };
        // Krótki tekst stoi w miejscu.
        assert_eq!(follow(0.0, 40.0, 50.0), 0.0);
        // Kursor za prawą krawędzią, w widoku i przed lewą krawędzią.
        assert_eq!(follow(0.0, 300.0, 302.0), 202.0);
        assert_eq!(follow(202.0, 250.0, 302.0), 202.0);
        assert_eq!(follow(202.0, 150.0, 302.0), 150.0);
        // Po skasowaniu końca tekst wraca, zamiast zostawić puste miejsce.
        assert_eq!(follow(202.0, 200.0, 202.0), 102.0);
        assert_eq!(follow(202.0, 0.0, 2.0), 0.0);
    }

    #[test]
    fn places_match_the_shown_characters() {
        let text = shown(&[line("żółw", &[])]);
        let left = |at| f32::from(text.spot(at).x);
        assert_eq!([0, 2, 4, 9].map(left), [0.0, 20.0, 40.0, 40.0]);
        let nearest = |x, y| text.nearest(point(px(x), px(y)));
        assert_eq!(
            [90.0, 114.0, 116.0, 900.0].map(|x| nearest(x, 60.0)),
            [0, 1, 2, 4]
        );
        // Kliknięcie nad tekstem i pod nim trafia w ten sam wiersz.
        assert_eq!([0.0, 500.0].map(|y| nearest(120.0, y)), [2, 2]);
        assert_eq!(Shown::default().nearest(Point::default()), 0);
    }

    #[test]
    fn wrapped_lines_keep_their_characters() {
        // "aa bb" złamane przed "bb", pusty wiersz i "c".
        let text = shown(&[line("aa bb", &[3]), line("", &[]), line("c", &[])]);
        let rows: Vec<_> = text.spots.iter().map(|spot| spot.1).collect();
        assert_eq!(rows, [0, 0, 0, 1, 1, 1, 2, 3, 3]);
        assert_eq!(text.spot(3).x, px(0.0));
        let (up, down) = (
            |at| text.beside(at, -1.0, None),
            |at| text.beside(at, 1.0, None),
        );
        assert_eq!([down(1), down(4), down(6), down(7)], [4, 6, 7, 7]);
        assert_eq!([up(8), up(6), up(5), up(1)], [6, 3, 2, 1]);
        let ends = |at| [px(0.0), FAR].map(|x| text.beside(at, 0.0, Some(x)));
        assert_eq!([ends(1), ends(4), ends(8)], [[0, 2], [3, 5], [7, 8]]);
    }

    #[test]
    fn only_tall_fields_take_new_lines() {
        let mut field = field("");
        field.put(0..0, "a\r\nb");
        assert_eq!(field.slice(0..field.text.len()), "ab");
        field.tall = true;
        field.put(1..2, "\r\nc\t");
        assert_eq!(field.slice(0..field.text.len()), "a\nc");
    }
}
