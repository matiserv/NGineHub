//! Device-independent actions live in the hub. Only an explicit Apply activates
//! shortcuts. Reuse the same focused recorder as the hardware profiles.
use super::*;
use crate::{
    field::{FieldEditor, text_field},
    spatial::Spatial,
};
use gpui::{Entity, FocusHandle, KeyDownEvent, PathPromptOptions, SharedString, Subscription};
use ngine_core::bindings::{Chord, MAX_BINDINGS, MAX_MACROS, MAX_PROFILES, general::*};

#[derive(PartialEq, Eq, Clone, Copy)]
enum Tab {
    Sequences,
    Commands,
    Shortcuts,
}
struct Capture {
    focus: FocusHandle,
    _blur: Subscription,
    _active: Subscription,
    #[cfg(windows)]
    _pause: Option<ngine_core::bindings::RecordingPause>,
}

struct Panel {
    controls: Controls<Self>,
    saved: General,
    draft: General,
    broken: bool,
    view: Option<AnyView>,
    tab: Tab,
    game: usize,
    command: usize,
    selected: Option<usize>,
    chord: Chord,
    target: Option<Target>,
    capture: Option<Capture>,
    error: Option<&'static str>,
    applied: bool,
}
impl std::ops::Deref for Panel {
    type Target = Controls<Self>;
    fn deref(&self) -> &Self::Target {
        &self.controls
    }
}
impl std::ops::DerefMut for Panel {
    fn deref_mut(&mut self) -> &mut Self::Target {
        &mut self.controls
    }
}
struct Draft(Entity<Panel>);
impl gpui::Global for Draft {}

pub(crate) fn mount(app: Option<&str>, cx: &mut App) -> AnyView {
    let panel = if let Some(view) = cx.try_global::<Draft>() {
        view.0.clone()
    } else {
        let panel = cx.new(|cx| {
            let mut view = Panel {
                controls: Controls::new(cx),
                saved: Default::default(),
                draft: Default::default(),
                broken: false,
                view: None,
                tab: Tab::Sequences,
                game: 0,
                command: 0,
                selected: None,
                chord: Default::default(),
                target: None,
                capture: None,
                error: None,
                applied: false,
            };
            view.reload(cx);
            view
        });
        cx.set_global(Draft(panel.clone()));
        panel
    };
    if let Some(app) = app {
        panel.update(cx, |v, cx| {
            let index = v
                .draft
                .profiles
                .iter()
                .position(|g| g.app.eq_ignore_ascii_case(app))
                .unwrap_or(0);
            v.switch(Tab::Shortcuts, cx);
            v.game = index;
            v.reset_binding();
        });
    }
    panel.into()
}

fn label(config: &General, t: Target) -> String {
    let kind = match t {
        Target::Macro(_) => t!("global.sequence"),
        Target::Command(_) => t!("global.command"),
    };
    format!("{} · {}", kind, config.label(t).unwrap_or_default())
}
fn error(problem: Problem) -> &'static str {
    match problem {
        Problem::Command => t!("global.bad_command"),
        Problem::Sequence => t!("profiles.invalid_step"),
        Problem::Empty => t!("global.empty"),
        Problem::Game => t!("profiles.invalid_app"),
        Problem::Duplicate => t!("global.duplicate"),
        Problem::Shortcut => t!("global.bad_key"),
        Problem::Limit => t!("profiles.limit"),
    }
}

impl Panel {
    fn changed(&mut self) {
        self.error = None;
        self.applied = false;
    }
    fn switch(&mut self, tab: Tab, cx: &mut Context<Self>) {
        let previous = self.tab;
        self.tab = tab;
        self.field = None;
        self.menu = None;
        self.capture = None;
        self.reset_binding();
        if tab == Tab::Shortcuts {
            self.target = match previous {
                Tab::Sequences => self
                    .view
                    .as_ref()
                    .and_then(|v| editor::active_macro(v, cx))
                    .map(Target::Macro),
                Tab::Commands => self
                    .draft
                    .commands
                    .get(self.command)
                    .map(|c| Target::Command(c.id)),
                Tab::Shortcuts => None,
            }
            .or(self.target);
        }
        cx.notify();
    }
    fn reset_binding(&mut self) {
        self.chord = Chord::default();
        self.target = self.draft.targets().next();
        self.selected = None;
        self.capture = None;
        self.menu = None;
        self.field = None;
    }
    fn select_game(&mut self, index: usize) {
        let target = self.target;
        self.game = index;
        self.reset_binding();
        self.target = target.or(self.target);
        self.error = None;
    }
    fn reload(&mut self, cx: &mut Context<Self>) {
        let data = General::load();
        self.broken = data.is_err();
        self.saved = data.unwrap_or_default();
        self.draft = self.saved.clone();
        self.command = 0;
        self.game = 0;
        self.changed();
        self.reset_binding();
        let weak = cx.weak_entity();
        self.view = Some(macro_library(
            Library::Once,
            self.draft.macros.clone(),
            move |items, cx| {
                let _ = weak.update(cx, |v, cx| {
                    v.draft.macros = items;
                    v.draft.prune();
                    v.changed();
                    cx.notify();
                });
            },
            cx,
        ));
        cx.notify();
    }
    fn apply(&mut self, cx: &mut Context<Self>) {
        self.field = None;
        self.capture = None;
        self.applied = false;
        if self.tab == Tab::Shortcuts && self.chord.key != 0 {
            self.bind(cx);
            if self.error.is_some() {
                return;
            }
        }
        if let Err(p) = self.draft.validate() {
            self.error = Some(error(p));
            return;
        }
        if let Err(e) = self.draft.save(&self.saved) {
            self.error = Some(if e.kind() == std::io::ErrorKind::AlreadyExists {
                t!("profiles.stale")
            } else {
                t!("hub.save_error")
            });
            return;
        }
        self.saved = self.draft.clone();
        self.error = None;
        self.applied = true;
        #[cfg(windows)]
        if cx.has_global::<Runtime>() && !cx.global::<Runtime>().paused {
            start_general(cx);
        }
        cx.notify();
    }
    fn add_command(&mut self, program: bool, cx: &mut Context<Self>) {
        let id = (1..)
            .find(|n| self.draft.commands.iter().all(|c| c.id != *n))
            .unwrap();
        let action = if program {
            CommandAction::Program {
                path: String::new(),
                args: String::new(),
            }
        } else {
            CommandAction::Text {
                text: String::new(),
                enter: false,
            }
        };
        self.command = self.draft.commands.len();
        self.draft.commands.push(Command {
            id,
            name: format!("{} {}", t!("global.command"), id),
            action,
        });
        self.field = None;
        self.changed();
        cx.notify();
    }
    fn browse(&mut self, program: bool, cx: &mut Context<Self>) {
        let prompt = cx.prompt_for_paths(PathPromptOptions {
            files: true,
            directories: false,
            multiple: false,
            prompt: None,
        });
        let game = self.game;
        let command = self.command;
        cx.spawn(async move |view, cx| {
            let Ok(Ok(Some(files))) = prompt.await else {
                return;
            };
            let Some(file) = files.first() else { return };
            let _ = view.update(cx, |v, cx| {
                v.field = None;
                v.changed();
                if !file
                    .extension()
                    .is_some_and(|s| s.eq_ignore_ascii_case("exe"))
                {
                    v.error = Some(t!("profiles.invalid_app"));
                } else if program {
                    if command == v.command
                        && let Some(Command {
                            action: CommandAction::Program { path, .. },
                            ..
                        }) = v.draft.commands.get_mut(command)
                    {
                        *path = file.to_string_lossy().to_string();
                    }
                } else if game == v.game
                    && game != 0
                    && let Some(p) = v.draft.profiles.get_mut(game)
                {
                    p.app = file
                        .file_name()
                        .unwrap_or_default()
                        .to_string_lossy()
                        .to_string();
                }
                cx.notify();
            });
        })
        .detach();
    }

    fn commands(&self, cx: &mut Context<Self>) -> gpui::Div {
        let items = &self.draft.commands;
        let can_add = items.len() < MAX_MACROS;
        let mut body = card_with(
            t!("global.commands"),
            row()
                .gap_2()
                .flex_wrap()
                .child(button_with(
                    "add-text",
                    Icon::Text,
                    t!("global.text"),
                    can_add,
                    cx,
                    |v, cx| v.add_command(false, cx),
                ))
                .child(button_with(
                    "add-program",
                    Icon::External,
                    t!("global.program"),
                    can_add,
                    cx,
                    |v, cx| v.add_command(true, cx),
                )),
        )
        .child(hint(t!("global.command_hint")));
        let Some(command) = items.get(self.command) else {
            return body;
        };
        let index = self.command;
        body = body
            .child(
                row()
                    .gap_2()
                    .child(div().min_w_0().flex_1().child(select(
                        "command-list",
                        "",
                        command.name.clone(),
                        items.iter().map(|c| c.name.clone().into()).collect(),
                        self,
                        cx,
                        |v, n, _| {
                            v.field = None;
                            v.command = n;
                        },
                    )))
                    .child(icon_button(
                        "delete-command",
                        Icon::Trash,
                        t!("profiles.delete"),
                        true,
                        cx,
                        move |v, _| {
                            v.field = None;
                            v.draft.commands.remove(index);
                            v.command = index.saturating_sub(1);
                            v.draft.prune();
                            v.changed();
                        },
                    )),
            )
            .child(labeled(
                t!("global.name"),
                text_field(
                    "command-name",
                    &command.name,
                    t!("global.name"),
                    self,
                    cx,
                    move |v, name, _| {
                        v.draft.commands[index].name = name;
                        v.changed();
                    },
                ),
            ));
        match &command.action {
            CommandAction::Text { text, enter } => body
                .child(labeled(
                    t!("global.text"),
                    text_field(
                        "command-text",
                        text,
                        t!("global.text_hint"),
                        self,
                        cx,
                        move |v, value, _| {
                            if let CommandAction::Text { text, .. } =
                                &mut v.draft.commands[index].action
                            {
                                *text = value;
                            }
                            v.changed();
                        },
                    ),
                ))
                .child(switch(
                    "text-enter",
                    t!("global.enter"),
                    "",
                    *enter,
                    cx,
                    move |v, _| {
                        if let CommandAction::Text { enter, .. } =
                            &mut v.draft.commands[index].action
                        {
                            *enter = !*enter;
                        }
                        v.changed();
                    },
                )),
            CommandAction::Program { path, args } => body
                .child(
                    row()
                        .gap_2()
                        .child(div().flex_1().min_w_0().child(text_field(
                            "command-path",
                            path,
                            t!("global.path"),
                            self,
                            cx,
                            move |v, value, _| {
                                if let CommandAction::Program { path, .. } =
                                    &mut v.draft.commands[index].action
                                {
                                    *path = value;
                                }
                                v.changed();
                            },
                        )))
                        .child(button_with(
                            "command-browse",
                            Icon::Folder,
                            t!("global.browse"),
                            true,
                            cx,
                            |v, cx| v.browse(true, cx),
                        )),
                )
                .child(labeled(
                    t!("global.args"),
                    text_field("command-args", args, "", self, cx, move |v, value, _| {
                        if let CommandAction::Program { args, .. } =
                            &mut v.draft.commands[index].action
                        {
                            *args = value;
                        }
                        v.changed();
                    }),
                ))
                .child(hint(t!("global.program_hint"))),
        }
    }

    fn capture(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.field = None;
        self.menu = None;
        let focus = cx.focus_handle();
        let blur = cx.on_blur(&focus, window, |v, _, cx| {
            v.capture = None;
            cx.notify();
        });
        let active = cx.observe_window_activation(window, |v, w, cx| {
            if !w.is_window_active() {
                v.capture = None;
                cx.notify();
            }
        });
        editor::recorder::register_focus(&focus, cx);
        window.focus(&focus, cx);
        self.capture = Some(Capture {
            focus,
            _blur: blur,
            _active: active,
            #[cfg(windows)]
            _pause: ngine_core::bindings::begin_recording(),
        });
        cx.notify();
    }
    fn capture_key(&mut self, ev: &KeyDownEvent, window: &mut Window, cx: &mut Context<Self>) {
        if !self
            .capture
            .as_ref()
            .is_some_and(|c| c.focus.is_focused(window))
        {
            return;
        }
        window.prevent_default();
        cx.stop_propagation();
        if ev.is_held {
            return;
        }
        let stroke = &ev.keystroke;
        if matches!(stroke.key.as_str(), "escape" | "f12") {
            self.capture = None;
        } else if let Some(key) =
            editor::recorder::virtual_key(&stroke.key).filter(|k| key_allowed(*k))
        {
            let m = stroke.modifiers;
            self.chord = Chord {
                key,
                ctrl: m.control,
                shift: m.shift,
                alt: m.alt,
                win: m.platform,
            };
            self.capture = None;
            self.error = None;
        }
        cx.notify();
    }
    fn bind(&mut self, cx: &mut Context<Self>) {
        let Some(target) = self.target else { return };
        let item = Shortcut {
            chord: self.chord,
            target,
        };
        let mut next = self.draft.clone();
        let first = next.profiles.iter().all(|p| p.bindings.is_empty());
        let keys = &mut next.profiles[self.game].bindings;
        if let Some(i) = self.selected {
            keys[i] = item;
        } else {
            keys.push(item);
        }
        if first && cfg!(windows) {
            next.enabled = true;
        }
        if let Err(p) = next.validate() {
            self.error = Some(error(p));
            return;
        }
        self.draft = next;
        self.changed();
        self.reset_binding();
        cx.notify();
    }
    fn shortcuts(&self, cx: &mut Context<Self>) -> gpui::Div {
        let profile = &self.draft.profiles[self.game];
        let title = |p: &Game| -> SharedString {
            if p.app.is_empty() {
                t!("global.everywhere").into()
            } else {
                p.app.clone().into()
            }
        };
        let mut group = card_with(
            t!("global.scope"),
            button_with(
                "new-game",
                Icon::Plus,
                t!("global.new_game"),
                self.draft.profiles.len() < MAX_PROFILES,
                cx,
                |v, _| {
                    v.draft.profiles.push(Game::default());
                    v.select_game(v.draft.profiles.len() - 1);
                    v.changed();
                },
            ),
        )
        .child(select(
            "game-select",
            "",
            if self.game > 0 && profile.app.is_empty() {
                t!("global.new_game").into()
            } else {
                title(profile)
            },
            self.draft
                .profiles
                .iter()
                .enumerate()
                .map(|(i, g)| {
                    if i > 0 && g.app.is_empty() {
                        t!("global.new_game").into()
                    } else {
                        title(g)
                    }
                })
                .collect(),
            self,
            cx,
            |v, i, _| v.select_game(i),
        ));
        if self.game > 0 {
            group = group.child(
                row()
                    .gap_2()
                    .child(div().min_w_0().flex_1().child(text_field(
                        "game-exe",
                        &profile.app,
                        "game.exe",
                        self,
                        cx,
                        |v, file, _| {
                            v.draft.profiles[v.game].app = file;
                            v.changed();
                        },
                    )))
                    .child(button_with(
                        "game-choose",
                        Icon::Folder,
                        t!("global.browse"),
                        true,
                        cx,
                        |v, cx| v.browse(false, cx),
                    ))
                    .child(icon_button(
                        "game-drop",
                        Icon::Trash,
                        t!("profiles.delete"),
                        true,
                        cx,
                        |v, _| {
                            v.draft.profiles.remove(v.game);
                            v.game = 0;
                            v.reset_binding();
                            v.draft.prune();
                            v.changed();
                        },
                    )),
            );
        }
        group = group.child(hint(t!("global.game_hint")));
        let mut list = column().gap_3().child(group);
        let Some(target) = self.target else {
            return list.child(panel_box().child(hint(t!("global.empty"))));
        };
        let mut actions = card(t!("global.bind"));
        for (i, &item) in profile.bindings.iter().enumerate() {
            actions = actions.child(
                row()
                    .gap_2()
                    .child(button(
                        format!("pick-chord-{i}"),
                        editor::chord_label(item.chord),
                        true,
                        cx,
                        move |v, _| {
                            v.reset_binding();
                            v.selected = Some(i);
                            v.chord = item.chord;
                            v.target = Some(item.target);
                            v.error = None;
                        },
                    ))
                    .child(
                        div()
                            .flex_1()
                            .min_w_0()
                            .truncate()
                            .child(label(&self.draft, item.target)),
                    )
                    .child(icon_button(
                        format!("erase-{i}"),
                        Icon::Trash,
                        t!("profiles.delete"),
                        true,
                        cx,
                        move |v, _| {
                            v.draft.profiles[v.game].bindings.remove(i);
                            v.draft.prune();
                            v.reset_binding();
                            v.changed();
                        },
                    )),
            );
        }
        actions = actions.child(select(
            "shortcut-action",
            t!("global.action"),
            label(&self.draft, target),
            self.draft
                .targets()
                .map(|target| label(&self.draft, target).into())
                .collect(),
            self,
            cx,
            |v, n, _| v.target = v.draft.targets().nth(n),
        ));
        let mut line = row().gap_2().flex_wrap();
        if let Some(capture) = &self.capture {
            line = line.child(
                row()
                    .track_focus(&capture.focus)
                    .on_key_down(cx.listener(Self::capture_key))
                    .child(hint(t!("global.press"))),
            );
        } else {
            line = line.child(
                action_style(
                    row().spatial_id("record-chord", cx),
                    Some(Icon::Record),
                    Weight::Plain,
                    true,
                )
                .on_click(cx.listener(|v, _, w, cx| v.capture(w, cx)))
                .child(t!("global.capture")),
            );
        }
        for (i, (name, on)) in [
            ("Ctrl", self.chord.ctrl),
            ("Alt", self.chord.alt),
            ("Shift", self.chord.shift),
            ("Win", self.chord.win),
        ]
        .into_iter()
        .enumerate()
        {
            line = line.child(tile(format!("modifier-{i}"), name, on, cx, move |v, _| {
                v.error = None;
                let c = &mut v.chord;
                match i {
                    0 => c.ctrl = !on,
                    1 => c.alt = !on,
                    2 => c.shift = !on,
                    _ => c.win = !on,
                }
            }));
        }
        let mut tools = row().flex_wrap().gap_2();
        if self.chord.key != 0 {
            tools = tools.child(card_title(editor::chord_label(self.chord)));
        }
        tools = tools.child(button_with(
            "add-binding",
            Icon::Check,
            if self.selected.is_some() {
                t!("global.update")
            } else {
                t!("global.add")
            },
            self.chord.key != 0
                && (self.selected.is_some() || profile.bindings.len() < MAX_BINDINGS),
            cx,
            Self::bind,
        ));
        if self.selected.is_some() {
            tools = tools.child(button(
                "cancel-update",
                t!("profiles.cancel"),
                true,
                cx,
                |v, _| v.reset_binding(),
            ));
        }
        list = list.child(
            actions
                .child(line)
                .child(editor::shortcut_picker(
                    self.chord.key,
                    self,
                    cx,
                    |v, k, _| {
                        v.chord.key = k;
                        v.error = None;
                    },
                ))
                .child(tools)
                .child(hint(t!("global.tip"))),
        );
        list
    }
    fn notices(&self, cx: &App) -> gpui::Div {
        let mut notes = column().gap_1();
        if let Some(err) = self.error {
            notes = notes.child(warning(err));
        } else if self.saved != self.draft {
            notes = notes.child(hint(t!("profiles.edited")));
        } else if self.applied {
            notes = notes.child(hint(t!("profiles.saved")));
        }
        #[cfg(not(windows))]
        {
            let _ = cx;
            notes = notes.child(hint(t!("global.offline")));
        }
        #[cfg(windows)]
        if self.saved.enabled
            && let Some(runtime) = cx.try_global::<Runtime>()
        {
            if runtime.paused {
                notes = notes.child(warning(t!("global.paused")));
            } else if let Some(service) = &runtime.general {
                let status = service.status();
                if !status.unavailable.is_empty() {
                    let labels = status
                        .unavailable
                        .into_iter()
                        .map(editor::chord_label)
                        .collect::<Vec<_>>()
                        .join(", ");
                    notes = notes.child(warning(t!("global.busy", labels)));
                }
                if status.failed {
                    notes = notes.child(warning(t!("global.failed")));
                }
            } else {
                notes = notes.child(warning(t!("global.failed")));
            }
        }
        notes
    }
}

impl Render for Panel {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        if self.broken {
            return column()
                .child(warning(t!("profiles.read_error")))
                .child(button(
                    "reload",
                    t!("hub.rgb.refresh"),
                    true,
                    cx,
                    Self::reload,
                ));
        }
        let tabs = local_tabs(
            "general-tabs",
            self.tab,
            [
                (Tab::Sequences, t!("global.sequences"), Icon::Record),
                (Tab::Commands, t!("global.commands"), Icon::Text),
                (Tab::Shortcuts, t!("global.keys"), Icon::Keyboard),
            ],
            cx,
            Self::switch,
        );
        let buttons = row()
            .gap_2()
            .child(icon_button(
                "general-reset",
                Icon::Undo,
                t!("profiles.reset"),
                self.draft != self.saved,
                cx,
                Self::reload,
            ))
            .child(primary(
                "general-apply",
                Icon::Save,
                t!("profiles.save"),
                cx,
                Self::apply,
            ));
        let header = panel_box()
            .gap_2()
            .child(
                row()
                    .gap_3()
                    .flex_wrap()
                    .justify_between()
                    .child(tabs)
                    .child(buttons),
            )
            .when(cfg!(windows), |el| {
                el.child(switch(
                    "general-enable",
                    t!("global.enable"),
                    t!("global.runtime"),
                    self.draft.enabled,
                    cx,
                    |v, _| {
                        v.draft.enabled = !v.draft.enabled;
                        v.changed();
                    },
                ))
            })
            .child(self.notices(cx));
        let mut body = column()
            .gap_3()
            .min_w_0()
            .track_focus(&self.focus)
            .on_key_down(cx.listener(|v, e, _, cx| {
                if v.field_key(e, cx) {
                    cx.stop_propagation();
                }
            }))
            .child(header);
        match self.tab {
            Tab::Sequences => body = body.children(self.view.clone()),
            Tab::Commands => body = body.child(self.commands(cx)),
            Tab::Shortcuts => body = body.child(self.shortcuts(cx)),
        }
        body
    }
}
