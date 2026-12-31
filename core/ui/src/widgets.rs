//! Wspólne kontrolki okna.

use ngine_core::i18n::label as localize;
use std::rc::Rc;
use std::time::Instant;

use gpui::{
    AnyElement, AppContext, Context, FontWeight, HitboxBehavior, InteractiveElement, IntoElement,
    MouseButton, MouseDownEvent, MouseMoveEvent, MouseUpEvent, ParentElement, Pixels, Render,
    SharedString, StatefulInteractiveElement, Styled, Window, anchored, canvas, deferred, div,
    linear_color_stop, linear_gradient, prelude::FluentBuilder, px, relative, rgb, rgba,
};
use ngine_core::config::Rgb;

use crate::field::Field;
use crate::field::text_field;
pub use crate::icons::{Icon, icon};
use crate::spatial::{Spatial, scroll};

mod battery;
pub(crate) use battery::{battery_indicator, large_battery};

pub const BACKGROUND: u32 = 0x0e0f11;
pub const SIDEBAR: u32 = 0x090a0b;
pub const CARD: u32 = 0x16181b;
pub const RAISED: u32 = 0x22252a;
pub const LINE: u32 = 0x272a30;
pub const TRACK: u32 = 0x343840;
pub const TEXT: u32 = 0xeef0f2;
pub const TEXT_DIM: u32 = 0x9ba1ab;
pub const TEXT_FAINT: u32 = 0x666c76;
/// Kolor Gry i całego programu.
pub const ACCENT: u32 = 0xff6b2c;
/// Kolor Czatu.
pub const CHAT: u32 = 0x3fb8f0;
/// Kolor mikrofonu.
pub(crate) const GOOD_RGB: Rgb = Rgb(90, 216, 166);
pub const VOICE: u32 = hex(GOOD_RGB);
pub const WARNING: u32 = 0xf2b84b;
pub const DANGER: u32 = 0xf04e46;
/// Świecący piksel ekranu OLED.
pub const OLED: u32 = 0xe9f2ff;
/// Krój tablic przyrządów: tytuły i liczby.
pub const DISPLAY: &str = if cfg!(windows) {
    "Bahnschrift"
} else {
    ".SystemUIFont"
};
pub const BODY_FONT: &str = if cfg!(windows) {
    "Segoe UI"
} else {
    ".SystemUIFont"
};

/// Równe kolumny, np. bajty w raporcie.
pub const MONO_FONT: &str = if cfg!(windows) {
    "Consolas"
} else {
    "monospace"
};

const KNOB: f32 = 14.0;

pub const GOOD: u32 = VOICE;

/// Stan kontrolek należy do widoku. Dwa panele nie dzielą fokusu ani otwartych menu.
pub struct Controls<P> {
    pub dragging: Option<SharedString>,
    pub menu: Option<SharedString>,
    pub menu_closed: Option<(SharedString, Instant)>,
    pub focus: gpui::FocusHandle,
    pub field: Option<Field<P>>,
    pub hsv: [f32; 3],
    pub(crate) expanded: Option<SharedString>,
    pub(crate) favorite_failed: bool,
}

impl<P: 'static> Controls<P> {
    pub fn new(cx: &mut Context<P>) -> Self {
        Self {
            dragging: None,
            menu: None,
            menu_closed: None,
            focus: cx.focus_handle(),
            field: None,
            hsv: [0.0; 3],
            expanded: None,
            favorite_failed: false,
        }
    }

    pub fn toggle_menu(&mut self, id: &SharedString) {
        let open = self.menu.as_ref() == Some(id);
        let just_closed = self.menu_closed.take().is_some_and(|(closed, at)| {
            closed == *id && at.elapsed() < std::time::Duration::from_millis(300)
        });
        self.menu = (!open && !just_closed).then(|| id.clone());
    }
}

pub trait WidgetHost: Sized + 'static + std::ops::DerefMut<Target = Controls<Self>> {}
impl<P: 'static + std::ops::DerefMut<Target = Controls<P>>> WidgetHost for P {}

pub fn column() -> gpui::Div {
    div().flex().flex_col()
}

pub fn row() -> gpui::Div {
    div().flex().items_center()
}

/// Kolor z przezroczystością 0.0–1.0.
pub fn faded(color: u32, alpha: f32) -> gpui::Rgba {
    rgba(color << 8 | (alpha.clamp(0.0, 1.0) * 255.0) as u32)
}

/// Nagłówek strony. Po prawej jest miejsce na najważniejsze przyciski.
pub fn heading(title: &'static str, note: impl Into<SharedString>) -> gpui::Div {
    row().justify_between().gap_4().pb_1().child(
        column()
            .min_w_0()
            .child(
                div()
                    .font_family(DISPLAY)
                    .text_size(px(26.0))
                    .line_height(px(32.0))
                    .child(title),
            )
            .child(div().text_color(rgb(TEXT_DIM)).child(note.into())),
    )
}

pub fn panel_box() -> gpui::Div {
    column()
        .gap_4()
        .p(px(18.0))
        .rounded_xl()
        .border_1()
        .border_color(rgb(LINE))
        .bg(rgb(CARD))
}

/// Ramka z tytułem, która trzyma razem jedną sprawę.
pub fn card(title: impl Into<SharedString>) -> gpui::Div {
    panel_box().child(card_title(title))
}

pub fn card_title(title: impl Into<SharedString>) -> gpui::Div {
    div()
        .font_weight(FontWeight::SEMIBOLD)
        .text_size(px(15.0))
        .child(title.into())
}

/// Tytuł ramki z czymś po prawej.
pub fn card_with(title: impl Into<SharedString>, side: impl IntoElement) -> gpui::Div {
    panel_box().child(
        row()
            .justify_between()
            .gap_3()
            .child(card_title(title))
            .child(side),
    )
}

pub fn divider() -> gpui::Div {
    div().h(px(1.0)).w_full().bg(rgb(LINE))
}

pub fn hint(text: impl Into<SharedString>) -> gpui::Div {
    div()
        .text_xs()
        .line_height(px(17.0))
        .text_color(rgb(TEXT_DIM))
        .child(text.into())
}

pub fn warning(text: impl Into<SharedString>) -> gpui::Div {
    hint(text).text_color(rgb(WARNING))
}

/// Wyróżniona uwaga na całą szerokość.
pub fn banner(text: impl Into<SharedString>) -> gpui::Div {
    row()
        .gap_4()
        .justify_between()
        .p_3()
        .rounded_lg()
        .border_1()
        .border_color(faded(WARNING, 0.35))
        .bg(faded(WARNING, 0.08))
        .child(div().min_w_0().text_color(rgb(WARNING)).child(text.into()))
}

/// Podpis nad kontrolką.
pub fn labeled(label: impl Into<SharedString>, control: impl IntoElement) -> gpui::Div {
    column()
        .gap_1p5()
        .min_w_0()
        .child(div().text_color(rgb(TEXT_DIM)).child(label.into()))
        .child(control)
}

pub struct Tip(SharedString);

impl Render for Tip {
    fn render(&mut self, window: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        div()
            .max_w((window.viewport_size().width - px(20.)).clamp(px(1.), px(360.)))
            .whitespace_normal()
            .px_2()
            .py_1()
            .rounded_md()
            .border_1()
            .border_color(rgb(TRACK))
            .bg(rgb(RAISED))
            .text_color(rgb(TEXT))
            .text_xs()
            .font_family(BODY_FONT)
            .child(self.0.clone())
    }
}

pub(crate) fn tooltip(text: SharedString, cx: &mut gpui::App) -> gpui::AnyView {
    cx.new(|_| Tip(text)).into()
}

#[derive(Clone, Copy, PartialEq)]
pub enum Weight {
    Plain,
    Primary,
}

/// Przycisk akcji także dla okien dialogowych i akcji wymagających dostępu do Window.
pub fn action_style(
    element: gpui::Stateful<gpui::Div>,
    symbol: Option<Icon>,
    weight: Weight,
    enabled: bool,
) -> gpui::Stateful<gpui::Div> {
    let (back, over, ink) = match weight {
        Weight::Plain => (RAISED, TRACK, TEXT),
        Weight::Primary => (ACCENT, 0xff8450, 0x1b0b03),
    };
    let button = element
        .flex_none()
        .justify_center()
        .gap_2()
        .px_3()
        .h(px(34.0))
        .rounded_md()
        .bg(rgb(back))
        .text_color(rgb(ink))
        .whitespace_nowrap()
        .when(weight == Weight::Primary, |this| {
            this.font_weight(FontWeight::SEMIBOLD)
        })
        .when(!enabled, |this| this.opacity(0.4))
        .when(enabled, |this| {
            this.cursor_pointer()
                .hover(move |style| style.bg(rgb(over)))
        });
    button.children(symbol.map(|symbol| icon(symbol, 16., ink)))
}

fn any_button<P: 'static>(
    id: SharedString,
    symbol: Option<Icon>,
    label: SharedString,
    weight: Weight,
    enabled: bool,
    cx: &mut Context<P>,
    click: impl Fn(&mut P, &mut Context<P>) + 'static,
) -> AnyElement {
    action_style(row().enabled_id(id, enabled, cx), symbol, weight, enabled)
        .when(enabled, |this| {
            this.on_click(cx.listener(move |panel, _, _, cx| {
                click(panel, cx);
                cx.notify();
            }))
        })
        .child(label)
        .into_any_element()
}

pub fn button<P: 'static>(
    id: impl Into<SharedString>,
    label: impl Into<SharedString>,
    enabled: bool,
    cx: &mut Context<P>,
    click: impl Fn(&mut P, &mut Context<P>) + 'static,
) -> AnyElement {
    any_button(
        id.into(),
        None,
        label.into(),
        Weight::Plain,
        enabled,
        cx,
        click,
    )
}

pub fn button_with<P: 'static>(
    id: impl Into<SharedString>,
    symbol: Icon,
    label: impl Into<SharedString>,
    enabled: bool,
    cx: &mut Context<P>,
    click: impl Fn(&mut P, &mut Context<P>) + 'static,
) -> AnyElement {
    let (id, label) = (id.into(), label.into());
    any_button(id, Some(symbol), label, Weight::Plain, enabled, cx, click)
}

pub fn primary<P: 'static>(
    id: impl Into<SharedString>,
    symbol: Icon,
    label: impl Into<SharedString>,
    cx: &mut Context<P>,
    click: impl Fn(&mut P, &mut Context<P>) + 'static,
) -> AnyElement {
    let (id, label) = (id.into(), label.into());
    any_button(id, Some(symbol), label, Weight::Primary, true, cx, click)
}

/// Gwiazdka na kafelku: kliknięcie nie wybiera samego kafelka.
pub fn toggle_icon<P: 'static>(
    id: impl Into<SharedString>,
    symbol: Icon,
    tip: impl Into<SharedString>,
    on: bool,
    cx: &mut Context<P>,
    toggle: impl Fn(&mut P, &mut Context<P>) + 'static,
) -> AnyElement {
    let tip = tip.into();
    row()
        .spatial_id(id.into(), cx)
        .flex_none()
        .justify_center()
        .size(px(26.0))
        .rounded_md()
        .cursor_pointer()
        .when(!on, |this| this.opacity(0.55))
        .hover(|style| style.bg(rgb(TRACK)).opacity(1.))
        .on_click(cx.listener(move |panel, _, _, cx| {
            cx.stop_propagation();
            toggle(panel, cx);
            cx.notify();
        }))
        .tooltip(move |_, cx| cx.new(|_| Tip(tip.clone())).into())
        .child(icon(symbol, 15.0, if on { ACCENT } else { TEXT_DIM }))
        .into_any_element()
}

/// Rzadziej używana część ustawień. Zwinięta pokazuje tytuł i swój stan,
/// a treść dokłada wywołujący, gdy jest otwarta.
pub fn fold<P: 'static>(
    id: impl Into<SharedString>,
    title: impl Into<SharedString>,
    state: impl Into<SharedString>,
    open: bool,
    cx: &mut Context<P>,
    toggle: impl Fn(&mut P, &mut Context<P>) + 'static,
) -> gpui::Div {
    let head = row()
        .spatial_id(id.into(), cx)
        .justify_between()
        .gap_3()
        .cursor_pointer()
        .on_click(cx.listener(move |panel, _, _, cx| {
            toggle(panel, cx);
            cx.notify();
        }))
        .child(card_title(title).flex_none())
        .child(
            row()
                .min_w_0()
                .gap_2()
                .child(hint(state).truncate())
                .child(icon(
                    if open { Icon::Down } else { Icon::Right },
                    15.0,
                    TEXT_DIM,
                )),
        );
    panel_box().py(px(13.0)).child(head)
}

/// Sama ikona, a jej nazwa pokazuje się po najechaniu.
pub fn icon_button<P: 'static>(
    id: impl Into<SharedString>,
    symbol: Icon,
    tip: impl Into<SharedString>,
    enabled: bool,
    cx: &mut Context<P>,
    click: impl Fn(&mut P, &mut Context<P>) + 'static,
) -> AnyElement {
    let tip = tip.into();
    row()
        .enabled_id(id.into(), enabled, cx)
        .flex_none()
        .justify_center()
        .size(px(30.0))
        .rounded_md()
        .when(!enabled, |this| this.opacity(0.3))
        .when(enabled, |this| {
            this.cursor_pointer()
                .hover(|style| style.bg(rgb(TRACK)))
                .on_click(cx.listener(move |panel, _, _, cx| {
                    click(panel, cx);
                    cx.notify();
                }))
        })
        .tooltip(move |_, cx| cx.new(|_| Tip(tip.clone())).into())
        .child(icon(symbol, 17.0, TEXT_DIM))
        .into_any_element()
}

fn toggle_mark(on: bool, color: u32) -> gpui::Div {
    div()
        .flex()
        .flex_none()
        .when(on, |this| this.justify_end())
        .w(px(38.0))
        .h(px(22.0))
        .p(px(3.0))
        .rounded_full()
        .bg(rgb(if on { color } else { TRACK }))
        .child(
            div()
                .size(px(16.0))
                .rounded_full()
                .bg(rgb(if on { 0xffffff } else { TEXT_DIM })),
        )
}

pub fn switch<P: 'static>(
    id: impl Into<SharedString>,
    label: impl Into<SharedString>,
    note: impl Into<SharedString>,
    on: bool,
    cx: &mut Context<P>,
    toggle: impl Fn(&mut P, &mut Context<P>) + 'static,
) -> AnyElement {
    switch_enabled(id, label, note, on, true, cx, toggle)
}

pub fn switch_enabled<P: 'static>(
    id: impl Into<SharedString>,
    label: impl Into<SharedString>,
    note: impl Into<SharedString>,
    on: bool,
    enabled: bool,
    cx: &mut Context<P>,
    toggle: impl Fn(&mut P, &mut Context<P>) + 'static,
) -> AnyElement {
    let note = note.into();
    row()
        .enabled_id(id.into(), enabled, cx)
        .justify_between()
        .gap_4()
        .when(!enabled, |view| view.opacity(0.4))
        .when(enabled, |view| {
            view.cursor_pointer()
                .on_click(cx.listener(move |panel, _, _, cx| {
                    toggle(panel, cx);
                    cx.notify();
                }))
        })
        .child(
            column()
                .min_w_0()
                .child(label.into())
                .when(!note.is_empty(), |this| this.child(hint(note))),
        )
        .child(toggle_mark(on, ACCENT))
        .into_any_element()
}

/// Sam przełącznik, bez podpisu.
pub fn toggle<P: 'static>(
    id: impl Into<SharedString>,
    on: bool,
    cx: &mut Context<P>,
    toggle: impl Fn(&mut P, &mut Context<P>) + 'static,
) -> AnyElement {
    div()
        .spatial_id(id.into(), cx)
        .cursor_pointer()
        .on_click(cx.listener(move |panel, _, _, cx| {
            toggle(panel, cx);
            cx.notify();
        }))
        .child(toggle_mark(on, ACCENT))
        .into_any_element()
}

/// Wybór pojedynczej wartości. Wąskie panele zawijają kolejne opcje.
pub use tiles as choices;

pub fn tiles<P: 'static, T: Copy + PartialEq + 'static>(
    id: &str,
    current: T,
    options: &[(T, &'static str)],
    cx: &mut Context<P>,
    pick: impl Fn(&mut P, T, &mut Context<P>) + 'static,
) -> AnyElement {
    let pick = Rc::new(pick);
    let tiles: Vec<_> = options
        .iter()
        .enumerate()
        .map(|(n, (value, name))| {
            let (value, pick) = (*value, pick.clone());
            tile(
                format!("{id}-{n}"),
                localize(name),
                value == current,
                cx,
                move |panel, cx| {
                    pick(panel, value, cx);
                },
            )
        })
        .collect();
    div()
        .flex()
        .flex_wrap()
        .gap_2()
        .children(tiles)
        .into_any_element()
}

pub fn tile<P: 'static>(
    id: impl Into<SharedString>,
    name: impl Into<SharedString>,
    selected: bool,
    cx: &mut Context<P>,
    pick: impl Fn(&mut P, &mut Context<P>) + 'static,
) -> AnyElement {
    tile_content(id, name.into(), selected, cx, pick)
}

/// Ramka kafelka bez ustalonej wysokości, np. dla próbki efektu.
pub fn tile_box<P: 'static>(
    id: impl Into<SharedString>,
    selected: bool,
    cx: &mut Context<P>,
) -> gpui::Stateful<gpui::Div> {
    choice_style(div().spatial_id(id.into(), cx), selected).p_2()
}

/// Wspólna ramka wyboru dla tekstu, miniaturek, klawiszy i próbek efektów.
pub fn choice_style(
    element: gpui::Stateful<gpui::Div>,
    selected: bool,
) -> gpui::Stateful<gpui::Div> {
    element
        .rounded_md()
        .border_1()
        .cursor_pointer()
        .border_color(rgb(if selected { ACCENT } else { LINE }))
        .when(selected, |this| {
            this.bg(faded(ACCENT, 0.14)).text_color(rgb(TEXT))
        })
        .when(!selected, |this| {
            this.text_color(rgb(TEXT_DIM))
                .hover(|style| style.bg(rgb(RAISED)).text_color(rgb(TEXT)))
        })
}

/// Ten sam kafelek z własną zawartością, np. próbką efektu.
pub fn tile_content<P: 'static>(
    id: impl Into<SharedString>,
    content: impl IntoElement,
    selected: bool,
    cx: &mut Context<P>,
    pick: impl Fn(&mut P, &mut Context<P>) + 'static,
) -> AnyElement {
    choice_style(row().spatial_id(id.into(), cx), selected)
        .h(px(32.0))
        .px_3()
        .justify_center()
        .whitespace_nowrap()
        .on_click(cx.listener(move |panel, _, _, cx| {
            pick(panel, cx);
            cx.notify();
        }))
        .child(content)
        .into_any_element()
}

const POPUP_MARGIN: Pixels = px(10.);
const POPUP_PADDING: Pixels = px(6.);

/// Coś, co wyskakuje nad stroną i znika po kliknięciu obok.
pub fn popover<P: WidgetHost>(
    id: &SharedString,
    content: impl IntoElement,
    cx: &mut Context<P>,
) -> AnyElement {
    let closed = id.clone();
    div()
        .absolute()
        .top(px(38.0))
        .left_0()
        .child(
            deferred(
                anchored().snap_to_window_with_margin(POPUP_MARGIN).child(
                    column()
                        .id(SharedString::from(format!("{id}-okno")))
                        .whitespace_normal()
                        .min_w_0()
                        .occlude()
                        .p(POPUP_PADDING)
                        .rounded_lg()
                        .border_1()
                        .border_color(rgb(TRACK))
                        .bg(rgb(RAISED))
                        .shadow_lg()
                        .on_mouse_down_out(cx.listener(move |panel, _, _, cx| {
                            if panel.menu.as_ref() == Some(&closed) {
                                panel.menu = None;
                                panel.menu_closed = Some((closed.clone(), Instant::now()));
                                cx.notify();
                            }
                        }))
                        .child(content),
                ),
            )
            .with_priority(1),
        )
        .into_any_element()
}

#[derive(IntoElement)]
struct SelectList {
    id: SharedString,
    items: Vec<gpui::Stateful<gpui::Div>>,
}

// Kotwica może przesunąć menu, ale nie zmniejszy go przy krawędzi okna.
// Przed obliczeniem łamania tekstu uwzględnij oba marginesy, ramkę i odstępy.
fn menu_extent(viewport: Pixels, limit: Pixels) -> Pixels {
    (viewport - (POPUP_MARGIN + POPUP_PADDING + px(1.)) * 2.).clamp(px(1.), limit)
}

impl gpui::RenderOnce for SelectList {
    fn render(self, window: &mut Window, _: &mut gpui::App) -> impl IntoElement {
        let viewport = window.viewport_size();
        let width = menu_extent(viewport.width, px(460.));
        let list = column()
            .id(SharedString::from(format!("{}-lista", self.id)))
            .min_w(width.min(px(260.)))
            .max_w(width)
            .max_h(menu_extent(viewport.height, px(300.)))
            .children(self.items);
        scroll(format!("{}-przewijanie", self.id), list)
    }
}

/// Lista rozwijana.
pub fn select<P: WidgetHost>(
    id: impl Into<SharedString>,
    label: impl Into<SharedString>,
    current: impl Into<SharedString>,
    options: Vec<SharedString>,
    panel: &P,
    cx: &mut Context<P>,
    pick: impl Fn(&mut P, usize, &mut Context<P>) + 'static,
) -> AnyElement {
    let current = current.into();
    let index = options.iter().position(|name| name == &current);
    select_marked(id, label, (current, index), options, panel, cx, pick)
}

/// W menu urządzeń powtarzające się etykiety nie są tożsamością wyboru.
pub(crate) fn select_marked<P: WidgetHost>(
    id: impl Into<SharedString>,
    label: impl Into<SharedString>,
    (current, index): (SharedString, Option<usize>),
    options: Vec<SharedString>,
    panel: &P,
    cx: &mut Context<P>,
    pick: impl Fn(&mut P, usize, &mut Context<P>) + 'static,
) -> AnyElement {
    let (id, label): (SharedString, SharedString) = (id.into(), label.into());
    let open = panel.menu.as_ref() == Some(&id);
    let pick = Rc::new(pick);
    let list = open.then(|| {
        let items: Vec<_> = options
            .into_iter()
            .enumerate()
            .map(|(n, name)| {
                let pick = pick.clone();
                let selected = Some(n) == index;
                row()
                    .spatial_id(SharedString::from(format!("{id}-{n}")), cx)
                    .flex_none()
                    .justify_between()
                    .gap_4()
                    .pl_2()
                    .pr_4()
                    .py_1p5()
                    .rounded_md()
                    .cursor_pointer()
                    .hover(|style| style.bg(rgb(TRACK)))
                    .on_click(cx.listener(move |panel, _, _, cx| {
                        panel.menu = None;
                        pick(panel, n, cx);
                        cx.notify();
                    }))
                    .child(div().min_w_0().flex_1().whitespace_normal().child(name))
                    .children(selected.then(|| icon(Icon::Check, 15.0, ACCENT)))
            })
            .collect();
        let list = SelectList {
            id: id.clone(),
            items,
        };
        popover(&id, list, cx)
    });
    let toggled = id.clone();
    let control = div()
        .relative()
        .child(
            row()
                .spatial_id(id, cx)
                .justify_between()
                .gap_2()
                .h(px(34.0))
                .px_3()
                .rounded_md()
                .border_1()
                .border_color(rgb(if open { ACCENT } else { LINE }))
                .bg(rgb(BACKGROUND))
                .cursor_pointer()
                .hover(|style| style.border_color(rgb(TRACK)))
                .on_click(cx.listener(move |panel, _, _, cx| {
                    panel.toggle_menu(&toggled);
                    cx.notify();
                }))
                .child(div().min_w_0().truncate().child(current))
                .child(icon(Icon::Down, 14.0, TEXT_DIM)),
        )
        .children(list);
    if label.is_empty() {
        control.into_any_element()
    } else {
        labeled(label, control).into_any_element()
    }
}

/// Przeciąganie w prostokącie. `change` dostaje położenie 0.0–1.0 w obu osiach.
/// `inset` to margines, na którym uchwyt nie wystaje poza kontrolkę.
pub fn drag_area<P: WidgetHost>(
    id: SharedString,
    inset: f32,
    panel: &P,
    cx: &mut Context<P>,
    change: impl Fn(&mut P, (f32, f32), &mut Context<P>) + 'static,
) -> impl IntoElement {
    let dragging = panel.dragging.as_ref() == Some(&id);
    let entity = cx.entity();
    let change = Rc::new(change);
    canvas(
        |bounds, window, _| window.insert_hitbox(bounds, HitboxBehavior::Normal),
        move |bounds, hitbox, window, _| {
            let ratio = move |at: gpui::Point<Pixels>| {
                let part = |at: Pixels, start: Pixels, size: Pixels| {
                    ((at - start - px(inset)) / (size - px(2.0 * inset)).max(px(1.0)))
                        .clamp(0.0, 1.0)
                };
                (
                    part(at.x, bounds.origin.x, bounds.size.width),
                    part(at.y, bounds.origin.y, bounds.size.height),
                )
            };
            window.on_mouse_event({
                let (entity, change, id) = (entity.clone(), change.clone(), id.clone());
                move |event: &MouseDownEvent, phase, window, cx| {
                    let ours = event.button == MouseButton::Left && hitbox.is_hovered(window);
                    if phase.bubble() && ours {
                        entity.update(cx, |panel, cx| {
                            panel.dragging = Some(id.clone());
                            change(panel, ratio(event.position), cx);
                            cx.notify();
                        });
                    }
                }
            });
            if !dragging {
                return;
            }
            window.on_mouse_event({
                let entity = entity.clone();
                move |event: &MouseMoveEvent, phase, _, cx| {
                    if phase.bubble() && event.pressed_button == Some(MouseButton::Left) {
                        entity.update(cx, |panel, cx| {
                            change(panel, ratio(event.position), cx);
                            cx.notify();
                        });
                    }
                }
            });
            stop_dragging(entity, window);
        },
    )
    // Bez położenia pole trafia za poprzednie dziecko, czyli poza kontrolkę.
    .absolute()
    .top_0()
    .left_0()
    .size_full()
}

pub fn stop_dragging<P: WidgetHost>(entity: gpui::Entity<P>, window: &mut gpui::Window) {
    window.on_mouse_event(move |_: &MouseUpEvent, phase, _, cx| {
        if phase.bubble() {
            entity.update(cx, |panel, cx| {
                panel.dragging = None;
                cx.notify();
            });
        }
    });
}

/// Suwak bez podpisu. Wartość biegnie od 0.0 do 1.0.
pub fn track<P: WidgetHost>(
    id: impl Into<SharedString>,
    value: f32,
    color: u32,
    panel: &P,
    cx: &mut Context<P>,
    change: impl Fn(&mut P, f32, &mut Context<P>) + 'static,
) -> AnyElement {
    track_step(id, value, 0.01, color, panel, cx, change)
}

/// A discrete slider advances one legal interval per arrow press.
pub fn track_step<P: WidgetHost>(
    id: impl Into<SharedString>,
    value: f32,
    step: f32,
    color: u32,
    panel: &P,
    cx: &mut Context<P>,
    change: impl Fn(&mut P, f32, &mut Context<P>) + 'static,
) -> AnyElement {
    let id = id.into();
    let value = value.clamp(0.0, 1.0);
    let held = panel.dragging.as_ref() == Some(&id);
    let change = Rc::new(change);
    let keyboard = change.clone();
    div()
        .spatial_id(id.clone(), cx)
        .rounded_md()
        .on_key_down(
            cx.listener(move |panel, event: &gpui::KeyDownEvent, _, cx| {
                let key = &event.keystroke;
                if key.modifiers.alt || key.modifiers.control {
                    return;
                }
                let step = if key.modifiers.shift {
                    step * 10.
                } else {
                    step
                };
                let next = match key.key.as_str() {
                    "left" => value - step,
                    "right" => value + step,
                    "home" => 0.,
                    "end" => 1.,
                    _ => return,
                };
                keyboard(panel, next.clamp(0., 1.), cx);
                cx.stop_propagation();
                cx.notify();
            }),
        )
        .h(px(22.0))
        .cursor_pointer()
        .child(
            div()
                .absolute()
                .top(px(9.0))
                .w_full()
                .h(px(4.0))
                .rounded_full()
                .bg(rgb(TRACK))
                .child(
                    div()
                        .w(px(KNOB))
                        .h_full()
                        .rounded_full()
                        .bg(rgb(if value > 0.0 { color } else { TRACK })),
                ),
        )
        .child(
            div()
                .absolute()
                .top(px(9.0))
                .left(px(KNOB / 2.0))
                .right(px(KNOB / 2.0))
                .h(px(4.0))
                .rounded_full()
                .child(
                    div()
                        .h_full()
                        .w(relative(value))
                        .rounded_full()
                        .bg(rgb(color)),
                )
                .child(
                    div()
                        .absolute()
                        .top(px(2.0 - KNOB / 2.0))
                        .left(relative(value))
                        .ml(px(-KNOB / 2.0))
                        .size(px(KNOB))
                        .rounded_full()
                        .border_2()
                        .border_color(rgb(color))
                        .bg(rgb(if held { color } else { CARD })),
                ),
        )
        .child(drag_area(
            id,
            KNOB / 2.0,
            panel,
            cx,
            move |panel, at, cx| {
                change(panel, at.0, cx);
            },
        ))
        .into_any_element()
}

/// Suwak z podpisem i wartością.
#[allow(clippy::too_many_arguments)]
pub fn slider<P: WidgetHost>(
    id: impl Into<SharedString>,
    label: impl Into<SharedString>,
    value: f32,
    text: impl Into<SharedString>,
    color: u32,
    panel: &P,
    cx: &mut Context<P>,
    change: impl Fn(&mut P, f32, &mut Context<P>) + 'static,
) -> AnyElement {
    column()
        .min_w_0()
        .child(
            row()
                .justify_between()
                .gap_2()
                .child(div().min_w_0().child(label.into()))
                .child(
                    div()
                        .flex_none()
                        .font_family(DISPLAY)
                        .text_color(rgb(TEXT_DIM))
                        .child(text.into()),
                ),
        )
        .child(track(id, value, color, panel, cx, change))
        .into_any_element()
}

/// Liczba z przyciskami minus i plus. Z klawiszem Shift krok jest ośmiokrotny.
pub fn stepper<P: 'static>(
    id: &str,
    label: &'static str,
    value: i32,
    (low, high): (i32, i32),
    cx: &mut Context<P>,
    change: impl Fn(&mut P, i32, &mut Context<P>) + 'static,
) -> AnyElement {
    let change = Rc::new(change);
    let side = |symbol: Icon, step: i32, cx: &mut Context<P>| {
        let change = change.clone();
        row()
            .spatial_id(SharedString::from(format!("{id}{step}")), cx)
            .justify_center()
            .size(px(26.0))
            .rounded(px(5.0))
            .cursor_pointer()
            .hover(|style| style.bg(rgb(TRACK)))
            .on_click(cx.listener(move |panel, event: &gpui::ClickEvent, _, cx| {
                let step = if event.modifiers().shift {
                    step * 8
                } else {
                    step
                };
                change(panel, (value + step).clamp(low, high), cx);
                cx.notify();
            }))
            .child(icon(symbol, 13.0, TEXT_DIM))
    };
    row()
        .justify_between()
        .gap_2()
        .child(div().text_color(rgb(TEXT_DIM)).child(label))
        .child(
            row()
                .p(px(3.0))
                .rounded_md()
                .bg(rgb(BACKGROUND))
                .child(side(Icon::Minus, -1, cx))
                .child(
                    div()
                        .w(px(40.0))
                        .text_center()
                        .font_family(DISPLAY)
                        .child(value.to_string()),
                )
                .child(side(Icon::Plus, 1, cx)),
        )
        .into_any_element()
}

/// Wskaźnik poziomu od -60 do 0 dBFS.
pub fn meter(db: f32, color: u32) -> gpui::Div {
    let level = ((db + 60.0) / 60.0).clamp(0.0, 1.0);
    let color = if db > -1.0 { WARNING } else { color };
    div()
        .h(px(5.0))
        .w_full()
        .rounded_full()
        .bg(rgb(BACKGROUND))
        .child(
            div()
                .h_full()
                .w(relative(level))
                .rounded_full()
                .bg(linear_gradient(
                    90.0,
                    linear_color_stop(faded(color, 0.35), 0.0),
                    linear_color_stop(rgb(color), 1.0),
                )),
        )
}

pub const fn hex(color: Rgb) -> u32 {
    (color.0 as u32) << 16 | (color.1 as u32) << 8 | color.2 as u32
}

pub const PALETTE: [Rgb; 12] = [
    Rgb(255, 255, 255),
    Rgb(255, 0, 0),
    Rgb(255, 60, 0),
    Rgb(255, 140, 0),
    Rgb(255, 220, 0),
    Rgb(120, 255, 0),
    Rgb(0, 255, 60),
    Rgb(0, 255, 200),
    Rgb(0, 140, 255),
    Rgb(0, 20, 255),
    Rgb(130, 0, 255),
    Rgb(255, 0, 140),
];

/// Barwa, nasycenie i jasność, każde 0.0–1.0.
pub fn to_hsv(Rgb(r, g, b): Rgb) -> [f32; 3] {
    let [r, g, b] = [r, g, b].map(|c| c as f32 / 255.0);
    let (max, min) = (r.max(g).max(b), r.min(g).min(b));
    let span = max - min;
    let hue = if span == 0.0 {
        0.0
    } else if max == r {
        ((g - b) / span).rem_euclid(6.0)
    } else if max == g {
        (b - r) / span + 2.0
    } else {
        (r - g) / span + 4.0
    };
    let saturation = if max == 0.0 { 0.0 } else { span / max };
    [hue / 6.0, saturation, max]
}

pub fn from_hsv([h, s, v]: [f32; 3]) -> Rgb {
    Rgb(255, 255, 255).mix(Rgb::hue(h), s).scale(v)
}

/// Kolor: próbka, która otwiera próbnik.
/// Czerń przywraca wygaszanie zgodne ze starszymi profilami.
pub fn background_field<P: WidgetHost>(
    id: impl Into<SharedString>,
    current: Rgb,
    panel: &P,
    cx: &mut Context<P>,
    pick: impl Fn(&mut P, Rgb, &mut Context<P>) + 'static,
) -> gpui::Div {
    labeled(
        ngine_core::t!("hub.rgb.background"),
        color_field(id, current, panel, cx, pick),
    )
}

pub fn color_field<P: WidgetHost>(
    id: impl Into<SharedString>,
    current: Rgb,
    panel: &P,
    cx: &mut Context<P>,
    pick: impl Fn(&mut P, Rgb, &mut Context<P>) + 'static,
) -> AnyElement {
    let id: SharedString = id.into();
    let open = panel.menu.as_ref() == Some(&id);
    let pick = Rc::new(pick);
    let window = open.then(|| {
        let picker = picker(&id, current, panel, cx, pick);
        popover(&id, picker, cx)
    });
    let toggled = id.clone();
    div()
        .relative()
        .child(
            row()
                .spatial_id(id, cx)
                .gap_2()
                .h(px(34.0))
                .px_2()
                .rounded_md()
                .border_1()
                .border_color(rgb(if open { ACCENT } else { LINE }))
                .bg(rgb(BACKGROUND))
                .cursor_pointer()
                .hover(|style| style.border_color(rgb(TRACK)))
                .on_click(cx.listener(move |panel, _, _, cx| {
                    panel.hsv = to_hsv(current);
                    panel.toggle_menu(&toggled);
                    cx.notify();
                }))
                .child(div().size(px(20.0)).rounded(px(5.0)).bg(rgb(hex(current))))
                .child(
                    div()
                        .font_family(DISPLAY)
                        .text_color(rgb(TEXT_DIM))
                        .child(format!("#{:06X}", hex(current))),
                ),
        )
        .children(window)
        .into_any_element()
}

fn picker<P: WidgetHost>(
    id: &SharedString,
    current: Rgb,
    panel: &P,
    cx: &mut Context<P>,
    pick: Rc<impl Fn(&mut P, Rgb, &mut Context<P>) + 'static>,
) -> AnyElement {
    // Próbnik pamięta barwę, bo czerń i biel same jej nie mają.
    let hsv = if from_hsv(panel.hsv) == current {
        panel.hsv
    } else {
        to_hsv(current)
    };
    let [hue, saturation, value] = hsv;
    let part = |name: &str| SharedString::from(format!("{id}-{name}"));
    let mark = |x: f32, y: f32| {
        div()
            .absolute()
            .left(relative(x))
            .top(relative(y))
            .ml(px(-7.0))
            .mt(px(-7.0))
            .size(px(14.0))
            .rounded_full()
            .border_2()
            .border_color(rgb(0xffffff))
            .shadow_md()
    };
    let (square, strip) = (pick.clone(), pick.clone());
    let field = div()
        .relative()
        .h(px(150.0))
        .rounded_md()
        .bg(linear_gradient(
            90.0,
            linear_color_stop(rgb(0xffffff), 0.0),
            linear_color_stop(rgb(hex(Rgb::hue(hue))), 1.0),
        ))
        .child(
            div()
                .absolute()
                .size_full()
                .rounded_md()
                .bg(linear_gradient(
                    180.0,
                    linear_color_stop(rgba(0x00000000), 0.0),
                    linear_color_stop(rgba(0x000000ff), 1.0),
                )),
        )
        .child(mark(saturation, 1.0 - value))
        .child(drag_area(
            part("pole"),
            0.0,
            panel,
            cx,
            move |panel, (x, y), cx| {
                panel.hsv = [hue, x, 1.0 - y];
                square(panel, from_hsv(panel.hsv), cx);
            },
        ));
    let rainbow = (0..6).map(|n| {
        let edge = |n: u32| rgb(hex(Rgb::hue(n as f32 / 6.0)));
        div().flex_1().h_full().bg(linear_gradient(
            90.0,
            linear_color_stop(edge(n), 0.0),
            linear_color_stop(edge(n + 1), 1.0),
        ))
    });
    let hues = div()
        .relative()
        .h(px(14.0))
        .child(
            div()
                .flex()
                .size_full()
                .rounded_full()
                .overflow_hidden()
                .children(rainbow),
        )
        .child(mark(hue, 0.5))
        .child(drag_area(
            part("barwa"),
            0.0,
            panel,
            cx,
            move |panel, (x, _), cx| {
                // Pełny obrót to znowu czerwień, więc zatrzymujemy się tuż przed.
                panel.hsv = [x.min(0.999), saturation.max(0.02), value.max(0.02)];
                strip(panel, from_hsv(panel.hsv), cx);
            },
        ));
    let typed = pick.clone();
    column()
        .w(px(248.0))
        .p_2()
        .gap_3()
        .child(field)
        .child(hues)
        .child(swatches(
            &part("paleta"),
            current,
            cx,
            move |panel, color, cx| {
                panel.hsv = to_hsv(color);
                pick(panel, color, cx);
            },
        ))
        .child(text_field(
            part("kod"),
            &format!("#{:06X}", hex(current)),
            "#FF6B2C",
            panel,
            cx,
            move |panel, text, cx| {
                if let Some(color) = parse_hex(&text) {
                    panel.hsv = to_hsv(color);
                    typed(panel, color, cx);
                }
            },
        ))
        .into_any_element()
}

fn parse_hex(text: &str) -> Option<Rgb> {
    let digits = text.trim().trim_start_matches('#');
    let value = u32::from_str_radix(digits, 16).ok()?;
    (digits.len() == 6).then_some(Rgb((value >> 16) as u8, (value >> 8) as u8, value as u8))
}

pub(crate) fn swatches<P: 'static>(
    id: &str,
    current: Rgb,
    cx: &mut Context<P>,
    pick: impl Fn(&mut P, Rgb, &mut Context<P>) + 'static,
) -> AnyElement {
    let pick = Rc::new(pick);
    let tiles: Vec<_> = PALETTE
        .iter()
        .copied()
        .chain([Rgb(0, 0, 0), Rgb(20, 25, 72)])
        .enumerate()
        .map(|(n, color)| {
            let pick = pick.clone();
            div()
                .spatial_id(SharedString::from(format!("{id}-{n}")), cx)
                .size(px(26.0))
                .rounded_md()
                .border_2()
                .border_color(rgb(if color == current { TEXT } else { RAISED }))
                .bg(rgb(hex(color)))
                .cursor_pointer()
                .on_click(cx.listener(move |panel, _, _, cx| {
                    pick(panel, color, cx);
                    cx.notify();
                }))
        })
        .collect();
    div()
        .flex()
        .flex_wrap()
        .gap(px(7.0))
        .children(tiles)
        .into_any_element()
}

pub fn percent(value: f32) -> String {
    format!("{:.0}%", value * 100.0)
}

pub fn decibels(db: f32) -> String {
    let db = if db.abs() < 0.05 { 0.0 } else { db };
    let sign = if db > 0.0 { "+" } else { "" };
    format!("{sign}{} dB", ngine_core::i18n::decimal(db, 1))
}

pub fn milliseconds(ms: f32) -> String {
    format!("{} ms", ngine_core::i18n::decimal(ms, 1))
}

pub fn hertz(freq: f32) -> String {
    if freq >= 1000.0 {
        let text = ngine_core::i18n::decimal(freq / 1000.0, 1);
        let short = text.strip_suffix(",0").or_else(|| text.strip_suffix(".0"));
        format!("{} kHz", short.unwrap_or(&text))
    } else {
        format!("{freq:.0} Hz")
    }
}

/// Stały układ integracji. Każda strona zachowuje własną pozycję przewijania.
pub struct PanelNavigation {
    bar: gpui::Div,
    horizontal: bool,
}

impl PanelNavigation {
    pub fn status(mut self, status: Option<impl IntoElement>) -> Self {
        if !self.horizontal {
            self.bar = self.bar.children(status);
        }
        self
    }
}

pub fn device_page(id: impl Into<SharedString>, content: impl IntoElement) -> gpui::Div {
    let id = id.into();
    div().flex().size_full().child(crate::spatial::page_scroll(
        id.clone(),
        div().id(id).flex_1().min_w_0().min_h_0().child(content),
    ))
}

pub fn panel_layout(
    side: PanelNavigation,
    page: impl Into<SharedString>,
    content: impl IntoElement,
) -> gpui::Div {
    let page = page.into();
    div()
        .flex()
        .size_full()
        .bg(rgb(BACKGROUND))
        .text_color(rgb(TEXT))
        .text_sm()
        .font_family(BODY_FONT)
        .when(side.horizontal, |layout| layout.flex_col())
        .child(side.bar)
        .child(crate::spatial::page_scroll(
            page.clone(),
            div().id(page).flex_1().min_w_0().min_h_0().child(content),
        ))
}

/// Jak `panel_layout`, dla treści, która sama się przewija.
pub(crate) fn panel_frame(side: PanelNavigation, content: impl IntoElement) -> gpui::Div {
    div()
        .flex()
        .size_full()
        .when(side.horizontal, |layout| layout.flex_col())
        .child(side.bar)
        .child(div().flex_1().min_w_0().min_h_0().child(content))
}

/// Nagłówek i karty w każdej integracji mają ten sam odstęp od nawigacji.
pub fn panel_page() -> gpui::Div {
    column().gap_4().p_6()
}

/// A group is presentation only. Its children keep their own history,
/// restoration labels and keyboard targets. Missing capabilities stay hidden.
pub struct TabGroup<'a, T> {
    pub title: &'static str,
    pub icon: Icon,
    pub tabs: &'a [T],
}

pub fn sidebar<T: Copy + PartialEq + 'static, P: 'static>(
    tabs: &[(T, &'static str, Icon, &'static str)],
    current: T,
    cx: &mut Context<P>,
    go: fn(&mut P, T, &mut Context<P>),
) -> PanelNavigation {
    grouped_sidebar(tabs, &[], current, cx, go)
}

pub fn grouped_sidebar<T: Copy + PartialEq + 'static, P: 'static>(
    tabs: &[(T, &'static str, Icon, &'static str)],
    groups: &[TabGroup<'_, T>],
    current: T,
    cx: &mut Context<P>,
    go: fn(&mut P, T, &mut Context<P>),
) -> PanelNavigation {
    let horizontal = cx.has_global::<crate::host::HubMode>();
    PanelNavigation {
        bar: sections(tabs, current, cx, go, horizontal, groups),
        horizontal,
    }
}

/// Zakładki strony urządzenia. Wyglądają tak samo w hubie i w oknie marki.
pub(crate) fn tab_bar<T: Copy + PartialEq + 'static, P: 'static>(
    tabs: &[(T, &'static str, Icon, &'static str)],
    current: T,
    cx: &mut Context<P>,
    go: fn(&mut P, T, &mut Context<P>),
) -> gpui::Div {
    grouped_tab_bar(tabs, &[], current, cx, go)
}

pub(crate) fn grouped_tab_bar<T: Copy + PartialEq + 'static, P: 'static>(
    tabs: &[(T, &'static str, Icon, &'static str)],
    groups: &[TabGroup<'_, T>],
    current: T,
    cx: &mut Context<P>,
    go: fn(&mut P, T, &mut Context<P>),
) -> gpui::Div {
    sections(tabs, current, cx, go, true, groups)
}

fn tab_strip() -> gpui::Div {
    row()
        .flex_none()
        .flex_wrap()
        .gap_1()
        .p_1()
        .rounded_lg()
        .border_1()
        .border_color(rgb(LINE))
        .bg(rgb(SIDEBAR))
}

/// Lokalne zakładki edytora nie dopisują pozycji do historii całego urządzenia.
pub(crate) fn local_tabs<T: Copy + PartialEq + 'static, P: 'static>(
    id: &'static str,
    current: T,
    tabs: impl IntoIterator<Item = (T, &'static str, Icon)>,
    cx: &mut Context<P>,
    pick: fn(&mut P, T, &mut Context<P>),
) -> gpui::Div {
    tab_strip().children(
        tabs.into_iter()
            .enumerate()
            .map(|(i, (tab, name, symbol))| {
                navigation_item(
                    (id, i),
                    localize(name),
                    symbol,
                    tab == current,
                    cx,
                    move |panel, cx| pick(panel, tab, cx),
                )
            }),
    )
}

fn section_matches(title: &'static str, requested: &str) -> bool {
    title == requested
        || localize(title) == requested
        || (title == crate::preferences::CHANNELS
            && ["Strefy RGB", "Wyjścia RGB"]
                .into_iter()
                .any(|old| old == requested || localize(old) == requested))
}

/// Zakładki, do których prowadzą przyciski wstecz i dalej.
fn sections<T: Copy + PartialEq + 'static, P: 'static>(
    tabs: &[(T, &'static str, Icon, &'static str)],
    current: T,
    cx: &mut Context<P>,
    go: fn(&mut P, T, &mut Context<P>),
    horizontal: bool,
    groups: &[TabGroup<'_, T>],
) -> gpui::Div {
    let previous = tabs
        .iter()
        .find(|item| item.0 == current)
        .map(|item| item.1);
    // Odtwarzamy tylko istniejącą zakładkę. Po zmianie listy urządzeń
    // zapamiętany indeks mógłby wskazać inny model. Panel aktualizujemy po renderze.
    if let Some(name) = crate::host::restored_section(cx)
        && let Some(&(tab, ..)) = tabs
            .iter()
            .find(|item| section_matches(item.1, name))
            .or_else(|| {
                // Profile assignments share the native button tab when present.
                if name == crate::bindings::SECTION {
                    tabs.iter()
                        .find(|item| item.1 == ngine_core::device::Topic::Buttons.title())
                } else {
                    None
                }
            })
        && tab != current
    {
        let panel = cx.weak_entity();
        cx.defer(move |cx| {
            let _ = panel.update(cx, |panel, cx| {
                go(panel, tab, cx);
                cx.notify();
            });
        });
    }
    navigation(tabs, current, cx, go, horizontal, previous, groups)
}

pub const SIDEBAR_WIDTH: f32 = 220.;

/// Wspólny stan aktywny w nawigacji, także na listach edytorów.
pub fn navigation_style(
    element: gpui::Stateful<gpui::Div>,
    selected: bool,
) -> gpui::Stateful<gpui::Div> {
    element
        .gap_2()
        .h(px(32.))
        .flex_none()
        .text_size(px(13.))
        .px_2()
        .rounded_md()
        .cursor_pointer()
        .when(selected, |this| {
            this.bg(rgb(RAISED))
                .text_color(rgb(TEXT))
                .font_weight(FontWeight::SEMIBOLD)
        })
        .when(!selected, |this| {
            this.text_color(rgb(TEXT_DIM))
                .hover(|style| style.text_color(rgb(TEXT)).bg(rgb(CARD)))
        })
}

/// Pozycja menu: sekcja, zakładka albo urządzenie.
pub(crate) fn navigation_item<P: 'static>(
    id: impl Into<gpui::ElementId>,
    name: impl Into<SharedString>,
    symbol: Icon,
    selected: bool,
    cx: &mut Context<P>,
    pick: impl Fn(&mut P, &mut Context<P>) + 'static,
) -> gpui::Stateful<gpui::Div> {
    navigation_style(row().spatial_id(id, cx), selected)
        .on_click(cx.listener(move |panel, _, _, cx| {
            pick(panel, cx);
            cx.notify();
        }))
        .child(icon(symbol, 18.0, if selected { ACCENT } else { TEXT_DIM }))
        .child(div().min_w_0().truncate().child(name.into()))
}

struct TabLink<T> {
    tab: T,
    section: &'static str,
    title: &'static str,
    icon: Icon,
    children: Vec<(T, &'static str, Icon)>,
}

fn tab_link<T: Copy + PartialEq>(
    tabs: &[(T, &'static str, Icon, &'static str)],
    groups: &[TabGroup<'_, T>],
    current: T,
    index: usize,
) -> Option<TabLink<T>> {
    let (tab, section, icon, _) = tabs[index];
    let mut link = TabLink {
        tab,
        section,
        title: section,
        icon,
        children: Vec::new(),
    };
    if let Some(group) = groups.iter().find(|g| g.tabs.contains(&tab)) {
        if tabs[..index].iter().any(|t| group.tabs.contains(&t.0)) {
            return None;
        }
        let members = tabs[index..]
            .iter()
            .filter(|t| group.tabs.contains(&t.0))
            .map(|t| (t.0, t.1, t.2))
            .collect::<Vec<_>>();
        if members.len() > 1 {
            link.title = group.title;
            link.icon = group.icon;
            if let Some(&(active, name, _)) = members.iter().find(|t| t.0 == current) {
                link.tab = active;
                link.section = name;
                link.children = members;
            }
        }
    }
    Some(link)
}

fn navigation<T: Copy + PartialEq + 'static, P: 'static>(
    tabs: &[(T, &'static str, Icon, &'static str)],
    current: T,
    cx: &mut Context<P>,
    go: fn(&mut P, T, &mut Context<P>),
    horizontal: bool,
    previous: Option<&'static str>,
    groups: &[TabGroup<'_, T>],
) -> gpui::Div {
    let mut group = "";
    let mut items = Vec::new();
    let mut sub_bar = None;
    for (index, &(_, _, _, part)) in tabs.iter().enumerate() {
        let Some(link) = tab_link(tabs, groups, current, index) else {
            continue;
        };
        let tab = link.tab;
        let name = link.section;
        if !horizontal && part != group {
            group = part;
            items.push(if part.is_empty() {
                div().h(px(14.0)).into_any_element()
            } else {
                div()
                    .px_3()
                    .pt_2()
                    .pb_1()
                    .text_xs()
                    .text_color(rgb(TEXT_DIM))
                    .child(localize(part))
                    .into_any_element()
            });
        }
        let selected = tab == current;
        let item = navigation_item(
            ("section", index),
            localize(link.title),
            link.icon,
            selected,
            cx,
            move |panel, cx| {
                if selected {
                    return;
                }
                if let Some(previous) = previous {
                    crate::host::record_section(previous, name, cx);
                }
                go(panel, tab, cx);
            },
        );
        items.push(
            item.h(px(if horizontal { 32. } else { 27. }))
                .into_any_element(),
        );
        if !link.children.is_empty() {
            let children =
                link.children
                    .into_iter()
                    .enumerate()
                    .map(|(i, (child, label, icon))| {
                        navigation_item(
                            ("subsection", i),
                            localize(label),
                            icon,
                            child == current,
                            cx,
                            move |panel, cx| {
                                if child != current {
                                    crate::host::record_section(name, label, cx);
                                    go(panel, child, cx);
                                }
                            },
                        )
                    });
            if horizontal {
                sub_bar = Some(row().gap_1().flex_wrap().children(children));
            } else {
                items.push(
                    column()
                        .pl_3()
                        .gap_1()
                        .children(children)
                        .into_any_element(),
                );
            }
        }
    }
    if horizontal {
        let bar = tab_strip().children(items);
        return match sub_bar {
            Some(children) => column().gap_2().flex_none().child(bar).child(children),
            None => bar,
        };
    }
    column()
        .flex_none()
        .w(px(SIDEBAR_WIDTH))
        .justify_between()
        .p_3()
        .pt_2()
        .bg(rgb(SIDEBAR))
        .child(scroll(
            "sekcje",
            column().id("sekcje").min_h_0().gap(px(1.)).children(items),
        ))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn select_list_fits_the_viewport_with_its_frame_and_margins() {
        assert_eq!(menu_extent(px(388.), px(460.)), px(354.));
        assert_eq!(menu_extent(px(260.), px(300.)), px(226.));
        assert_eq!(menu_extent(px(0.), px(460.)), px(1.));
        assert_eq!(menu_extent(px(1440.), px(460.)), px(460.));
    }

    #[test]
    fn both_rgb_settings_links_restore_the_shared_page() {
        let title = crate::preferences::CHANNELS;
        assert_eq!(localize(title), ngine_core::t!("lights.zones_outputs"));
        for requested in [
            title,
            localize(title),
            "Strefy RGB",
            "Wyjścia RGB",
            ngine_core::t!("lights.outputs"),
            ngine_core::t!("studio.channels"),
        ] {
            assert!(section_matches(title, requested));
            assert!(!section_matches("Ogólne", requested));
        }
    }

    #[test]
    fn grouped_tabs_keep_the_active_section_and_hide_missing_capabilities() {
        let tabs = [
            (0, "Ogólne", Icon::Gear, ""),
            (1, "Strefy RGB", Icon::Grid, ""),
            (2, "Wyjścia RGB", Icon::Lamp, ""),
            (3, "O programie", Icon::Info, ""),
        ];
        let groups = [TabGroup {
            title: "RGB",
            icon: Icon::Lamp,
            tabs: &[1, 2, 4],
        }];
        let closed = tab_link(&tabs, &groups, 0, 1).unwrap();
        assert_eq!((closed.title, closed.section), ("RGB", "Strefy RGB"));
        assert!(closed.children.is_empty());
        assert!(tab_link(&tabs, &groups, 2, 2).is_none());
        let selected = tab_link(&tabs, &groups, 2, 1).unwrap();
        assert_eq!(
            (selected.tab, selected.title, selected.section),
            (2, "RGB", "Wyjścia RGB")
        );
        assert_eq!(selected.children.len(), 2);
        assert_eq!(selected.children[1].1, selected.section);
        let single = tab_link(&tabs[..2], &groups, 1, 1).unwrap();
        assert_eq!(single.title, "Strefy RGB");
        assert_eq!(single.icon, Icon::Grid);
        assert!(single.children.is_empty());
        assert_eq!(localize(tabs[2].1), ngine_core::t!("studio.channels"));
    }

    #[test]
    fn numbers_follow_the_selected_language() {
        use ngine_core::i18n::{Language, language};
        let mark = if language() == Language::En { '.' } else { ',' };
        assert_eq!(decibels(8.64), format!("+8{mark}6 dB"));
        assert_eq!(decibels(-0.01), format!("0{mark}0 dB"));
        assert_eq!(hertz(142.3), "142 Hz");
        assert_eq!(hertz(4000.0), "4 kHz");
        assert_eq!(hertz(4498.0), format!("4{mark}5 kHz"));
        assert_eq!(milliseconds(1.44), format!("1{mark}4 ms"));
    }

    #[test]
    fn colors_survive_the_picker() {
        for color in PALETTE
            .into_iter()
            .chain([Rgb(12, 200, 90), Rgb(0, 0, 0), Rgb(90, 90, 90)])
        {
            let Rgb(r, g, b) = from_hsv(to_hsv(color));
            let near = |a: u8, b: u8| a.abs_diff(b) <= 1;
            assert!(
                near(r, color.0) && near(g, color.1) && near(b, color.2),
                "{color:?}"
            );
        }
        assert_eq!(parse_hex("#ff6b2C"), Some(Rgb(255, 107, 44)));
        assert_eq!((parse_hex("ff6"), parse_hex("#zzzzzz")), (None, None));
    }
}
