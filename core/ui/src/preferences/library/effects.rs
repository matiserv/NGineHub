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

fn first_group(lib: &Library, layout: &Layout, slot: Slot) -> Option<u32> {
    let profile = lib.active();
    lib.groups
        .iter()
        .find(|g| {
            profile.groups.contains(&g.id)
                && profile.effects.contains_key(&g.id)
                && g.contains(layout, slot)
        })
        .map(|g| g.id)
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

    pub(in super::super) fn effects_supported(&self) -> bool {
        let active = self.library.edit.active();
        supported(&self.master())
            && active
                .groups
                .iter()
                .filter_map(|id| active.effects.get(id))
                .all(supported)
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
        self.library.target = target;
        self.draft = self.edited_effect();
        self.group = gallery::group_of(self.draft.mode);
        self.move_start = false;
        self.started = Instant::now();
        self.notice = None;
        self.menu = None;
        self.dragging = None;
        if self.draft.mode.audio() && self.sources.is_empty() {
            self.read_sources(cx);
        }
        if self.editor == Editor::Background && self.draft.mode == SyncMode::Solid {
            self.open_tab(Editor::Effects);
        }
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

    pub(super) fn effect_picker(&self, cx: &mut Context<Self>) -> gpui::Div {
        let lib = &self.library.edit;
        let active = lib.active();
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
        bar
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
                    gallery::effect_name(p.mode)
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

    pub(super) fn member_effect_note(&self, active: bool, slot: Slot) -> String {
        if !self.map.layout.get(slot).visible {
            return t!("studio.hidden").to_owned();
        }
        let lib = &self.library.edit;
        if active
            && let Some(id) = first_group(lib, &self.map.layout, slot)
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
            assert_eq!(first_group(&lib, &lib.active().layout, slot), Some(winner));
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
        assert_eq!(first_group(&lib, &lib.active().layout, slot), Some(b));
    }
}
