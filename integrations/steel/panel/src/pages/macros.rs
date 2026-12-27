//! Konwersja między starym formatem makr sterownika a wspólną biblioteką.
use crate::capture::Goal;
use crate::panel::Panel;
use ngine_core::bindings::{self, Macro as Item, Playback, Step as Event};
pub use ngine_ui::audio_tools::macros::page;
use ngine_ui::audio_tools::macros::{Host, MacroLibrary, Shortcut as Binding, Trigger};
use ngine_ui::panel::Context;
use steelngine_core::config::{Action, Config, Macro, Step};

impl Host for Panel {
    type Action = Action;
    fn library(&self) -> &MacroLibrary {
        &self.library
    }
    fn items(&self) -> Vec<Item> {
        self.config.macros.iter().map(read).collect()
    }
    fn save(&mut self, items: Vec<Item>, cx: &mut Context<Self>) {
        self.edit(cx, |c| save(c, items));
    }
    fn shortcuts_only(&self) -> bool {
        self.is_audio()
    }
    fn triggers(&self) -> Vec<Trigger> {
        self.config
            .macros
            .iter()
            .map(|m| Trigger {
                id: m.id,
                name: m.name.clone(),
                on: m.on,
                trigger: m.trigger,
                modifiers: m.modifiers,
                conflict: self.state.macro_errors.contains(&m.name),
            })
            .collect()
    }
    fn edit_trigger(&mut self, id: u32, cx: &mut Context<Self>, change: impl FnOnce(&mut Trigger)) {
        self.edit(cx, |c| {
            if let Some(item) = c.macros.iter_mut().find(|m| m.id == id) {
                let mut trigger = Trigger {
                    id,
                    name: item.name.clone(),
                    on: item.on,
                    trigger: item.trigger,
                    modifiers: item.modifiers,
                    conflict: false,
                };
                change(&mut trigger);
                item.on = trigger.on;
                item.trigger = trigger.trigger;
                item.modifiers = trigger.modifiers;
            }
        });
    }
    fn shortcuts(&self) -> Vec<Binding<Self::Action>> {
        Action::ALL
            .into_iter()
            .filter(|(action, _)| (*action == Action::NextPage) != self.is_audio())
            .map(|(action, name)| {
                let known = self.config.shortcuts.iter().find(|s| s.action == action);
                Binding {
                    action,
                    name: ngine_core::i18n::label(name),
                    key: known.map(|s| (s.key, [s.ctrl, s.alt, s.shift])),
                    waiting: self
                        .capture
                        .as_ref()
                        .is_some_and(|c| c.goal == Goal::Shortcut(action)),
                    taken: self.state.macro_errors.iter().any(|error| error == name),
                    note: (action == Action::PushToTalk)
                        .then(|| ngine_core::t!("steel.macro.talk")),
                }
            })
            .collect()
    }
    fn capture_shortcut(&mut self, action: Action, cx: &mut Context<Self>) {
        self.capture(Goal::Shortcut(action), cx);
    }
    fn clear_shortcut(&mut self, action: Action, cx: &mut Context<Self>) {
        self.capture = None;
        self.edit(cx, |c| c.shortcuts.retain(|s| s.action != action));
    }
}

fn read(m: &Macro) -> Item {
    Item {
        id: m.id,
        name: m.name.clone(),
        playback: Playback::Once,
        steps: bindings::compact_steps(m.steps.iter().map(|s| match *s {
            Step::Down(k) => Event::Down(k),
            Step::Up(k) => Event::Up(k),
            Step::WaitMs(ms) => Event::Delay(ms),
        })),
    }
}

fn save(config: &mut Config, items: Vec<Item>) {
    let old = std::mem::take(&mut config.macros);
    config.macros = items
        .into_iter()
        .map(|item| {
            let steps = bindings::expand_steps(&item.steps, Step::Down, Step::Up, Step::WaitMs);
            let base = old
                .iter()
                .find(|m| m.id == item.id)
                .cloned()
                .unwrap_or_else(|| Macro {
                    on: true,
                    ..Default::default()
                });
            Macro {
                id: item.id,
                name: item.name,
                steps,
                ..base
            }
        })
        .collect();
}

pub(crate) fn normalize(config: &mut Config) {
    let mut ids = std::collections::BTreeSet::new();
    let mut next = 1;
    for m in &mut config.macros {
        if m.id == 0 || !ids.insert(m.id) {
            while !ids.insert(next) {
                next += 1;
            }
            m.id = next;
        }
    }
}

#[test]
fn legacy_triggers_survive_a_deletion_and_a_rename() {
    let mut config = Config {
        macros: [0x71, 0x72]
            .map(|trigger| Macro {
                trigger,
                on: true,
                ..Default::default()
            })
            .to_vec(),
        ..Default::default()
    };
    normalize(&mut config);
    let mut second = read(&config.macros[1]);
    second.name = "renamed".into();
    save(&mut config, vec![second]);
    assert_eq!(config.macros[0].trigger, 0x72);
    assert!(config.macros[0].on);
}
