//! Klawiatury Apex: światła i własne kolory klawiszy, z podglądem na żywo.

use gpui::{
    AnyElement, InteractiveElement, IntoElement, MouseButton, MouseMoveEvent, ParentElement,
    Styled, div, prelude::FluentBuilder, px, rgb,
};
use steelngine_core::config::{Effect, Rgb};
use steelngine_core::effects;
use steelngine_core::keyboards::{self, Lights, Model};
use steelngine_core::keys::{KEYS, Key, width};

use super::{lighting, untested};
use crate::panel::Panel;
use crate::widgets::*;

pub fn page(panel: &Panel, cx: &mut Cx) -> AnyElement {
    let model = panel.state.keyboard.unwrap_or(panel.config.keyboard.model);
    let Some(model) = keyboards::find(model) else {
        return heading(
            ngine_core::t!("steel.panel.keyboard"),
            ngine_core::t!("steel.keyboard.connect"),
        )
        .into_any_element();
    };
    let name = model.name;
    let note = match (panel.state.keyboard, paintable(model)) {
        (None, _) => {
            ngine_core::t!("steel.keyboard.configure")
        }
        (_, true) => ngine_core::t!("steel.keyboard.paint_guide"),
        (_, false) => ngine_core::t!("steel.keyboard.zones"),
    };
    column()
        .gap_4()
        .child(heading(
            panel.page_title(ngine_core::t!("steel.panel.keyboard")),
            note,
        ))
        .children(untested(panel.state.keyboard))
        .children(panel.cards())
        .children(model.has_lights().then(|| lights(panel, model, cx)))
        .into_any_element()
}

fn lights(panel: &Panel, model: &'static Model, cx: &mut Cx) -> gpui::Div {
    let sleep = panel.config.lights_sleep;
    column()
        .gap_4()
        .children(lighting::sync_hint(
            lighting::Target::Keyboard,
            &panel.config.keyboard.lighting,
            panel,
        ))
        .child(keys(panel, model, cx))
        .child(
            div()
                .flex()
                .items_start()
                .gap_4()
                .child(
                    card(ngine_core::t!("steel.keyboard.effect"))
                        .flex_1()
                        .min_w_0()
                        .child(lighting::editor(
                            "key-light",
                            lighting::Target::Keyboard,
                            &panel.config.keyboard.lighting,
                            panel,
                            cx,
                            |c| Some(&mut c.keyboard.lighting),
                        )),
                )
                .child(
                    card(ngine_core::t!("steel.keyboard.power"))
                        .flex_none()
                        .w(px(300.0))
                        .child(slider(
                            "lights-sleep",
                            ngine_core::t!("steel.keyboard.idle"),
                            sleep as f32 / 60.0,
                            match sleep {
                                0 => ngine_core::t!("steel.headset.never").into(),
                                1 => ngine_core::t!("steel.headset.minute").into(),
                                n => ngine_core::t!("steel.keyboard.minutes"),
                            },
                            ACCENT,
                            panel,
                            cx,
                            |panel, v, cx| {
                                panel.edit(cx, |c| c.lights_sleep = (v * 60.0).round() as u16);
                            },
                        ))
                        .child(hint(ngine_core::t!("steel.keyboard.applies_to"))),
                ),
        )
}

/// Czy każdy klawisz ma własną diodę.
fn paintable(model: &Model) -> bool {
    matches!(model.lights, Lights::Keys | Lights::Matrix)
}

fn paint(panel: &mut Panel, hid: u8, cx: &mut Cx) {
    let color = (!panel.erasing).then_some(panel.brush);
    if panel.config.keyboard.keys.get(&hid).copied() != color {
        panel.edit(cx, |c| {
            match color {
                Some(color) => c.keyboard.keys.insert(hid, color),
                None => c.keyboard.keys.remove(&hid),
            };
        });
    }
}

type Group = (&'static str, fn(&Key) -> bool);

const GROUPS: [Group; 5] = [
    ("WASD", |key| matches!(key.name, "W" | "A" | "S" | "D")),
    ("Strzałki", |key| (0x25..=0x28).contains(&key.vk)),
    ("Cyfry", |key| (0x30..=0x39).contains(&key.vk)),
    ("Rząd F", |key| (0x70..=0x7b).contains(&key.vk)),
    ("Wszystkie", |_| true),
];

fn keys(panel: &Panel, model: &'static Model, cx: &mut Cx) -> impl IntoElement + use<> {
    let paintable = paintable(model);
    let wide = width(model.full);
    let keyboard = &panel.config.keyboard;
    let device = keyboard.lighting.effect == Effect::Device;
    let unit = ((panel.width - SIDEBAR_WIDTH - 48.0 - 60.0) / wide).clamp(30.0, 56.0);
    let lit = effects::keys(
        &keyboard.lighting,
        &keyboard.keys,
        &panel.motion(keyboard.lighting.effect),
        model.full,
    );
    let caps: Vec<_> = KEYS
        .iter()
        .filter(|key| model.has_key(key))
        .map(|key| {
            let own = keyboard.keys.contains_key(&key.hid);
            let lit = lit
                .as_ref()
                .and_then(|lit| lit.iter().find(|(hid, _)| *hid == key.hid));
            let painted = || keyboard.keys.get(&key.hid).copied();
            let color = lit
                .map(|(_, color)| *color)
                .or_else(painted)
                .unwrap_or(Rgb(70, 74, 82));
            let hid = key.hid;
            // Kapturek jest czarny, a świeci spod niego i przez literę.
            let glow = Rgb(18, 19, 22).mix(color, 0.32);
            let letter = color.mix(Rgb(255, 255, 255), 0.53);
            row()
                .id(key.name)
                .absolute()
                .left(px((key.x - key.width / 2.0) * unit))
                .top(px(key.row as f32 * unit))
                .w(px(key.width * unit - 5.0))
                .h(px(unit - 5.0))
                .justify_center()
                .rounded_md()
                .border_1()
                .border_color(rgb(hex(Rgb(40, 43, 50).mix(color, 0.7))))
                .text_xs()
                .bg(rgb(hex(glow)))
                .text_color(rgb(hex(letter)))
                .when(paintable, |this| {
                    this.cursor_pointer()
                        .hover(|style| style.border_color(rgb(TEXT)))
                        .on_mouse_down(
                            MouseButton::Left,
                            cx.listener(move |panel, _, _, cx| paint(panel, hid, cx)),
                        )
                        .on_mouse_move(cx.listener(move |panel, event: &MouseMoveEvent, _, cx| {
                            let held = event.pressed_button == Some(MouseButton::Left);
                            if held && panel.menu.is_none() {
                                paint(panel, hid, cx);
                            }
                        }))
                })
                .child(match key.name {
                    "SteelSeries" => "SS",
                    name => name.strip_prefix("Num ").unwrap_or(name),
                })
                .when(own, |this| {
                    this.child(
                        div()
                            .absolute()
                            .bottom(px(3.0))
                            .size(px(4.0))
                            .rounded_full()
                            .bg(rgb(hex(letter))),
                    )
                })
        })
        .collect();
    let groups = GROUPS.map(|(name, belongs)| {
        button(
            format!("group-{name}"),
            ngine_core::i18n::label(name),
            true,
            cx,
            move |panel, cx| {
                for key in KEYS.iter().filter(|key| belongs(key) && model.has_key(key)) {
                    paint(panel, key.hid, cx);
                }
            },
        )
    });
    let erasing = panel.erasing;
    let tools = row()
        .gap_2()
        .child(choices(
            "brush-mode",
            erasing,
            &[
                (false, ngine_core::t!("steel.keyboard.paint")),
                (true, ngine_core::t!("steel.keyboard.erase")),
            ],
            cx,
            |panel, erasing, _| panel.erasing = erasing,
        ))
        .child(color_field(
            "brush",
            panel.brush,
            panel,
            cx,
            |panel, color, _| {
                panel.brush = color;
                panel.erasing = false;
            },
        ))
        .children(groups);
    let tools = paintable.then(|| {
        row().justify_between().gap_2().child(tools).child(button(
            "clear-keys",
            ngine_core::t!("steel.keyboard.clear"),
            !keyboard.keys.is_empty(),
            cx,
            |panel, cx| panel.edit(cx, |c| c.keyboard.keys.clear()),
        ))
    });
    panel_box()
        .children(tools)
        .child(
            div()
                .relative()
                .mx_auto()
                .w(px(wide * unit))
                .h(px(6.0 * unit))
                .children(caps),
        )
        .children(device.then(|| warning(ngine_core::t!("steel.keyboard.factory"))))
}
