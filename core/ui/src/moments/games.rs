use super::*;
use gpui::{PathPromptOptions, SharedString, relative};

fn title(id: impl Into<SharedString>, value: String) -> impl IntoElement {
    let full = SharedString::from(value);
    hint(full.clone())
        .truncate()
        .id(id.into())
        .tooltip(move |_, cx| tooltip(full.clone(), cx))
}

pub(super) fn quality(high: bool) -> String {
    let (size, rate) = if high { (1080, 60) } else { (720, 30) };
    format!("{size}p · {}", t!("moments.fps", rate))
}

fn index(config: &Config, game: &Game) -> Option<usize> {
    config
        .games
        .iter()
        .position(|g| g.path == game.path && g.class == game.class)
}

fn update(config: &Config, game: Game) -> Config {
    let mut next = config.clone();
    if let Some(i) = index(config, &game) {
        next.games[i] = game;
    } else {
        next.games.push(game);
    }
    next
}

fn unique(windows: &[Candidate], window: &Candidate) -> bool {
    !windows
        .iter()
        .any(|w| w.hwnd != window.hwnd && w.path == window.path && w.class == window.class)
}

impl Clips {
    fn choose(&mut self, cx: &mut Context<Self>) {
        self.confirm_game = None;
        self.notice = None;
        self.editor = Editor::Choose(Vec::new());
        if self.controller.is_none() {
            #[cfg(debug_assertions)]
            {
                self.editor = Editor::Choose(super::preview::windows());
            }
            return;
        }
        self.search = Some(cx.spawn(async move |view, cx| {
            let windows = cx.background_spawn(async { platform::windows() }).await;
            let _ = view.update(cx, |view, cx| {
                view.editor = Editor::Choose(windows);
                view.search = None;
                cx.notify();
            });
        }));
    }

    fn sources(&mut self, cx: &mut Context<Self>) {
        if self.controller.is_none() {
            return;
        }
        self.menu = None;
        self.search = Some(cx.spawn(async move |view, cx| {
            let entries = cx
                .background_spawn(async { ngine_core::audio::sources() })
                .await;
            let _ = view.update(cx, |view, cx| {
                view.microphones = entries
                    .unwrap_or_default()
                    .into_iter()
                    .filter(|s| s.input && !s.id.is_empty())
                    .map(|s| (s.id, s.name))
                    .collect();
                view.search = None;
                cx.notify();
            });
        }));
    }

    pub(super) fn edit(&mut self, draft: Game, window: String, cx: &mut Context<Self>) {
        self.editor = Editor::Game { draft, window };
        self.notice = None;
        self.confirm_game = None;
        self.sources(cx);
    }

    fn cancel(&mut self, _: &mut Context<Self>) {
        self.editor = Editor::List;
        self.search = None;
        self.confirm_game = None;
        self.menu = None;
        self.notice = None;
    }

    fn change(&mut self, edit: impl FnOnce(&mut Game)) {
        if let Editor::Game { draft, .. } = &mut self.editor {
            edit(draft);
        }
    }

    fn folder(&mut self, cx: &mut Context<Self>) {
        let Editor::Game { draft, .. } = &self.editor else {
            return;
        };
        let key = (draft.path.clone(), draft.class.clone());
        let reply = cx.prompt_for_paths(PathPromptOptions {
            files: false,
            directories: true,
            multiple: false,
            prompt: None,
        });
        cx.spawn(async move |view, cx| {
            if let Ok(Ok(Some(paths))) = reply.await
                && let Some(path) = paths.into_iter().next()
            {
                let _ = view.update(cx, |view, cx| {
                    view.change(|g| {
                        if g.path == key.0 && g.class == key.1 {
                            g.folder = path;
                        }
                    });
                    cx.notify();
                });
            }
        })
        .detach();
    }

    pub(super) fn games(&self, cx: &mut Context<Self>) -> (&'static str, Div) {
        match &self.editor {
            Editor::List => (
                "moments-games",
                column()
                    .gap_4()
                    .children(self.performance(cx))
                    .child(self.permissions(cx)),
            ),
            Editor::Choose(items) => ("moments-windows", self.windows(items, cx)),
            Editor::Game { draft, window } => ("moments-editor", self.editor(draft, window, cx)),
        }
    }

    fn permissions(&self, cx: &mut Context<Self>) -> Div {
        let config = &self.state.config;
        let add = primary(
            "moments-add",
            Icon::Plus,
            t!("moments.add"),
            cx,
            Self::choose,
        );
        if config.games.is_empty() {
            return panel_box()
                .py_8()
                .items_center()
                .gap_3()
                .child(
                    row()
                        .justify_center()
                        .size(px(56.))
                        .rounded_full()
                        .bg(faded(ACCENT, 0.12))
                        .child(icon(Icon::Film, 29., ACCENT)),
                )
                .child(card_title(t!("moments.empty_games")))
                .child(hint(t!("moments.privacy")).max_w(px(450.)).text_center())
                .child(add);
        }
        let mut content = card_with(t!("moments.allowed"), add);
        if config.games.len() >= 64 {
            content = content.child(hint(t!("moments.max_games")));
        }
        for (i, game) in config.games.iter().enumerate() {
            let icon_color = if game.enabled { ACCENT } else { TEXT_DIM };
            let mut tools = row().gap_2().flex_none().child(button_with(
                format!("game-edit-{i}"),
                Icon::Gear,
                t!("alerts.edit"),
                true,
                cx,
                move |v, cx| {
                    if let Some(game) = v.state.config.games.get(i) {
                        v.edit(game.clone(), String::new(), cx);
                    }
                },
            ));
            if game.enabled {
                tools = tools.child(icon_button(
                    format!("game-disable-{i}"),
                    Icon::Power,
                    t!("moments.disable"),
                    true,
                    cx,
                    move |v, cx| {
                        let mut config = v.state.config.clone();
                        if let Some(g) = config.games.get_mut(i) {
                            g.enabled = false;
                            v.apply(config, cx);
                        }
                    },
                ));
            }
            tools = tools.child(icon_button(
                format!("game-remove-{i}"),
                Icon::Trash,
                t!("moments.remove"),
                true,
                cx,
                move |v, _| v.confirm_game = Some(i),
            ));
            let info = row()
                .gap_2()
                .flex_wrap()
                .child(card_title(game.name()).min_w_0().truncate())
                .child(if game.enabled {
                    badge(mode(game.automatic()), icon_color)
                } else {
                    badge(t!("game_profiles.off"), TEXT_DIM)
                });
            let details = row()
                .gap_2()
                .flex_wrap()
                .child(hint(format!(
                    "{} · {} s + {} s",
                    quality(game.high),
                    game.before,
                    game.after
                )))
                .child(icon(
                    if game.sound {
                        Icon::Volume
                    } else {
                        Icon::VolumeOff
                    },
                    15.,
                    TEXT_DIM,
                ))
                .child(icon(
                    if game.microphone.is_some() {
                        Icon::Mic
                    } else {
                        Icon::MicOff
                    },
                    15.,
                    TEXT_DIM,
                ));
            let details = details.when(game.discord, |d| d.child(icon(Icon::Chat, 15., CHAT)));
            content = content.child(divider()).child(
                row()
                    .gap_3()
                    .child(icon(Icon::Gamepad, 25., icon_color))
                    .child(
                        column()
                            .flex_1()
                            .min_w_0()
                            .gap_1()
                            .child(info)
                            .child(details)
                            .child(title(
                                format!("game-path-{i}"),
                                format!("{} · {}", game.path.display(), game.class),
                            )),
                    )
                    .child(tools),
            );
            if self.confirm_game == Some(i) {
                content = content.child(
                    banner(t!("moments.remove_confirm")).flex_wrap().child(
                        row()
                            .gap_2()
                            .child(button(
                                format!("game-cancel-{i}"),
                                t!("profiles.cancel"),
                                true,
                                cx,
                                Self::cancel,
                            ))
                            .child(button(
                                format!("game-forget-{i}"),
                                t!("moments.remove"),
                                true,
                                cx,
                                move |v, cx| {
                                    let mut config = v.state.config.clone();
                                    if i < config.games.len() {
                                        config.games.remove(i);
                                        v.apply(config, cx);
                                    }
                                },
                            )),
                    ),
                );
            }
        }
        content.child(divider()).child(
            row()
                .gap_2()
                .flex_wrap()
                .child(icon(Icon::Keyboard, 17., TEXT_DIM))
                .child(hint(t!("moments.hotkey")))
                .child(badge(hotkey(config.fkey), TEXT)),
        )
    }

    fn windows(&self, items: &[Candidate], cx: &mut Context<Self>) -> Div {
        let mut body = card_with(
            t!("moments.choose"),
            row()
                .gap_2()
                .child(button(
                    "choose-cancel",
                    t!("profiles.cancel"),
                    true,
                    cx,
                    Self::cancel,
                ))
                .child(button_with(
                    "choose-refresh",
                    Icon::Refresh,
                    t!("hub.rgb.refresh"),
                    self.search.is_none(),
                    cx,
                    Self::choose,
                )),
        )
        .child(hint(t!("moments.choose_help")));
        if items.is_empty() {
            return body.child(hint(if self.search.is_some() {
                t!("game_profiles.loading")
            } else {
                t!("moments.no_windows")
            }));
        }
        for (i, item) in items.iter().enumerate() {
            let selectable = unique(items, item);
            let name = item
                .path
                .file_name()
                .unwrap_or_default()
                .to_string_lossy()
                .into_owned();
            let window = item.clone();
            let mut entry = column()
                .min_w_0()
                .flex_1()
                .gap_1()
                .child(card_title(name).truncate())
                .child(title(
                    format!("window-title-{i}"),
                    format!("{} · {}", item.title, item.class),
                ))
                .child(title(
                    format!("window-path-{i}"),
                    item.path.display().to_string(),
                ));
            if !selectable {
                entry = entry.child(warning(t!("moments.multiple")));
            }
            body = body.child(divider()).child(
                row()
                    .gap_3()
                    .child(icon(Icon::Screen, 21., TEXT_DIM))
                    .child(entry)
                    .child(button_with(
                        format!("choose-window-{i}"),
                        Icon::Right,
                        t!("hub.settings"),
                        selectable,
                        cx,
                        move |v, cx| {
                            let mut draft = Game::from_window(&window);
                            if let Some(i) = index(&v.state.config, &draft) {
                                draft = v.state.config.games[i].clone();
                            } else if v.state.config.games.len() >= 64 {
                                v.notice = Some(t!("moments.max_games"));
                                return;
                            }
                            v.edit(draft, window.title.clone(), cx);
                        },
                    )),
            );
        }
        body
    }

    fn editor(&self, game: &Game, window: &str, cx: &mut Context<Self>) -> Div {
        let live = self.applying.is_none();
        let controls = row()
            .gap_2()
            .child(button(
                "game-cancel",
                t!("profiles.cancel"),
                live,
                cx,
                Self::cancel,
            ))
            .child(primary(
                "game-save",
                Icon::Save,
                t!("studio.save"),
                cx,
                |v, cx| {
                    if let Editor::Game { draft, .. } = &v.editor {
                        v.apply(update(&v.state.config, draft.clone()), cx);
                    }
                },
            ));
        let permission = panel_box()
            .child(
                row()
                    .justify_between()
                    .gap_3()
                    .child(card_title(game.name()).min_w_0().truncate())
                    .child(controls.flex_none()),
            )
            .gap_3()
            .child(
                column()
                    .gap_1()
                    .when(!window.is_empty(), |v| {
                        v.child(title("game-title", window.to_owned()))
                    })
                    .child(title("game-path", game.path.display().to_string()))
                    .child(title(
                        "game-class",
                        format!("{} · {}", t!("moments.class"), game.class),
                    )),
            )
            .child(divider())
            .child(switch(
                "game-enabled",
                t!("moments.record"),
                t!("moments.approval"),
                game.enabled,
                cx,
                |v, _| v.change(|g| g.enabled = !g.enabled),
            ));
        let mut recording = card(t!("moments.duration"))
            .gap_3()
            .child(timeline(game.before, game.after))
            .child(
                row()
                    .gap_4()
                    .flex_wrap()
                    .child(column().flex_1().min_w(px(232.)).child(stepper(
                        "game-before",
                        t!("moments.before"),
                        game.before as i32,
                        (5, 60),
                        cx,
                        |v, n, _| v.change(|g| g.before = n as u32),
                    )))
                    .child(column().flex_1().min_w(px(232.)).child(stepper(
                        "game-after",
                        t!("moments.after"),
                        game.after as i32,
                        (1, 30),
                        cx,
                        |v, n, _| v.change(|g| g.after = n as u32),
                    ))),
            )
            .child(divider())
            .child(
                row()
                    .justify_between()
                    .gap_2()
                    .flex_wrap()
                    .child(card_title(t!("moments.quality")))
                    .children([false, true].map(|high| {
                        tile(
                            format!("game-quality-{high}"),
                            quality(high),
                            game.high == high,
                            cx,
                            move |v, _| v.change(|g| g.high = high),
                        )
                    })),
            )
            .child(divider())
            .child(
                row()
                    .gap_3()
                    .child(
                        column()
                            .min_w_0()
                            .flex_1()
                            .child(card_title(t!("moments.folder")))
                            .child(title("game-folder-path", game.folder.display().to_string())),
                    )
                    .child(button_with(
                        "game-folder",
                        Icon::Folder,
                        t!("moments.choose_folder"),
                        self.controller.is_some(),
                        cx,
                        Self::folder,
                    )),
            );
        {
            let events = row()
                .flex_wrap()
                .gap_2()
                .child(tile(
                    "clip-kill",
                    t!("hub.sync.game_kill"),
                    game.kill,
                    cx,
                    |v, _| v.change(|g| g.kill = !g.kill),
                ))
                .child(tile(
                    "clip-death",
                    t!("hub.sync.game_death"),
                    game.death,
                    cx,
                    |v, _| v.change(|g| g.death = !g.death),
                ))
                .child(tile(
                    "clip-assist",
                    t!("hub.sync.game_assist"),
                    game.assist,
                    cx,
                    |v, _| v.change(|g| g.assist = !g.assist),
                ))
                .child(tile(
                    "clip-other",
                    t!("moments.other_event"),
                    game.other,
                    cx,
                    |v, _| v.change(|g| g.other = !g.other),
                ));
            recording = recording
                .child(divider())
                .child(card_title(t!("moments.events")))
                .child(hint(t!("moments.events_help")))
                .child(events)
                .child(hint(t!(
                    "moments.manual_help",
                    hotkey(self.state.config.fkey)
                )));
        }
        column().gap_4().child(permission).child(
            div()
                .flex()
                .flex_wrap()
                .gap_4()
                .child(recording.flex_1().min_w(px(470.)))
                .child(self.audio(game, cx).flex_1().min_w(px(360.))),
        )
    }

    fn audio(&self, game: &Game, cx: &mut Context<Self>) -> Div {
        let mut body = card_with(
            t!("moments.clip_audio"),
            icon_button(
                "mic-refresh",
                Icon::Refresh,
                t!("hub.rgb.refresh"),
                self.search.is_none(),
                cx,
                Self::sources,
            ),
        )
        .child(switch(
            "game-sound",
            t!("moments.sound"),
            t!("moments.sound_help"),
            game.sound,
            cx,
            |v, _| v.change(|g| g.sound = !g.sound),
        ));
        if game.sound {
            body = body.child(slider(
                "game-volume",
                t!("moments.game_level"),
                game.game_volume as f32 / 150.,
                format!("{}%", game.game_volume),
                ACCENT,
                self,
                cx,
                |v, n, _| v.change(|g| g.game_volume = (n * 150.).round() as u32),
            ));
        }
        let choices: Vec<_> = std::iter::once((None, t!("device.off").to_string()))
            .chain(
                self.microphones
                    .iter()
                    .map(|(id, name)| (Some(id.clone()), name.clone())),
            )
            .collect();
        let pos = choices.iter().position(|(id, _)| id == &game.microphone);
        let current = pos
            .map(|i| choices[i].1.clone())
            .unwrap_or_else(|| t!("moments.unavailable").to_string());
        let options = choices
            .iter()
            .map(|(_, name)| SharedString::from(name.clone()))
            .collect();
        body = body.child(divider()).child(select_marked(
            "clip-mic",
            t!("moments.mic"),
            (current.into(), pos),
            options,
            self,
            cx,
            move |v, i, _| {
                v.change(|g| g.microphone = choices[i].0.clone());
            },
        ));
        if game.microphone.is_some() {
            if pos.is_none() && self.search.is_none() {
                body = body.child(warning(t!("moments.error.audio")));
            }
            body = body.child(hint(t!("moments.mic_help"))).child(slider(
                "mic-volume",
                t!("moments.mic_level"),
                game.mic_volume as f32 / 150.,
                format!("{}%", game.mic_volume),
                GOOD,
                self,
                cx,
                |v, n, _| v.change(|g| g.mic_volume = (n * 150.).round() as u32),
            ));
        }
        body = body.child(divider()).child(switch(
            "game-discord",
            t!("moments.discord"),
            t!("moments.discord_help"),
            game.discord,
            cx,
            |v, _| v.change(|g| g.discord = !g.discord),
        ));
        if game.discord {
            body = body.child(slider(
                "discord-volume",
                t!("moments.discord_level"),
                game.discord_volume as f32 / 150.,
                format!("{}%", game.discord_volume),
                CHAT,
                self,
                cx,
                |v, n, _| v.change(|g| g.discord_volume = (n * 150.).round() as u32),
            ));
        }
        if game.sound || game.microphone.is_some() || game.discord {
            body = body
                .child(divider())
                .child(hint(t!("moments.original_tracks")));
        }
        body
    }

    pub(super) fn settings(&self, cx: &mut Context<Self>) -> Div {
        let config = &self.options;
        let dirty = config.fkey != self.state.config.fkey
            || config.limit_gb != self.state.config.limit_gb
            || config.auto_delete != self.state.config.auto_delete
            || config.notifications != self.state.config.notifications
            || config.overlay != self.state.config.overlay;
        let mut controls = row().gap_2();
        if dirty {
            controls = controls
                .child(button(
                    "options-cancel",
                    t!("profiles.cancel"),
                    self.applying.is_none(),
                    cx,
                    |v, _| v.options = v.state.config.clone(),
                ))
                .child(primary(
                    "options-save",
                    Icon::Save,
                    t!("studio.save"),
                    cx,
                    |v, cx| {
                        let mut next = v.options.clone();
                        next.games.clone_from(&v.state.config.games);
                        v.apply(next, cx);
                    },
                ));
        }
        card_with(t!("moments.options"), controls)
            .child(
                row()
                    .flex_wrap()
                    .gap_4()
                    .child(column().flex_1().min_w(px(220.)).child(select(
                        "clip-hotkey",
                        t!("moments.hotkey"),
                        hotkey(config.fkey),
                        (1..=12).map(|key| hotkey(key).into()).collect(),
                        self,
                        cx,
                        |v, i, _| v.options.fkey = (i + 1) as u8,
                    )))
                    .child(column().flex_1().min_w(px(246.)).child(stepper(
                        "clip-limit",
                        t!("moments.limit"),
                        config.limit_gb as i32,
                        (1, 1000),
                        cx,
                        |v, n, _| v.options.limit_gb = n as u32,
                    ))),
            )
            .child(divider())
            .child(switch(
                "clip-cleanup",
                t!("moments.cleanup"),
                t!("moments.cleanup_help"),
                config.auto_delete,
                cx,
                |v, _| v.options.auto_delete = !v.options.auto_delete,
            ))
            .child(divider())
            .child(switch(
                "clip-notify",
                t!("moments.notify"),
                t!("moments.notify_help"),
                config.notifications,
                cx,
                |v, _| v.options.notifications = !v.options.notifications,
            ))
            .child(divider())
            .child(switch(
                "clip-overlay",
                t!("moments.overlay"),
                t!("moments.overlay_help"),
                config.overlay,
                cx,
                |v, _| v.options.overlay = !v.options.overlay,
            ))
    }
}

fn timeline(before: u32, after: u32) -> Div {
    row()
        .rounded_full()
        .overflow_hidden()
        .bg(rgb(RAISED))
        .child(
            div()
                .h(px(7.))
                .w(relative(before as f32 / (before + after).max(1) as f32))
                .bg(rgb(ACCENT)),
        )
        .child(div().w(px(3.)).h(px(7.)).bg(rgb(TEXT)))
        .child(div().flex_1().h(px(7.)).bg(rgb(CHAT)))
}

#[cfg(test)]
mod tests {
    use super::*;
    fn window(hwnd: isize, class: &str) -> Candidate {
        Candidate {
            hwnd,
            pid: 1,
            started: 1,
            path: r"C:\Games\Demo.exe".into(),
            class: class.into(),
            title: "One".into(),
        }
    }
    #[test]
    fn only_a_distinct_selected_window_can_be_added_and_edited() {
        let one = window(1, "Game");
        let two = window(2, "Game");
        let splash = window(3, "Splash");
        assert!(!unique(&[one.clone(), two], &one));
        assert!(unique(&[one.clone(), splash], &one));
        let mut draft = Game::from_window(&one);
        assert!(draft.enabled && !draft.sound && draft.microphone.is_none());
        let before = Config::default();
        let approved = update(&before, draft.clone());
        assert!(before.games.is_empty());
        draft.enabled = false;
        let revised = update(&approved, draft);
        assert_eq!(revised.games.len(), 1);
        assert!(!revised.games[0].enabled);
    }
}
