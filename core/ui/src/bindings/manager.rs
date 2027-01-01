use super::*;
use crate::field::{FieldEditor, text_field};
use gpui::{PathPromptOptions, px, rgb};
use ngine_core::bindings::{Invalid, MAX_PROFILES, Profile};

fn demo(mouse: bool) -> Deck {
    use ngine_core::bindings::{Action, Binding};
    let mut deck = Deck::default();
    if !mouse && std::env::args().any(|arg| arg == "--axes") {
        deck.profiles[0].axes = Some(Default::default());
    }
    let action = std::env::args().find_map(|arg| match arg.as_str() {
        "--gestures" if mouse => Some(Action::Gesture(Default::default())),
        "--dpi-shift" if mouse => Some(Action::DpiShift(800)),
        "--toggle-layer" => Some(Action::ToggleLayer),
        _ => None,
    });
    if let Some(action) = action {
        deck.profiles[0].bindings.push(Binding {
            source: if mouse { 5 } else { 0x70 },
            shifted: false,
            action,
        });
    }
    deck
}

pub(super) fn mount(device: Device, cx: &mut App) -> AnyView {
    cx.new(|cx| {
        let saved = if device.instance.is_empty() && cx.has_global::<crate::host::Preview>() {
            Ok(demo(device.mouse))
        } else if device.instance.is_empty() {
            Ok(Deck::default())
        } else {
            device.load()
        };
        let broken = saved.is_err();
        let original = saved.unwrap_or_default();
        let mut panel = Manager {
            controls: Controls::new(cx),
            device,
            selected: original.selected,
            draft: original.clone(),
            original,
            broken,
            details: false,
            confirm: false,
            editor: None,
            notice: None,
            tick: false,
        };
        panel.edit(panel.selected, cx);
        cx.observe_global::<crate::host::Refresh>(|panel, cx| {
            if !panel.offline() && panel.draft == panel.original {
                panel.reload(cx);
            }
        })
        .detach();
        panel
    })
    .into()
}

/// Folder domowy w Windows i na Linuksie, od którego zaczyna okno zapisu.
fn save_folder() -> Option<std::path::PathBuf> {
    std::env::home_dir().filter(|folder| folder.is_absolute())
}

struct Manager {
    controls: Controls<Self>,
    device: Device,
    selected: usize,
    original: Deck,
    draft: Deck,
    editor: Option<gpui::Entity<editor::Editor>>,
    details: bool,
    confirm: bool,
    broken: bool,
    tick: bool,
    notice: Option<(&'static str, bool)>,
}

impl std::ops::Deref for Manager {
    type Target = Controls<Self>;
    fn deref(&self) -> &Self::Target {
        &self.controls
    }
}
impl std::ops::DerefMut for Manager {
    fn deref_mut(&mut self) -> &mut Self::Target {
        &mut self.controls
    }
}

fn explain(error: Invalid) -> &'static str {
    match error {
        Invalid::Name => t!("profiles.invalid_name"),
        Invalid::App => t!("profiles.invalid_app"),
        Invalid::Limit => t!("profiles.limit"),
        Invalid::Layer => t!("profiles.invalid_layer"),
        Invalid::PhysicalMouse => t!("binding_editor.physical_mouse"),
        Invalid::Block => t!("profiles.invalid_block"),
        Invalid::LeftClick => t!("profiles.invalid_left"),
        Invalid::Assignment => t!("profiles.invalid_key"),
        Invalid::Sequence => t!("profiles.invalid_step"),
    }
}

fn incompatible(device: &Device, replace: bool, other: &Device, other_replaces: bool) -> bool {
    device.mouse == other.mouse
        && device != other
        && (replace || other_replaces || device.instance == other.instance)
}

impl Manager {
    fn offline(&self) -> bool {
        self.device.instance.is_empty()
    }

    fn edit(&mut self, n: usize, cx: &mut Context<Self>) {
        self.selected = n;
        self.confirm = false;
        self.menu = None;
        self.field = None;
        self.notice = None;
        let weak = cx.weak_entity();
        let profile = self.draft.profiles[n].clone();
        self.editor = Some(editor::edit(
            profile,
            self.device.clone(),
            self.draft.replace,
            move |p, cx| {
                let _ = weak.update(cx, |panel, cx| {
                    let draft = &mut panel.draft.profiles[panel.selected];
                    draft.bindings = p.bindings;
                    draft.macros = p.macros;
                    draft.axes = p.axes;
                    panel.notice = None;
                    cx.notify();
                });
            },
            cx,
        ));
        cx.notify();
    }

    fn add(&mut self, mut profile: Profile, cx: &mut Context<Self>) {
        if self.draft.profiles.len() >= MAX_PROFILES {
            self.notice = Some((t!("profiles.limit"), false));
            return;
        }
        profile.name = self.draft.unique_name(&profile.name);
        profile.app.clear();
        let i = self.draft.profiles.len();
        self.draft.profiles.push(profile);
        self.details = true;
        self.edit(i, cx);
    }

    fn delete(&mut self, cx: &mut Context<Self>) {
        if self.draft.profiles.len() < 2 {
            return;
        }
        self.draft.profiles.remove(self.selected);
        if self.draft.selected == self.selected {
            self.draft.selected = 0;
        } else if self.draft.selected > self.selected {
            self.draft.selected -= 1;
        }
        self.edit(self.draft.selected, cx);
    }

    fn reload(&mut self, cx: &mut Context<Self>) {
        if !self.offline() {
            match self.device.load() {
                Ok(data) => {
                    self.original = data;
                    self.broken = false;
                }
                Err(_) => {
                    self.broken = true;
                    return;
                }
            }
        }
        self.draft = self.original.clone();
        self.edit(self.original.selected, cx);
    }

    fn save(&mut self, cx: &mut Context<Self>) {
        if self.offline() || self.broken {
            return;
        }
        if let Err(message) = self.try_save(cx) {
            self.notice = Some((message, false));
        } else {
            self.original = self.draft.clone();
            refresh(cx, true);
            self.notice = Some((t!("profiles.saved"), true));
        }
        cx.notify();
    }

    fn try_save(&self, cx: &App) -> Result<(), &'static str> {
        self.draft.validate(self.device.mouse).map_err(explain)?;
        let inventory = cx.global::<Inventory>();
        if inventory.scanning
            || inventory
                .reports
                .iter()
                .filter_map(device)
                .filter(|id| id == &self.device)
                .count()
                != 1
        {
            return Err(t!("profiles.stale"));
        }
        if self.draft.enabled {
            if self
                .draft
                .profiles
                .iter()
                .all(|p| p.bindings.is_empty() && p.axes.is_none())
            {
                return Err(t!("profiles.empty"));
            }
            if let Some(message) = output_error(&self.draft, &self.device) {
                return Err(message);
            }
            if configured(cx)
                .iter()
                .any(|(d, p)| incompatible(&self.device, self.draft.replace, d, p.replace))
            {
                return Err(t!("profiles.conflict"));
            }
        }
        self.device.save(&self.original, &self.draft).map_err(|e| {
            if e.kind() == std::io::ErrorKind::AlreadyExists {
                t!("profiles.stale")
            } else {
                t!("hub.save_error")
            }
        })
    }

    fn pick(&mut self, app: bool, cx: &mut Context<Self>) {
        let prompt = cx.prompt_for_paths(PathPromptOptions {
            files: true,
            directories: false,
            multiple: false,
            prompt: None,
        });
        let device = self.device.clone();
        let selected = self.selected;
        cx.spawn(async move |panel, cx| {
            let Ok(Ok(Some(files))) = prompt.await else {
                return;
            };
            let Some(path) = files.into_iter().next() else {
                return;
            };
            if app {
                let file = path
                    .file_name()
                    .and_then(|s| s.to_str())
                    .unwrap_or_default()
                    .to_owned();
                let _ = panel.update(cx, |panel, cx| {
                    if selected != panel.selected {
                        return;
                    }
                    if file.to_ascii_lowercase().ends_with(".exe") {
                        panel.draft.profiles[selected].app = file;
                        panel.notice = None;
                    } else {
                        panel.notice = Some((t!("profiles.invalid_app"), false));
                    }
                    cx.notify();
                });
            } else {
                let data = cx
                    .background_spawn(async move { device.import(&path) })
                    .await;
                let _ = panel.update(cx, |panel, cx| {
                    if let Ok(profile) = data {
                        panel.add(profile, cx);
                        panel.notice = Some((t!("profiles.imported"), true));
                    } else {
                        panel.notice = Some((t!("profiles.file_error"), false));
                    }
                    cx.notify();
                });
            }
        })
        .detach();
    }

    fn export(&mut self, cx: &mut Context<Self>) {
        let profile = self.draft.profiles[self.selected].clone();
        let device = self.device.clone();
        if let Err(problem) = profile.validate_portable(device.mouse) {
            self.notice = Some((explain(problem), false));
            return;
        }
        let Some(folder) = save_folder() else {
            self.notice = Some((t!("profiles.file_error"), false));
            return;
        };
        let prompt = cx.prompt_for_new_path(&folder, Some("NGineHub-profile.json"));
        cx.spawn(async move |panel, cx| {
            let Ok(Ok(Some(mut path))) = prompt.await else {
                return;
            };
            if path.extension().is_none() {
                path.set_extension("json");
                if path.exists() {
                    let _ = panel.update(cx, |v, cx| {
                        v.notice = Some((t!("profiles.file_error"), false));
                        cx.notify();
                    });
                    return;
                }
            }
            let saved = cx
                .background_spawn(async move { device.export(&path, &profile) })
                .await;
            let _ = panel.update(cx, |view, cx| {
                view.notice = Some(if saved.is_ok() {
                    (t!("profiles.exported"), true)
                } else {
                    (t!("profiles.file_error"), false)
                });
                cx.notify();
            });
        })
        .detach();
    }

    fn details(&self, cx: &mut Context<Self>) -> gpui::Div {
        let p = &self.draft.profiles[self.selected];
        let name = text_field(
            "profile-name",
            &p.name,
            t!("profiles.name"),
            self,
            cx,
            |v, name, _| {
                v.draft.profiles[v.selected].name = name;
                v.notice = None;
            },
        );
        let mut links = row().gap_2().flex_wrap().child(button_with(
            "profile-link",
            Icon::Folder,
            t!("profiles.app"),
            true,
            cx,
            |v, cx| v.pick(true, cx),
        ));
        if !p.app.is_empty() {
            links = links
                .child(div().max_w_64().truncate().child(p.app.clone()))
                .child(icon_button(
                    "profile-clear",
                    Icon::Close,
                    t!("profiles.unlink"),
                    true,
                    cx,
                    |v, _| {
                        v.draft.profiles[v.selected].app.clear();
                        v.notice = None;
                    },
                ));
        }
        let full = self.draft.profiles.len() == MAX_PROFILES;
        let actions = row()
            .gap_2()
            .flex_wrap()
            .child(button_with(
                "profile-import",
                Icon::Folder,
                t!("profiles.import"),
                !full,
                cx,
                |v, cx| v.pick(false, cx),
            ))
            .child(button_with(
                "profile-export",
                Icon::Download,
                t!("profiles.export"),
                true,
                cx,
                Self::export,
            ))
            .child(button_with(
                "profile-copy",
                Icon::Copy,
                t!("profiles.copy"),
                !full,
                cx,
                |v, cx| v.add(v.draft.profiles[v.selected].clone(), cx),
            ))
            .child(button_with(
                "profile-delete",
                Icon::Trash,
                t!("profiles.delete"),
                self.draft.profiles.len() > 1,
                cx,
                |v, _| v.confirm = true,
            ));
        let mut group = column()
            .gap_3()
            .child(labeled(t!("profiles.name"), name))
            .child(links)
            .child(hint(t!("profiles.app_hint")))
            .child(actions);
        if self.confirm {
            group = group.child(
                row()
                    .gap_2()
                    .flex_wrap()
                    .child(warning(t!("profiles.confirm")))
                    .child(button(
                        "profile-no",
                        t!("profiles.cancel"),
                        true,
                        cx,
                        |v, _| v.confirm = false,
                    ))
                    .child(button(
                        "profile-yes",
                        t!("profiles.delete"),
                        true,
                        cx,
                        Self::delete,
                    )),
            );
        }
        group
    }

    fn policy(&self, cx: &mut Context<Self>) -> gpui::Div {
        let choices = [false, true].map(|replace| {
            let selected = replace == self.draft.replace;
            let (title, description) = if !replace {
                (t!("profiles.add"), t!("profiles.local"))
            } else if self.device.mouse {
                (t!("profiles.replace"), t!("profiles.wide_mouse"))
            } else {
                (t!("profiles.replace_key"), t!("profiles.wide_key"))
            };
            let conflict = !self.offline()
                && cx.try_global::<Runtime>().is_some_and(|runtime| {
                    runtime
                        .enabled
                        .iter()
                        .any(|(d, mode)| incompatible(&self.device, replace, d, *mode))
                });
            let choice = tile_box(format!("profile-policy-{}", replace as u8), selected, cx)
                .flex_1()
                .flex_basis(px(236.))
                .min_w_0()
                .p_3()
                .child(
                    column()
                        .gap_1()
                        .child(
                            row()
                                .gap_2()
                                .child(card_title(title))
                                .when(selected, |v| v.child(icon(Icon::Check, 16., ACCENT))),
                        )
                        .child(hint(description))
                        .when(conflict, |v| {
                            v.child(warning(t!("profiles.policy_conflict")))
                        }),
                );
            choice.on_click(cx.listener(move |panel, _, _, cx| {
                if panel.draft.replace == replace {
                    return;
                }
                panel.draft.replace = replace;
                if let Some(editor) = &panel.editor {
                    editor.update(cx, |editor, cx| editor.set_policy(replace, cx));
                }
                panel.notice = None;
                cx.notify();
            }))
        });
        column()
            .gap_2()
            .child(row().items_stretch().gap_2().flex_wrap().children(choices))
            .when(self.device.mouse, |v| {
                v.child(hint(t!("profiles.side_panel")))
            })
    }

    fn header(&self, cx: &mut Context<Self>) -> gpui::Div {
        let profile = &self.draft.profiles[self.selected];
        let list = select(
            "profile-index",
            "",
            profile.name.clone(),
            self.draft
                .profiles
                .iter()
                .map(|p| p.name.clone().into())
                .collect(),
            self,
            cx,
            Self::edit,
        );
        let mut top = row()
            .gap_2()
            .flex_wrap()
            .child(div().min_w_40().flex_1().child(list))
            .child(button_with(
                "profile-new",
                Icon::Plus,
                t!("profiles.new"),
                self.draft.profiles.len() < MAX_PROFILES,
                cx,
                |v, cx| {
                    let name = t!("profiles.number", v.draft.profiles.len() + 1);
                    v.add(
                        Profile {
                            name,
                            ..Default::default()
                        },
                        cx,
                    );
                },
            ))
            .child(button_with(
                "profile-details",
                Icon::Gear,
                t!("profiles.more"),
                true,
                cx,
                |v, _| {
                    v.details = !v.details;
                    v.confirm = false;
                },
            ));
        if self.offline() {
            top = top.child(button_with(
                "profile-export-top",
                Icon::Download,
                t!("profiles.export"),
                true,
                cx,
                Self::export,
            ));
        } else {
            top = top.child(primary(
                "profile-apply",
                Icon::Save,
                t!("profiles.save"),
                cx,
                Self::save,
            ));
        }
        let editing = crate::macro_page::editing(cx);
        if editing && !self.offline() {
            top = top.child(button_with(
                "profile-assign",
                Icon::Buttons,
                t!("binding_editor.assignments"),
                true,
                cx,
                |manager, cx| {
                    let report = cx
                        .global::<Inventory>()
                        .reports
                        .iter()
                        .find(|r| device(r).as_ref() == Some(&manager.device));
                    if let Some(report) = report {
                        cx.global::<crate::Navigation>()
                            .manage_section(report, SECTION);
                    }
                },
            ));
        }
        let mut body = panel_box().gap_3().child(top);
        if self.details {
            body = body.child(self.details(cx));
        }
        if self.draft.selected != self.selected {
            body = body.child(
                row()
                    .gap_2()
                    .flex_wrap()
                    .child(hint(t!(
                        "profiles.default",
                        self.draft.profiles[self.draft.selected].name.clone()
                    )))
                    .child(button(
                        "profile-select",
                        t!("profiles.fallback"),
                        true,
                        cx,
                        |v, _| {
                            v.draft.selected = v.selected;
                            v.notice = None;
                        },
                    )),
            );
        }
        if self.offline() {
            body = body.child(hint(t!("profiles.demo")));
        } else {
            body = body.child(switch(
                "profile-enabled",
                t!("profiles.enable"),
                if self.draft.enabled || !crate::in_hub(cx) {
                    t!("profiles.tray")
                } else {
                    t!("profiles.hint")
                },
                self.draft.enabled,
                cx,
                |v, _| {
                    v.draft.enabled = !v.draft.enabled;
                    v.notice = None;
                },
            ));
        }
        if !editing {
            body = body.child(self.policy(cx));
        }
        if self.original.enabled && !self.offline() {
            let conflict = cx
                .try_global::<Runtime>()
                .is_some_and(|r| r.conflicts[self.device.mouse as usize]);
            body = body.child(match status(&self.device, cx) {
                _ if conflict => warning(t!("profiles.conflict")),
                Some(Status::Active(i)) if i < self.original.profiles.len() => hint(t!(
                    "profiles.active",
                    self.original.profiles[i].name.clone()
                ))
                .text_color(rgb(GOOD)),
                Some(Status::Paused) => warning(t!("profiles.paused")),
                _ => warning(t!("profiles.busy")),
            });
            #[cfg(windows)]
            if let Some(axis) = cx
                .try_global::<Runtime>()
                .and_then(|r| r.service.as_ref())
                .filter(|s| matches!(s.status(&self.device), Some(Status::Active(_))))
                .and_then(|s| s.axis_status(&self.device))
            {
                use ngine_core::analog::Status as Axis;
                body = body.child(match axis {
                    Axis::Missing => warning(t!("analog.missing")),
                    Axis::NoBus => warning(t!("analog.bus")),
                    Axis::Unavailable => warning(t!("analog.error")),
                    Axis::Waiting => hint(t!("analog.idle")),
                    Axis::Paused(backend, index) => hint(t!("analog.paused", backend, index)),
                    Axis::Active(backend, index) => {
                        hint(t!("analog.ready", backend, index)).text_color(rgb(GOOD))
                    }
                });
            }
        }
        if let Some((note, good)) = self.notice {
            body = body.child(if good {
                hint(note).text_color(rgb(GOOD))
            } else {
                warning(note)
            });
        }
        if self.draft != self.original {
            body = body.child(
                row()
                    .gap_3()
                    .child(hint(if self.offline() {
                        t!("binding_editor.offline")
                    } else {
                        t!("profiles.edited")
                    }))
                    .child(button_with(
                        "profile-undo",
                        Icon::Undo,
                        t!("profiles.reset"),
                        true,
                        cx,
                        Self::reload,
                    )),
            );
        }
        body
    }
}

impl Render for Manager {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        if self.broken {
            return column()
                .gap_2()
                .child(warning(t!("profiles.read_error")))
                .child(button(
                    "profile-reload",
                    t!("hub.rgb.refresh"),
                    true,
                    cx,
                    Self::reload,
                ));
        }
        if self.original.enabled && !self.tick {
            self.tick = true;
            cx.spawn(async move |v, cx| {
                cx.background_executor()
                    .timer(std::time::Duration::from_millis(650))
                    .await;
                let _ = v.update(cx, |v, cx| {
                    v.tick = false;
                    cx.notify();
                });
            })
            .detach();
        }
        column()
            .gap_3()
            .min_w_0()
            .track_focus(&self.focus)
            .on_key_down(cx.listener(|v, event, _, cx| {
                if v.field_key(event, cx) {
                    cx.stop_propagation();
                }
            }))
            .child(self.header(cx))
            .children(self.editor.clone())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn export_starts_in_the_home_folder_without_windows_variables() {
        const CHILD: &str = "NGINE_TEST_SAVE_FOLDER";
        if std::env::var_os(CHILD).is_some() {
            assert!(save_folder().is_some_and(|folder| folder.is_dir()));
            return;
        }
        let this = std::thread::current().name().unwrap().to_owned();
        let child = std::process::Command::new(std::env::current_exe().unwrap())
            .args(["--exact", &this])
            .env(CHILD, "1")
            .env_remove("USERPROFILE")
            .output()
            .unwrap();
        let text = String::from_utf8_lossy(&child.stdout);
        assert!(
            child.status.success() && text.contains("1 passed"),
            "{text}"
        );
    }

    #[test]
    fn conflict_preview_matches_save_for_two_devices_and_a_shared_receiver() {
        let mouse = Device {
            mouse: true,
            instance: "a".into(),
            provider: "first".into(),
        };
        let second = Device {
            instance: "b".into(),
            provider: "second".into(),
            ..mouse.clone()
        };
        let keyboard = Device {
            mouse: false,
            ..mouse.clone()
        };
        let duplicate = Device {
            provider: "other".into(),
            ..mouse.clone()
        };
        for selected in [true, false] {
            for other in [true, false] {
                assert_eq!(
                    incompatible(&mouse, selected, &second, other),
                    selected || other
                );
                assert!(!incompatible(&mouse, selected, &keyboard, other));
                assert!(!incompatible(&mouse, selected, &mouse, other));
                assert!(incompatible(&mouse, selected, &duplicate, other));
            }
        }
    }
}
