//! Klawiatura, na której maluje się kolory klawiszy.

use gpui::{
    AnyElement, InteractiveElement, IntoElement, MouseButton, MouseDownEvent, MouseMoveEvent,
    ParentElement, SharedString, Styled, div, prelude::FluentBuilder, px, relative, rgb,
};
use lifengine_core::config::Rgb;
use lifengine_core::gadget::{Gadget, KeyColors};
use lifengine_core::keys::{KEYS, WIDTH};
use lifengine_core::lamps::{self, Lamp};

use super::gadgets::edit;
use crate::panel::Panel;
use crate::widgets::*;

const ROW: f32 = 36.0;
const ROWS: u8 = 6;
/// Klawisz obok lewego Shift mają tylko układy europejskie.
const NARROW: u8 = 0x64;
const LEFT_SHIFT: u8 = 0xe1;

pub fn keyboard(
    gadget: &Gadget,
    colors: &KeyColors,
    tinted: bool,
    panel: &Panel,
    cx: &mut Cx,
) -> AnyElement {
    let has = |lamp: Lamp| gadget.lamps.contains(&lamp);
    let drawn = |lamp: &Lamp| KEYS.iter().any(|key| Lamp::from(key.hid) == *lamp);
    let right = KEYS
        .iter()
        .filter(|key| has(key.hid.into()))
        .map(|key| key.x + key.width / 2.0)
        .fold(0.0, f32::max);
    // Klawiatura bez cyfr po prawej zajmuje mniej miejsca.
    let keys: Vec<_> = KEYS
        .iter()
        .filter(|key| has(key.hid.into()))
        .map(|key| {
            let mut left = key.x - key.width / 2.0;
            let mut width = key.width;
            if key.hid == LEFT_SHIFT && !has(NARROW.into()) {
                (left, width) = (0.0, 2.25);
            }
            div()
                .absolute()
                .left(relative(left / right))
                .top(px(f32::from(key.row) * ROW))
                .w(relative(width / right))
                .h(px(ROW))
                .p(px(1.5))
                .child(cap(gadget, key.hid.into(), short(key.name), colors, cx).size_full())
        })
        .collect();
    let others: Vec<_> = gadget
        .lamps
        .iter()
        .filter(|lamp| !drawn(lamp))
        .map(|lamp| {
            cap(gadget, *lamp, lamps::name(*lamp).into(), colors, cx)
                .h(px(28.0))
                .px_3()
        })
        .collect();
    let board = (right > 0.0).then(|| {
        div()
            .relative()
            .w(relative(right / WIDTH))
            .h(px(f32::from(ROWS) * ROW))
            .children(keys)
    });
    let (all, clear) = (gadget.id.clone(), gadget.id.clone());
    let id = gadget.id.clone();
    let background = background_field(
        format!("{id}-key-background"),
        colors.base,
        panel,
        cx,
        move |panel, color, cx| {
            edit(panel, &id, cx, |s| {
                if let Some(keys) = &mut s.colors {
                    keys.base = color;
                }
            });
        },
    );
    column()
        .gap_4()
        .children(board)
        .children((!others.is_empty()).then(|| div().flex().flex_wrap().gap_2().children(others)))
        .children((!tinted).then_some(background))
        .children(tinted.then(|| hint(ngine_core::t!("life.colors.palette_hint"))))
        .child(
            row()
                .gap_3()
                .child(color_field(
                    format!("{}-brush", gadget.id),
                    panel.brush,
                    panel,
                    cx,
                    |panel, color, _| panel.brush = color,
                ))
                .child(button(
                    format!("{}-paint-all", gadget.id),
                    ngine_core::t!("life.colors.fill"),
                    true,
                    cx,
                    {
                        move |panel, cx| {
                            let base = panel.brush;
                            let colors = KeyColors {
                                base,
                                ..Default::default()
                            };
                            edit(panel, &all, cx, |s| {
                                s.tint = Default::default();
                                s.colors = Some(colors);
                            });
                        }
                    },
                ))
                .child(button(
                    format!("{}-dark-all", gadget.id),
                    ngine_core::t!("life.colors.off"),
                    true,
                    cx,
                    {
                        move |panel, cx| {
                            edit(panel, &clear, cx, |s| {
                                s.tint = Default::default();
                                s.colors = Some(KeyColors::default());
                            });
                        }
                    },
                )),
        )
        .child(hint(ngine_core::t!("life.colors.help")))
        .into_any_element()
}

/// Na rysunku klawisze numeryczne nie potrzebują dopisku.
fn short(name: &'static str) -> SharedString {
    name.strip_prefix("Num ")
        .or(name.strip_prefix("ISO "))
        .unwrap_or(name)
        .into()
}

fn cap(
    gadget: &Gadget,
    lamp: Lamp,
    name: SharedString,
    colors: &KeyColors,
    cx: &mut Cx,
) -> gpui::Stateful<gpui::Div> {
    let color = colors.of(lamp);
    let paint = move |panel: &mut Panel, id: &str, cx: &mut Cx| {
        let brush = panel.brush;
        edit(panel, id, cx, |s| {
            let colors = s.colors.get_or_insert_default();
            if color != brush {
                colors.keys.insert(lamp, brush);
            }
        });
    };
    let (click, drag) = (gadget.id.clone(), gadget.id.clone());
    row()
        .id(SharedString::from(format!("{}-lamp-{lamp}", gadget.id)))
        .justify_center()
        .rounded(px(5.0))
        .border_1()
        .border_color(rgb(LINE))
        .bg(rgb(hex(color)))
        .text_xs()
        .whitespace_nowrap()
        .overflow_hidden()
        .cursor_pointer()
        .when(is_bright(color), |this| this.text_color(rgb(BACKGROUND)))
        .hover(|style| style.border_color(rgb(TEXT)))
        .on_mouse_down(
            MouseButton::Left,
            cx.listener(move |panel, _: &MouseDownEvent, _, cx| paint(panel, &click, cx)),
        )
        .on_mouse_move(cx.listener(move |panel, event: &MouseMoveEvent, _, cx| {
            // Bez nowego koloru nie ma czego wysyłać przy każdym ruchu.
            if event.pressed_button == Some(MouseButton::Left) && color != panel.brush {
                paint(panel, &drag, cx);
            }
        }))
        .child(name)
}

/// Czy na tym kolorze lepiej widać ciemny napis.
fn is_bright(Rgb(r, g, b): Rgb) -> bool {
    u32::from(r) * 3 + u32::from(g) * 6 + u32::from(b) > 1300
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn labels_stay_readable() {
        assert!(is_bright(Rgb(255, 255, 255)) && is_bright(Rgb(0, 255, 60)));
        assert!(!is_bright(Rgb(0, 0, 255)) && !is_bright(Rgb(0, 0, 0)));
        assert_eq!(
            (short("Num 7"), short("Num"), short("A")),
            ("7".into(), "Num".into(), "A".into())
        );
    }
}
