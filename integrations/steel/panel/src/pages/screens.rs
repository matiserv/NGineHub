//! Edytor ekranów OLED: strony układane z elementów, z podglądem na żywo.

use std::cell::RefCell;
use std::rc::Rc;
use std::time::{Duration, Instant};

use gpui::{
    AnyElement, Bounds, FontWeight, HitboxBehavior, InteractiveElement, IntoElement, KeyDownEvent,
    MouseButton, MouseDownEvent, MouseMoveEvent, MouseUpEvent, ParentElement, Pixels, Point,
    SharedString, StatefulInteractiveElement, Styled, Window, canvas, div, fill, point, px, rgb,
    size,
};
use ngine_oled::{Bitmap, Painter};
use steelngine_core::Panel as Place;
use steelngine_core::config::Config;
use steelngine_core::keyboards;
use steelngine_core::oled::{
    Align, Area, DateStyle, Display, Font, Item, KEYBOARD, Kind, Live, Page, STATION, Scene,
    Source, SpectrumStyle, Stir, Symbol, Tone, Transition, templates,
};

use crate::field::text_field;
use crate::panel::Panel;
use crate::widgets::*;

const UNDO_STEPS: usize = 60;
/// Zmiany bliższe sobie niż to cofają się razem.
const UNDO_PAUSE: Duration = Duration::from_millis(700);
/// Z tylu pikseli element przyciąga się do krawędzi i środka.
const SNAP: i16 = 2;

#[derive(Default)]
pub struct Editor {
    place: Place,
    page: usize,
    item: Option<usize>,
    gallery: bool,
    grab: Option<Grab>,
    guides: (Option<i16>, Option<i16>),
    undo: Vec<(Place, Display)>,
    touched: Option<Instant>,
    painters: RefCell<[Painter; 2]>,
    samples: RefCell<Painter>,
    /// Ruchome szablony w galerii.
    moving: RefCell<Painter>,
    now: Duration,
}

#[derive(Clone, Copy)]
enum Grab {
    /// Odległość chwytu od lewego górnego rogu elementu.
    Move(i16, i16),
    Resize,
}

impl Editor {
    pub fn new(place: Place) -> Self {
        Self {
            place,
            ..Self::default()
        }
    }

    /// Strona, którą urządzenie ma pokazywać podczas edycji.
    pub fn shown(&self) -> Option<(Place, usize)> {
        Some((self.place, self.page))
    }

    pub fn remember(&mut self, live: &Live, now: Duration) {
        self.now = now;
        for painter in self.painters.get_mut() {
            painter.remember(live, now);
        }
    }
}

fn area(place: Place) -> Area {
    match place {
        Place::Station => STATION,
        Place::Keyboard => KEYBOARD,
    }
}

fn of(config: &Config, place: Place) -> &Display {
    match place {
        Place::Station => &config.screens.station,
        Place::Keyboard => &config.screens.keyboard,
    }
}

fn of_mut(config: &mut Config, place: Place) -> &mut Display {
    match place {
        Place::Station => &mut config.screens.station,
        Place::Keyboard => &mut config.screens.keyboard,
    }
}

impl Panel {
    /// Zmienia układ ekranu i zapamiętuje poprzedni, żeby dało się go cofnąć.
    fn layout(&mut self, cx: &mut Cx, change: impl FnOnce(&mut Display)) {
        let place = self.editor.place;
        let paused = self
            .editor
            .touched
            .is_none_or(|at| at.elapsed() > UNDO_PAUSE);
        if paused {
            let before = of(&self.config, place).clone();
            self.editor.undo.push((place, before));
            if self.editor.undo.len() > UNDO_STEPS {
                self.editor.undo.remove(0);
            }
        }
        self.editor.touched = Some(Instant::now());
        self.edit(cx, |c| change(of_mut(c, place)));
        self.settle();
    }

    fn undo(&mut self, cx: &mut Cx) {
        if let Some((place, mut before)) = self.editor.undo.pop() {
            self.editor.place = place;
            self.editor.touched = None;
            // Cofnięcie edycji strony nie może przywrócić wycofanej zgody.
            before.sdk = of(&self.config, place).sdk;
            self.edit(cx, |c| *of_mut(c, place) = before);
            self.settle();
        }
    }

    /// Po zmianie układu wybrana strona i element mogły zniknąć.
    fn settle(&mut self) {
        let pages = &of(&self.config, self.editor.place).pages;
        let page = self.editor.page.min(pages.len().saturating_sub(1));
        let items = pages.get(page).map_or(0, |p| p.items.len());
        self.editor.item = self.editor.item.filter(|n| *n < items);
        self.editor.page = page;
        self.watch();
    }

    fn change_page(&mut self, cx: &mut Cx, change: impl FnOnce(&mut Page)) {
        let page = self.editor.page;
        self.layout(cx, |display| {
            if let Some(page) = display.pages.get_mut(page) {
                change(page);
            }
        });
    }

    fn change_item(&mut self, cx: &mut Cx, change: impl FnOnce(&mut Item)) {
        if let Some(n) = self.editor.item {
            self.change_page(cx, |page| {
                if let Some(item) = page.items.get_mut(n) {
                    change(item);
                }
            });
        }
    }

    fn open_page(&mut self, page: usize) {
        self.editor.page = page;
        self.editor.item = None;
        self.editor.gallery = false;
        self.settle();
    }

    fn current(&self) -> Option<&Page> {
        of(&self.config, self.editor.place)
            .pages
            .get(self.editor.page)
    }

    fn remove_item(&mut self, cx: &mut Cx) {
        if let Some(n) = self.editor.item.take() {
            self.change_page(cx, |page| drop(page.items.remove(n)));
        }
    }

    fn copy_item(&mut self, cx: &mut Cx) {
        let item = self
            .editor
            .item
            .and_then(|n| self.current()?.items.get(n).cloned());
        if let Some(mut item) = item {
            item.x += 4;
            item.y += 4;
            self.add_item(item, cx);
        }
    }

    fn add_item(&mut self, item: Item, cx: &mut Cx) {
        if self.current().is_none() {
            self.layout(cx, |display| {
                display.pages.push(Page {
                    name: ngine_core::t!("oled.page.first").into(),
                    items: Vec::new(),
                });
                display.on = true;
            });
        }
        self.change_page(cx, |page| page.items.push(item));
        self.editor.item = self.current().map(|page| page.items.len() - 1);
    }
}

/// Skróty klawiszowe edytora. `false`: to nie był jego klawisz.
pub fn key(panel: &mut Panel, event: &KeyDownEvent, cx: &mut Cx) -> bool {
    let key = &event.keystroke;
    let ctrl = key.modifiers.control;
    if ctrl && key.key == "z" {
        panel.undo(cx);
        return true;
    }
    if panel.editor.item.is_none() {
        return false;
    }
    let step = if key.modifiers.shift { 8 } else { 1 };
    let (dx, dy) = match key.key.as_str() {
        "left" => (-step, 0),
        "right" => (step, 0),
        "up" => (0, -step),
        "down" => (0, step),
        "delete" | "backspace" => {
            panel.remove_item(cx);
            return true;
        }
        "d" if ctrl => {
            panel.copy_item(cx);
            return true;
        }
        "escape" => {
            panel.editor.item = None;
            cx.notify();
            return true;
        }
        _ => return false,
    };
    let area = area(panel.editor.place);
    panel.change_item(cx, |item| place_item(item, item.x + dx, item.y + dy, area));
    true
}

/// Przesuwa element tak, żeby choć kawałek został na ekranie.
fn place_item(item: &mut Item, x: i16, y: i16, (w, h): Area) {
    const LEFT: i16 = 4;
    item.x = x.clamp(LEFT - item.w as i16, w as i16 - LEFT);
    item.y = y.clamp(LEFT - item.h as i16, h as i16 - LEFT);
}

/// Przyciąga początek elementu do krawędzi albo środka. Zwraca też linię
/// pomocniczą.
fn snapped(start: i16, length: u16, room: usize) -> (i16, Option<i16>) {
    let (length, room) = (length as i16, room as i16);
    let lines = [
        (0, 0),
        ((room - length) / 2, room / 2),
        (room - length, room),
    ];
    lines
        .into_iter()
        .find(|(at, _)| (start - at).abs() <= SNAP)
        .map_or((start, None), |(at, line)| (at, Some(line)))
}

pub fn page(panel: &Panel, cx: &mut Cx) -> AnyElement {
    let editor = &panel.editor;
    let place = editor.place;
    let display = of(&panel.config, place);
    let present = match place {
        Place::Station => panel.state.nova.is_some(),
        Place::Keyboard => panel.state.keyboard.is_some(),
    };
    let blank = |pid| keyboards::find(pid).is_some_and(|k| k.screen == keyboards::Screen::None);
    let blank = place == Place::Keyboard && panel.state.keyboard.is_some_and(blank);
    let note = if !present {
        ngine_core::t!("oled.editor.disconnected")
    } else if blank {
        ngine_core::t!("oled.editor.unsupported")
    } else if display.on {
        ngine_core::t!("oled.editor.live")
    } else {
        ngine_core::t!("oled.editor.inactive")
    };
    let on = display.on;
    let actions = row()
        .flex_none()
        .gap_4()
        .children(panel.device().is_none().then(|| {
            div().w(px(230.0)).child(choices(
                "screen-place",
                place,
                &[
                    (Place::Station, ngine_core::t!("oled.symbol.headset")),
                    (Place::Keyboard, ngine_core::t!("oled.editor.keyboard")),
                ],
                cx,
                |panel, place, _| {
                    panel.editor.place = place;
                    panel.open_page(0);
                },
            ))
        }))
        .child(
            row()
                .gap_2()
                .child(
                    div()
                        .text_color(rgb(TEXT_DIM))
                        .child(ngine_core::t!("oled.editor.control")),
                )
                .child(toggle("screen-on", on, cx, move |panel, cx| {
                    let ready = templates(area(place));
                    panel.layout(cx, |display| {
                        display.on = !on;
                        // Pusty ekran nikomu się nie przyda.
                        if display.pages.is_empty() {
                            let start = [
                                ngine_core::t!("oled.template.clock"),
                                "ChatMix",
                                ngine_core::t!("oled.template.music"),
                            ];
                            let chosen = ready.into_iter();
                            display.pages = chosen
                                .filter(|p| start.contains(&p.name.as_str()))
                                .collect();
                        }
                    });
                })),
        );
    column()
        .gap_4()
        .child(heading(ngine_core::t!("oled.editor.title"), note).child(actions))
        .child(
            div()
                .flex()
                .items_start()
                .gap_4()
                .child(
                    column()
                        .flex_1()
                        .min_w_0()
                        .gap_4()
                        .child(stage(panel, cx))
                        .child(strip(panel, cx))
                        .child(palette(panel, cx)),
                )
                .child(
                    column()
                        .flex_none()
                        .w(px(276.0))
                        .gap_4()
                        .child(inspector(panel, cx)),
                ),
        )
        .child(behaviour(panel, cx))
        .into_any_element()
}

/// Obudowa ekranu z podglądem, po którym przeciąga się elementy.
fn stage(panel: &Panel, cx: &mut Cx) -> impl IntoElement + use<> {
    let editor = &panel.editor;
    let area = area(editor.place);
    let scale = if panel.width >= 1230.0 { 5.0 } else { 4.0 };
    let bitmap = panel.current().map(|page| {
        let painter = &mut editor.painters.borrow_mut()[editor.place as usize];
        let mut bitmap = painter.page(area, page, &panel.live, editor.now);
        if of(&panel.config, editor.place).invert {
            bitmap.invert();
        }
        bitmap
    });
    let empty = bitmap.is_none().then(|| {
        column()
            .absolute()
            .size_full()
            .items_center()
            .justify_center()
            .gap_3()
            .child(
                div()
                    .text_color(rgb(TEXT_DIM))
                    .child(ngine_core::t!("oled.editor.empty")),
            )
            .child(primary(
                "stage-new",
                Icon::Plus,
                ngine_core::t!("oled.editor.template"),
                cx,
                |panel, _| {
                    panel.editor.gallery = true;
                },
            ))
    });
    let can_undo = !editor.undo.is_empty();
    let selected = editor.item.is_some();
    panel_box()
        .items_center()
        .gap_3()
        .bg(rgb(0x121316))
        .child(
            div()
                .relative()
                .p(px(10.0))
                .rounded_lg()
                .border_1()
                .border_color(rgb(LINE))
                .bg(rgb(0x000000))
                .child(
                    div()
                        .relative()
                        .w(px(area.0 as f32 * scale))
                        .h(px(area.1 as f32 * scale))
                        .child(screen(panel, bitmap, scale, cx))
                        .children(empty),
                ),
        )
        .child(
            row()
                .w_full()
                .justify_between()
                .child(hint(if selected {
                    ngine_core::t!("oled.editor.keys")
                } else {
                    ngine_core::t!("oled.editor.drag")
                }))
                .child(icon_button(
                    "undo",
                    Icon::Undo,
                    ngine_core::t!("oled.editor.undo"),
                    can_undo,
                    cx,
                    |p, cx| {
                        p.undo(cx);
                    },
                )),
        )
}

fn paint(bitmap: &Bitmap, origin: Point<Pixels>, scale: f32, window: &mut Window) {
    // Duży podgląd pokazuje osobne piksele, tak jak widać je na szkle.
    let gap = if scale >= 4.0 { 0.7 } else { 0.0 };
    for y in 0..bitmap.height() {
        let mut x = 0;
        while x < bitmap.width() {
            if !bitmap.get(x, y) {
                x += 1;
                continue;
            }
            let start = x;
            while x < bitmap.width() && bitmap.get(x, y) && (gap == 0.0 || x == start) {
                x += 1;
            }
            let corner = point(
                origin.x + px(start as f32 * scale),
                origin.y + px(y as f32 * scale),
            );
            let extent = size(px((x - start) as f32 * scale - gap), px(scale - gap));
            window.paint_quad(fill(Bounds::new(corner, extent), rgb(OLED)));
        }
    }
}

fn screen(panel: &Panel, bitmap: Option<Bitmap>, scale: f32, cx: &mut Cx) -> impl IntoElement {
    let editor = &panel.editor;
    let boxes: Vec<(i16, i16, u16, u16)> = panel.current().map_or(Vec::new(), |page| {
        page.items.iter().map(|i| (i.x, i.y, i.w, i.h)).collect()
    });
    let area = area(editor.place);
    let (selected, guides, grabbed) = (editor.item, editor.guides, editor.grab);
    let entity = cx.entity();
    let focus = panel.focus.clone();
    canvas(
        |bounds, window, _| window.insert_hitbox(bounds, HitboxBehavior::Normal),
        move |bounds, hitbox, window, _| {
            if let Some(bitmap) = &bitmap {
                paint(bitmap, bounds.origin, scale, window);
            }
            let on_screen = |x: f32, y: f32| {
                point(
                    bounds.origin.x + px(x * scale),
                    bounds.origin.y + px(y * scale),
                )
            };
            if let Some((x, y, w, h)) = selected.and_then(|n| boxes.get(n).copied()) {
                let (x, y, w, h) = (x as f32, y as f32, w as f32, h as f32);
                let mut edge = |x: f32, y: f32, w: f32, h: f32| {
                    let extent = size(px((w * scale).max(1.5)), px((h * scale).max(1.5)));
                    let line = Bounds::new(on_screen(x, y), extent);
                    window.paint_quad(fill(line, rgb(ACCENT)));
                };
                edge(x, y, w, 0.0);
                edge(x, y + h, w, 0.0);
                edge(x, y, 0.0, h);
                edge(x + w, y, 0.0, h);
                let corner = on_screen(x + w, y + h);
                let handle = Bounds::new(
                    point(corner.x - px(5.0), corner.y - px(5.0)),
                    size(px(10.0), px(10.0)),
                );
                window.paint_quad(fill(handle, rgb(ACCENT)).corner_radii(px(2.0)));
            }
            if matches!(grabbed, Some(Grab::Move(..))) {
                if let Some(x) = guides.0 {
                    let line =
                        Bounds::new(on_screen(x as f32, 0.0), size(px(1.0), bounds.size.height));
                    window.paint_quad(fill(line, faded(CHAT, 0.8)));
                }
                if let Some(y) = guides.1 {
                    let line =
                        Bounds::new(on_screen(0.0, y as f32), size(bounds.size.width, px(1.0)));
                    window.paint_quad(fill(line, faded(CHAT, 0.8)));
                }
            }

            let pixel = move |at: Point<Pixels>| {
                let x = (at.x - bounds.origin.x) / px(scale);
                let y = (at.y - bounds.origin.y) / px(scale);
                (x, y)
            };
            window.on_mouse_event({
                let (entity, boxes) = (entity.clone(), boxes.clone());
                move |event: &MouseDownEvent, phase, window, cx| {
                    let ours = event.button == MouseButton::Left && hitbox.is_hovered(window);
                    if !phase.bubble() || !ours {
                        return;
                    }
                    window.focus(&focus, cx);
                    let at = pixel(event.position);
                    entity.update(cx, |panel, cx| {
                        let editor = &mut panel.editor;
                        (editor.item, editor.grab) = grab(&boxes, editor.item, at, scale);
                        editor.guides = (None, None);
                        editor.touched = None;
                        panel.field = None;
                        cx.notify();
                    });
                }
            });
            let Some(grabbed) = grabbed else { return };
            window.on_mouse_event({
                let entity = entity.clone();
                move |event: &MouseMoveEvent, phase, _, cx| {
                    if !phase.bubble() || event.pressed_button != Some(MouseButton::Left) {
                        return;
                    }
                    let (x, y) = pixel(event.position);
                    entity.update(cx, |panel, cx| drag(panel, grabbed, (x, y), area, cx));
                }
            });
            window.on_mouse_event(move |_: &MouseUpEvent, phase, _, cx| {
                if phase.bubble() {
                    entity.update(cx, |panel, cx| {
                        panel.editor.grab = None;
                        cx.notify();
                    });
                }
            });
        },
    )
    .absolute()
    .size_full()
}

type ItemBox = (i16, i16, u16, u16);

/// Co złapało kliknięcie w punkcie `at` (w pikselach ekranu OLED).
fn grab(
    boxes: &[ItemBox],
    selected: Option<usize>,
    at: (f32, f32),
    scale: f32,
) -> (Option<usize>, Option<Grab>) {
    if let Some((x, y, w, h)) = selected.and_then(|n| boxes.get(n)) {
        let corner = (*x as f32 + *w as f32, *y as f32 + *h as f32);
        if (at.0 - corner.0).abs() * scale < 9.0 && (at.1 - corner.1).abs() * scale < 9.0 {
            return (selected, Some(Grab::Resize));
        }
    }
    // Najmniejszy z trafionych, żeby tło nie zasłaniało drobnych elementów.
    let hit = boxes
        .iter()
        .enumerate()
        .filter(|(_, (x, y, w, h))| {
            // Cienka linia ma szerszy uchwyt.
            let spare = |length: u16| if length < 4 { 2.0 } else { 0.0 };
            let inside = |at: f32, start: i16, length: u16| {
                let start = start as f32;
                at >= start - spare(length) && at < start + length as f32 + spare(length)
            };
            inside(at.0, *x, *w) && inside(at.1, *y, *h)
        })
        .min_by_key(|(n, (_, _, w, h))| (*w as u32 * *h as u32, std::cmp::Reverse(*n)));
    match hit {
        Some((n, (x, y, ..))) => {
            let offset = Grab::Move(at.0 as i16 - x, at.1 as i16 - y);
            (Some(n), Some(offset))
        }
        None => (None, None),
    }
}

fn drag(panel: &mut Panel, grab: Grab, (x, y): (f32, f32), area: Area, cx: &mut Cx) {
    let (x, y) = (x.round() as i16, y.round() as i16);
    let mut guides = (None, None);
    panel.change_item(cx, |item| match grab {
        Grab::Move(dx, dy) => {
            let (left, vertical) = snapped(x - dx, item.w, area.0);
            let (top, horizontal) = snapped(y - dy, item.h, area.1);
            guides = (vertical, horizontal);
            place_item(item, left, top, area);
        }
        Grab::Resize => {
            item.w = (x - item.x).clamp(1, area.0 as i16) as u16;
            item.h = (y - item.y).clamp(1, area.1 as i16) as u16;
        }
    });
    panel.editor.guides = guides;
    cx.notify();
}

/// Miniatura strony.
fn thumbnail(bitmap: Bitmap) -> impl IntoElement {
    let extent = (bitmap.width() as f32, bitmap.height() as f32);
    canvas(
        |_, _, _| (),
        move |bounds, _, window, _| paint(&bitmap, bounds.origin, 1.0, window),
    )
    .w(px(extent.0))
    .h(px(extent.1))
}

fn frame(bitmap: Bitmap, name: SharedString, selected: bool) -> gpui::Div {
    column()
        .gap_1p5()
        .child(
            div()
                .p(px(5.0))
                .rounded_md()
                .border_1()
                .border_color(rgb(if selected { ACCENT } else { LINE }))
                .bg(rgb(0x000000))
                .child(thumbnail(bitmap)),
        )
        .child(
            div()
                .w(px(138.0))
                .text_xs()
                .text_center()
                .truncate()
                .text_color(rgb(if selected { TEXT } else { TEXT_DIM }))
                .child(name),
        )
}

/// Strony ekranu po kolei i galeria szablonów.
fn strip(panel: &Panel, cx: &mut Cx) -> impl IntoElement + use<> {
    let editor = &panel.editor;
    let area = area(editor.place);
    let display = of(&panel.config, editor.place);
    let (count, now) = (display.pages.len(), editor.page);
    let pages: Vec<_> = display
        .pages
        .iter()
        .enumerate()
        .map(|(n, page)| {
            let painter = &mut editor.painters.borrow_mut()[editor.place as usize];
            let bitmap = painter.page(area, page, &panel.live, editor.now);
            frame(
                bitmap,
                page.name.clone().into(),
                n == now && !editor.gallery,
            )
            .id(("page", n))
            .cursor_pointer()
            .on_click(cx.listener(move |panel, _, _, cx| {
                panel.open_page(n);
                cx.notify();
            }))
        })
        .collect();
    let has = count > 0;
    let actions = row()
        .gap_1()
        .child(icon_button(
            "page-left",
            Icon::Left,
            ngine_core::t!("oled.page.left"),
            has && now > 0,
            cx,
            {
                move |panel, cx| {
                    panel.layout(cx, |display| display.pages.swap(now, now - 1));
                    panel.open_page(now - 1);
                }
            },
        ))
        .child(icon_button(
            "page-right",
            Icon::Right,
            ngine_core::t!("oled.page.right"),
            now + 1 < count,
            cx,
            move |panel, cx| {
                panel.layout(cx, |display| display.pages.swap(now, now + 1));
                panel.open_page(now + 1);
            },
        ))
        .child(icon_button(
            "page-copy",
            Icon::Copy,
            ngine_core::t!("oled.page.copy"),
            has,
            cx,
            move |panel, cx| {
                panel.layout(cx, |display| {
                    let mut copy = display.pages[now].clone();
                    copy.name += ngine_core::t!("oled.page.copy_suffix");
                    display.pages.insert(now + 1, copy);
                });
                panel.open_page(now + 1);
            },
        ))
        .child(icon_button(
            "page-delete",
            Icon::Trash,
            ngine_core::t!("oled.page.delete"),
            has,
            cx,
            move |panel, cx| {
                panel.layout(cx, |display| drop(display.pages.remove(now)));
                panel.open_page(now);
            },
        ))
        .child(button_with(
            "page-new",
            Icon::Plus,
            ngine_core::t!("oled.page.add"),
            true,
            cx,
            |panel, _| {
                panel.editor.gallery = !panel.editor.gallery;
            },
        ));
    let gallery = editor.gallery.then(|| gallery(panel, area, cx));
    card_with(ngine_core::t!("oled.page.title"), actions)
        .children(gallery)
        .children(has.then(|| div().flex().flex_wrap().gap_3().children(pages)))
}

fn gallery(panel: &Panel, area: Area, cx: &mut Cx) -> impl IntoElement + use<> {
    let blank = Page {
        name: ngine_core::t!("oled.page.blank").into(),
        items: Vec::new(),
    };
    let live = Live::example();
    let tiles: Vec<_> = templates(area)
        .into_iter()
        .chain([blank])
        .enumerate()
        .map(|(n, page)| {
            let mut painter = panel.editor.samples.borrow_mut();
            // Wykresy w galerii potrzebują przykładowej historii.
            if n == 0 && !painter.has_history() {
                for step in 0..130u64 {
                    let mut live = Live::example();
                    let turn = step as f32;
                    live.stats.cpu = 0.5 + 0.35 * (turn * 0.21).sin();
                    live.stats.download = 10f32.powf(5.6 + (turn * 0.13).sin() * 1.6);
                    painter.remember(&live, Duration::from_millis(step * 500));
                }
            }
            let bitmap = if page.uses(|item| matches!(item.kind, Kind::Motion(_))) {
                let mut moving = panel.editor.moving.borrow_mut();
                moving.page(area, &page, &live, panel.editor.now)
            } else {
                painter.page(area, &page, &live, Duration::from_secs(65))
            };
            frame(bitmap, page.name.clone().into(), false)
                .id(("template", n))
                .cursor_pointer()
                .rounded_md()
                .hover(|style| style.bg(rgb(RAISED)))
                .on_click(cx.listener(move |panel, _, _, cx| {
                    let page = page.clone();
                    panel.layout(cx, |display| {
                        display.pages.push(page);
                        display.on = true;
                    });
                    let last = of(&panel.config, panel.editor.place).pages.len() - 1;
                    panel.open_page(last);
                    cx.notify();
                }))
        })
        .collect();
    column()
        .gap_3()
        .p_3()
        .rounded_lg()
        .bg(rgb(BACKGROUND))
        .child(hint(ngine_core::t!("oled.page.hint")))
        .child(div().flex().flex_wrap().gap_2().children(tiles))
}

fn describe(kind: &Kind) -> (&'static str, Icon) {
    match kind {
        Kind::Time { .. } => (ngine_core::t!("oled.item.time"), Icon::Clock),
        Kind::Analog { .. } => (ngine_core::t!("oled.item.analog"), Icon::Analog),
        Kind::Binary => (ngine_core::t!("oled.template.binary"), Icon::Binary),
        Kind::Motion(_) => (ngine_core::t!("oled.item.motion"), Icon::Motion),
        Kind::Date(_) => (ngine_core::t!("oled.item.date"), Icon::Calendar),
        Kind::Text(_) => (ngine_core::t!("oled.template.text"), Icon::Text),
        Kind::Title => (ngine_core::t!("oled.track.title"), Icon::Note),
        Kind::Artist => (ngine_core::t!("oled.track.artist"), Icon::Person),
        Kind::TrackBar => (ngine_core::t!("oled.item.track_progress"), Icon::Bar),
        Kind::TrackTime => (ngine_core::t!("oled.item.track_time"), Icon::Timer),
        Kind::Value { .. } => (ngine_core::t!("oled.item.value"), Icon::Number),
        Kind::Bar(_) => (ngine_core::t!("oled.item.bar"), Icon::Bar),
        Kind::Ring(_) => (ngine_core::t!("oled.item.ring"), Icon::Ring),
        Kind::Graph(_) => (ngine_core::t!("oled.item.graph"), Icon::Graph),
        Kind::Battery => (ngine_core::t!("oled.item.battery"), Icon::Battery),
        Kind::Spectrum(_) => (ngine_core::t!("oled.item.spectrum"), Icon::Bars),
        Kind::Image { .. } => (ngine_core::t!("oled.item.image"), Icon::Image),
        Kind::Symbol(_) => (ngine_core::t!("oled.item.symbol"), Icon::Heart),
        Kind::Frame => (ngine_core::t!("oled.item.frame"), Icon::Frame),
        Kind::Line => (ngine_core::t!("oled.spectrum.line"), Icon::Line),
    }
}

/// Nowe elementy: rodzaj, rozmiar pola i wysokość pisma.
fn elements((_, height): Area) -> Vec<Item> {
    let tall = height as u16;
    let side = tall.min(40);
    let time = Kind::Time {
        seconds: false,
        twelve: false,
    };
    let value = Kind::Value {
        source: Source::Cpu,
        label: true,
    };
    let image = Kind::Image {
        path: Default::default(),
        tone: Tone::Dither,
    };
    let list = [
        (time, 64, 22, 22),
        (Kind::Date(DateStyle::Long), 100, 12, 10),
        (Kind::Analog { seconds: true }, side, side, 10),
        (Kind::Binary, 80, tall.min(40), 10),
        (
            Kind::Text(ngine_core::t!("oled.template.text").into()),
            80,
            18,
            16,
        ),
        (Kind::Title, 128, 14, 13),
        (Kind::Artist, 128, 11, 10),
        (Kind::TrackBar, 100, 8, 10),
        (Kind::TrackTime, 80, 11, 10),
        (value, 64, 11, 10),
        (Kind::Bar(Source::Cpu), 64, 10, 10),
        (Kind::Ring(Source::Cpu), side, side, 10),
        (Kind::Graph(Source::Cpu), 84, 24, 10),
        (Kind::Spectrum(SpectrumStyle::Peaks), 128, 26, 10),
        (Kind::Motion(Scene::Cat), 64, 40, 10),
        (Kind::Battery, 30, 12, 10),
        (image, side, side, 10),
        (Kind::Symbol(Symbol::Headphones), 16, 16, 10),
        (Kind::Frame, 128, tall, 10),
        (Kind::Line, 128, 1, 10),
    ];
    list.into_iter()
        .map(|(kind, w, h, letters)| Item {
            font: if letters > 13 {
                Font::Bahnschrift
            } else {
                Font::Pixel
            },
            align: Align::Center,
            x: (128 - w as i16) / 2,
            y: (tall as i16 - h as i16) / 2,
            size: letters,
            w,
            h,
            kind,
            ..Default::default()
        })
        .collect()
}

fn palette(panel: &Panel, cx: &mut Cx) -> impl IntoElement + use<> {
    let tiles: Vec<_> = elements(area(panel.editor.place))
        .into_iter()
        .enumerate()
        .map(|(n, item)| {
            let (name, symbol) = describe(&item.kind);
            row()
                .id(("element", n))
                .gap_2()
                .h(px(34.0))
                .px_3()
                .rounded_md()
                .bg(rgb(RAISED))
                .cursor_pointer()
                .hover(|style| style.bg(rgb(TRACK)))
                .on_click(cx.listener(move |panel, _, window, cx| {
                    window.focus(&panel.focus, cx);
                    panel.add_item(item.clone(), cx);
                }))
                .child(icon(symbol, 16.0, ACCENT))
                .child(name)
        })
        .collect();
    card(ngine_core::t!("oled.item.add")).child(div().flex().flex_wrap().gap_2().children(tiles))
}

fn inspector(panel: &Panel, cx: &mut Cx) -> AnyElement {
    let editor = &panel.editor;
    let Some(page) = panel.current() else {
        return card(ngine_core::t!("oled.page.details"))
            .child(hint(ngine_core::t!("oled.page.create")))
            .into_any_element();
    };
    let Some((n, item)) = editor.item.and_then(|n| Some((n, page.items.get(n)?))) else {
        return page_card(page, panel, cx).into_any_element();
    };
    let (name, symbol) = describe(&item.kind);
    let (w, h) = area(editor.place);
    let number = |id: &str, label, value: i32, range, set: fn(&mut Item, i32), cx: &mut Cx| {
        stepper(id, label, value, range, cx, move |panel, v, cx| {
            panel.change_item(cx, |item| set(item, v));
        })
    };
    let last = n + 1 == page.items.len();
    let place = column()
        .gap_2()
        .child(number(
            "item-x",
            ngine_core::t!("oled.item.x"),
            item.x as i32,
            (-120, w as i32),
            |i, v| i.x = v as i16,
            cx,
        ))
        .child(number(
            "item-y",
            ngine_core::t!("oled.item.y"),
            item.y as i32,
            (-60, h as i32),
            |i, v| i.y = v as i16,
            cx,
        ))
        .child(number(
            "item-w",
            ngine_core::t!("oled.item.width"),
            item.w as i32,
            (1, w as i32),
            |i, v| i.w = v as u16,
            cx,
        ))
        .child(number(
            "item-h",
            ngine_core::t!("oled.item.height"),
            item.h as i32,
            (1, h as i32),
            |i, v| i.h = v as u16,
            cx,
        ));
    let head = row()
        .justify_between()
        .child(
            row()
                .gap_2()
                .min_w_0()
                .child(icon(symbol, 18.0, ACCENT))
                .child(
                    div()
                        .font_weight(FontWeight::SEMIBOLD)
                        .truncate()
                        .child(name),
                ),
        )
        .child(
            row()
                .child(icon_button(
                    "item-front",
                    Icon::Front,
                    ngine_core::t!("oled.item.front"),
                    !last,
                    cx,
                    move |p, cx| {
                        p.change_page(cx, |page| {
                            let item = page.items.remove(n);
                            page.items.push(item);
                        });
                        p.editor.item = p.current().map(|page| page.items.len() - 1);
                    },
                ))
                .child(icon_button(
                    "item-copy",
                    Icon::Copy,
                    ngine_core::t!("oled.item.copy"),
                    true,
                    cx,
                    |p, cx| {
                        p.copy_item(cx);
                    },
                ))
                .child(icon_button(
                    "item-delete",
                    Icon::Trash,
                    ngine_core::t!("oled.item.delete"),
                    true,
                    cx,
                    |p, cx| {
                        p.remove_item(cx);
                    },
                )),
        );
    panel_box()
        .child(head)
        .children(options(item, panel, cx))
        .children(item.kind.is_text().then(|| letters(item, panel, cx)))
        .child(select(
            "item-stir",
            ngine_core::t!("oled.item.stir"),
            named(&Stir::ALL, item.stir),
            Stir::ALL
                .map(|(_, name)| ngine_core::i18n::label(name).into())
                .to_vec(),
            panel,
            cx,
            |panel, n, cx| panel.change_item(cx, |item| item.stir = Stir::ALL[n].0),
        ))
        .child(switch(
            "item-invert",
            ngine_core::t!("oled.item.invert"),
            "",
            item.invert,
            cx,
            |panel, cx| panel.change_item(cx, |item| item.invert = !item.invert),
        ))
        .child(divider())
        .child(place)
        .into_any_element()
}

fn page_card(page: &Page, panel: &Panel, cx: &mut Cx) -> impl IntoElement + use<> {
    let items: Vec<_> = page
        .items
        .iter()
        .enumerate()
        .rev()
        .map(|(n, item)| {
            let (name, symbol) = describe(&item.kind);
            row()
                .id(("layer", n))
                .gap_2()
                .h(px(28.0))
                .px_2()
                .rounded_md()
                .cursor_pointer()
                .hover(|style| style.bg(rgb(RAISED)))
                .on_click(cx.listener(move |panel, _, window, cx| {
                    window.focus(&panel.focus, cx);
                    panel.editor.item = Some(n);
                    cx.notify();
                }))
                .child(icon(symbol, 15.0, TEXT_DIM))
                .child(name)
        })
        .collect();
    let empty = items.is_empty();
    card(ngine_core::t!("oled.page.details"))
        .child(labeled(
            ngine_core::t!("oled.page.name"),
            text_field(
                "page-name",
                &page.name,
                ngine_core::t!("oled.page.untitled"),
                panel,
                cx,
                |panel, name, cx| {
                    panel.change_page(cx, |page| page.name = name);
                },
            ),
        ))
        .child(labeled(
            ngine_core::t!("oled.page.layers"),
            column().children(items),
        ))
        .children(empty.then(|| hint(ngine_core::t!("oled.page.empty"))))
}

/// Nazwa wybranej możliwości z listy.
fn named<T: PartialEq>(list: &[(T, &'static str)], current: T) -> &'static str {
    list.iter()
        .find(|(value, _)| *value == current)
        .map_or("", |(_, name)| ngine_core::i18n::label(name))
}

const FONTS: [(Font, &str); 6] = [
    (Font::Pixel, "Pikselowe"),
    (Font::PixelBold, "Pikselowe grube"),
    (Font::Bahnschrift, "Bahnschrift"),
    (Font::Segoe, "Segoe UI"),
    (Font::Consolas, "Consolas"),
    (Font::Impact, "Impact"),
];

fn letters(item: &Item, panel: &Panel, cx: &mut Cx) -> impl IntoElement + use<> {
    let name = |font: Font| FONTS.iter().find(|(f, _)| *f == font).map_or("", |f| f.1);
    column()
        .gap_3()
        .child(select(
            "item-font",
            ngine_core::t!("oled.font.family"),
            name(item.font),
            FONTS
                .map(|(_, name)| ngine_core::i18n::label(name).into())
                .to_vec(),
            panel,
            cx,
            |panel, n, cx| panel.change_item(cx, |item| item.font = FONTS[n].0),
        ))
        .child(stepper(
            "item-size",
            ngine_core::t!("oled.font.size"),
            item.size as i32,
            (6, 64),
            cx,
            |panel, v, cx| {
                panel.change_item(cx, |item| {
                    item.size = v as u8;
                    // Pole rośnie razem z pismem, żeby go nie ucinało.
                    item.h = item.h.max(v as u16);
                });
            },
        ))
        .child(choices(
            "item-align",
            item.align,
            &[
                (Align::Left, ngine_core::t!("oled.align.left")),
                (Align::Center, ngine_core::t!("oled.align.center")),
                (Align::Right, ngine_core::t!("oled.align.right")),
            ],
            cx,
            |panel, align, cx| panel.change_item(cx, |item| item.align = align),
        ))
}

/// Zmiana rodzaju elementu bez ruszania reszty.
fn set_kind(panel: &mut Panel, kind: Kind, cx: &mut Cx) {
    panel.change_item(cx, |item| item.kind = kind);
}

fn source_select(
    source: Source,
    panel: &Panel,
    cx: &mut Cx,
    make: impl Fn(Source) -> Kind + 'static,
) -> AnyElement {
    let names = Source::ALL.map(|s| s.name().into()).to_vec();
    let note = (source == Source::Mic).then(|| hint(ngine_core::t!("oled.item.mic_hint")));
    column()
        .gap_2()
        .child(select(
            "item-source",
            ngine_core::t!("oled.item.source"),
            source.name(),
            names,
            panel,
            cx,
            move |panel, n, cx| set_kind(panel, make(Source::ALL[n]), cx),
        ))
        .children(note)
        .into_any_element()
}

fn options(item: &Item, panel: &Panel, cx: &mut Cx) -> Vec<AnyElement> {
    match item.kind.clone() {
        Kind::Time { seconds, twelve } => vec![
            switch(
                "time-seconds",
                ngine_core::t!("oled.time.seconds"),
                "",
                seconds,
                cx,
                move |panel, cx| {
                    let kind = Kind::Time {
                        seconds: !seconds,
                        twelve,
                    };
                    set_kind(panel, kind, cx);
                },
            ),
            switch(
                "time-twelve",
                ngine_core::t!("oled.time.twelve"),
                "",
                twelve,
                cx,
                move |panel, cx| {
                    let kind = Kind::Time {
                        seconds,
                        twelve: !twelve,
                    };
                    set_kind(panel, kind, cx);
                },
            ),
        ],
        Kind::Analog { seconds } => {
            vec![switch(
                "analog-seconds",
                ngine_core::t!("oled.time.hand"),
                "",
                seconds,
                cx,
                move |panel, cx| {
                    set_kind(panel, Kind::Analog { seconds: !seconds }, cx);
                },
            )]
        }
        Kind::Date(style) => vec![choices(
            "date-style",
            style,
            &[
                (DateStyle::Long, ngine_core::t!("oled.time.long")),
                (DateStyle::Short, "25.12"),
                (DateStyle::Weekday, ngine_core::t!("oled.time.weekday")),
            ],
            cx,
            |panel, style, cx| set_kind(panel, Kind::Date(style), cx),
        )],
        Kind::Text(text) => vec![
            labeled(
                ngine_core::t!("oled.text.content"),
                text_field(
                    "item-text",
                    &text,
                    ngine_core::t!("oled.text.prompt"),
                    panel,
                    cx,
                    |panel, text, cx| {
                        set_kind(panel, Kind::Text(text), cx);
                    },
                ),
            )
            .into_any_element(),
        ],
        Kind::Value { source, label } => vec![
            source_select(source, panel, cx, move |source| Kind::Value {
                source,
                label,
            }),
            switch(
                "value-label",
                ngine_core::t!("oled.item.label"),
                "",
                label,
                cx,
                move |panel, cx| {
                    let kind = Kind::Value {
                        source,
                        label: !label,
                    };
                    set_kind(panel, kind, cx);
                },
            ),
        ],
        Kind::Bar(source) => vec![source_select(source, panel, cx, Kind::Bar)],
        Kind::Ring(source) => vec![source_select(source, panel, cx, Kind::Ring)],
        Kind::Graph(source) => vec![source_select(source, panel, cx, Kind::Graph)],
        Kind::Spectrum(style) => vec![tiles(
            "spectrum-style",
            style,
            &SpectrumStyle::ALL,
            cx,
            |panel, style, cx| set_kind(panel, Kind::Spectrum(style), cx),
        )],
        Kind::Motion(scene) => {
            let picker = tiles("scene", scene, &Scene::ALL, cx, |panel, scene, cx| {
                set_kind(panel, Kind::Motion(scene), cx);
            });
            let note = (scene == Scene::Cat).then(|| hint(ngine_core::t!("oled.scene.cat_hint")));
            [picker]
                .into_iter()
                .chain(note.map(IntoElement::into_any_element))
                .collect()
        }
        Kind::Symbol(symbol) => vec![tiles(
            "symbol",
            symbol,
            &Symbol::ALL,
            cx,
            |panel, symbol, cx| set_kind(panel, Kind::Symbol(symbol), cx),
        )],
        Kind::Image { path, tone } => image_options(path, tone, cx),
        _ => Vec::new(),
    }
}

fn image_options(path: std::path::PathBuf, tone: Tone, cx: &mut Cx) -> Vec<AnyElement> {
    let name = path
        .file_name()
        .map(|name| name.to_string_lossy().into_owned());
    let kept = Rc::new(path);
    vec![
        column()
            .gap_2()
            .child(button_with(
                "image-pick",
                Icon::Folder,
                ngine_core::t!("oled.image.browse"),
                true,
                cx,
                {
                    move |panel, cx| {
                        let (place, page) = (panel.editor.place, panel.editor.page);
                        let Some(n) = panel.editor.item else { return };
                        panel.choose_path(false, cx, move |c, path| {
                            let pages = &mut of_mut(c, place).pages;
                            let item = pages.get_mut(page).and_then(|p| p.items.get_mut(n));
                            if let Some(item) = item
                                && let Kind::Image { path: old, .. } = &mut item.kind
                            {
                                *old = path;
                            }
                        });
                    }
                },
            ))
            .child(hint(name.unwrap_or_else(|| {
                ngine_core::t!("oled.image.formats").into()
            })))
            .into_any_element(),
        choices(
            "image-tone",
            tone,
            &[
                (Tone::Dither, ngine_core::t!("oled.image.dither")),
                (Tone::Sharp, ngine_core::t!("oled.image.sharp")),
                (Tone::Edges, ngine_core::t!("oled.image.edges")),
            ],
            cx,
            move |panel, tone, cx| {
                let path = kept.as_ref().clone();
                set_kind(panel, Kind::Image { path, tone }, cx);
            },
        ),
    ]
}

fn behaviour(panel: &Panel, cx: &mut Cx) -> impl IntoElement + use<> {
    let display = of(&panel.config, panel.editor.place);
    let flag = |id: &'static str,
                label: &'static str,
                note: &'static str,
                on: bool,
                field: fn(&mut Display) -> &mut bool,
                cx: &mut Cx| {
        switch(id, label, note, on, cx, move |panel, cx| {
            let place = panel.editor.place;
            panel.edit(cx, |c| {
                let on = field(of_mut(c, place));
                *on = !*on;
            });
        })
    };
    let sleep = match display.sleep {
        0 => ngine_core::t!("oled.saver.never").to_string(),
        1 => ngine_core::t!("oled.saver.minute").into(),
        n => ngine_core::t!("oled.saver.minutes"),
    };
    let many = display.pages.len() > 1;
    let dark = ngine_core::i18n::label("Ekran gaśnie");
    let savers = [dark]
        .into_iter()
        .chain(Scene::ALL.map(|(_, name)| ngine_core::i18n::label(name)));
    let saver = select(
        "saver",
        ngine_core::t!("oled.saver.idle"),
        display
            .saver
            .map_or(dark, |scene| named(&Scene::ALL, scene)),
        savers.map(Into::into).collect(),
        panel,
        cx,
        |panel, n, cx| {
            let place = panel.editor.place;
            let saver = n.checked_sub(1).map(|n| Scene::ALL[n].0);
            panel.edit(cx, |c| of_mut(c, place).saver = saver);
        },
    );
    let transition = select(
        "transition",
        ngine_core::t!("oled.saver.transition"),
        named(&Transition::ALL, display.transition),
        Transition::ALL
            .map(|(_, name)| ngine_core::i18n::label(name).into())
            .to_vec(),
        panel,
        cx,
        |panel, n, cx| {
            let place = panel.editor.place;
            panel.edit(cx, |c| of_mut(c, place).transition = Transition::ALL[n].0);
        },
    );
    div()
        .flex()
        .items_start()
        .gap_4()
        .child(
            card(ngine_core::t!("oled.saver.title"))
                .flex_1()
                .min_w_0()
                .child(slider(
                    "rotate",
                    ngine_core::t!("oled.saver.rotate"),
                    (display.rotate as f32 - 2.0) / 58.0,
                    if many {
                        format!("{} s", display.rotate)
                    } else {
                        ngine_core::t!("oled.saver.single").into()
                    },
                    ACCENT,
                    panel,
                    cx,
                    |panel, v, cx| {
                        let place = panel.editor.place;
                        panel.edit(cx, |c| {
                            of_mut(c, place).rotate = (2.0 + v * 58.0).round() as u16
                        });
                    },
                ))
                .child(transition)
                .child(slider(
                    "sleep",
                    ngine_core::t!("oled.saver.delay"),
                    display.sleep as f32 / 60.0,
                    sleep,
                    ACCENT,
                    panel,
                    cx,
                    |panel, v, cx| {
                        let place = panel.editor.place;
                        panel.edit(cx, |c| of_mut(c, place).sleep = (v * 60.0).round() as u16);
                    },
                ))
                .children((display.sleep > 0).then_some(saver))
                .child(flag(
                    "shift",
                    ngine_core::t!("oled.saver.protect"),
                    ngine_core::t!("oled.saver.protect_hint"),
                    display.shift,
                    |d| &mut d.shift,
                    cx,
                ))
                .child(flag(
                    "invert",
                    ngine_core::t!("oled.saver.invert"),
                    ngine_core::t!("oled.saver.invert_hint"),
                    display.invert,
                    |d| &mut d.invert,
                    cx,
                )),
        )
        .child(
            card(ngine_core::t!("oled.overlay.title"))
                .flex_1()
                .min_w_0()
                .child(flag(
                    "oled-sdk",
                    ngine_core::t!("oled.sdk"),
                    ngine_core::t!("oled.sdk_hint"),
                    display.sdk,
                    |d| &mut d.sdk,
                    cx,
                ))
                .child(flag(
                    "show-dial",
                    ngine_core::t!("oled.overlay.dial"),
                    ngine_core::t!("oled.overlay.dial_hint"),
                    display.show_dial,
                    |d| &mut d.show_dial,
                    cx,
                ))
                .child(flag(
                    "show-track",
                    ngine_core::t!("oled.overlay.track"),
                    ngine_core::t!("oled.overlay.track_hint"),
                    display.show_track,
                    |d| &mut d.show_track,
                    cx,
                ))
                .child(flag(
                    "show-battery",
                    ngine_core::t!("oled.overlay.battery"),
                    ngine_core::t!("oled.overlay.battery_hint"),
                    display.show_battery,
                    |d| &mut d.show_battery,
                    cx,
                ))
                .child(flag(
                    "show-mute",
                    ngine_core::t!("oled.overlay.mute"),
                    ngine_core::t!("oled.overlay.mute_hint"),
                    display.show_mute,
                    |d| &mut d.show_mute,
                    cx,
                )),
        )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn small_items_win_over_the_background() {
        let boxes = [(0, 0, 128, 64), (10, 10, 20, 10), (0, 40, 128, 1)];
        let hit = |at| grab(&boxes, None, at, 5.0).0;
        assert_eq!(hit((15.0, 15.0)), Some(1));
        assert_eq!(hit((60.0, 60.0)), Some(0));
        assert_eq!(hit((60.0, 41.5)), Some(2));
        assert_eq!(hit((200.0, 10.0)), None);
        let resize = grab(&boxes, Some(1), (30.5, 20.5), 5.0);
        assert!(matches!(resize, (Some(1), Some(Grab::Resize))));
    }

    #[test]
    fn items_snap_to_edges_and_center_and_stay_reachable() {
        assert_eq!(snapped(1, 20, 128), (0, Some(0)));
        assert_eq!(snapped(53, 20, 128), (54, Some(64)));
        assert_eq!(snapped(109, 20, 128), (108, Some(128)));
        assert_eq!(snapped(30, 20, 128), (30, None));
        let mut item = elements(STATION).remove(0);
        place_item(&mut item, -500, 500, STATION);
        assert_eq!((item.x + item.w as i16, item.y), (4, 60));
    }

    #[test]
    fn new_elements_fit_both_screens() {
        for area in [STATION, KEYBOARD] {
            for item in elements(area) {
                assert!(item.x >= 0 && item.y >= 0, "{item:?}");
                assert!(item.x as usize + item.w as usize <= area.0, "{item:?}");
                assert!(item.y as usize + item.h as usize <= area.1, "{item:?}");
            }
        }
    }
}
