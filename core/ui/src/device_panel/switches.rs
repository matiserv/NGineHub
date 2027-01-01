//! One response editor for every keyboard exposing Magnetic controls.

use gpui::{Context, ParentElement, Styled, div, px, rgb};
use ngine_core::{
    device::{
        Identity, Input, Magnetic, Setting, Settings, SnapPair, Stroke, Unit, Value,
        switches::{self, Phase, Priority, Review, SelectionValue, WASD},
    },
    protocols::onboard::functions,
    t,
};

use super::{
    Panel,
    view::{BOX, Controls},
};
use crate::{
    stage::{Cap, Press},
    widgets::*,
};

#[derive(Default)]
pub(super) struct Selection {
    pub ids: Vec<u16>,
    multiple: bool,
}

impl Selection {
    fn choose(&mut self, id: u16, current: u16) {
        if !self.multiple {
            self.ids = vec![id];
        } else {
            if self.ids.is_empty() {
                self.ids.push(current);
            }
            if self.ids.contains(&id) {
                if self.ids.len() > 1 {
                    self.ids.retain(|&key| key != id);
                }
            } else {
                self.ids.push(id);
            }
        }
    }
}

fn names(ids: impl IntoIterator<Item = u16>) -> String {
    ids.into_iter()
        .map(Magnetic::key)
        .collect::<Vec<_>>()
        .join(" · ")
}

fn pair_name(pair: SnapPair) -> String {
    names(pair.keys().map(u16::from))
}

fn selected_label(input: &Input) -> Option<&'static str> {
    let Input::Choice { selected, options } = input else {
        return None;
    };
    options
        .iter()
        .find(|o| o.value == *selected)
        .map(|o| o.caption())
}

impl Panel {
    pub(super) fn mixed(&self, setting: Setting) -> bool {
        matches!(setting,Setting::Magnetic(_,field) if self.switches.ids.len() > 1 &&
            self.edited().is_some_and(|s| switches::common(s,&self.switches.ids,field)
            == Some(SelectionValue::Mixed)))
    }

    fn pick_switch(&mut self, key: u16, current: u16) {
        self.travel = None;
        self.switches.choose(key, current);
    }

    pub(super) fn switch_page(
        &self,
        draft: &Settings,
        controls: &Controls,
        ids: Vec<u16>,
        cx: &mut Context<Self>,
    ) -> gpui::Div {
        let first = [ids[0]];
        let selection: &[u16] = if self.switches.ids.is_empty() {
            &first
        } else {
            &self.switches.ids
        };
        let key = selection[0];
        let single = selection.len() == 1;
        let width = (self.width - BOX).max(0.);
        let keyboard = self.keyboard();
        let physical = keyboard
            .keys
            .iter()
            .any(|placed| ids.contains(&u16::from(placed.key.hid)));
        let head = if selection.len() == 1 {
            Magnetic::key(key)
        } else {
            t!("device.switch.count", selection.len())
        };
        let changed = self
            .draft
            .as_ref()
            .and_then(|d| Review::changed(&d.stored, &d.edited));
        let board = physical.then(|| {
            keyboard.render(
                &self.scene(width),
                &self.id("switch-board"),
                |placed| {
                    let id = u16::from(placed.hid);
                    Cap {
                        enabled: ids.contains(&id),
                        selected: selection.contains(&id),
                        light: keyboard.colours[usize::from(placed.hid)],
                        marked: changed.as_ref().is_some_and(|review| review.affects(id)),
                    }
                },
                Press::Pick,
                cx,
                move |panel, picked, _, _| panel.pick_switch(picked.hid.into(), key),
            )
        });
        let mut tools = row()
            .flex_wrap()
            .gap_2()
            .child(tile(
                self.id("one-switch"),
                t!("device.switch.one"),
                !self.switches.multiple,
                cx,
                move |panel: &mut Panel, _| {
                    panel.travel = None;
                    panel.switches = Selection {
                        ids: vec![key],
                        multiple: false,
                    };
                },
            ))
            .child(tile(
                self.id("many-switches"),
                t!("device.switch.many"),
                self.switches.multiple,
                cx,
                |panel: &mut Panel, _| panel.switches.multiple = true,
            ));
        if WASD.iter().all(|id| ids.contains(id)) {
            tools = tools.child(button(
                self.id("switch-wasd"),
                "WASD",
                true,
                cx,
                |panel: &mut Panel, _| {
                    panel.travel = None;
                    panel.switches = Selection {
                        ids: WASD.to_vec(),
                        multiple: true,
                    };
                },
            ));
        }
        let choose = select(
            self.id("magnetic-key"),
            if self.switches.multiple {
                t!("device.switch.pick")
            } else {
                t!("device.pick_key")
            },
            head.clone(),
            ids.iter().map(|&id| Magnetic::key(id).into()).collect(),
            self,
            cx,
            move |panel, index, _| {
                if let Some(&id) = ids.get(index) {
                    panel.pick_switch(id, key);
                }
            },
        );
        let picker = panel_box()
            .gap_3()
            .child(tools)
            .children(board)
            .child(choose)
            .children(
                (!single).then(|| hint(names(selection.iter().copied())).text_color(rgb(ACCENT))),
            );
        let mut own = Vec::new();
        let mut global = Vec::new();
        for &(setting, input) in controls {
            match setting {
                Setting::Magnetic(id, field)
                    if id == key && switches::common(draft, selection, field).is_some() =>
                {
                    own.push((setting, input));
                }
                Setting::Magnetic(..) => {}
                _ => global.push((setting, input)),
            }
        }
        let mut editor = card(format!("{} · {head}", t!("device.topic.response")));
        if !single {
            editor = editor.child(hint(t!("device.switch.shared")));
        }
        if own.is_empty() {
            editor = editor.child(warning(t!("device.switch.no_common")));
        }
        for &(setting, input) in &own {
            editor = editor.child(self.control(setting, input, cx));
        }
        let travel = self.travel(draft, &own, cx);
        let sample = single.then(|| self.travel_sample(key, cx)).flatten();
        let actions = single.then(|| self.actions(draft, key, cx)).flatten();
        let show_graph = travel.is_some() || sample.is_some() || actions.is_some();
        let visual = column()
            .min_w_0()
            .gap_3()
            .children(travel.map(|graph| panel_box().child(graph)))
            .children(sample)
            .children(actions);
        let details = if !show_graph {
            editor
        } else if self.width >= 780. {
            row()
                .items_start()
                .gap_4()
                .child(visual.flex_1())
                .child(editor.w(px(320.)).flex_none())
        } else {
            column().gap_3().child(visual).child(editor)
        };
        let global = (!global.is_empty()).then(|| {
            let only_global_point = !controls
                .iter()
                .any(|(s, _)| matches!(s, Setting::Magnetic(_, Magnetic::Actuation)));
            card(t!("device.switch.global"))
                .children(
                    only_global_point
                        .then(|| self.travel(draft, &global, cx))
                        .flatten(),
                )
                .children(
                    global
                        .into_iter()
                        .map(|(setting, input)| self.control(setting, input, cx)),
                )
        });
        column()
            .gap_4()
            .child(picker)
            .child(details)
            .children(global)
            .children(self.calibration(cx))
    }

    fn travel_sample(&self, key: u16, cx: &mut Context<Self>) -> Option<gpui::Div> {
        if !self.device.connection.as_ref()?.can_preview_travel() {
            return None;
        }
        let sample = self
            .travel
            .and_then(|(id, _, value)| (id == key).then_some(value).flatten());
        let value = sample
            .map(|v| format!("{v}%"))
            .unwrap_or_else(|| t!("device.magnetic.no_sample").into());
        Some(
            panel_box()
                .gap_2()
                .child(switch_enabled(
                    self.id("preview-travel"),
                    t!("device.magnetic.preview"),
                    value,
                    self.travel.is_some(),
                    !self.busy(),
                    cx,
                    move |panel: &mut Panel, cx| panel.preview_travel(key, cx),
                ))
                .children(sample.map(|v| {
                    div().h(px(4.)).w_full().rounded_full().bg(rgb(LINE)).child(
                        div()
                            .h_full()
                            .rounded_full()
                            .bg(rgb(ACCENT))
                            .w(gpui::relative(f32::from(v) / 100.)),
                    )
                })),
        )
    }

    fn actions(&self, draft: &Settings, id: u16, cx: &mut Context<Self>) -> Option<gpui::Div> {
        let field = |key| Setting::Magnetic(id, key);
        let mut content = column().gap_3();
        let mut any = false;
        if let Some(pair) = switches::custom_pairs(draft).find(|p| p.contains(&id)) {
            let mode = draft
                .input(Setting::Magnetic(pair[0], Magnetic::Socd))
                .and_then(selected_label);
            let owner = Magnetic::key(pair[0]);
            let mut item = card(format!("SOCD · {}", names(pair))).children(mode.map(hint));
            if let Some(mode) = draft.number(Setting::Magnetic(pair[0], Magnetic::Socd)) {
                item = item.child(hint(t!("device.switch.sequence", names(pair))));
                for reverse in [false, true] {
                    if let Some(states) = switches::custom_sequence(pair, mode, reverse, true) {
                        let labels = states.map(|ids| {
                            if ids.is_empty() {
                                "—".to_owned()
                            } else {
                                names(ids)
                            }
                        });
                        item = item.child(div().text_color(rgb(ACCENT)).child(labels.join(" → ")));
                    }
                }
                if draft.is_on(Setting::Magnetic(pair[0], Magnetic::SocdBottom)) == Some(true) {
                    item = item.child(hint(t!("device.socd.bottom")));
                }
            }
            if pair[0] != id {
                item = item.child(hint(t!("device.socd.owner", owner)));
            }
            content = content.child(item);
            any = true;
        }
        if let Some(depth) = draft.number(field(Magnetic::Secondary)) {
            let item = card(format!(
                "{} · {}",
                t!("device.magnetic.secondary"),
                Unit::Travel.format(depth)
            ))
            .child(hint(t!("device.switch.threshold")));
            content = content.child(item);
            any = true;
        }
        if let Some(mode) = draft.input(field(Magnetic::Socd)).and_then(selected_label)
            && let Some(&pair) = draft.socd_pairs.iter().find(|p| p[0] == id)
        {
            content = content.child(hint(format!("Rapid Tap · {} · {mode}", names(pair))));
            any = true;
        }
        if let Some(pair) = SnapPair::ALL
            .into_iter()
            .find(|p| p.keys().map(u16::from).contains(&id))
            && draft.is_on(Setting::SnapTap(pair)) == Some(true)
            && draft.visible_controls().any(|(setting, input)| {
                matches!((setting,input),
                (Setting::Magnetic(_,Magnetic::Function),Input::Choice{options,..})
                if options.iter().any(|choice|choice.value == u32::from(functions::DKS)))
            })
        {
            content = content.child(banner(t!("device.switch.in_pair", pair_name(pair))));
            any = true;
        }
        if draft.input(field(Magnetic::Dks(1, Stroke::Key))).is_some() {
            content = content.child(timeline(draft, id));
            if let Some(pair) = SnapPair::ALL
                .into_iter()
                .find(|p| p.keys().map(u16::from).contains(&id))
                && !draft
                    .visible_controls()
                    .any(|(s, _)| matches!(s, Setting::Magnetic(_, Magnetic::SocdPartner)))
                && [self.stored(), Some(draft)].into_iter().flatten().any(|s| {
                    SnapPair::ALL
                        .iter()
                        .any(|&p| s.input(Setting::SnapTap(p)).is_some())
                })
            {
                content = content.child(warning(t!("device.switch.dks_pair", pair_name(pair))));
            }
            any = true;
        } else if let Some(connection) = &self.device.connection
            && let Some(saved) = self.stored()
            && let Some(proposal) = switches::two_stage(connection.as_ref(), saved, draft, id)
            && let Some(Input::Choice { options, .. }) =
                proposal.input(field(Magnetic::Dks(2, Stroke::Key)))
        {
            let choices = options
                .iter()
                .filter(|o| o.value != 0 && o.value != u32::from(id))
                .copied()
                .collect::<Vec<_>>();
            if !choices.is_empty() {
                let select = select(
                    self.id("two-stage"),
                    t!("device.switch.two_stage"),
                    t!("device.switch.second"),
                    choices.iter().map(|choice| choice.label.into()).collect(),
                    self,
                    cx,
                    move |panel, index, _| {
                        if let Some(choice) = choices.get(index) {
                            panel.apply_two_stage(id, choice.value);
                        }
                    },
                );
                content = content.child(
                    card("2-in-1 · DKS")
                        .child(hint(t!("device.switch.depths")))
                        .child(select),
                );
                any = true;
            }
        }
        any.then_some(content)
    }

    fn apply_two_stage(&mut self, id: u16, second: u32) {
        if self.busy()
            || self.review.is_some()
            || self.switches.ids.len() > 1
            || self.switches.ids.first().is_some_and(|&key| key != id)
        {
            return;
        }
        if let (Some(draft), Some(connection)) = (&self.draft, &self.device.connection)
            && let Some(mut proposal) =
                switches::two_stage(connection.as_ref(), &draft.stored, &draft.edited, id)
            && proposal.set(
                Setting::Magnetic(id, Magnetic::Dks(2, Stroke::Key)),
                Value::Number(second),
            )
        {
            self.replace_edit(proposal);
        }
    }

    pub(super) fn pair_preview(&self, draft: &Settings) -> gpui::Div {
        let mut preview = column().gap_2();
        for pair in SnapPair::ALL {
            if switches::dks_pair(draft, pair) {
                preview = preview.child(warning(t!("device.switch.dks_pair", pair_name(pair))));
                continue;
            }
            if draft.is_on(Setting::SnapTap(pair)) != Some(true) {
                continue;
            }
            let Some(mode) = draft
                .number(Setting::SnapTapMode(pair))
                .and_then(Priority::from_mode)
            else {
                preview = preview.child(hint(format!("Snap Tap · {}", pair_name(pair))));
                continue;
            };
            let mut rows = column()
                .gap_1()
                .child(hint(t!("device.switch.sequence", pair_name(pair))));
            for reverse in [false, true] {
                let states = mode.sequence(pair, reverse, true);
                let keys = states
                    .map(|v| v.map_or_else(|| "—".into(), |k| Magnetic::key(k.into())))
                    .join(" → ");
                rows = rows.child(div().text_color(rgb(ACCENT)).child(keys));
            }
            preview = preview.child(rows);
        }
        preview
    }

    pub(super) fn can_save_switches(&self, review: &Review) -> bool {
        !review.blocked()
            && self.cache.current(self.request_id)
            && self
                .stored()
                .is_some_and(|s| s.identity != Identity::Unknown)
            && !self.device.instance.trim().is_empty()
            && self.read_instance.as_ref() == Some(&self.device.instance)
    }

    pub(super) fn switch_review(&self, review: &Review) -> gpui::Div {
        let mut notes = column().gap_1();
        if review.global {
            notes = notes.child(hint(t!("device.switch.global_change")));
        }
        if review.rapid_tap {
            notes = notes.child(hint("Rapid Tap"));
        }
        let labels = review.labels().collect::<Vec<_>>();
        if !labels.is_empty() {
            notes = notes.child(hint(t!("device.switch.affected", labels.join(" · "))));
        }
        for &pair in &review.conflicts {
            notes = notes.child(warning(t!("device.switch.conflict", pair_name(pair))));
        }
        for &pair in &review.overlaps {
            notes = notes.child(warning(t!("device.socd.overlap", names(pair))));
        }
        if !review.invalid_dks.is_empty() {
            notes = notes.child(warning(t!(
                "device.dks.invalid",
                names(review.invalid_dks.iter().copied())
            )));
        }
        if !review.blocked() && !self.can_save_switches(review) {
            notes = notes.child(warning(t!("device.error.changed")));
        }
        notes
    }
}

fn timeline(draft: &Settings, id: u16) -> gpui::Div {
    let field = |field| Setting::Magnetic(id, field);
    let at = |parameter| {
        draft
            .number(field(parameter))
            .map(|d| Unit::Travel.format(d))
    };
    let full = at(Magnetic::DksFull);
    let first =
        at(Magnetic::DksStart).or_else(|| full.as_ref().and_then(|_| at(Magnetic::Actuation)));
    let names = [
        t!("device.dks.press"),
        t!("device.dks.bottom"),
        t!("device.dks.lift"),
        t!("device.dks.release"),
    ];
    let mut grid = card("DKS").gap_2();
    let mut lines = 0;
    for step in 1..=4 {
        let entry = |part| field(Magnetic::Dks(step, part));
        let Some(input) = draft.input(entry(Stroke::Key)) else {
            continue;
        };
        if input.value() == Value::Number(0) {
            continue;
        }
        let Some(mask) = draft.number(entry(Stroke::Moment)) else {
            continue;
        };
        let label = selected_label(input).unwrap_or("?");
        let Some(phases) = switches::phases(mask) else {
            grid = grid.child(warning(format!("{label} · {}", t!("device.other"))));
            lines += 1;
            continue;
        };
        let phases = phases.into_iter().enumerate().map(|(i, phase)| {
            let symbol = phase.symbol();
            let color = match phase {
                Phase::Tap => ACCENT,
                Phase::Hold => GOOD,
                Phase::Release => CHAT,
                Phase::Idle => TEXT_DIM,
            };
            let depth = if i == 0 || i == 3 { &first } else { &full };
            column()
                .flex_1()
                .min_w_0()
                .p_2()
                .gap_1()
                .rounded_md()
                .bg(faded(color, 0.10))
                .child(
                    div()
                        .text_color(rgb(color))
                        .child(format!("{symbol} {label}")),
                )
                .child(hint(names[i]))
                .children(depth.as_ref().map(|depth| hint(depth.clone())))
        });
        grid = grid.child(row().items_start().gap_1().children(phases));
        lines += 1;
    }
    if lines == 0 {
        grid = grid.child(hint(t!("device.magnetic.none")));
    }
    grid.child(hint(t!("device.switch.legend")))
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn switch_picker_preserves_an_explicit_focus_and_treats_matrix_indices_separately() {
        let mut picked = Selection {
            ids: Vec::new(),
            multiple: true,
        };
        picked.choose(7, 4);
        assert_eq!(picked.ids, [4, 7]);
        picked.choose(260, 4);
        picked.choose(4, 4);
        assert_eq!(picked.ids, [7, 260]);
        picked.choose(7, 7);
        picked.choose(260, 260);
        assert_eq!(picked.ids, [260]);
        picked.multiple = false;
        picked.choose(4, 260);
        assert_eq!(picked.ids, [4]);
    }
}
