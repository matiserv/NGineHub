//! Edytor wspólny dla okna huba i programów samodzielnych.
//! Ekran pokazuje tylko symulację. Zmiany trafiają do silników po zapisaniu.
use std::time::Instant;

use gpui::{
    App, Context, Entity, FocusHandle, IntoElement, KeyDownEvent, MouseButton, MouseDownEvent,
    MouseMoveEvent, MouseUpEvent, Pixels, Point, Render, Window, div, prelude::*, px, rgb,
};
use ngine_core::{
    config::Rgb,
    desk,
    layout::{Element as Part, HEIGHT, Layout, Placement, Slot, WIDTH},
    moment::Spark,
    t,
};

use crate::{Navigation, device_art::device, spatial::Spatial, widgets::*};

/// Rozstaw środków sąsiednich klawiszy w standardowej klawiaturze.
const KEY_CM: f32 = 1.905;

pub(crate) fn centimeters(units: f32) -> f32 {
    units * KEY_CM
}

const STEP: f32 = 0.5;
const HISTORY: usize = 32;

/// Podglądy zwalniamy niezależnie od tempa ustawionego dla fizycznych diod.
pub fn preview_seconds(elapsed: std::time::Duration) -> f32 {
    elapsed.as_secs_f32() * 0.5
}

/// Punkty na mapie są wiązane z kluczem USB, nigdy z numerem na etykiecie.
/// Przy jednej myszy zachowujemy pozycję z istniejącego układu.
pub(crate) fn assign_instances(layout: &mut Layout, inventory: &crate::Inventory) {
    for kind in [crate::DeviceKind::Mouse, crate::DeviceKind::Strip] {
        let part = kind.art();
        let devices: Vec<_> = inventory
            .devices(kind)
            .filter_map(|r| Some((r.device.instance.as_deref()?, r.device.name.as_str())))
            .collect();
        if devices.len() >= 2 || layout.slots(part).any(|s| s != part.into()) {
            layout.reconcile(part, &devices);
        }
    }
}

pub(crate) fn mount(nav: Navigation, window: &mut Window, cx: &mut App) -> Entity<Studio> {
    let (layout, message) = match Layout::load() {
        Ok(value) => (value, Notice::None),
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => {
            (Layout::default(), Notice::None)
        }
        Err(_) => (Layout::default(), Notice::LoadError),
    };
    let on_disk = layout.clone();
    let mut layout = layout;
    if let Some(inventory) = cx.try_global::<crate::Inventory>() {
        assign_instances(&mut layout, inventory);
    }
    cx.new(|cx| {
        let focus = cx.focus_handle();
        window.focus(&focus, cx);
        Studio {
            nav,
            focus,
            on_disk,
            saved: layout.clone(),
            layout,
            message,
            drag: None,
            preview: None,
            selection: Part::Keyboard.into(),
            history: Vec::new(),
            unreadable: message == Notice::LoadError,
            scanned: cx
                .try_global::<crate::Inventory>()
                .map_or(0, |inv| inv.generation),
        }
    })
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Notice {
    None,
    Saved,
    LoadError,
    SaveError,
    Conflict,
}

struct Drag {
    start: Point<Pixels>,
    before: Layout,
    resize: bool,
}

pub(crate) struct Studio {
    nav: Navigation,
    focus: FocusHandle,
    layout: Layout,
    /// Stan pliku służy wykrywaniu konfliktu, a stan po dopasowaniu urządzeń
    /// rozróżnia własną edycję od automatycznej zmiany przy podłączeniu.
    on_disk: Layout,
    saved: Layout,
    unreadable: bool,
    scanned: u64,
    selection: Slot,
    history: Vec<Layout>,
    message: Notice,
    drag: Option<Drag>,
    preview: Option<Instant>,
}

fn snap(value: f32) -> f32 {
    (value / STEP).round() * STEP
}

fn inside(parent: Placement, child: Placement) -> bool {
    (parent.x - child.x).abs() <= parent.width / 2.
        && (parent.y - child.y).abs() <= parent.height / 2.
}

/// Obudowa zabiera ze sobą widoczne podzespoły z jej wnętrza.
/// Po wyciągnięciu na zewnątrz można je przesuwać niezależnie.
fn translate(layout: &mut Layout, part: Slot, x: f32, y: f32) {
    let old = layout.get(part);
    layout.move_to(part, x, y);
    let new = layout.get(part);
    if part.element == Part::Case {
        for component in [Part::Motherboard, Part::Gpu, Part::Fan, Part::Ram] {
            let item = layout.get(component);
            if item.visible && inside(old, item) {
                layout.move_to(component, item.x + new.x - old.x, item.y + new.y - old.y);
            }
        }
    }
}

enum Edit {
    Move,
    Scale,
    Stretch,
}

fn change_by(layout: &mut Layout, part: impl Into<Slot>, dx: f32, dy: f32, edit: Edit) {
    let part = part.into();
    if dx == 0. && dy == 0. {
        return;
    }
    let p = layout.get(part);
    // Podczas zmiany rozmiaru lewy górny róg pozostaje na miejscu.
    let left = p.x - p.width / 2.;
    let top = p.y - p.height / 2.;
    let max_w = (WIDTH - left).max(1.);
    let max_h = (HEIGHT - top).max(1.);
    let (w, h) = match edit {
        Edit::Move => return translate(layout, part, p.x + dx, p.y + dy),
        Edit::Stretch => (
            (p.width + dx).clamp(1., max_w),
            (p.height + dy).clamp(1., max_h),
        ),
        Edit::Scale => {
            // Rzut ruchu kursora na przekątną. Ograniczamy obie osie
            // jednym mnożnikiem, również przy krawędzi planszy.
            let delta = (dx * p.width + dy * p.height) / (p.width * p.width + p.height * p.height);
            let min = 1. / p.width.min(p.height);
            let max = (max_w / p.width).min(max_h / p.height);
            let factor = (1. + delta).clamp(min, max.max(min));
            (p.width * factor, p.height * factor)
        }
    };
    layout.set_size(part, w, h);
    layout.move_to(part, left + w / 2., top + h / 2.);
}

impl Studio {
    fn remember(&mut self, before: Layout) {
        if self.layout == before {
            return;
        }
        if self.history.len() == HISTORY {
            self.history.remove(0);
        }
        self.history.push(before);
        self.message = Notice::None;
    }

    fn change(&mut self, update: impl FnOnce(&mut Layout)) {
        let before = self.layout.clone();
        update(&mut self.layout);
        self.remember(before);
    }

    fn undo(&mut self) {
        if let Some(previous) = self.history.pop() {
            self.layout = previous;
            self.message = Notice::None;
        }
    }

    fn toggle(&mut self, part: Slot) {
        self.selection = part;
        self.change(|layout| layout.set_visible(part, !layout.get(part).visible));
    }

    pub(crate) fn save(&mut self) {
        self.finish_drag();
        if !self.unreadable {
            let current = match Layout::load() {
                Ok(layout) => layout,
                Err(error) if error.kind() == std::io::ErrorKind::NotFound => Layout::default(),
                Err(_) => {
                    self.message = Notice::SaveError;
                    return;
                }
            };
            if current != self.on_disk && current != self.layout {
                self.message = Notice::Conflict;
                return;
            }
        }
        match self.layout.save() {
            Ok(()) => {
                self.unreadable = false;
                self.on_disk = self.layout.clone();
                self.saved = self.layout.clone();
                self.message = Notice::Saved;
                if desk::SyncProfile::load().is_ok_and(|p| p.enabled) {
                    self.nav.apply_rgb();
                }
            }
            Err(_) => self.message = Notice::SaveError,
        }
    }

    pub(crate) fn dirty(&mut self) -> bool {
        self.finish_drag();
        self.layout != self.saved
    }

    fn key(&mut self, event: &KeyDownEvent, window: &mut Window, cx: &mut Context<Self>) {
        let key = &event.keystroke;
        // Podczas nawigacji po przyciskach strzałki nie powinny zmieniać mapy.
        if key.modifiers.alt
            || (!self.focus.is_focused(window)
                && matches!(
                    key.key.as_str(),
                    "left" | "right" | "up" | "down" | "space" | "delete"
                ))
        {
            return;
        }
        let part = self.selection;
        let step = if key.modifiers.shift { 2. } else { STEP };
        match key.key.as_str() {
            "escape" if !event.is_held => self.nav.close_layout(),
            "s" if key.modifiers.control => self.save(),
            "z" if key.modifiers.control => self.undo(),
            "delete" if self.layout.get(part).visible => self.toggle(part),
            "space" => self.preview = Some(Instant::now()),
            direction if self.layout.get(part).visible => {
                let (dx, dy) = match direction {
                    "left" => (-step, 0.),
                    "right" => (step, 0.),
                    "up" => (0., -step),
                    "down" => (0., step),
                    _ => return,
                };
                self.change(|layout| change_by(layout, part, dx, dy, Edit::Move));
            }
            _ => return,
        }
        cx.stop_propagation();
        cx.notify();
    }

    fn start_drag(&mut self, part: Slot, resize: bool, at: Point<Pixels>) {
        self.selection = part;
        self.drag = Some(Drag {
            start: at,
            before: self.layout.clone(),
            resize,
        });
    }

    fn finish_drag(&mut self) {
        if let Some(drag) = self.drag.take() {
            self.remember(drag.before);
        }
    }

    fn drag(&mut self, event: &MouseMoveEvent, scale: f32, cx: &mut Context<Self>) {
        let Some(drag) = &self.drag else { return };
        if event.pressed_button != Some(MouseButton::Left) {
            self.finish_drag();
            cx.notify();
            return;
        }
        let dx = snap((event.position.x - drag.start.x) / px(scale));
        let dy = snap((event.position.y - drag.start.y) / px(scale));
        let mut next = drag.before.clone();
        let edit = if !drag.resize {
            Edit::Move
        } else if event.modifiers.shift {
            Edit::Stretch
        } else {
            Edit::Scale
        };
        change_by(&mut next, self.selection, dx, dy, edit);
        if next != self.layout {
            self.layout = next;
            self.message = Notice::None;
            cx.notify();
        }
    }

    fn toolbar(&self, cx: &mut Context<Self>) -> gpui::Div {
        row()
            .gap_3()
            .flex_none()
            .flex_wrap()
            .child(
                div()
                    .flex_1()
                    .min_w(px(174.))
                    .font_family(DISPLAY)
                    .text_size(px(24.))
                    .child(t!("layout.title")),
            )
            .child(icon_button(
                "undo",
                Icon::Undo,
                t!("layout.undo"),
                !self.history.is_empty(),
                cx,
                |view, _| view.undo(),
            ))
            .child(button(
                "default",
                t!("layout.default"),
                true,
                cx,
                |view, cx| {
                    view.change(|layout| {
                        *layout = Layout::default();
                        if let Some(inventory) = cx.try_global::<crate::Inventory>() {
                            assign_instances(layout, inventory);
                        }
                    });
                    view.selection = Part::Keyboard.into();
                },
            ))
            .child(button_with(
                "wave",
                Icon::Play,
                t!("hub.desk.demo"),
                true,
                cx,
                |view, _| view.preview = Some(Instant::now()),
            ))
            .child(primary(
                "save",
                Icon::Save,
                t!("layout.save"),
                cx,
                |view, _| view.save(),
            ))
    }

    fn list(&self, width: f32, height: f32, cx: &mut Context<Self>) -> gpui::Div {
        let parts: Vec<_> = Part::ALL
            .into_iter()
            .flat_map(|part| self.layout.slots(part))
            .collect();
        let total = parts.len();
        let item_height = ((height - 56.) / total as f32).clamp(28., 44.).floor();
        let mut shown = 0;
        let mut entries = column().id("layout-elements").flex_1().min_h_0();
        for part in parts {
            let visible = self.layout.get(part).visible;
            shown += usize::from(visible);
            let selected = part == self.selection;
            let (symbol, action) = if visible {
                (Icon::Minus, t!("layout.hide"))
            } else {
                (Icon::Plus, t!("layout.add"))
            };
            let pick = row()
                .spatial_id(format!("choose-{part:?}"), cx)
                .flex_1()
                .min_w_0()
                .h_full()
                .gap_2()
                .cursor_pointer()
                .on_click(cx.listener(move |view, _, window, cx| {
                    window.focus(&view.focus, cx);
                    view.selection = part;
                    if !view.layout.get(part).visible {
                        view.toggle(part);
                    }
                    cx.notify();
                }))
                .child(icon(
                    symbol_for(part.element),
                    16.,
                    if selected {
                        ACCENT
                    } else if visible {
                        part_color(part.element)
                    } else {
                        TEXT_FAINT
                    },
                ))
                .child(div().truncate().child(self.layout.label(part).to_owned()));
            entries = entries.child(
                navigation_style(row().id(format!("item-{part:?}")), selected)
                    .h(px(item_height))
                    .pr_0()
                    .gap_1()
                    .when(visible && !selected, |v| v.text_color(rgb(TEXT)))
                    .child(pick)
                    .child(icon_button(
                        format!("display-{part:?}"),
                        symbol,
                        action,
                        true,
                        cx,
                        move |view, _| view.toggle(part),
                    )),
            );
        }
        panel_box()
            .w(px(width))
            .h(px(height))
            .flex_none()
            .rounded_xl()
            .bg(rgb(CARD))
            .px_3()
            .py_2()
            .gap_2()
            .child(
                row()
                    .px_2()
                    .justify_between()
                    .child(card_title(t!("layout.items")))
                    .child(hint(format!("{shown} / {total}"))),
            )
            .child(divider())
            .child(crate::spatial::scroll("layout-list", entries))
    }

    fn controls(&self, cx: &mut Context<Self>) -> gpui::Div {
        let part = self.selection;
        let p = self.layout.get(part);
        let controls = row().gap_4().justify_between().flex_wrap();
        if !p.visible {
            return controls.child(hint(t!("layout.none"))).child(button_with(
                "restore",
                Icon::Plus,
                self.layout.label(part).to_owned(),
                true,
                cx,
                move |view, _| view.toggle(part),
            ));
        }
        let mut controls = controls.child(
            row()
                .w(px(188.))
                .min_w_0()
                .gap_2()
                .child(icon(symbol_for(part.element), 18., ACCENT))
                .child(card_title(self.layout.label(part).to_owned()).truncate()),
        );
        for (i, (caption, value)) in [
            ("X", p.x),
            ("Y", p.y),
            (t!("layout.width"), p.width),
            (t!("layout.height"), p.height),
        ]
        .into_iter()
        .enumerate()
        {
            let press = |up: bool, cx: &mut Context<Self>| {
                let symbol = if up { Icon::Plus } else { Icon::Minus };
                icon_button(
                    format!("adjust-{i}-{up}"),
                    symbol,
                    caption,
                    true,
                    cx,
                    move |view, _| {
                        let step = if up { STEP } else { -STEP };
                        let (dx, dy) = if i % 2 == 0 { (step, 0.) } else { (0., step) };
                        let edit = if i >= 2 { Edit::Stretch } else { Edit::Move };
                        view.change(|layout| change_by(layout, part, dx, dy, edit));
                    },
                )
            };
            controls = controls.child(
                column()
                    .gap_1()
                    .child(hint(format!("{caption}  ·  cm")))
                    .child(
                        row()
                            .border_1()
                            .border_color(rgb(LINE))
                            .rounded_md()
                            .bg(rgb(SIDEBAR))
                            .child(press(false, cx))
                            .child(
                                div()
                                    .w(px(56.))
                                    .text_center()
                                    .child(ngine_core::i18n::decimal(centimeters(value), 1)),
                            )
                            .child(press(true, cx)),
                    ),
            );
        }
        controls
    }

    fn board(&self, scale: f32, age: Option<f32>, cx: &mut Context<Self>) -> gpui::Div {
        let mut map = surface(scale);
        if self.drag.is_some() {
            let at = self.layout.get(self.selection);
            map = map
                .child(
                    div()
                        .absolute()
                        .left(px(at.x * scale))
                        .w(px(1.))
                        .h_full()
                        .bg(faded(ACCENT, 0.5)),
                )
                .child(
                    div()
                        .absolute()
                        .top(px(at.y * scale))
                        .h(px(1.))
                        .w_full()
                        .bg(faded(ACCENT, 0.5)),
                );
        }
        for part in layers(&self.layout) {
            let selected = self.selection == part;
            let grip = move |resize: bool| {
                move |view: &mut Self,
                      event: &MouseDownEvent,
                      window: &mut Window,
                      cx: &mut Context<Self>| {
                    window.focus(&view.focus, cx);
                    view.start_drag(part, resize, event.position);
                    cx.stop_propagation();
                    cx.notify();
                }
            };
            let tile = illustration(&self.layout, part, scale, age)
                .id(format!("part-{part:?}"))
                .cursor_pointer()
                .on_mouse_down(MouseButton::Left, cx.listener(grip(false)))
                .child(
                    div()
                        .absolute()
                        .inset_0()
                        .id(format!("frame-{part:?}"))
                        .rounded_md()
                        .border_1()
                        .border_color(faded(ACCENT, if selected { 1. } else { 0. }))
                        .when(selected, |v| v.border_2().bg(faded(ACCENT, 0.055)))
                        .hover(|style| style.border_color(rgb(ACCENT))),
                );
            map = map.child(tile.when(selected, |tile| {
                tile.child(
                    div()
                        .id("resize")
                        .absolute()
                        .right(px(-3.))
                        .bottom(px(-3.))
                        .size(px(13.))
                        .rounded_full()
                        .bg(rgb(ACCENT))
                        .border_1()
                        .border_color(rgb(BACKGROUND))
                        .cursor_pointer()
                        .on_mouse_down(MouseButton::Left, cx.listener(grip(true))),
                )
            }));
        }
        ring(map, &self.layout, scale, age)
    }

    fn status(&self) -> gpui::Div {
        let text = match self.message {
            Notice::SaveError => return warning(t!("hub.save_error")),
            Notice::Conflict => return warning(t!("layout.conflict")),
            Notice::Saved => return hint(t!("layout.saved")).text_color(rgb(GOOD)),
            _ if self.unreadable => return warning(t!("layout.load_error")),
            _ if self.layout != self.saved => {
                return hint(t!("layout.dirty")).text_color(rgb(WARNING));
            }
            _ => t!("layout.drag"),
        };
        hint(text)
    }
}

const GAP: f32 = 16.;
/// Szerokość listy elementów, gdy w oknie jest ciasno i gdy zostaje miejsce.
const LIST: (f32, f32) = (224., 340.);

/// Skala mapy i szerokość listy dla podanego okna. Mapa rośnie razem z oknem,
/// a dolna granica zostawia ją czytelną, gdy trzeba przewijać.
fn fit(width: f32, height: f32) -> (f32, f32) {
    let room = (width - 48. - GAP).max(1.);
    let list_min = LIST.0.min(room * 0.36);
    // Przewijanie dotyczy tylko wysokości. Nawet przy otwartym menu nie
    // można obciąć prawej krawędzi mapy ani uchwytów urządzeń.
    let scale = ((room - list_min) / WIDTH).min(((height - 280.) / HEIGHT).max(10.5));
    (scale, (room - WIDTH * scale).clamp(list_min, LIST.1))
}

fn base(scale: f32) -> gpui::Div {
    div()
        .relative()
        .flex_none()
        .overflow_hidden()
        .w(px(WIDTH * scale))
        .h(px(HEIGHT * scale))
}

/// Jeden canvas zamiast osobnych kontrolek w każdym punkcie siatki.
fn surface(scale: f32) -> gpui::Div {
    let grid = gpui::canvas(
        |_, _, _| (),
        move |bounds, _, window, _| {
            let mark = |x: f32, y: f32, w: f32, h: f32, color| {
                let at = bounds.origin + gpui::point(px(x), px(y));
                gpui::fill(gpui::Bounds::new(at, gpui::size(px(w), px(h))), rgb(color))
            };
            let step = if scale >= 8. { 2 } else { 4 };
            for x in (step..WIDTH as usize).step_by(step) {
                for y in (step..HEIGHT as usize).step_by(step) {
                    let major = x % 8 == 0 && y % 8 == 0;
                    let (d, color) = if major {
                        (2., 0x3a424e)
                    } else {
                        (1., 0x292e36)
                    };
                    window.paint_quad(mark(
                        x as f32 * scale - d / 2.,
                        y as f32 * scale - d / 2.,
                        d,
                        d,
                        color,
                    ));
                }
            }
            let w = WIDTH * scale;
            let h = HEIGHT * scale;
            // Podziałka przy brzegu odpowiada siatce, nie zmienia współrzędnych urządzeń.
            for x in (4..WIDTH as usize).step_by(4) {
                let length = if x % 8 == 0 { 7. } else { 4. };
                for y in [0., h - length] {
                    window.paint_quad(mark(x as f32 * scale, y, 1., length, TRACK));
                }
            }
            for y in (4..HEIGHT as usize).step_by(4) {
                let length = if y % 8 == 0 { 7. } else { 4. };
                for x in [0., w - length] {
                    window.paint_quad(mark(x, y as f32 * scale, length, 1., TRACK));
                }
            }
        },
    )
    .absolute()
    .size_full();
    base(scale).rounded_xl().bg(rgb(0x101216)).child(grid)
}

fn symbol_for(part: Part) -> Icon {
    match part {
        Part::Mouse => Icon::Mouse,
        Part::Keyboard => Icon::Keyboard,
        Part::Mousepad => Icon::Mousepad,
        Part::Microphone => Icon::Mic,
        Part::Headset => Icon::Headphones,
        Part::Monitor => Icon::Screen,
        Part::Speakers => Icon::Volume,
        Part::Wheel => Icon::Wheel,
        Part::Motherboard => Icon::Grid,
        Part::Fan => Icon::Gear,
        Part::Case => Icon::Frame,
        Part::Ram | Part::Gpu => Icon::Bars,
        Part::Strip => Icon::Lamp,
    }
}

fn layers(layout: &Layout) -> impl Iterator<Item = Slot> + '_ {
    const BACK: [Part; 3] = [Part::Mousepad, Part::Case, Part::Motherboard];
    BACK.into_iter()
        .chain(Part::ALL.into_iter().filter(|part| !BACK.contains(part)))
        .flat_map(|part| layout.slots(part))
        .filter(|&part| layout.get(part).visible)
}

fn part_color(part: Part) -> u32 {
    match part {
        Part::Case | Part::Gpu | Part::Motherboard | Part::Ram | Part::Fan => 0x9b94ff,
        Part::Mouse | Part::Mousepad | Part::Keyboard => ACCENT,
        Part::Headset | Part::Speakers | Part::Microphone => VOICE,
        _ => CHAT,
    }
}

fn illustration(layout: &Layout, part: Slot, scale: f32, age: Option<f32>) -> gpui::Div {
    let p = layout.get(part);
    let accent = if let Some(age) = age {
        let press = Spark {
            x: 3.,
            y: 2.,
            seed: 1,
            age,
        };
        let light = desk::wave(
            layout,
            layout.point(part, 0.5, 0.5),
            &[press],
            Rgb(255, 255, 255),
        );
        hex(Rgb(75, 81, 92).mix(Rgb(255, 158, 78), light.0 as f32 / 255.))
    } else {
        part_color(part.element)
    };
    tile(part.element, p, scale, accent)
}

fn tile(part: Part, p: Placement, scale: f32, accent: u32) -> gpui::Div {
    let art = device(part, p.width * scale, p.height * scale, accent);
    placed(p, scale, art)
}

fn placed(p: Placement, scale: f32, art: impl IntoElement) -> gpui::Div {
    let (width, height) = (p.width * scale, p.height * scale);
    div()
        .absolute()
        .left(px(p.x * scale - width / 2.))
        .top(px(p.y * scale - height / 2.))
        .w(px(width))
        .h(px(height))
        .child(art)
}

fn ring(map: gpui::Div, layout: &Layout, scale: f32, age: Option<f32>) -> gpui::Div {
    let origin = layout.keyboard(3., 2.);
    pulse_ring(map, scale, age.map(|age| desk::Impulse { origin, age }))
}

fn pulse_ring(map: gpui::Div, scale: f32, event: Option<desk::Impulse>) -> gpui::Div {
    let Some(event) = event else { return map };
    let radius = (event.age * desk::WAVE_SPEED * scale).max(1.);
    let at = event.origin;
    let circle = |width: f32, alpha: f32| {
        div()
            .absolute()
            .top(px(at.y * scale - radius))
            .left(px(at.x * scale - radius))
            .size(px(2. * radius))
            .rounded_full()
            .border(px(width.min(radius)))
            .border_color(faded(ACCENT, alpha))
    };
    map.child(circle(scale * 1.6, 0.11)).child(circle(2., 0.85))
}

/// Podgląd na stronie głównej używa tego samego rysunku i współrzędnych.
pub fn overview(layout: &Layout, scale: f32, age: Option<f32>) -> gpui::Div {
    let parts = layers(layout).map(|part| illustration(layout, part, scale, age));
    ring(base(scale).children(parts), layout, scale, age)
}

pub(crate) fn sync_preview(frame: &desk::SyncFrame, scale: f32) -> gpui::Div {
    let layout = &frame.layout;
    let parts = layers(layout).map(|part| {
        if part.element == Part::Keyboard {
            let p = layout.get(part);
            let keys = std::array::from_fn(|y| {
                std::array::from_fn(|x| {
                    let color = frame.at(layout.keyboard(x as f32 + 0.5, y as f32));
                    hex(Rgb(41, 46, 55).mix(color, 0.85))
                })
            });
            let art = crate::device_art::illuminated(
                part.element,
                p.width * scale,
                p.height * scale,
                hex(frame.at(layout.point(part, 0.5, 0.5))),
                Some(Box::new(keys)),
                None,
            );
            return placed(p, scale, art);
        }
        if part.element == Part::Strip {
            let p = layout.get(part);
            let strip = std::array::from_fn(|i| hex(frame.at(layout.strip(part, i as f32 / 23.))));
            let art = crate::device_art::illuminated(
                part.element,
                p.width * scale,
                p.height * scale,
                strip[12],
                None,
                Some(strip),
            );
            return placed(p, scale, art);
        }
        tile(
            part.element,
            layout.get(part),
            scale,
            if !frame.profile.pc
                && matches!(part.element, Part::Motherboard | Part::Gpu | Part::Ram)
            {
                TRACK
            } else {
                hex(frame.at(layout.point(part, 0.5, 0.5)))
            },
        )
    });
    let mut map = surface(scale).children(parts);
    if frame.profile.mode == desk::SyncMode::Desk && !frame.profile.route.enabled {
        for &event in frame.events.iter().rev().take(4) {
            map = pulse_ring(map, scale, Some(event));
        }
    }
    map
}

impl Render for Studio {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        // Przy uruchomieniu z --layout skan może zakończyć się po otwarciu okna.
        if self.drag.is_none()
            && let Some(inv) = cx.try_global::<crate::Inventory>()
            && inv.generation != self.scanned
        {
            self.scanned = inv.generation;
            assign_instances(&mut self.layout, inv);
            // Skan mógł dopisać to samo do pliku. To nie jest cudza zmiana.
            assign_instances(&mut self.saved, inv);
            let mut followed = self.on_disk.clone();
            assign_instances(&mut followed, inv);
            if Layout::load().is_ok_and(|file| file == followed) {
                self.on_disk = followed;
            }
            // Po scaleniu wpisów zaznaczenie mogło wskazywać usunięty.
            let part = self.selection.element;
            if !self.layout.slots(part).any(|slot| slot == self.selection)
                && let Some(first) = self.layout.slots(part).next()
            {
                self.selection = first;
            }
        }
        let age = self
            .preview
            .map(|start| preview_seconds(start.elapsed()))
            .filter(|age| *age < desk::RIPPLE_LIFETIME);
        if age.is_some() {
            window.request_animation_frame();
        } else {
            self.preview = None;
        }
        let viewport = window.viewport_size();
        let sidebar = if crate::in_hub(cx) { SIDEBAR_WIDTH } else { 0. };
        let (scale, side) = fit(viewport.width / px(1.) - sidebar, viewport.height / px(1.));
        let width = WIDTH * scale + side + GAP;
        let view = column()
            .w(px(width))
            .flex_none()
            .gap_3()
            .child(self.toolbar(cx))
            .child(
                row()
                    .gap_4()
                    .child(self.list(side, HEIGHT * scale, cx))
                    .child(self.board(scale, age, cx)),
            )
            .child(
                panel_box()
                    .p_3()
                    .gap_2()
                    .child(self.controls(cx))
                    .child(self.status()),
            )
            .child(hint(t!("layout.info")));
        let page = div()
            .id("studio")
            .size_full()
            .track_focus(&self.focus)
            .on_key_down(cx.listener(Self::key))
            .on_mouse_move(
                cx.listener(move |view, event: &MouseMoveEvent, _, cx| view.drag(event, scale, cx)),
            )
            .on_mouse_up(
                MouseButton::Left,
                cx.listener(|view, _: &MouseUpEvent, _, cx| {
                    if view.drag.is_some() {
                        view.finish_drag();
                        cx.notify();
                    }
                }),
            )
            .child(div().flex().justify_center().py_5().child(view));
        crate::spatial::scroll("studio-page", page)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn map_fills_the_window_at_any_size() {
        for (width, height) in [
            (1200., 780.),
            (1920., 1040.),
            (2560., 1400.),
            (3840., 2100.),
        ] {
            let (scale, list) = fit(width, height);
            let used = (WIDTH * scale + list + GAP + 48., HEIGHT * scale + 280.);
            assert!(used.0 <= width + 0.1 && used.1 <= height + 0.1);
            assert!((used.0 - width).abs() < 0.1 || (used.1 - height).abs() < 0.1);
        }
        assert_eq!(fit(980., 500.).0, 10.5);
    }

    #[test]
    fn sidebar_never_pushes_the_map_out_of_the_window() {
        for width in [800., 980., 1024., 1200., 1366., 1920.] {
            let (scale, list) = fit(width - SIDEBAR_WIDTH, 780.);
            assert!(scale > 0. && list > 0.);
            assert!(WIDTH * scale + list + GAP + 48. + SIDEBAR_WIDTH <= width + 0.1);
        }
    }

    #[test]
    fn drag_and_resize_use_the_same_coordinates_as_the_preview() {
        let mut layout = Layout::default();
        let w = layout.keyboard(3., 2.);
        change_by(&mut layout, Part::Keyboard, -2., 1., Edit::Move);
        let shifted = layout.keyboard(3., 2.);
        assert_eq!((shifted.x, shifted.y), (w.x - 2., w.y + 1.));
        let corner = layout.point(Part::Keyboard, 0., 0.);
        change_by(&mut layout, Part::Keyboard, 90., 90., Edit::Stretch);
        let after = layout.point(Part::Keyboard, 0., 0.);
        assert_eq!((after.x, after.y), (corner.x, corner.y));
        assert_eq!(layout.point(Part::Keyboard, 1., 1.).x, WIDTH);
    }

    #[test]
    fn corner_drag_preserves_the_anchor_and_ratio_even_at_the_edges() {
        for part in Part::ALL {
            for (dx, dy) in [(0., 2.), (-3., 1.), (100., 100.), (-100., -100.)] {
                let mut layout = Layout::default();
                let before = layout.get(part);
                let anchor = layout.point(part, 0., 0.);
                change_by(&mut layout, part, dx, dy, Edit::Scale);
                let after = layout.get(part);
                let corner = layout.point(part, 0., 0.);
                let end = layout.point(part, 1., 1.);
                assert!((corner.x - anchor.x).abs() < 0.0001);
                assert!((corner.y - anchor.y).abs() < 0.0001);
                assert!(end.x <= WIDTH + 0.0001 && end.y <= HEIGHT + 0.0001);
                assert!(after.width >= 1. && after.height >= 1.);
                assert!((after.width / after.height - before.width / before.height).abs() < 0.0001);
                if dx == 0. {
                    assert!(after.width > before.width && after.height > before.height);
                }
            }
        }
    }

    #[test]
    fn dragging_a_second_mouse_does_not_move_the_first() {
        let mut layout = Layout::default();
        layout.assign(Part::Mouse, "one", "Rival 5 #1");
        layout.assign(Part::Mouse, "two", "Rival 5 #2");
        let slots: Vec<_> = layout.slots(Part::Mouse).collect();
        let first = layout.get(slots[0]);
        change_by(&mut layout, slots[1], 6., 0., Edit::Move);
        assert_eq!(layout.get(slots[0]), first);
        assert!(layout.get(slots[1]).x > first.x + 6.);
    }

    #[test]
    fn moving_the_case_keeps_its_components_together() {
        let mut layout = Layout::default();
        let board = layout.get(Part::Motherboard);
        let gpu = layout.get(Part::Gpu);
        let mouse = layout.get(Part::Mouse);
        change_by(&mut layout, Part::Case, -4., 2., Edit::Move);
        assert_eq!(layout.get(Part::Motherboard).x, board.x - 4.);
        assert_eq!(layout.get(Part::Gpu).y, gpu.y + 2.);
        assert_eq!(layout.get(Part::Mouse), mouse);
        let parts = layers(&layout).collect::<Vec<_>>();
        let rank = |part| parts.iter().position(|p| p.element == part).unwrap();
        assert!(rank(Part::Case) < rank(Part::Motherboard));
    }
}
