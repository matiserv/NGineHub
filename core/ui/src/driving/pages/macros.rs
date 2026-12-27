use crate::driving::Config;
use crate::driving::{Cx, Panel};
use crate::widgets::*;
use gpui::{AnyElement, AnyView, IntoElement, ParentElement, Styled};
use ngine_core::bindings::{self, Macro as Item, Playback, Step as Event};
use ngine_core::driving::{Macro, Repeat, Step};

fn read(m: &Macro) -> Item {
    Item {
        id: m.id,
        name: m.name.clone(),
        playback: match m.repeat {
            Repeat::Once => Playback::Once,
            Repeat::Held => Playback::WhileHeld,
            Repeat::Toggle => Playback::Toggle,
        },
        steps: bindings::compact_steps(m.steps.iter().map(|s| match *s {
            Step::Down(k) => Event::Down(k),
            Step::Up(k) => Event::Up(k),
            Step::WaitMs(ms) => Event::Delay(ms),
        })),
    }
}

fn save(config: &mut Config, items: Vec<Item>) {
    let removed: Vec<_> = config
        .macros
        .iter()
        .filter(|m| !items.iter().any(|i| i.id == m.id))
        .map(|m| m.id)
        .collect();
    for id in removed {
        config.remove_macro(id);
    }
    config.macros = items
        .into_iter()
        .map(|item| {
            let steps = bindings::expand_steps(&item.steps, Step::Down, Step::Up, Step::WaitMs);
            Macro {
                id: item.id,
                name: item.name,
                steps,
                repeat: match item.playback {
                    Playback::WhileHeld => Repeat::Held,
                    Playback::Toggle => Repeat::Toggle,
                    _ => Repeat::Once,
                },
            }
        })
        .collect();
}

fn library(panel: &Panel, cx: &mut Cx) -> AnyView {
    panel
        .library
        .get_or_init(|| {
            let weak = cx.weak_entity();
            let items = panel.config.macros.iter().map(read).collect();
            crate::bindings::macro_library(
                crate::bindings::Library::Repeat,
                items,
                move |items, cx| {
                    let _ = weak.update(cx, |p, cx| p.edit(cx, |config| save(config, items)));
                },
                cx,
            )
        })
        .clone()
}

pub fn page(panel: &Panel, cx: &mut Cx) -> AnyElement {
    column()
        .gap_3()
        .child(hint(ngine_core::t!("life.macros.hint")))
        .child(library(panel, cx))
        .into_any_element()
}

#[test]
fn edit_keeps_repeat_and_stable_ids() {
    let mut config = Config::default();
    let id = config.new_macro();
    config.macros[0].repeat = Repeat::Held;
    config.macros[0].steps = vec![Step::Down(5), Step::Up(5), Step::WaitMs(120)];
    let before = config.macros.clone();
    save(&mut config, before.iter().map(read).collect());
    assert_eq!(config.macros, before);
    assert_eq!(config.macros[0].id, id);
}
