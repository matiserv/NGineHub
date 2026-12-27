//! Nawigacja klawiaturą według rzeczywistych prostokątów GPUI.
//! Słabe referencje pozwalają usunąć kontrolki zamkniętego panelu.
use gpui::{
    App, Bounds, Context, Div, ElementId, EntityId, FocusHandle, KeyDownEvent, MouseButton,
    MouseDownEvent, MouseMoveEvent, MouseUpEvent, Pixels, ScrollHandle, SharedString, Stateful,
    WeakFocusHandle, Window, canvas, prelude::*, px, rgb,
};
use std::cell::{Cell, RefCell};
use std::collections::HashMap;
use std::rc::{Rc, Weak};

#[derive(Default)]
struct Registry {
    items: RefCell<HashMap<(EntityId, ElementId), Target>>,
    scrolls: RefCell<Vec<Weak<ScrollHandle>>>,
    positions: RefCell<PagePositions>,
}
impl gpui::Global for Registry {}

// Retain only the vertical position. Views and device handles can close normally.
#[derive(Default)]
struct PagePositions(std::collections::VecDeque<(SharedString, Rc<Cell<Pixels>>)>);
impl PagePositions {
    fn slot(&mut self, id: SharedString) -> Rc<Cell<Pixels>> {
        let saved = self
            .0
            .iter()
            .position(|(key, _)| *key == id)
            .and_then(|i| self.0.remove(i))
            .map(|(_, value)| value)
            .unwrap_or_default();
        self.0.push_front((id, saved.clone()));
        self.0.truncate(64);
        saved
    }
}

#[derive(Clone)]
struct Target {
    focus: WeakFocusHandle,
    bounds: Bounds<Pixels>,
    clip: Bounds<Pixels>,
}

pub fn init(cx: &mut App) {
    cx.set_global(Registry::default());
}

pub(crate) fn prune(cx: &App) {
    if let Some(registry) = cx.try_global::<Registry>() {
        registry
            .items
            .borrow_mut()
            .retain(|_, v| v.focus.upgrade().is_some());
    }
}

pub(crate) trait Spatial {
    fn spatial_id<P: 'static>(self, id: impl Into<ElementId>, cx: &Context<P>) -> Stateful<Div>;
    fn enabled_id<P: 'static>(
        self,
        id: impl Into<ElementId>,
        enabled: bool,
        cx: &Context<P>,
    ) -> Stateful<Div>;
}

impl Spatial for Div {
    fn enabled_id<P: 'static>(
        self,
        id: impl Into<ElementId>,
        enabled: bool,
        cx: &Context<P>,
    ) -> Stateful<Div> {
        if enabled {
            self.spatial_id(id, cx)
        } else {
            self.id(id)
        }
    }

    fn spatial_id<P: 'static>(self, id: impl Into<ElementId>, cx: &Context<P>) -> Stateful<Div> {
        let id = id.into();
        let Some(registry) = cx.try_global::<Registry>() else {
            return self.id(id);
        };
        let key = (cx.entity_id(), id.clone());
        let focus = registry
            .items
            .borrow()
            .get(&key)
            .and_then(|item| item.focus.upgrade())
            .unwrap_or_else(|| cx.focus_handle().tab_stop(true));
        let weak = focus.downgrade();
        let probe = canvas(
            move |bounds, window, cx| {
                let mut items = cx.global::<Registry>().items.borrow_mut();
                let clip = window.content_mask().bounds;
                items.insert(
                    key,
                    Target {
                        focus: weak,
                        bounds,
                        clip,
                    },
                );
            },
            |_, _, _, _| {},
        )
        .absolute()
        .top_0()
        .left_0()
        .size_full();
        self.relative()
            .id(id)
            .track_focus(&focus)
            .focus_visible(|s| {
                s.bg(rgb(0x593c33))
                    .text_color(rgb(0xffffff))
                    .border_color(rgb(crate::widgets::ACCENT))
            })
            .child(probe)
    }
}

/// Uchwyt przewijania jest powiązany z konkretną stroną, a nie z całym oknem.
#[derive(IntoElement)]
pub(crate) struct ScrollArea {
    id: SharedString,
    view: Stateful<Div>,
    remember: bool,
}

pub(crate) fn scroll(id: impl Into<SharedString>, view: Stateful<Div>) -> ScrollArea {
    ScrollArea {
        id: id.into(),
        view,
        remember: false,
    }
}
pub(crate) fn page_scroll(id: SharedString, view: Stateful<Div>) -> ScrollArea {
    ScrollArea {
        id,
        view,
        remember: true,
    }
}

/// Miejsce na pasek przy prawej krawędzi i najkrótszy uchwyt, który da się złapać.
const BAR: Pixels = px(12.);
const SHORTEST: Pixels = px(32.);

struct Scroll {
    handle: Rc<ScrollHandle>,
    saved: Option<Rc<Cell<Pixels>>>,
    /// Odległość kursora od góry uchwytu, dopóki użytkownik go trzyma.
    held: Rc<Cell<Option<Pixels>>>,
}

impl RenderOnce for ScrollArea {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let id = self.id.clone();
        let state = window.use_keyed_state(self.id, cx, |_, cx| {
            let handle = Rc::new(ScrollHandle::new());
            let saved = cx
                .try_global::<Registry>()
                .filter(|_| self.remember)
                .map(|r| r.positions.borrow_mut().slot(id));
            if let Some(position) = &saved {
                handle.set_offset(gpui::point(px(0.), position.get()));
            }
            if let Some(registry) = cx.try_global::<Registry>() {
                let mut scrolls = registry.scrolls.borrow_mut();
                scrolls.retain(|v| v.strong_count() > 0);
                scrolls.push(Rc::downgrade(&handle));
            }
            Scroll {
                handle,
                saved,
                held: Rc::default(),
            }
        });
        let state = state.read(cx);
        let bar = scrollbar(
            state.handle.clone(),
            state.held.clone(),
            state.saved.clone(),
        );
        let handle = state.handle.clone();
        self.view
            .track_scroll(&state.handle)
            // GPUI domyślnie dodaje tę samą deltę do każdego przewijanego
            // przodka. Zachowujemy jego pomiar i przycinanie, a kółko
            // obsługuje pierwszy panel, który może się jeszcze przesunąć.
            .overflow_y_hidden()
            .on_scroll(move |event, window, cx| {
                let delta = event.delta.pixel_delta(window.line_height());
                let offset = handle.offset();
                if let Some(y) = wheel_offset(offset.y, handle.max_offset().y, delta.y) {
                    handle.set_offset(gpui::point(offset.x, y));
                    cx.stop_propagation();
                    window.refresh();
                }
            })
            .child(bar)
    }
}

/// Długi tekst, np. raport. GPUI układa tylko widoczne wiersze, dlatego każdy
/// musi się zmieścić bez zawijania.
#[derive(IntoElement)]
pub(crate) struct Lines {
    pub id: SharedString,
    pub text: Rc<[SharedString]>,
    pub line: Pixels,
    /// Najwyżej tyle wierszy naraz.
    pub visible: usize,
}

#[derive(Default)]
struct LinesScroll {
    list: gpui::UniformListScrollHandle,
    held: Rc<Cell<Option<Pixels>>>,
}

impl RenderOnce for Lines {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let id = self.id.clone();
        let state = window.use_keyed_state(self.id, cx, |_, _| LinesScroll::default());
        let panel = state.update(cx, |_, cx| gpui::div().spatial_id(id.clone(), cx));
        let state = state.read(cx);
        let handle = state.list.0.borrow().base_handle.clone();
        let keyboard = handle.clone();
        let visible = self.visible;
        let bar = scrollbar(Rc::new(handle.clone()), state.held.clone(), None);
        let (text, line) = (self.text, self.line);
        let count = text.len();
        let list = gpui::uniform_list(format!("{id}-list"), count, move |range, _, _| {
            let row = |text: &SharedString| {
                let row = gpui::div().h(line).line_height(line).whitespace_nowrap();
                row.child(text.clone())
            };
            text[range].iter().map(row).collect()
        })
        .track_scroll(&state.list)
        // Kółko obsługujemy tak samo jak na przewijanych stronach.
        .overflow_y_hidden()
        .size_full();
        panel
            .relative()
            .h(line * count.min(self.visible))
            .on_key_down(move |event, window, cx| {
                let stroke = &event.keystroke;
                let mods = stroke.modifiers;
                if mods.control || mods.alt || mods.platform {
                    return;
                }
                let offset = keyboard.offset();
                if let Some(y) = line_offset(
                    &stroke.key,
                    offset.y,
                    keyboard.max_offset().y,
                    line,
                    visible,
                ) {
                    keyboard.set_offset(gpui::point(offset.x, y));
                    cx.stop_propagation();
                    window.refresh();
                }
            })
            .on_scroll(move |event, window, cx| {
                let delta = event.delta.pixel_delta(window.line_height());
                let offset = handle.offset();
                if let Some(y) = wheel_offset(offset.y, handle.max_offset().y, delta.y) {
                    handle.set_offset(gpui::point(offset.x, y));
                    cx.stop_propagation();
                    window.refresh();
                }
            })
            .child(list)
            .child(bar)
    }
}

fn line_offset(
    key: &str,
    offset: Pixels,
    hidden: Pixels,
    line: Pixels,
    visible: usize,
) -> Option<Pixels> {
    let page = line * visible.saturating_sub(1).max(1);
    let next = match key {
        "up" => offset + line,
        "down" => offset - line,
        "pageup" => offset + page,
        "pagedown" => offset - page,
        "home" => px(0.),
        "end" => -hidden,
        _ => return None,
    };
    Some(next.clamp(-hidden, px(0.)))
}

fn wheel_offset(offset: Pixels, hidden: Pixels, delta: Pixels) -> Option<Pixels> {
    let next = (offset + delta).clamp(-hidden, px(0.));
    (next != offset).then_some(next)
}

/// Uchwyt paska: góra i wysokość względem widocznego obszaru.
fn thumb(visible: Pixels, hidden: Pixels, offset: Pixels) -> Option<(Pixels, Pixels)> {
    if hidden < px(1.) || visible <= SHORTEST {
        return None;
    }
    let height = (visible * (visible / (visible + hidden))).max(SHORTEST);
    let done = (-offset / hidden).clamp(0., 1.);
    Some(((visible - height) * done, height))
}

/// Pasek jest dzieckiem przewijanej strony, ale rysuje się w miejscu jej okna,
/// więc nie zmienia układu żadnej ze stron.
fn scrollbar(
    handle: Rc<ScrollHandle>,
    held: Rc<Cell<Option<Pixels>>>,
    saved: Option<Rc<Cell<Pixels>>>,
) -> impl IntoElement {
    let measured = handle.clone();
    canvas(
        move |_, window, _| {
            let area = measured.bounds();
            let hidden = measured.max_offset().y;
            if hidden > px(0.)
                && let Some(saved) = &saved
            {
                saved.set(measured.offset().y.clamp(-hidden, px(0.)));
            }
            let (top, height) = thumb(area.size.height, hidden, measured.offset().y)?;
            let track = Bounds::new(
                gpui::point(area.right() - BAR, area.top()),
                gpui::size(BAR, area.size.height),
            );
            let hitbox = window.insert_hitbox(track, gpui::HitboxBehavior::BlockMouseExceptScroll);
            Some((hitbox, track, top, height))
        },
        move |_, bar, window, _| {
            let Some((hitbox, track, top, height)) = bar else {
                held.set(None);
                return;
            };
            let active = held.get().is_some() || hitbox.is_hovered(window);
            let width = px(if active { 8. } else { 5. });
            let place = gpui::point(track.right() - width - px(2.), track.top() + top);
            let shape = Bounds::new(place, gpui::size(width, height));
            let color = rgb(if active { 0x6b7280 } else { 0x3f4550 });
            window.paint_quad(gpui::fill(shape, color).corner_radii(width / 2.));

            let hidden = handle.max_offset().y;
            let travel = track.size.height - height;
            let go = move |handle: &ScrollHandle, top: Pixels| {
                let done = (top / travel).clamp(0., 1.);
                handle.set_offset(gpui::point(handle.offset().x, -hidden * done));
            };
            window.on_mouse_event({
                let (handle, held, hitbox) = (handle.clone(), held.clone(), hitbox.clone());
                move |event: &MouseDownEvent, phase, window, cx| {
                    let ours = phase.bubble() && event.button == MouseButton::Left;
                    if !ours || !hitbox.is_hovered(window) {
                        return;
                    }
                    let y = event.position.y - track.top();
                    // Kliknięcie obok uchwytu przenosi go pod kursor.
                    let inside = y >= top && y <= top + height;
                    let grip = if inside { y - top } else { height / 2. };
                    held.set(Some(grip));
                    go(&handle, y - grip);
                    cx.stop_propagation();
                    window.refresh();
                }
            });
            let mut hovered = hitbox.is_hovered(window);
            window.on_mouse_event({
                let held = held.clone();
                move |event: &MouseMoveEvent, phase, window, cx| {
                    if !phase.bubble() {
                        return;
                    }
                    if let Some(grip) = held.get() {
                        if event.pressed_button != Some(MouseButton::Left) {
                            held.set(None);
                        } else {
                            go(&handle, event.position.y - track.top() - grip);
                            cx.stop_propagation();
                        }
                        window.refresh();
                    } else if hitbox.is_hovered(window) != hovered {
                        hovered = !hovered;
                        window.refresh();
                    }
                }
            });
            window.on_mouse_event(move |_: &MouseUpEvent, _, window, _| {
                if held.take().is_some() {
                    window.refresh();
                }
            });
        },
    )
    .absolute()
    .size_0()
}

// Priorytet ma sąsiad z tego samego rzędu lub kolumny. Używamy krawędzi
// zamiast samych środków, żeby szeroki suwak nie przegrywał z odległą ikoną.
fn distance(from: Bounds<Pixels>, to: Bounds<Pixels>, key: &str) -> Option<f32> {
    let (a, b) = (from.center(), to.center());
    let (dx, dy) = ((b.x - a.x) / px(1.), (b.y - a.y) / px(1.));
    let w = (from.size.width + to.size.width) / px(2.);
    let h = (from.size.height + to.size.height) / px(2.);
    let (ahead, across, length, width) = match key {
        "up" => (-dy, dx.abs(), h, w),
        "down" => (dy, dx.abs(), h, w),
        "left" => (-dx, dy.abs(), w, h),
        "right" => (dx, dy.abs(), w, h),
        _ => return None,
    };
    if ahead < 1. || (ahead < length * 0.5 && across > width) {
        return None;
    }
    let gap = (ahead - length).max(0.);
    let sideways = (across - width).max(0.);
    Some(gap + 0.15 * ahead + 0.35 * across + 3. * sideways)
}

fn reveal(target: &Target, cx: &App) {
    let bounds = target.bounds;
    for scroll in cx
        .global::<Registry>()
        .scrolls
        .borrow()
        .iter()
        .filter_map(Weak::upgrade)
    {
        let clip = scroll.bounds();
        if clip != target.clip {
            continue;
        }
        let mut offset = scroll.offset();
        let top = bounds.top() - px(5.);
        let bottom = bounds.bottom() + px(5.);
        if top < clip.top() {
            offset.y += clip.top() - top;
        } else if bottom > clip.bottom() {
            offset.y -= bottom - clip.bottom();
        } else {
            return;
        }
        scroll.set_offset(offset);
        return;
    }
}

pub fn key(event: &KeyDownEvent, window: &mut Window, cx: &mut App) {
    let stroke = &event.keystroke;
    let key = stroke.key.as_str();
    let mods = stroke.modifiers;
    if mods.control
        || mods.alt
        || mods.platform
        || mods.function
        || !matches!(key, "tab" | "up" | "down" | "left" | "right")
    {
        return;
    }
    let registry = cx.global::<Registry>();
    let controls: Vec<(FocusHandle, Target)> = {
        prune(cx);
        registry
            .items
            .borrow()
            .values()
            .filter_map(|v| Some((v.focus.upgrade()?, v.clone())))
            .collect()
    };
    let current = controls.iter().find(|(f, _)| f.is_focused(window));
    if key == "tab" || current.is_none() {
        if mods.shift {
            window.focus_prev(cx);
        } else {
            window.focus_next(cx);
        }
    } else if let Some((_, start)) = current {
        let candidate = controls
            .iter()
            .filter_map(|(focus, target)| {
                let cost = distance(start.bounds, target.bounds, key)?;
                Some((cost, focus))
            })
            .min_by(|a, b| a.0.total_cmp(&b.0));
        if let Some((_, focus)) = candidate {
            window.focus(focus, cx);
        }
    }
    if let Some((_, target)) = controls.iter().find(|(f, _)| f.is_focused(window)) {
        reveal(target, cx);
    }
    cx.stop_propagation();
}

#[cfg(test)]
mod tests {
    use super::*;
    use gpui::{point, size};
    fn rect(x: f32, y: f32, w: f32) -> Bounds<Pixels> {
        Bounds::new(point(px(x), px(y)), size(px(w), px(32.)))
    }
    #[test]
    fn a_hundred_line_preview_is_keyboard_scrollable_and_releases_tab() {
        let line = px(16.);
        let hidden = line * 76usize;
        let key = |key, y| line_offset(key, y, hidden, line, 24);
        let mut y = key("down", px(0.)).unwrap();
        assert_eq!(y, -line);
        for _ in 0..4 {
            y = key("pagedown", y).unwrap();
        }
        assert_eq!(y, -hidden);
        assert_eq!(key("tab", y), None);
        assert_eq!(key("up", y), Some(y + line));
        assert_eq!(key("pageup", y), Some(y + line * 23usize));
        assert_eq!(key("home", y), Some(px(0.)));
        assert_eq!(key("end", px(0.)), Some(y));
    }

    #[test]
    fn page_positions_are_independent_bounded_and_reusable() {
        let mut positions = PagePositions::default();
        positions.slot("gpu".into()).set(px(-145.));
        assert_eq!(positions.slot("settings".into()).get(), px(0.));
        assert_eq!(positions.slot("gpu".into()).get(), px(-145.));
        for n in 0..64 {
            positions.slot(format!("mouse-{n}").into());
        }
        assert_eq!(positions.0.len(), 64);
        assert_eq!(positions.slot("gpu".into()).get(), px(0.));
    }

    #[test]
    fn only_a_wheel_event_at_the_boundary_moves_the_parent() {
        let step = |at, dy| wheel_offset(px(at), px(100.), px(dy));
        assert_eq!(step(0., -0.5), Some(px(-0.5)));
        assert_eq!(step(-85., -50.), Some(px(-100.)));
        assert_eq!(step(-100., -50.), None);
        assert_eq!(step(-100., 50.), Some(px(-50.)));
        assert_eq!(step(-5., 50.), Some(px(0.)));
        assert_eq!(step(0., 50.), None);
        assert_eq!(step(-50., 0.), None);
        assert_eq!(wheel_offset(px(0.), px(0.), px(-50.)), None);
    }

    #[test]
    fn thumb_shows_how_much_is_visible_and_reaches_both_ends() {
        let at = |offset: f32| thumb(px(400.), px(400.), px(offset)).unwrap();
        assert_eq!(at(0.), (px(0.), px(200.)));
        assert_eq!(at(-400.), (px(200.), px(200.)));
        assert_eq!(at(-900.).0, px(200.));
        assert_eq!(thumb(px(400.), px(90000.), px(0.)).unwrap().1, SHORTEST);
        assert!(thumb(px(400.), px(0.), px(0.)).is_none());
    }

    #[test]
    fn keeps_rows_and_finds_wide_controls() {
        let at = rect(100., 100., 80.);
        let right = rect(190., 100., 90.);
        let diagonal = rect(182., 145., 80.);
        let slider = rect(90., 145., 270.);
        assert!(distance(at, right, "right").unwrap() < distance(at, diagonal, "right").unwrap());
        assert!(distance(at, right, "left").is_none());
        assert!(distance(at, slider, "down").is_some());
        assert!(distance(at, at, "up").is_none());
        assert!(distance(at, slider, "right").is_none());
    }
}
