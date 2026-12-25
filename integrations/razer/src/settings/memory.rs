//! Edytor pamięci myszy. Jeden zapis dotyczy jednej sekcji.

use super::protocol::buttons::{Assignment, Layout};
use super::protocol::memory::{Binding, MAX_DPI, Shortcut, Snapshot};
use super::{Feature, Panel, State};
use gpui::{Context, Div, prelude::*};
use ngine_core::{keys, t};
use ngine_ui::widgets::*;

#[derive(Clone, Copy, PartialEq, Eq, Default)]
enum Section {
    #[default]
    Profile,
    Button(usize),
    Stages,
}

#[derive(Default)]
pub(super) struct Editor {
    section: Section,
    originals: [Option<Snapshot>; 5],
    assignments: Vec<Assignment>,
}

impl Editor {
    pub fn first_assignment(&mut self, current: Assignment) -> Assignment {
        if let Some(first) = self
            .assignments
            .iter()
            .find(|saved| saved.compatible(current))
        {
            return *first;
        }
        self.assignments.push(current);
        current
    }

    pub fn remember(&mut self, snapshot: Snapshot) {
        self.originals[usize::from(snapshot.active - 1)].get_or_insert(snapshot);
    }

    pub fn restore(&self, first: Snapshot, current: Snapshot) -> Option<Snapshot> {
        let initial = self.originals[usize::from(current.active - 1)]?;
        let mut draft = current;
        match self.section {
            Section::Profile => {
                if !current.assigned[usize::from(first.active - 1)] {
                    return None;
                }
                draft.active = first.active;
            }
            Section::Button(index) => {
                current.binding(index)?;
                draft.bind(index, initial.binding(index)?);
            }
            Section::Stages => {
                let stages = draft.stages.as_mut()?;
                for (row, old) in stages.rows.iter_mut().zip(initial.stages?.rows) {
                    row.dpi = old.dpi;
                }
            }
        }
        Some(draft)
    }
}

fn actions() -> [(Binding, &'static str); 9] {
    [
        (Binding::Back, t!("razer.memory.back")),
        (Binding::Forward, t!("razer.memory.forward")),
        (Binding::Middle, t!("razer.memory.middle")),
        (Binding::ScrollUp, t!("razer.memory.up")),
        (Binding::ScrollDown, t!("razer.memory.down")),
        (Binding::COPY, t!("razer.memory.copy")),
        (Binding::PASTE, t!("razer.memory.paste")),
        (Binding::CycleDpi, t!("razer.memory.dpi")),
        (Binding::CycleProfile, t!("razer.memory.next")),
    ]
}

fn keyboard_usages() -> impl Iterator<Item = u8> {
    // Najpierw F13–F24, aby można było szybko przypisać panel MMO.
    keys::EXTRA
        .map(keys::extra_hid)
        .chain(0x3a..=0x45)
        .chain(0x04..=0x39)
        .chain(0x49..=0x63)
        .filter(|&key| Shortcut::new(key, 0).is_some())
}

impl Panel {
    pub(super) fn button_picker(&self, layout: Layout, slot: u8, cx: &mut Context<Self>) -> Div {
        let mut picker = row().gap_2().flex_wrap();
        for &id in layout.slots() {
            let label = match id {
                3 => t!("razer.memory.middle").to_owned(),
                4 => t!("razer.memory.rear").to_owned(),
                5 => t!("razer.memory.front").to_owned(),
                0x0f => t!("razer.memory.clutch").to_owned(),
                0x34 => t!("razer.memory.tilt_left").to_owned(),
                0x35 => t!("razer.memory.tilt_right").to_owned(),
                0x39 => "Hypershift".to_owned(),
                0x40..=0x4b => t!("razer.memory.plate", 12, id - 0x40 + 1),
                0x50..=0x55 => t!("razer.memory.plate", 6, id - 0x50 + 1),
                0x60 => t!("razer.memory.top").to_owned(),
                _ => continue,
            };
            picker = picker.child(tile(
                format!("razer-button-{id}"),
                label,
                slot == id,
                cx,
                move |panel, _| {
                    if id != slot && !panel.busy {
                        panel.target.model.feature = Feature::Button { layout, slot: id };
                        panel.values = None;
                        panel.menu = None;
                        panel.initial = None;
                        panel.confirmed = false;
                        panel.error = None;
                    }
                },
            ));
        }
        picker
    }

    pub(super) fn assignment(
        &self,
        layout: Layout,
        current: Assignment,
        draft: Assignment,
        cx: &mut Context<Self>,
    ) -> Div {
        let view = column()
            .gap_3()
            .child(hint(t!("razer.memory.bank", current.bank)));
        if !current.editable(layout) {
            return view.child(warning(t!("razer.memory.locked")));
        }
        view.child(self.binding_controls(
            t!("razer.memory.setting"),
            draft.display_binding(layout),
            layout == Layout::BasiliskPro,
            move |binding| State::Button(current.remap(layout, binding)),
            cx,
        ))
    }

    fn binding_controls(
        &self,
        label: &'static str,
        selected: Option<Binding>,
        cycle_profile: bool,
        edit: impl Fn(Binding) -> State + Copy + 'static,
        cx: &mut Context<Self>,
    ) -> Div {
        let mut view = column().gap_3();
        if selected.is_none() {
            view = view.child(hint(t!("razer.memory.native")));
        }
        let options: Vec<_> = actions()
            .into_iter()
            .filter(|(binding, _)| *binding != Binding::CycleProfile || cycle_profile)
            .map(|(binding, label)| (Some(binding), label))
            .collect();
        view = view.child(labeled(
            label,
            tiles(
                "razer-assignment",
                selected,
                &options,
                cx,
                move |panel, binding, _| {
                    if let Some(binding) = binding {
                        panel.menu = None;
                        panel.edit(edit(binding));
                    }
                },
            ),
        ));
        let shortcut = match selected {
            Some(Binding::Keyboard(key)) => Some(key),
            _ => None,
        };
        let mask = shortcut.map_or(0, Shortcut::modifiers);
        const MENU: &str = "razer-shortcut-key";
        // Lista etykiet powstaje tylko dla otwartego menu.
        let keys = if self.menu.as_deref() == Some(MENU) {
            keyboard_usages()
                .map(|hid| keys::hid_name(hid).into())
                .collect()
        } else {
            Vec::new()
        };
        let key_name = shortcut
            .map(|key| keys::hid_name(key.hid()))
            .unwrap_or_else(|| t!("razer.memory.pick_key").to_owned());
        view = view.child(select(
            MENU,
            t!("razer.memory.shortcut"),
            key_name.clone(),
            keys,
            self,
            cx,
            move |panel, index, _| {
                if let Some(key) = keyboard_usages()
                    .nth(index)
                    .and_then(|hid| Shortcut::new(hid, mask))
                {
                    panel.edit(edit(Binding::Keyboard(key)));
                }
            },
        ));
        let Some(shortcut) = shortcut else {
            return view;
        };
        let mut parts = Vec::new();
        for side in 0..2 {
            let mut modifiers = row().gap_2().flex_wrap();
            for (index, name) in ["Ctrl", "Shift", "Alt", "Win"].into_iter().enumerate() {
                let bit = 1u8 << (4 * side + index);
                let enabled = mask & bit != 0;
                let name = if side == 0 {
                    t!("razer.memory.left_mod", name)
                } else {
                    t!("razer.memory.right_mod", name)
                };
                if enabled {
                    parts.push(name.clone());
                }
                modifiers = modifiers.child(tile(
                    format!("razer-shortcut-mod-{bit}"),
                    name,
                    enabled,
                    cx,
                    move |panel, _| panel.edit(edit(Binding::Keyboard(shortcut.toggle(bit)))),
                ));
            }
            view = view.child(modifiers);
        }
        parts.push(key_name);
        view.child(hint(t!("razer.memory.shortcut_value", parts.join(" + "))))
            .child(hint(t!("razer.memory.shortcut_help")))
    }

    pub(super) fn onboard(
        &self,
        current: Snapshot,
        draft: Snapshot,
        cx: &mut Context<Self>,
    ) -> Div {
        let view = column()
            .gap_3()
            .child(hint(t!("razer.memory.active", current.active)))
            .child(tiles(
                "razer-memory-section",
                self.memory.section,
                &[
                    (Section::Profile, t!("razer.memory.profile")),
                    (Section::Button(0), t!("razer.memory.rear")),
                    (Section::Button(1), t!("razer.memory.front")),
                    (Section::Stages, t!("razer.memory.stages")),
                ],
                cx,
                move |panel, section, _| {
                    if panel.memory.section != section {
                        panel.menu = None;
                        panel.memory.section = section;
                        panel.edit(State::Onboard(current));
                    }
                },
            ));

        match self.memory.section {
            Section::Profile => {
                let profiles: Vec<_> = (1u8..=5)
                    .zip(["1", "2", "3", "4", "5"])
                    .filter(|(id, _)| current.assigned[usize::from(*id - 1)])
                    .collect();
                view.child(labeled(
                    t!("razer.memory.choose"),
                    choices(
                        "razer-memory-id",
                        draft.active,
                        &profiles,
                        cx,
                        move |panel, id, _| {
                            let mut next = current;
                            next.active = id;
                            panel.edit(State::Onboard(next));
                        },
                    ),
                ))
            }
            Section::Button(index) => {
                let Some(binding) = draft.binding(index) else {
                    return view.child(warning(t!("razer.memory.locked")));
                };
                view.child(self.binding_controls(
                    t!("razer.memory.binding"),
                    Some(binding),
                    true,
                    move |binding| {
                        let mut next = current;
                        next.bind(index, binding);
                        State::Onboard(next)
                    },
                    cx,
                ))
            }
            Section::Stages => {
                let Some(stages) = draft.stages else {
                    return view.child(warning(t!("razer.memory.invalid_stages")));
                };
                view.child(self.dpi_stages(stages, MAX_DPI, cx))
            }
        }
    }

    pub(super) fn dpi_stages(
        &self,
        stages: super::protocol::memory::Stages,
        max_dpi: u16,
        cx: &mut Context<Self>,
    ) -> Div {
        let mut view = column().gap_3().child(hint(t!("razer.memory.stage_help")));
        for (i, stage) in stages.visible().iter().enumerate() {
            let label = if stages.is_active(i) {
                t!("razer.memory.current", i + 1)
            } else {
                t!("razer.memory.stage", i + 1)
            };
            let mut axes = row().gap_3();
            for (axis, name) in ["DPI X", "DPI Y"].into_iter().enumerate() {
                let position = (stage.dpi[axis] - 100) as f32 / (max_dpi - 100) as f32;
                axes = axes.child(column().flex_1().min_w_0().child(slider(
                    format!("razer-stage-{i}-{axis}"),
                    name,
                    position,
                    stage.dpi[axis].to_string(),
                    ACCENT,
                    self,
                    cx,
                    move |panel, position, _| {
                        let steps = max_dpi / 100 - 1;
                        let step = (position.clamp(0., 1.) * steps as f32).round() as u16;
                        if let Some(values) = &mut panel.values {
                            let table = match &mut values.draft {
                                State::Onboard(memory) => memory.stages.as_mut(),
                                State::Stages(stages) => Some(stages),
                                _ => None,
                            };
                            let Some(table) = table else { return };
                            table.rows[i].dpi[axis] = 100 + 100 * step;
                            panel.confirmed = false;
                        }
                    },
                )));
            }
            view = view.child(labeled(label, axes));
        }
        view
    }
}
