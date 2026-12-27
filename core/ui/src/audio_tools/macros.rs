//! Biblioteka makr wyzwalanych klawiszem i skróty integracji.
use crate::{panel::Content, spatial::Spatial, widgets::*};
use gpui::{AnyView, Context, IntoElement, ParentElement, Styled};
use gpui::{SharedString, StatefulInteractiveElement, div, px, rgb};
use ngine_core::{bindings::Macro as Item, keys::vk_name};
use std::cell::OnceCell;

#[derive(Default)]
pub struct MacroLibrary(OnceCell<AnyView>);

impl MacroLibrary {
    pub fn clear(&mut self) {
        self.0.take();
    }
}

pub struct Trigger {
    pub id: u32,
    pub name: String,
    pub modifiers: [bool; 3],
    pub on: bool,
    pub trigger: u16,
    pub conflict: bool,
}

pub struct Shortcut<A> {
    pub action: A,
    pub name: &'static str,
    pub key: Option<(u16, [bool; 3])>,
    pub waiting: bool,
    pub taken: bool,
    pub note: Option<&'static str>,
}

pub trait Host: WidgetHost {
    type Action: Copy + 'static;
    fn library(&self) -> &MacroLibrary;
    fn items(&self) -> Vec<Item>;
    fn save(&mut self, items: Vec<Item>, cx: &mut Context<Self>);
    fn shortcuts_only(&self) -> bool;
    fn triggers(&self) -> Vec<Trigger>;
    fn edit_trigger(&mut self, id: u32, cx: &mut Context<Self>, change: impl FnOnce(&mut Trigger));
    fn shortcuts(&self) -> Vec<Shortcut<Self::Action>>;
    fn capture_shortcut(&mut self, action: Self::Action, cx: &mut Context<Self>);
    fn clear_shortcut(&mut self, action: Self::Action, cx: &mut Context<Self>);
}

fn library<P: Host>(panel: &P, cx: &mut Context<P>) -> AnyView {
    panel
        .library()
        .0
        .get_or_init(|| {
            let weak = cx.weak_entity();
            let items = panel.items();
            crate::bindings::macro_library(
                crate::bindings::Library::Once,
                items,
                move |items, cx| {
                    let _ = weak.update(cx, |p, cx| p.save(items, cx));
                },
                cx,
            )
        })
        .clone()
}

pub fn page<P: Host>(panel: &P, cx: &mut Context<P>) -> Content {
    if panel.shortcuts_only() {
        return Content::new(shortcuts(panel, cx));
    }
    let mut page = column().gap_3().child(library(panel, cx));
    let items = panel.triggers();
    if !items.is_empty() {
        let mut triggers = card(ngine_core::t!("steel.macro.trigger"));
        for item in items {
            let n = item.id;
            let mut line = row()
                .gap_2()
                .flex_wrap()
                .child(div().min_w_0().flex_1().child(item.name.clone()));
            for (i, key) in ["Ctrl", "Alt", "Shift"].into_iter().enumerate() {
                line = line.child(tile(
                    format!("modifier-{n}-{i}"),
                    key,
                    item.modifiers[i],
                    cx,
                    move |p, cx| {
                        p.edit_trigger(n, cx, |m| {
                            m.modifiers[i] = !m.modifiers[i];
                        })
                    },
                ));
            }
            line = line.child(toggle(
                format!("macro-on-{n}"),
                item.on,
                cx,
                move |p, cx| {
                    p.edit_trigger(n, cx, |m| {
                        m.on = !m.on;
                    })
                },
            ));
            triggers = triggers.child(line).child(crate::bindings::trigger_picker(
                &format!("trigger-{n}"),
                item.trigger,
                panel,
                cx,
                move |p, vk, cx| {
                    p.edit_trigger(n, cx, |m| {
                        m.trigger = vk;
                    });
                },
            ));
            if item.conflict {
                triggers = triggers.child(warning(ngine_core::t!("steel.macro.occupied")));
            }
        }
        page = page.child(triggers);
    }
    Content::new(page.child(shortcuts(panel, cx)))
}

fn shortcut_name((vk, [ctrl, alt, shift]): (u16, [bool; 3])) -> String {
    let mut name = String::new();
    for (on, key) in [
        (ctrl, ngine_core::t!("steel.macro.ctrl")),
        (alt, "Alt + "),
        (shift, ngine_core::t!("steel.macro.shift")),
    ] {
        if on {
            name += key;
        }
    }
    name + &match vk {
        0x05 => ngine_core::t!("steel.macro.back").into(),
        0x06 => ngine_core::t!("steel.macro.forward").into(),
        key => vk_name(key),
    }
}

fn shortcuts<P: Host>(panel: &P, cx: &mut Context<P>) -> impl IntoElement + use<P> {
    let rows: Vec<_> = panel
        .shortcuts()
        .into_iter()
        .enumerate()
        .map(
            |(
                n,
                Shortcut {
                    action,
                    name,
                    key: known,
                    waiting,
                    taken,
                    note,
                },
            )| {
                let text: SharedString = match known {
                    _ if waiting => ngine_core::t!("steel.macro.press").into(),
                    Some(shortcut) => shortcut_name(shortcut).into(),
                    None => ngine_core::t!("steel.macro.unset").into(),
                };
                let ink = match known {
                    _ if waiting => ACCENT,
                    Some(_) => TEXT,
                    None => TEXT_FAINT,
                };

                row()
                    .justify_between()
                    .gap_4()
                    .flex_wrap()
                    .child(
                        column()
                            .min_w_0()
                            .child(name)
                            .children(note.map(hint))
                            .children(taken.then(|| warning(ngine_core::t!("steel.macro.taken")))),
                    )
                    .child(
                        row()
                            .flex_none()
                            .gap_1()
                            .child(
                                choice_style(row().spatial_id(("shortcut", n), cx), waiting)
                                    .justify_center()
                                    .min_w(px(190.0))
                                    .h(px(32.0))
                                    .px_3()
                                    .font_family(DISPLAY)
                                    .text_color(rgb(ink))
                                    .on_click(cx.listener(move |panel, _, _, cx| {
                                        panel.capture_shortcut(action, cx);
                                    }))
                                    .child(text),
                            )
                            .child(icon_button(
                                format!("shortcut-clear-{n}"),
                                Icon::Close,
                                ngine_core::t!("steel.macro.clear"),
                                known.is_some(),
                                cx,
                                move |panel, cx| {
                                    panel.clear_shortcut(action, cx);
                                },
                            )),
                    )
            },
        )
        .collect();
    card(ngine_core::t!("steel.macro.shortcuts"))
        .child(hint(ngine_core::t!("steel.macro.choose")))
        .children(rows)
}
