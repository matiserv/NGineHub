//! Nawigacja klawiaturą według rzeczywistych prostokątów GPUI.
//! Słabe referencje pozwalają usunąć kontrolki zamkniętego panelu.
use gpui::{
    App, Bounds, Context, Div, ElementId, EntityId, FocusHandle, KeyDownEvent, Pixels,
    ScrollHandle, SharedString, Stateful, WeakFocusHandle, Window, canvas, prelude::*, px, rgb,
};
use std::cell::RefCell;
use std::collections::HashMap;
use std::rc::{Rc, Weak};

#[derive(Default)]
struct Registry {
    items: RefCell<HashMap<(EntityId, ElementId), Target>>,
    scrolls: RefCell<Vec<Weak<ScrollHandle>>>,
}
impl gpui::Global for Registry {}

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
}

pub(crate) fn scroll(id: impl Into<SharedString>, view: Stateful<Div>) -> ScrollArea {
    ScrollArea {
        id: id.into(),
        view,
    }
}

impl RenderOnce for ScrollArea {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let handle = window.use_keyed_state(self.id, cx, |_, cx| {
            let scroll = Rc::new(ScrollHandle::new());
            if let Some(registry) = cx.try_global::<Registry>() {
                let mut scrolls = registry.scrolls.borrow_mut();
                scrolls.retain(|v| v.strong_count() > 0);
                scrolls.push(Rc::downgrade(&scroll));
            }
            scroll
        });
        self.view.track_scroll(handle.read(cx)).overflow_y_scroll()
    }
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
