//! Edytor wspólny dla okna huba i programów samodzielnych.
//! Ekran pokazuje tylko symulację. Zmiany trafiają do silników po zapisaniu.
use std::time::Instant;

use gpui::{
    App, Context, FocusHandle, IntoElement, KeyDownEvent, MouseButton, MouseDownEvent,
    MouseMoveEvent, MouseUpEvent, Pixels, Point, Window, canvas, div, prelude::*, px, rgb,
};
use ngine_core::{
    config::Rgb,
    desk,
    layout::{Element as Part, HEIGHT, Layout, Placement, Slot, WIDTH},
    moment::Spark,
    t,
};

use crate::{preferences::Settings, spatial::Spatial, widgets::*};

pub(crate) mod figures;
pub(crate) use figures::Target;
pub(crate) use figures::sync_preview;
use figures::{Light, Models, figure, layers, pulse_ring, surface};

/// Rozstaw środków sąsiednich klawiszy w standardowej klawiaturze.
const KEY_CM: f32 = 1.905;

pub(crate) fn centimeters(units: f32) -> f32 {
    units * KEY_CM
}

const STEP: f32 = 0.5;
const HISTORY: usize = 32;

/// Punkty na mapie są wiązane z kluczem USB, nigdy z numerem na etykiecie.
/// Przy jednej myszy zachowujemy pozycję z istniejącego układu.
pub(crate) fn assign_instances(layout: &mut Layout, inventory: &crate::Inventory) {
    for kind in crate::DeviceKind::ALL {
        let part = kind.art();
        let legacy = matches!(part, Part::Mouse | Part::Strip);
        let mut exact = Vec::new();
        let mut other = Vec::new();
        for report in inventory.lighting().filter(|r| r.device.kind == kind) {
            let device = &report.device;
            let Some(id) = device.instance.as_deref() else {
                continue;
            };
            if crate::hardware::is_rgbngine(report.entry) {
                if device.shared_rgb {
                    exact.push((id, device.name.as_str()));
                }
            } else if legacy || device.shared_rgb {
                other.push((id, device.name.as_str()));
            }
        }
        if legacy {
            layout.reconcile(part, &other);
        } else if !exact.is_empty() || layout.slots(part).any(|s| layout.instance_id(s).is_some()) {
            // Zachowaj dawny wspólny punkt, dopóki nie ma pozycji
            // przypisanych konkretnym urządzeniom. Przy
            // podziale pierwszeństwo do tego miejsca ma dotychczasowa marka.
            // Klawiatura za odbiornikiem zostaje w miejscu tej z kabla.
            layout.reconcile(part, &other);
        }
        // Również pojedyncza sztuka potrzebuje trwałego klucza.
        // Po odpięciu kolejny egzemplarz może dostać tę samą nazwę.
        for (id, name) in exact {
            layout.assign_exact(part, id, name);
        }
    }
}

struct Drag {
    start: Point<Pixels>,
    before: Layout,
    resize: bool,
}

pub(crate) struct Studio {
    focus: FocusHandle,
    pub(crate) layout: Layout,
    selection: Slot,
    /// Camera only. This never narrows the real outputs in the saved layout.
    pub(crate) closeup: Option<Target>,
    history: Vec<Layout>,
    future: Vec<Layout>,
    drag: Option<Drag>,
    preview: Option<Instant>,
    /// Miejsce na mapę zmierzone przy poprzednim rysowaniu.
    room: Option<(f32, f32)>,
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
            let slots: Vec<_> = layout.slots(component).collect();
            for slot in slots {
                let item = layout.get(slot);
                if item.visible && inside(old, item) {
                    layout.move_to(slot, item.x + new.x - old.x, item.y + new.y - old.y);
                }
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
    let edit = match edit {
        // Mysz szersza bez zmiany wysokości nie istnieje, więc rośnie cała.
        Edit::Stretch if part.element.keeps_shape() => Edit::Scale,
        edit => edit,
    };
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

/// Wraca do wymiarów prawdziwego sprzętu, bez przesuwania środka.
fn restore_size(layout: &mut Layout, part: Slot) {
    let place = layout.get(part);
    let (width, height) = part.element.size();
    layout.set_size(part, width, height);
    layout.move_to(part, place.x, place.y);
}

impl Studio {
    pub(crate) fn new(layout: Layout, cx: &mut App) -> Self {
        Self {
            focus: cx.focus_handle(),
            layout,
            history: Vec::new(),
            future: Vec::new(),
            drag: None,
            selection: Part::Keyboard.into(),
            closeup: None,
            preview: None,
            room: None,
        }
    }

    pub(crate) fn reset(&mut self, layout: Layout) {
        self.layout = layout;
        self.closeup = None;
        self.selection = Part::Keyboard.into();
        self.history.clear();
        self.future.clear();
        self.drag = None;
        self.preview = None;
    }

    pub(crate) fn focus_device(&mut self, slot: Slot, target: Target) {
        self.selection = slot;
        self.closeup = Some(target);
    }

    fn remember(&mut self, before: Layout) {
        if self.layout == before {
            return;
        }
        if self.history.len() == HISTORY {
            self.history.remove(0);
        }
        self.history.push(before);
        self.future.clear();
    }

    fn change(&mut self, update: impl FnOnce(&mut Layout)) {
        let before = self.layout.clone();
        update(&mut self.layout);
        self.remember(before);
    }

    fn undo(&mut self) {
        if let Some(previous) = self.history.pop() {
            self.future
                .push(std::mem::replace(&mut self.layout, previous));
        }
    }

    fn redo(&mut self) {
        if let Some(next) = self.future.pop() {
            self.history.push(std::mem::replace(&mut self.layout, next));
        }
    }

    fn toggle(&mut self, part: Slot) {
        self.selection = part;
        self.change(|layout| layout.set_visible(part, !layout.get(part).visible));
    }

    fn key(&mut self, event: &KeyDownEvent, window: &mut Window, cx: &mut Context<Settings>) {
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
            "y" if key.modifiers.control => self.redo(),
            "z" if key.modifiers.control && key.modifiers.shift => self.redo(),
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

    pub(crate) fn is_dragging(&self) -> bool {
        self.drag.is_some()
    }

    pub(crate) fn finish_drag(&mut self) {
        if let Some(drag) = self.drag.take() {
            self.remember(drag.before);
        }
    }

    fn drag(&mut self, event: &MouseMoveEvent, scale: f32, cx: &mut Context<Settings>) {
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
            cx.notify();
        }
    }

    fn toolbar(&self, note: &'static str, cx: &mut Context<Settings>) -> gpui::Div {
        row()
            .gap_3()
            .flex_none()
            .h(px(TOOLBAR))
            .child(hint(note).flex_1().min_w_0().line_clamp(2))
            .child(icon_button(
                "undo",
                Icon::Undo,
                t!("layout.undo"),
                !self.history.is_empty(),
                cx,
                |view, _| view.map.undo(),
            ))
            .child(icon_button(
                "redo",
                Icon::Refresh,
                t!("studio.redo"),
                !self.future.is_empty(),
                cx,
                |view, _| view.map.redo(),
            ))
            .child(button(
                "default",
                t!("layout.default"),
                true,
                cx,
                |view, cx| {
                    view.map.change(|layout| {
                        *layout = Layout::default();
                        if let Some(inventory) = cx.try_global::<crate::Inventory>() {
                            assign_instances(layout, inventory);
                        }
                    });
                    view.map.selection = Part::Keyboard.into();
                },
            ))
            .child(button_with(
                "wave",
                Icon::Play,
                t!("hub.desk.demo"),
                true,
                cx,
                |view, _| view.map.preview = Some(Instant::now()),
            ))
    }

    fn list(
        &self,
        models: &Models,
        width: f32,
        height: f32,
        cx: &mut Context<Settings>,
    ) -> gpui::Div {
        let parts = models.slots(&self.layout);
        let total = parts.len();
        let mut shown = 0;
        let mut entries = column().id("layout-elements").flex_1().min_h_0();
        // Przy wielu urządzeniach wiersze są ciaśniejsze, zanim lista zacznie
        // się przewijać.
        let line = ((height - 58.) / total.max(1) as f32).clamp(22., 40.);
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
                    window.focus(&view.map.focus, cx);
                    view.map.selection = part;
                    if !view.map.layout.get(part).visible {
                        view.map.toggle(part);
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
                .child(div().truncate().child(models.name(&self.layout, part)));
            entries = entries.child(
                navigation_style(row().id(format!("item-{part:?}")), selected)
                    .h(px(line))
                    .pr_0()
                    .gap_1()
                    .when(visible && !selected, |v| v.text_color(rgb(TEXT)))
                    .child(pick)
                    .child(
                        row()
                            .h(px(line.min(30.)))
                            .overflow_hidden()
                            .child(icon_button(
                                format!("display-{part:?}"),
                                symbol,
                                action,
                                true,
                                cx,
                                move |view, _| view.map.toggle(part),
                            )),
                    ),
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
            .when(total == 0, |v| v.child(hint(t!("layout.empty"))))
            .child(crate::spatial::scroll("layout-list", entries))
    }

    fn controls(&self, models: &Models, width: f32, cx: &mut Context<Settings>) -> gpui::Div {
        let part = self.selection;
        let p = self.layout.get(part);
        let is_narrow = width < 860.;
        let controls = row().h_full().gap_3().justify_between();
        if !models.has(&self.layout, part) {
            return controls.child(hint(t!("layout.none")));
        }
        if !p.visible {
            return controls.child(hint(t!("layout.none"))).child(button_with(
                "restore",
                Icon::Plus,
                models.name(&self.layout, part),
                true,
                cx,
                move |view, _| view.map.toggle(part),
            ));
        }
        let area = models.area(&self.layout, part);
        let mut controls = controls.child(
            row()
                .flex_1()
                .min_w_0()
                .gap_2()
                .child(icon(symbol_for(part.element), 18., ACCENT))
                .child(card_title(models.name(&self.layout, part)).truncate()),
        );
        for (i, (caption, value)) in [
            ("X", area.x),
            ("Y", area.y),
            (t!("layout.width"), area.width),
            (t!("layout.height"), area.height),
        ]
        .into_iter()
        .enumerate()
        {
            let press = |up: bool, cx: &mut Context<Settings>| {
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
                        view.map
                            .change(|layout| change_by(layout, part, dx, dy, edit));
                    },
                )
            };
            controls = controls.child(
                column()
                    .flex_none()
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
                                    .w(px(if is_narrow { 44. } else { 56. }))
                                    .text_center()
                                    .child(ngine_core::i18n::decimal(centimeters(value), 1)),
                            )
                            .child(press(true, cx)),
                    ),
            );
        }
        let is_changed = (p.width, p.height) != part.element.size();
        let restore = move |view: &mut Settings, _: &mut Context<Settings>| {
            view.map.change(|layout| restore_size(layout, part))
        };
        let title = t!("layout.real_size");
        controls.child(if is_narrow {
            icon_button("real-size", Icon::Frame, title, is_changed, cx, restore)
        } else {
            button("real-size", title, is_changed, cx, restore).into_any_element()
        })
    }

    fn board(
        &self,
        models: &Models,
        scale: f32,
        age: Option<f32>,
        frame: &desk::SyncFrame,
        cx: &mut Context<Settings>,
    ) -> gpui::Div {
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
        for part in layers(models, &self.layout) {
            let selected = self.selection == part;
            let grip = move |resize: bool| {
                move |view: &mut Settings,
                      event: &MouseDownEvent,
                      window: &mut Window,
                      cx: &mut Context<Settings>| {
                    window.focus(&view.map.focus, cx);
                    view.map.start_drag(part, resize, event.position);
                    cx.stop_propagation();
                    cx.notify();
                }
            };
            let is_in_use = frame.layout.get(part).visible;
            let light = match age {
                _ if !is_in_use => Light::Plain(TRACK),
                Some(age) => Light::Plain(wave_color(&self.layout, part, age)),
                None => Light::studio(frame, part),
            };
            let tile = figure(models, &self.layout, part, scale, light)
                .when(!is_in_use, |v| v.opacity(0.52))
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
        let origin = self.layout.keyboard(3., 2.);
        pulse_ring(map, scale, age.map(|age| desk::Impulse { origin, age }))
    }
}

const GAP: f32 = 16.;
/// Szerokość listy elementów, gdy w oknie jest ciasno i gdy zostaje miejsce.
const LIST: (f32, f32) = (252., 420.);

const TOOLBAR: f32 = 36.;
const CONTROLS: f32 = 82.;
/// Odstęp mapy od paska narzędzi i od pól pod nią.
const SPACE: f32 = 12.;

/// Skala mapy i szerokość listy dla podanego miejsca. Mapa rośnie razem
/// z oknem, a w ciasnym maleje, więc strony nie trzeba przewijać.
fn fit(width: f32, height: f32) -> (f32, f32) {
    let room = (width - GAP).max(1.);
    let list_min = LIST.0.min(room * 0.36);
    let height = (height - TOOLBAR - CONTROLS - 2. * SPACE).max(36.);
    let scale = ((room - list_min) / WIDTH).min(height / HEIGHT);
    (scale, (room - WIDTH * scale).clamp(list_min, LIST.1))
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
        Part::Gamepad => Icon::Gamepad,
    }
}

fn part_color(part: Part) -> u32 {
    match part {
        Part::Case | Part::Gpu | Part::Motherboard | Part::Ram | Part::Fan => 0x9b94ff,
        Part::Mouse | Part::Mousepad | Part::Keyboard => ACCENT,
        Part::Headset | Part::Speakers | Part::Microphone => VOICE,
        _ => CHAT,
    }
}

/// Kolor urządzenia podczas próby fali z klawisza W.
fn wave_color(layout: &Layout, part: Slot, age: f32) -> u32 {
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
}

impl Studio {
    pub(crate) fn draw(
        &mut self,
        frame: &desk::SyncFrame,
        window: &mut Window,
        cx: &mut Context<Settings>,
    ) -> impl IntoElement + use<> {
        let age = self
            .preview
            .map(|start| start.elapsed().as_secs_f32())
            .filter(|age| *age < desk::RIPPLE_LIFETIME);
        if age.is_some() {
            window.request_animation_frame();
        } else {
            self.preview = None;
        }
        let models = Models::connected(cx);
        if !models.has(&self.layout, self.selection)
            && let Some(first) = models.slots(&self.layout).first()
        {
            self.selection = *first;
        }
        // Zanim strona zmierzy swoje miejsce, wystarczy przybliżenie.
        let (width, height) = self.room.unwrap_or_else(|| {
            let viewport = window.viewport_size();
            let sidebar = if crate::in_hub(cx) { SIDEBAR_WIDTH } else { 0. };
            (
                viewport.width / px(1.) - sidebar - 48.,
                viewport.height / px(1.) - 230.,
            )
        });
        let (scale, side) = fit(width, height);
        let width = WIDTH * scale + side + GAP;
        let is_dimmed = layers(&models, &self.layout).any(|part| !frame.layout.get(part).visible);
        let note = if is_dimmed {
            t!("studio.map_hint")
        } else {
            t!("layout.drag")
        };
        let view = column()
            .w(px(width))
            .flex_none()
            .gap(px(SPACE))
            .child(self.toolbar(note, cx))
            .child(
                row()
                    .gap(px(GAP))
                    .child(self.list(&models, side, HEIGHT * scale, cx))
                    .child(self.board(&models, scale, age, frame, cx)),
            )
            .child(
                panel_box()
                    .h(px(CONTROLS))
                    .flex_none()
                    .px_3()
                    .py_2()
                    .child(self.controls(&models, width, cx)),
            );
        let entity = cx.entity();
        let ruler = canvas(
            move |bounds, _, cx| {
                let room = (bounds.size.width / px(1.), bounds.size.height / px(1.));
                if entity.read(cx).map.room != Some(room) {
                    // W trakcie rysowania nie wolno zlecić kolejnej klatki.
                    cx.defer(move |cx| {
                        entity.update(cx, |view, cx| {
                            view.map.room = Some(room);
                            cx.notify();
                        });
                    });
                }
            },
            |_, _, _, _| {},
        )
        .absolute()
        .size_full();
        div()
            .id("studio")
            .relative()
            .w_full()
            .flex_1()
            .min_h_0()
            .overflow_hidden()
            .child(ruler)
            .track_focus(&self.focus)
            .on_key_down(
                cx.listener(|view, event: &KeyDownEvent, window, cx| {
                    view.map.key(event, window, cx)
                }),
            )
            .on_mouse_move(cx.listener(move |view, event: &MouseMoveEvent, _, cx| {
                view.map.drag(event, scale, cx)
            }))
            .on_mouse_up(
                MouseButton::Left,
                cx.listener(|view, _: &MouseUpEvent, _, cx| {
                    if view.map.drag.is_some() {
                        view.map.finish_drag();
                        cx.notify();
                    }
                }),
            )
            .child(div().flex().justify_center().child(view))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::devices::{
        DeviceKind, Report,
        tests::{DPI, USB_RGB, mouse, organize},
    };

    fn device(kind: DeviceKind, id: &str, generic: bool) -> Report {
        let mut report = mouse(if generic { &USB_RGB } else { &DPI }, id);
        report.device.kind = kind;
        report.device.shared_rgb = true;
        report.device.name = "Twin".into();
        report
    }

    #[test]
    fn a_replacement_never_inherits_a_usb_targets_place_or_group() {
        for kind in [
            DeviceKind::Mouse,
            DeviceKind::Strip,
            DeviceKind::Keyboard,
            DeviceKind::Mousepad,
        ] {
            let part = kind.art();
            let mut library = desk::studio::Library::default();
            let layout = &mut library.active_mut().layout;
            layout.set_visible(part, true);
            let first = device(kind, "a", true);
            let second = device(kind, "b", true);
            assign_instances(layout, &organize(vec![first.clone()]));
            let a = layout.slots(part).next().unwrap();
            assert_eq!(layout.instance_id(a), Some("a"));
            layout.move_to(a, 29., 11.);
            let saved = layout.get(a);
            let group = library.add_group("Selected").unwrap();
            assert!(library.toggle_member(group, a));
            assert!(library.toggle_group(group));
            for reports in [
                vec![second.clone()],
                vec![first.clone(), second.clone()],
                vec![],
                vec![second.clone()],
                vec![second, first],
            ] {
                assign_instances(&mut library.active_mut().layout, &organize(reports));
                let active = library.effective_layout();
                assert_eq!(active.slots(part).count(), 2);
                assert_eq!(active.get(a), saved);
                assert!(active.includes(part, Some("a")));
                assert!(!active.includes(part, Some("b")));
            }
        }
    }

    #[test]
    fn shared_positions_split_only_when_usb_rgb_is_present_and_keep_both_ids() {
        for kind in [DeviceKind::Keyboard, DeviceKind::Mousepad] {
            let part = kind.art();
            let mut layout = Layout::default();
            let brand = device(kind, "brand", false);
            let other = device(kind, "other", false);
            let usb = device(kind, "rgb", true);
            assign_instances(&mut layout, &organize(vec![brand.clone(), other]));
            assert!(layout.slots(part).eq([Slot::from(part)]));
            layout.move_to(part, 30., 12.);
            assign_instances(&mut layout, &organize(vec![brand.clone(), usb.clone()]));
            let slot = layout
                .slots(part)
                .find(|&s| layout.instance_id(s) == Some("brand"))
                .unwrap();
            assert_eq!(layout.get(slot), layout.get(part));
            layout.move_to(slot, 33., 8.);
            let saved = layout.get(slot);
            for reports in [vec![brand.clone()], vec![usb.clone()], vec![usb, brand]] {
                assign_instances(&mut layout, &organize(reports));
                assert_eq!(layout.slots(part).count(), 2);
                assert_eq!(layout.instance_id(slot), Some("brand"));
                assert_eq!(layout.get(slot), saved);
            }
        }
    }

    #[test]
    fn dedicated_mouse_drivers_keep_their_existing_model_reconciliation() {
        let mut layout = Layout::default();
        layout.assign(Part::Mouse, "cable", "Logitech G502 HERO");
        let mut report = device(DeviceKind::Mouse, "radio", false);
        report.device.name = "G502 HERO Gaming Mouse".into();
        assign_instances(&mut layout, &organize(vec![report]));
        assert_eq!(layout.slots(Part::Mouse).count(), 1);
        assert!(layout.includes(Part::Mouse, Some("radio")));
    }

    #[test]
    fn a_keyboard_keeps_its_place_when_it_moves_to_the_receiver() {
        let mut layout = Layout::default();
        layout.assign(Part::Keyboard, "cable", "Keychron Q6 Ultra 8K");
        let slot = layout.slots(Part::Keyboard).next().unwrap();
        layout.move_to(slot, 30., 12.);
        let placed = layout.get(slot);
        let mut report = device(DeviceKind::Keyboard, "radio", false);
        report.device.name = "Keychron Q6 Ultra 8K (2.4 GHz)".into();
        assign_instances(&mut layout, &organize(vec![report]));
        assert_eq!(layout.slots(Part::Keyboard).count(), 1);
        assert!(layout.includes(Part::Keyboard, Some("radio")));
        assert_eq!(layout.get(slot), placed);
    }

    #[test]
    fn map_always_fits_the_window() {
        // Od najmniejszego okna, z nawigacją i bez, do ekranu 4K.
        for (width, height) in [
            (712., 330.),
            (932., 330.),
            (712., 480.),
            (1300., 840.),
            (2260., 1200.),
            (3560., 1900.),
        ] {
            let (scale, list) = fit(width, height);
            assert!(scale > 0. && list >= LIST.0.min(width * 0.35));
            let used = (
                WIDTH * scale + list + GAP,
                HEIGHT * scale + TOOLBAR + CONTROLS + 2. * SPACE,
            );
            assert!(used.0 <= width + 0.1 && used.1 <= height + 0.1);
            // Mapa bierze całe miejsce choć w jednym kierunku.
            assert!((used.0 - width).abs() < 0.1 || (used.1 - height).abs() < 0.1);
        }
        assert!(fit(712., 330.).0 * WIDTH > 300.);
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
    fn devices_with_a_fixed_shape_cannot_be_distorted() {
        let mut layout = Layout::default();
        for part in Part::ALL {
            let before = layout.get(part);
            change_by(&mut layout, part, -0.5, 0., Edit::Stretch);
            let after = layout.get(part);
            assert!(after.width < before.width, "{part:?}");
            let ratio = |p: Placement| p.width / p.height;
            let is_same = (ratio(after) - ratio(before)).abs() < 0.001;
            assert_eq!(is_same, part.keeps_shape(), "{part:?}");
            restore_size(&mut layout, part.into());
            let restored = layout.get(part);
            assert_eq!((restored.width, restored.height), part.size());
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
        let models = Models::sample(&[Part::Case, Part::Motherboard]);
        let parts = layers(&models, &layout).collect::<Vec<_>>();
        let rank = |part| parts.iter().position(|p| p.element == part).unwrap();
        assert!(rank(Part::Case) < rank(Part::Motherboard));
    }
}
