//! The effect controls edit one target at a time. Groups share the layout and
//! the master power/PC switches, but each profile owns its own overrides.
use super::*;
use ngine_core::layout::Slot;

fn starter(master: SyncProfile) -> SyncProfile {
    let builtin =
        !matches!(master.mode, SyncMode::Image | SyncMode::Script(_)) && supported(&master);
    SyncProfile {
        enabled: false,
        pc: false,
        mode: if builtin {
            master.mode
        } else {
            SyncMode::Solid
        },
        image_id: 0,
        screen: false,
        knobs: Default::default(),
        ..master
    }
}

impl Settings {
    pub(in super::super) fn master(&self) -> SyncProfile {
        if self.library.target.is_some() {
            self.library.edit.active().sync
        } else {
            self.draft
        }
    }

    pub(in super::super) fn toggle_pc(&mut self) {
        let pc = !self.master().pc;
        self.library.edit.active_mut().sync.pc = pc;
        if self.library.target.is_none() {
            self.draft.pc = pc;
        }
    }

    pub(in super::super) fn effect_error(&self, profile: &SyncProfile) -> Option<&'static str> {
        if !supported(profile) {
            Some(t!("hub.linux.unsupported"))
        } else if profile.mode == SyncMode::Game && !self.game_available() {
            Some(t!("hub.sync.game_help"))
        } else {
            None
        }
    }

    pub(in super::super) fn effects_error(&self) -> Option<&'static str> {
        let active = self.library.edit.active();
        self.effect_error(&self.master()).or_else(|| {
            active
                .groups
                .iter()
                .filter_map(|id| active.effects.get(id))
                .find_map(|p| self.effect_error(p))
        })
    }

    pub(super) fn edited_effect(&self) -> SyncProfile {
        let active = self.library.edit.active();
        self.library
            .target
            .and_then(|id| active.effects.get(&id))
            .copied()
            .unwrap_or(active.sync)
    }

    pub(in super::super) fn collect_effect(&mut self) {
        let active = self.library.edit.active_mut();
        if let Some(id) = self.library.target {
            if let Some(effect) = active.effects.get_mut(&id) {
                *effect = self.draft;
            }
        } else {
            active.sync = self.draft;
        }
    }

    fn set_target(&mut self, target: Option<u32>, cx: &mut Context<Self>) {
        self.map.closeup = None;
        self.library.target = target;
        self.draft = self.edited_effect();
        self.move_start = false;
        self.started.restart();
        self.notice = None;
        self.menu = None;
        self.dragging = None;
        if self.draft.mode.audio() && self.sources.is_empty() {
            self.read_sources(cx);
        }
    }

    /// Follow the same projected assignment as the LED renderer. A group
    /// inheriting its parent's effect must not gain an override on navigation.
    pub(crate) fn open_device(&mut self, target: &studio::Target, cx: &mut Context<Self>) {
        self.refresh_profile(true, cx);
        self.collect_effect();
        let layout = self.library.edit.project(&self.map.layout);
        let models = studio::figures::Models::connected(cx);
        if let Some((slot, _)) = models.isolate(&layout, target)
            && !self.library.failed
        {
            let group = layout.group_for(slot);
            self.set_target(group, cx);
            self.library.selected = group;
            self.map.focus_device(slot, target.clone());
            self.open_tab(Editor::Effects);
        } else {
            self.map.closeup = None;
            self.open_tab(Editor::Devices);
            self.notice = Some(t!("lights.map_unavailable"));
        }
        cx.notify();
    }

    pub(in super::super) fn preview_picker(
        &self,
        models: &studio::figures::Models,
        layout: &Layout,
        cx: &mut Context<Self>,
    ) -> Option<gpui::AnyElement> {
        let targets = models.targets(layout, self.library.target);
        if targets.is_empty() && self.map.closeup.is_none() {
            return None;
        }
        let mut names = vec![gpui::SharedString::from(t!("lights.map_all"))];
        let mut ids = vec![None];
        for (target, name) in targets {
            ids.push(Some(target));
            names.push(name.into());
        }
        let index = ids.iter().position(|id| *id == self.map.closeup);
        let current = index.map_or_else(|| t!("lights.map_missing").into(), |i| names[i].clone());
        Some(select_marked(
            "studio-preview-device",
            t!("lights.map_preview"),
            (current, index),
            names,
            self,
            cx,
            move |view, i, cx| {
                let Some(target) = ids.get(i) else { return };
                if let Some(target) = target {
                    let current = view.library.edit.project(&view.map.layout);
                    if let Some((slot, _)) =
                        studio::figures::Models::connected(cx).isolate(&current, target)
                        && current.group_for(slot) == view.library.target
                    {
                        view.map.focus_device(slot, target.clone());
                    } else {
                        view.notice = Some(t!("lights.map_unavailable"));
                    }
                } else {
                    view.map.closeup = None;
                }
            },
        ))
    }

    fn edit_target(&mut self, target: Option<u32>, cx: &mut Context<Self>) {
        self.collect_effect();
        if let Some(id) = target {
            let profile = self.library.edit.active_mut();
            if !profile.groups.contains(&id) {
                return;
            }
            let base = profile.sync;
            profile.effects.entry(id).or_insert_with(|| starter(base));
            self.library.selected = Some(id);
        }
        self.set_target(target, cx);
        self.open_tab(Editor::Effects);
    }

    pub(super) fn check_target(&mut self, cx: &mut Context<Self>) {
        let active = self.library.edit.active();
        if self
            .library
            .target
            .is_some_and(|id| !active.groups.contains(&id) || !active.effects.contains_key(&id))
        {
            self.set_target(None, cx);
        }
    }

    pub(super) fn toggle_assignment(&mut self, profile: u32, id: u32, cx: &mut Context<Self>) {
        self.collect_effect();
        self.library.edit.toggle_group_in(profile, id);
        self.check_target(cx);
        self.notice = None;
    }

    fn inherit(&mut self, id: u32, cx: &mut Context<Self>) {
        self.collect_effect();
        self.library.edit.active_mut().effects.remove(&id);
        self.check_target(cx);
        self.notice = None;
    }

    pub(in super::super) fn effect_picker(&self, cx: &mut Context<Self>) -> Option<gpui::Div> {
        let lib = &self.library.edit;
        let active = lib.active();
        if active.groups.is_empty() {
            return Some(crate::lighting::target_label(t!("studio.base")));
        }
        let mut ids = vec![None];
        let mut names = vec![t!("studio.base").to_owned()];
        for group in lib.groups.iter().filter(|g| active.groups.contains(&g.id)) {
            ids.push(Some(group.id));
            names.push(group.name.clone());
        }
        let current = ids
            .iter()
            .position(|&i| i == self.library.target)
            .unwrap_or(0);
        let picker = select(
            "effect-target",
            "",
            names[current].clone(),
            names.into_iter().map(Into::into).collect(),
            self,
            cx,
            move |view, idx, cx| {
                if let Some(&target) = ids.get(idx) {
                    view.edit_target(target, cx);
                }
            },
        );
        let mut bar = row()
            .gap_2()
            .flex_wrap()
            .child(card_title(t!("studio.target")))
            .child(div().w(px(186.)).child(picker));
        if let Some(id) = self.library.target {
            bar = bar.child(icon_button(
                "reset-group-effect",
                Icon::Undo,
                t!("studio.inherit_effect"),
                true,
                cx,
                move |view, cx| view.inherit(id, cx),
            ));
        }
        Some(bar)
    }

    pub(super) fn group_effect_panel(&self, id: u32, cx: &mut Context<Self>) -> gpui::Div {
        let lib = &self.library.edit;
        let active = lib.active();
        let Some(index) = lib.groups.iter().position(|g| g.id == id) else {
            return column();
        };
        if !active.groups.contains(&id) {
            return column().child(hint(t!("studio.unassigned")));
        }
        let effect = active.effects.get(&id);
        let mut controls = row().gap_2().flex_wrap().child(button_with(
            "group-edit-effect",
            Icon::Motion,
            if effect.is_some() {
                t!("studio.edit_effect")
            } else {
                t!("studio.override")
            },
            true,
            cx,
            move |view, cx| view.edit_target(Some(id), cx),
        ));
        if effect.is_some() {
            controls = controls.child(button(
                "group-inherit",
                t!("studio.inherit_effect"),
                true,
                cx,
                move |view, cx| view.inherit(id, cx),
            ));
        }
        let group = &lib.groups[index];
        let overlaps = lib.groups.iter().enumerate().any(|(i, g)| {
            i != index
                && active.groups.contains(&g.id)
                && active.effects.contains_key(&g.id)
                && g.members.iter().any(|m| group.members.contains(m))
        });
        let mut panel = column()
            .gap_2()
            .child(hint(if let Some(p) = effect {
                format!(
                    "{} · {}",
                    t!("studio.override"),
                    if p.mode == SyncMode::Game {
                        crate::lighting::game::assignment(p)
                    } else {
                        gallery::effect_name(p.mode).to_owned()
                    }
                )
            } else {
                t!("studio.base").to_owned()
            }))
            .child(controls);
        if overlaps && effect.is_some() {
            panel = panel.child(hint(t!("studio.priority")));
            if index > 0 {
                panel = panel.child(row().child(button(
                    "group-first",
                    t!("studio.first"),
                    true,
                    cx,
                    move |view, _| {
                        let groups = &mut view.library.edit.groups;
                        if let Some(i) = groups.iter().position(|g| g.id == id) {
                            groups[..=i].rotate_right(1);
                        }
                    },
                )));
            }
        }
        panel.child(divider())
    }

    pub(super) fn member_effect_note(&self, output: &Layout, active: bool, slot: Slot) -> String {
        if !self.map.layout.get(slot).visible {
            return t!("studio.hidden").to_owned();
        }
        let lib = &self.library.edit;
        if active
            && let Some(id) = output.group_for(slot)
            && let Some(group) = lib.groups.iter().find(|g| g.id == id)
        {
            return t!("studio.owner", group.name.as_str());
        }
        String::new()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn overrides_do_not_inherit_screen_sources_or_hardware_permissions() {
        let main = SyncProfile {
            mode: SyncMode::Image,
            screen: true,
            image_id: 17,
            pc: true,
            enabled: true,
            ..Default::default()
        };
        let custom = starter(main);
        assert_eq!(custom.mode, SyncMode::Solid);
        assert!(!custom.pc && !custom.enabled && !custom.screen);
        assert_eq!(custom.image_id, 0);
        assert_eq!(
            starter(SyncProfile {
                mode: SyncMode::Breathe,
                ..main
            })
            .mode,
            SyncMode::Breathe
        );
    }
    #[test]
    fn priority_indicator_agrees_with_the_projected_layout() {
        let mut lib = Library::default();
        let a = lib.add_group("A").unwrap();
        let b = lib.add_group("B").unwrap();
        let slot = Part::Keyboard.into();
        lib.active_mut().layout.set_visible(slot, true);
        for id in [b, a] {
            lib.toggle_group(id);
            lib.toggle_member(id, slot);
            let mut effect = starter(lib.active().sync);
            effect.mode = SyncMode::Solid;
            effect.color = ngine_core::config::Rgb(id as u8, 17, 0);
            lib.active_mut().effects.insert(id, effect);
        }
        for winner in [a, b] {
            assert_eq!(lib.effective_layout().group_for(slot), Some(winner));
            assert_eq!(
                lib.effective_layout()
                    .effect_for(Part::Keyboard, None)
                    .unwrap()
                    .color
                    .0,
                winner as u8
            );
            lib.groups.reverse();
        }
        lib.active_mut().effects.remove(&a);
        assert_eq!(lib.effective_layout().group_for(slot), Some(b));
        lib.active_mut().effects.remove(&b);
        let output = lib.effective_layout();
        assert!(output.get(slot).visible);
        assert_eq!(output.group_for(slot), None);
    }
}
