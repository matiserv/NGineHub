//! Lokalne API: włącznik, prośby o dostęp i programy, które go mają.
use super::*;
use crate::{field::text_field, remote};
use ngine_core::api::{Access, Pairing};

/// Pola formularza ręcznego klucza.
#[derive(Default)]
pub(super) struct NewProgram {
    name: String,
    access: Access,
    /// Świeży klucz. Znika po wyjściu z zakładki.
    pub(super) key: Option<String>,
}

pub(crate) fn access_name(access: Access) -> &'static str {
    match access {
        Access::Read => t!("remote.read"),
        Access::Control => t!("remote.control"),
        Access::Lighting => t!("remote.scope.lighting"),
        Access::Batteries => t!("remote.scope.batteries"),
        Access::GameProfiles => t!("remote.scope.profiles"),
        Access::Screens => t!("remote.scope.screens"),
        Access::Chatmix => t!("remote.scope.mix"),
        Access::ScreensChatmix => t!("remote.scope.screens_mix"),
    }
}

impl Settings {
    fn after(&mut self, saved: bool) {
        self.notice = (!saved).then(|| t!("hub.save_error"));
    }

    pub(super) fn programs(&self, cx: &mut Context<Self>) -> gpui::Div {
        let state = remote::shown(cx);
        let (enabled, lan) = (state.programs.enabled, state.programs.lan);
        let mut access = card(t!("remote.access")).child(switch(
            "remote-on",
            t!("remote.on"),
            t!("remote.on_hint"),
            enabled,
            cx,
            move |view, cx| {
                let saved = remote::switch(!enabled, lan, cx);
                view.after(saved);
            },
        ));
        if enabled {
            access = access.child(divider()).child(switch(
                "remote-lan",
                t!("remote.lan"),
                t!("remote.lan_hint"),
                lan,
                cx,
                move |view, cx| {
                    let saved = remote::switch(true, !lan, cx);
                    view.after(saved);
                },
            ));
        }
        if let Some(port) = state.port {
            access = access.child(hint(t!(
                "remote.address",
                format!("http://127.0.0.1:{port}/v1")
            )));
        }
        if state.failed {
            access = access.child(warning(t!("remote.port_busy")));
        }
        let mut page = panel_page()
            .child(heading(t!("remote.title"), t!("remote.intro")))
            .when(state.broken, |page| page.child(banner(t!("remote.broken"))))
            .children(state.waiting.iter().map(|ask| self.request(ask, cx)))
            .child(access);
        if enabled || !state.programs.list.is_empty() {
            page = page.child(self.allowed(&state, cx));
        }
        page
    }

    fn request(&self, ask: &Pairing, cx: &mut Context<Self>) -> gpui::Div {
        let decision = |allow: bool| {
            let id = ask.id.clone();
            move |view: &mut Self, cx: &mut Context<Self>| {
                let saved = remote::decide(&id, allow, cx);
                view.after(saved || !allow);
            }
        };
        card(t!("remote.request", ask.name))
            .child(hint(t!("remote.request_hint", access_name(ask.access))))
            .child(
                div()
                    .text_size(px(26.))
                    .font_weight(gpui::FontWeight::SEMIBOLD)
                    .child(ask.code.clone()),
            )
            .child(
                row()
                    .gap_2()
                    .child(button(
                        format!("allow-{}", ask.id),
                        t!("remote.allow"),
                        true,
                        cx,
                        decision(true),
                    ))
                    .child(button(
                        format!("deny-{}", ask.id),
                        t!("remote.deny"),
                        true,
                        cx,
                        decision(false),
                    )),
            )
    }

    fn allowed(&self, state: &remote::Shown, cx: &mut Context<Self>) -> gpui::Div {
        let mut list = card(t!("remote.programs"));
        if state.programs.list.is_empty() {
            list = list.child(hint(t!("remote.empty")));
        }
        for program in &state.programs.list {
            let id = program.id;
            list = list.child(
                row()
                    .gap_3()
                    .child(
                        column()
                            .flex_1()
                            .min_w_0()
                            .child(program.name.clone())
                            .child(hint(access_name(program.access))),
                    )
                    .child(icon_button(
                        format!("program-remove-{id}"),
                        Icon::Trash,
                        t!("remote.remove"),
                        true,
                        cx,
                        move |view: &mut Self, cx| {
                            let saved = remote::remove(id, cx);
                            view.after(saved);
                        },
                    )),
            );
        }
        if state.port.is_none() {
            return list;
        }
        list = list.child(divider());
        if let Some(key) = &self.program.key {
            let copied = key.clone();
            return list
                .child(warning(t!("remote.key_once")))
                .child(hint(key.clone()))
                .child(
                    row()
                        .gap_2()
                        .child(button(
                            "program-copy",
                            t!("remote.copy"),
                            true,
                            cx,
                            move |_: &mut Self, cx| {
                                let text = gpui::ClipboardItem::new_string(copied.clone());
                                cx.write_to_clipboard(text);
                            },
                        ))
                        .child(button(
                            "program-done",
                            t!("alerts.done"),
                            true,
                            cx,
                            |view: &mut Self, _| view.program = NewProgram::default(),
                        )),
                );
        }
        let levels = [
            Access::Read,
            Access::Control,
            Access::Screens,
            Access::Chatmix,
            Access::ScreensChatmix,
            Access::Lighting,
            Access::Batteries,
            Access::GameProfiles,
        ]
        .map(|access| (access, access_name(access)));
        let ready = !self.program.name.trim().is_empty();
        list.child(hint(t!("remote.manual")))
            .child(text_field(
                "program-name",
                &self.program.name,
                t!("remote.name"),
                self,
                cx,
                |view, text, _| view.program.name = text,
            ))
            .child(select(
                "program-access",
                t!("remote.access"),
                access_name(self.program.access),
                levels.iter().map(|(_, label)| (*label).into()).collect(),
                self,
                cx,
                move |view, i, _| {
                    if let Some((access, _)) = levels.get(i) {
                        view.program.access = *access
                    }
                },
            ))
            .child(row().child(button(
                "program-add",
                t!("remote.add"),
                ready,
                cx,
                |view: &mut Self, cx| {
                    let NewProgram { name, access, .. } = &view.program;
                    let key = remote::add(name, *access, cx);
                    view.after(key.is_some());
                    view.program.key = key;
                },
            )))
    }
}
