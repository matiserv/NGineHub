//! Profile i układ współdzielą szkic. Dopiero zapis przenosi go do silników.
use super::*;
use crate::field::text_field;
use ngine_core::desk::studio::{Library, MAX_GROUPS, MAX_PROFILES};
use std::io;

mod effects;

#[derive(Clone, Copy, PartialEq, Eq)]
enum Action {
    New,
    Copy,
    Rename,
    Remove,
    AddGroup,
    RenameGroup(u32),
    RemoveGroup(u32),
}

impl Action {
    fn title(self) -> &'static str {
        match self {
            Self::New => t!("studio.new_profile"),
            Self::Copy => t!("studio.duplicate"),
            Self::Rename | Self::RenameGroup(_) => t!("studio.rename"),
            Self::Remove => t!("studio.remove_profile"),
            Self::AddGroup => t!("studio.new_group"),
            Self::RemoveGroup(_) => t!("studio.remove_group"),
        }
    }

    fn deletes(self) -> bool {
        matches!(self, Self::Remove | Self::RemoveGroup(_))
    }
}

pub(super) struct Workspace {
    pub(super) saved: Library,
    pub(super) edit: Library,
    pub(super) failed: bool,
    pub(super) session: u64,
    scanned: u64,
    selected: Option<u32>,
    /// None selects the profile effect. Selecting a group edits only its
    /// override in this profile, leaving the shared geometry untouched.
    pub(super) target: Option<u32>,
    action: Option<Action>,
    name: String,
    invalid: bool,
}

impl Workspace {
    pub(super) fn open(rgb: bool, cx: &App) -> Self {
        let result = if rgb {
            Library::load()
        } else {
            Ok(Library::default())
        };
        let failed = result.is_err();
        let mut saved = result.unwrap_or_default();
        let mut scanned = 0;
        if rgb && let Some(inv) = cx.try_global::<crate::Inventory>() {
            scanned = inv.generation;
            for profile in &mut saved.profiles {
                studio::assign_instances(&mut profile.layout, inv);
            }
        }
        Self {
            selected: saved.groups.first().map(|g| g.id),
            target: None,
            edit: saved.clone(),
            saved,
            failed,
            scanned,
            action: None,
            name: String::new(),
            session: 0,
            invalid: false,
        }
    }
}

fn save_error(error: io::Error) -> &'static str {
    if error.kind() == io::ErrorKind::WouldBlock {
        t!("studio.conflict")
    } else {
        t!("hub.save_error")
    }
}

impl Settings {
    pub(crate) fn dirty(&self) -> bool {
        self.rgb
            && (self.library.edit != self.library.saved
                || self.draft != self.edited_effect()
                || self.map.layout != self.library.edit.active().layout)
    }

    pub(super) fn open_tab(&mut self, tab: Editor) {
        self.menu = None;
        self.field = None;
        self.dragging = None;
        self.map.finish_drag();
        self.library.action = None;
        self.editor = tab;
    }

    pub(crate) fn open_map(&mut self, cx: &mut Context<Self>) {
        self.open_tab(Editor::Map);
        cx.notify();
    }

    fn restore_profile(&mut self, cx: &mut Context<Self>) {
        self.library.target = None;
        self.library.session = self.library.session.wrapping_add(1);
        let profile = self.library.edit.active();
        self.map.reset(profile.layout.clone());
        self.draft = profile.sync;
        self.media = Default::default();
        self.started = Instant::now();
        self.group = gallery::group_of(self.draft.mode);
        self.notice = None;
        self.open_tab(
            if self.draft.mode == SyncMode::Solid && self.editor == Editor::Background {
                Editor::Effects
            } else {
                self.editor
            },
        );
        if self.draft.mode.audio() && self.sources.is_empty() {
            self.read_sources(cx);
        }
    }

    pub(super) fn reload_workspace(&mut self, cx: &mut Context<Self>) {
        let mut next = Workspace::open(true, cx);
        if next.failed {
            self.notice = Some(t!("studio.error"));
            return;
        }
        next.session = self.library.session;
        self.library = next;
        self.current = self.library.saved.output_profile();
        self.profile_cache = Default::default();
        self.restore_profile(cx);
    }

    pub(super) fn refresh_profile(&mut self, refresh: bool, cx: &mut Context<Self>) {
        if refresh {
            self.profile_cache = Default::default();
        }
        let profile = self.profile_cache.current();
        let scan = cx
            .try_global::<crate::Inventory>()
            .map_or(0, |inv| inv.generation);
        if !refresh && self.library.scanned == scan && self.current == profile {
            return;
        }
        self.library.scanned = scan;
        if self.dirty() || self.library.action.is_some() {
            // Zmiana z innego okna nie może nadpisać szkicu. Zapis porówna stan plików.
            self.current = profile;
        } else {
            self.reload_workspace(cx);
        }
    }

    fn collect_profile(&mut self) {
        self.map.finish_drag();
        self.collect_effect();
        let active = self.library.edit.active_mut();
        active.layout = self.map.layout.clone();
    }

    fn keep_profile(&mut self) -> bool {
        self.collect_profile();
        let master = self.master();
        if master.mode == SyncMode::Image && !master.screen
            || matches!(master.mode, SyncMode::Script(_))
        {
            let clip = self.media.ready_clip(&master);
            let script = self.scripts.source(master.mode);
            if let Err(e) = self.library.edit.store_source(clip, script) {
                self.notice = Some(save_error(e));
                return false;
            }
        }
        true
    }

    pub(crate) fn save_rgb(&mut self) -> bool {
        self.commit_rgb(self.current.enabled)
    }

    pub(super) fn commit_rgb(&mut self, enabled: bool) -> bool {
        if self.library.failed {
            self.notice = Some(t!("studio.error"));
            return false;
        }
        self.collect_profile();
        if enabled && !self.effects_supported() {
            self.notice = Some(t!("hub.linux.unsupported"));
            return false;
        }
        let profile = SyncProfile {
            enabled,
            ..self.master()
        };
        let script = self.scripts.source(profile.mode);
        let clip = match self.media.source_clip(&profile, script) {
            Ok(clip) => clip.or_else(|| self.media.ready_clip(&profile)),
            Err(message) => {
                self.notice = Some(message);
                return false;
            }
        };
        let mut next = self.library.edit.clone();
        next.active_mut().sync = profile;
        if let Err(error) = next.apply(clip, script) {
            self.notice = Some(save_error(error));
            return false;
        }
        self.current = next.output_profile();
        self.library.saved = next.clone();
        self.library.edit = next;
        self.draft = self.edited_effect();
        self.profile_cache = Default::default();
        self.nav.apply_rgb();
        self.notice = Some(t!("studio.saved"));
        true
    }

    pub(super) fn disable_rgb(&mut self, _cx: &mut Context<Self>) {
        if let Err(error) = self.library.edit.disable() {
            self.notice = Some(save_error(error));
            return;
        }
        // Przenosimy tylko zmianę stanu wyjścia, pozostawiając oba szkice.
        let mut baseline = self.library.edit.clone();
        let saved = &self.library.saved;
        baseline.active = saved.active;
        baseline.groups.clone_from(&saved.groups);
        baseline.profiles.clone_from(&saved.profiles);
        self.library.saved = baseline;
        self.current = self.library.edit.output_profile();
        self.profile_cache = Default::default();
        self.nav.apply_rgb();
        self.notice = None;
    }

    fn choose_profile(&mut self, i: usize, cx: &mut Context<Self>) {
        let Some(id) = self.library.edit.profiles.get(i).map(|p| p.id) else {
            return;
        };
        if id != self.library.edit.active && self.keep_profile() && self.library.edit.select(id) {
            self.restore_profile(cx);
        }
    }

    fn begin_action(&mut self, action: Action) {
        self.open_tab(Editor::Profiles);
        let ws = &mut self.library;
        ws.action = Some(action);
        ws.invalid = false;
        ws.name = match action {
            Action::Rename | Action::Remove => ws.edit.active().name.clone(),
            Action::RenameGroup(id) | Action::RemoveGroup(id) => ws
                .edit
                .groups
                .iter()
                .find(|g| g.id == id)
                .map(|g| g.name.clone())
                .unwrap_or_default(),
            _ => String::new(),
        };
    }

    fn confirm_action(&mut self, cx: &mut Context<Self>) {
        let Some(action) = self.library.action else {
            return;
        };
        if matches!(action, Action::New | Action::Copy) && !self.keep_profile() {
            return;
        }
        let ws = &mut self.library;
        let name = ws.name.trim();
        let id = ws.edit.active;
        let changed = match action {
            Action::New => ws.edit.new_profile(name).is_some(),
            Action::Copy => ws.edit.duplicate(name).is_some(),
            Action::Rename => ws.edit.rename_profile(id, name),
            Action::Remove => ws.edit.remove_profile(id),
            Action::AddGroup => {
                if let Some(id) = ws.edit.add_group(name) {
                    ws.selected = Some(id);
                    ws.edit.toggle_group(id)
                } else {
                    false
                }
            }
            Action::RenameGroup(group) => ws.edit.rename_group(group, name),
            Action::RemoveGroup(group) => {
                let removed = ws.edit.remove_group(group);
                ws.selected = ws.edit.groups.first().map(|g| g.id);
                removed
            }
        };
        if !changed {
            ws.invalid = true;
            return;
        }
        ws.action = None;
        self.field = None;
        self.notice = None;
        if self.library.edit.active != id {
            self.restore_profile(cx);
        } else {
            self.check_target(cx);
        }
    }

    pub(super) fn profile_bar(&self, cx: &mut Context<Self>) -> gpui::Div {
        let lib = &self.library.edit;
        let active = lib.active();
        let pick = select(
            "studio-profile",
            "",
            active.name.clone(),
            lib.profiles.iter().map(|p| p.name.clone().into()).collect(),
            self,
            cx,
            Self::choose_profile,
        );
        let room = lib.profiles.len() < MAX_PROFILES;
        let mut buttons = row().gap_1();
        for (i, (action, symbol, enabled)) in [
            (Action::New, Icon::Plus, room),
            (Action::Copy, Icon::Copy, room),
            (Action::Rename, Icon::Gear, true),
            (Action::Remove, Icon::Trash, lib.profiles.len() > 1),
        ]
        .into_iter()
        .enumerate()
        {
            buttons = buttons.child(icon_button(
                format!("profile-action-{i}"),
                symbol,
                action.title(),
                enabled,
                cx,
                move |view, _| view.begin_action(action),
            ));
        }
        let mut bar = row()
            .gap_3()
            .flex_wrap()
            .child(card_title(t!("studio.profile")))
            .child(div().w(px(200.)).child(pick))
            .child(buttons);
        if !active.groups.is_empty() {
            bar = bar.child(self.effect_picker(cx));
        }
        bar
    }

    fn action_panel(&self, action: Action, cx: &mut Context<Self>) -> gpui::Div {
        let ws = &self.library;
        let mut prompt = card(action.title());
        if action.deletes() {
            prompt = prompt.child(hint(ws.name.clone()));
        } else {
            prompt = prompt
                .child(text_field(
                    "studio-name",
                    &ws.name,
                    t!("studio.name"),
                    self,
                    cx,
                    |view, name, _| {
                        view.library.name = name;
                        view.library.invalid = false;
                    },
                ))
                .when(ws.invalid, |v| v.child(warning(t!("studio.invalid"))));
        }
        prompt.child(
            row()
                .gap_2()
                .flex_wrap()
                .child(button(
                    "studio-confirm",
                    if action.deletes() {
                        t!("studio.remove")
                    } else {
                        t!("studio.confirm")
                    },
                    action.deletes() || !ws.name.trim().is_empty(),
                    cx,
                    Self::confirm_action,
                ))
                .child(button(
                    "studio-cancel",
                    t!("layout.cancel"),
                    true,
                    cx,
                    |view, _| {
                        view.field = None;
                        view.library.action = None;
                    },
                )),
        )
    }

    pub(super) fn groups_panel(&self, cx: &mut Context<Self>) -> gpui::Div {
        let ws = &self.library;
        let lib = &ws.edit;
        let mut left = column().gap_3();
        if let Some(action) = ws.action {
            left = left.child(self.action_panel(action, cx));
        } else {
            left = left.child(
                card(t!("studio.profiles"))
                    .child(hint(t!("studio.profile_hint")))
                    .child(
                        row()
                            .gap_2()
                            .flex_wrap()
                            .child(button_with(
                                "create-profile",
                                Icon::Plus,
                                t!("studio.new_profile"),
                                lib.profiles.len() < MAX_PROFILES,
                                cx,
                                |view, _| view.begin_action(Action::New),
                            ))
                            .child(button_with(
                                "copy-profile",
                                Icon::Copy,
                                t!("studio.duplicate"),
                                lib.profiles.len() < MAX_PROFILES,
                                cx,
                                |view, _| view.begin_action(Action::Copy),
                            )),
                    ),
            );
        }
        let mut panel = card(t!("studio.groups"))
            .child(hint(t!("studio.scope")))
            .child(row().child(button_with(
                "new-group",
                Icon::Plus,
                t!("studio.new_group"),
                lib.groups.len() < MAX_GROUPS,
                cx,
                |view, _| view.begin_action(Action::AddGroup),
            )));
        for group in &lib.groups {
            let id = group.id;
            let selected = ws.selected == Some(id);
            let users = lib
                .profiles
                .iter()
                .filter(|p| p.groups.contains(&id))
                .map(|p| p.name.as_str())
                .collect::<Vec<_>>();
            let mut note = if users.is_empty() {
                t!("studio.none").to_owned()
            } else {
                format!("{} · {}", t!("studio.used"), users.join(", "))
            };
            if let Some(effect) = lib.active().effects.get(&id) {
                note = format!("{}  ·  {note}", gallery::effect_name(effect.mode));
            }
            let toggle = switch(
                format!("enable-group-{id}"),
                format!("{}  ·  {}", group.name, group.members.len()),
                note,
                lib.active().groups.contains(&id),
                cx,
                move |view, cx| {
                    view.toggle_assignment(view.library.edit.active, id, cx);
                    view.library.selected = Some(id);
                    view.notice = None;
                },
            );
            panel = panel.child(
                row()
                    .gap_2()
                    .py_2()
                    .px_2()
                    .rounded_md()
                    .when(selected, |v| v.bg(rgb(RAISED)))
                    .child(div().min_w_0().flex_1().child(toggle))
                    .child(icon_button(
                        format!("edit-group-{id}"),
                        Icon::Right,
                        t!("studio.edit"),
                        true,
                        cx,
                        move |view, _| {
                            view.library.selected = Some(id);
                        },
                    )),
            );
        }
        left.child(panel)
    }

    pub(super) fn member_panel(&self, cx: &mut Context<Self>) -> gpui::Div {
        let ws = &self.library;
        let Some(group) = ws.edit.groups.iter().find(|g| Some(g.id) == ws.selected) else {
            return column();
        };
        let id = group.id;
        let links = ws
            .edit
            .profiles
            .iter()
            .map(|profile| {
                let profile_id = profile.id;
                tile_content(
                    format!("group-{id}-profile-{profile_id}"),
                    div().max_w(px(184.)).truncate().child(profile.name.clone()),
                    profile.groups.contains(&id),
                    cx,
                    move |view, cx| view.toggle_assignment(profile_id, id, cx),
                )
            })
            .collect::<Vec<_>>();
        let mut panel = card_with(
            t!("studio.members"),
            row()
                .gap_1()
                .child(icon_button(
                    "rename-group",
                    Icon::Gear,
                    t!("studio.rename"),
                    true,
                    cx,
                    move |view, _| view.begin_action(Action::RenameGroup(id)),
                ))
                .child(icon_button(
                    "delete-group",
                    Icon::Trash,
                    t!("studio.remove_group"),
                    true,
                    cx,
                    move |view, _| view.begin_action(Action::RemoveGroup(id)),
                )),
        )
        .child(card_title(group.name.clone()))
        .child(self.group_effect_panel(id, cx))
        .child(hint(t!("studio.used")))
        .child(row().flex_wrap().gap_2().children(links))
        .child(hint(t!("studio.shared")));
        let layout = &self.map.layout;
        for slot in Part::ALL.into_iter().flat_map(|part| layout.slots(part)) {
            let active = group.contains(layout, slot);
            let note = self.member_effect_note(active, slot);
            panel = panel.child(switch(
                format!("member-{slot:?}"),
                layout.label(slot).to_owned(),
                note,
                active,
                cx,
                move |view, _| {
                    view.collect_profile();
                    if view.library.edit.toggle_member(id, slot) && !active {
                        view.map.layout.set_visible(slot, true);
                    }
                    view.notice = None;
                },
            ));
        }
        panel
    }
}
