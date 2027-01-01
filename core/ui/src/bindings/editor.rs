//! Edycja kopii jednego profilu. Zapis i uruchomienie należą do widoku nadrzędnego.
use crate::{
    field::{FieldEditor, text_field},
    spatial::Spatial,
    widgets::*,
};
use gpui::{AnyView, App, Context, Render, Window, div, prelude::*, rgb};
use ngine_core::{
    bindings::{
        Action, Binding, Chord, Gesture, MAX_BINDINGS, MAX_MACROS, MAX_STEPS, Macro, Playback,
        Profile, Step, WHEEL_DOWN, WHEEL_UP, device_source, valid_output, valid_source,
    },
    t,
};

mod axes;
mod controls;
mod keys;
mod macros;
pub(super) mod recorder;

pub(crate) use recorder::recording;

type Cx<'a> = Context<'a, Editor>;
type Changed = Box<dyn Fn(Profile, &mut App)>;

pub(super) struct Editor {
    axes: axes::EditorState,
    profile: Profile,
    device: ngine_core::bindings::Device,
    library: Option<super::Library>,
    on_change: Changed,
    controls: Controls<Self>,
    mouse: bool,
    replace: bool,
    source: u16,
    direction: usize,
    show_layout: bool,
    width: f32,
    shifted: bool,
    show_macros: bool,
    active: usize,
    confirm_delete: bool,
    selected: Option<usize>,
    pending: Step,
    preview: bool,
    recording: Option<recorder::Recording>,
}

impl std::ops::Deref for Editor {
    type Target = Controls<Self>;
    fn deref(&self) -> &Self::Target {
        &self.controls
    }
}
impl std::ops::DerefMut for Editor {
    fn deref_mut(&mut self) -> &mut Self::Target {
        &mut self.controls
    }
}

pub(super) fn edit(
    profile: Profile,
    device: ngine_core::bindings::Device,
    replace: bool,
    on_change: impl Fn(Profile, &mut App) + 'static,
    cx: &mut App,
) -> gpui::Entity<Editor> {
    let mouse = device.mouse;
    let first = profile.bindings.first();
    let source = first.map_or(if mouse { 5 } else { 0x70 }, |b| b.source);
    let shifted = first.is_some_and(|b| b.shifted);
    cx.new(|cx| Editor {
        axes: axes::EditorState::default(),
        profile,
        device,
        library: None,
        mouse,
        replace,
        source,
        direction: 0,
        show_layout: true,
        width: 0.,
        shifted,
        on_change: Box::new(on_change),
        controls: Controls::new(cx),
        show_macros: false,
        active: 0,
        confirm_delete: false,
        selected: None,
        pending: Step::Tap(0x41),
        preview: false,
        recording: None,
    })
}

pub(super) fn library(
    mode: super::Library,
    macros: Vec<Macro>,
    on_change: impl Fn(Vec<Macro>, &mut App) + 'static,
    cx: &mut App,
) -> AnyView {
    let view = edit(
        Profile {
            macros,
            ..Default::default()
        },
        ngine_core::bindings::Device {
            provider: String::new(),
            mouse: true,
            instance: String::new(),
        },
        false,
        move |p, cx| on_change(p.macros, cx),
        cx,
    );
    view.update(cx, |v, _| v.library = Some(mode));
    view.into()
}

pub(super) fn chord_label(c: Chord) -> String {
    keys::shortcut(c)
}
pub(super) fn active_macro(view: &AnyView, cx: &App) -> Option<u32> {
    let editor = view.clone().downcast::<Editor>().ok()?;
    let editor = editor.read(cx);
    editor.profile.macros.get(editor.active).map(|m| m.id)
}

pub(super) fn shortcut_picker<P: WidgetHost>(
    current: u16,
    panel: &P,
    cx: &mut Context<P>,
    choose: impl Fn(&mut P, u16, &mut Context<P>) + Copy + 'static,
) -> gpui::Div {
    keys::picker(
        "general-key",
        current,
        |k| k == 0 || ngine_core::bindings::general::key_allowed(k),
        panel,
        cx,
        choose,
    )
}

pub fn trigger_picker<P: WidgetHost>(
    id: &str,
    current: u16,
    panel: &P,
    cx: &mut Context<P>,
    choose: impl Fn(&mut P, u16, &mut Context<P>) + Copy + 'static,
) -> gpui::Div {
    keys::picker(
        id,
        current,
        |k| k == 0 || valid_source(k) && !keys::wheel(k) && !matches!(k, 0xa0..=0xa5 | 0x5b | 0x5c),
        panel,
        cx,
        choose,
    )
}

fn assign(profile: &mut Profile, source: u16, shifted: bool, action: Option<Action>) {
    let bindings = &mut profile.bindings;
    let existing = bindings
        .iter()
        .position(|b| b.source == source && b.shifted == shifted);
    match (existing, action) {
        (Some(i), Some(value)) => bindings[i].action = value,
        (Some(i), None) => {
            bindings.remove(i);
        }
        (None, Some(action)) if device_source(true, source) && bindings.len() < MAX_BINDINGS => {
            bindings.push(Binding {
                source,
                shifted,
                action,
            });
        }
        _ => {}
    }
}

// Dwa zaimportowane makra mogą mieć tę samą nazwę. Numer jest stały
// również po usunięciu innego makra z listy.
fn macro_title(item: &Macro) -> String {
    format!("#{} · {}", item.id, item.name)
}

pub(crate) fn direction_names() -> [&'static str; 4] {
    [
        t!("device.direction.up"),
        t!("device.direction.right"),
        t!("device.direction.down"),
        t!("device.direction.left"),
    ]
}

pub(crate) fn action_name(action: Action, profile: &Profile) -> String {
    match action {
        Action::Key(chord) => return keys::shortcut(chord),
        Action::Layer => t!("binding_editor.hold_layer"),
        Action::ToggleLayer => t!("binding_editor.toggle_layer"),
        Action::DpiShift(dpi) => return format!("DPI Shift · {dpi}"),
        Action::Gesture(gesture) => {
            let directions = gesture
                .outputs
                .into_iter()
                .zip(direction_names())
                .filter_map(|(c, direction)| {
                    c.map(|c| format!("{direction} {}", keys::shortcut(c)))
                })
                .collect::<Vec<_>>()
                .join(" · ");
            return format!("{} · {directions}", t!("binding_editor.gesture"));
        }
        Action::Macro(id) => {
            return profile
                .macros
                .iter()
                .find(|m| m.id == id)
                .map(macro_title)
                .unwrap_or_default();
        }
        Action::NextProfile => t!("binding_editor.next"),
        Action::PreviousProfile => t!("binding_editor.previous"),
        Action::Disabled => t!("binding_editor.disable"),
        Action::Stop => t!("binding_editor.stop"),
    }
    .into()
}

fn scope_example(mouse: bool, source: u16, replace: bool) -> String {
    let name = keys::name(source);
    if mouse && !keys::mouse_key(source) {
        t!("profiles.example_side", name)
    } else if !replace {
        t!("profiles.example_local", name)
    } else if mouse {
        t!("profiles.example_mouse", name)
    } else {
        t!("profiles.example_key", name)
    }
}

impl Editor {
    pub(super) fn set_policy(&mut self, replace: bool, cx: &mut Context<Self>) {
        self.replace = replace;
        cx.notify();
    }

    fn changed(&mut self, cx: &mut Context<Self>) {
        (self.on_change)(self.profile.clone(), cx);
        cx.notify();
    }

    fn bind(&mut self, action: Option<Action>, cx: &mut Context<Self>) {
        assign(&mut self.profile, self.source, self.shifted, action);
        self.changed(cx);
    }

    fn source_card(&self, cx: &mut Context<Self>) -> gpui::Div {
        let layers = choices(
            "bind-layer",
            self.shifted,
            &[
                (false, t!("binding_editor.base")),
                (true, t!("binding_editor.layer")),
            ],
            cx,
            |view, shifted, _| {
                view.menu = None;
                view.shifted = shifted;
            },
        );
        let mut card = card_with(t!("binding_editor.source"), layers).gap_2();
        if self.shifted {
            let mut found = false;
            for action in [Action::Layer, Action::ToggleLayer] {
                let sources = self
                    .profile
                    .bindings
                    .iter()
                    .filter(|b| b.action == action && !b.shifted)
                    .map(|b| keys::name(b.source))
                    .collect::<Vec<_>>();
                if !sources.is_empty() {
                    let names = sources.join(", ");
                    let text = if action == Action::Layer {
                        t!("binding_editor.hold", names)
                    } else {
                        t!("binding_editor.layer_keys", names)
                    };
                    card = card.child(hint(text));
                    found = true;
                }
            }
            if !found {
                card = card.child(warning(t!("binding_editor.no_layer")));
            }
        }
        let mouse = self.mouse;
        let side_panel = mouse && !keys::mouse_key(self.source);
        if mouse {
            card = card.child(tiles(
                "bind-mouse-source",
                side_panel,
                &[
                    (false, t!("binding_editor.buttons")),
                    (true, t!("binding_editor.keypad")),
                ],
                cx,
                |view, panel, _| {
                    let on_panel = !keys::mouse_key(view.source);
                    if panel != on_panel {
                        let source = view
                            .profile
                            .bindings
                            .iter()
                            .find(|b| {
                                keys::mouse_key(b.source) != panel && b.shifted == view.shifted
                            })
                            .map_or(if panel { 0x7c } else { 5 }, |b| b.source);
                        view.pick_source(source);
                    }
                },
            ));
        }
        let picker = keys::picker(
            "bind-source",
            self.source,
            move |key| device_source(mouse, key) && keys::mouse_key(key) == (mouse && !side_panel),
            self,
            cx,
            |view, key, _| view.pick_source(key),
        );
        let toggle = button_with(
            "bind-layout",
            if mouse { Icon::Mouse } else { Icon::Keyboard },
            if self.show_layout {
                t!("binding_editor.hide")
            } else {
                t!("binding_editor.show")
            },
            true,
            cx,
            |view, _| {
                view.menu = None;
                view.show_layout = !view.show_layout;
            },
        );
        let note = if side_panel {
            t!("binding_editor.keypad_hint")
        } else if mouse {
            t!("binding_editor.safe_mouse")
        } else {
            t!("binding_editor.safe_key")
        };
        card.child(
            row()
                .gap_2()
                .child(div().min_w_0().flex_1().child(picker))
                .child(toggle),
        )
        .when(self.show_layout, |v| v.child(keys::diagram(self, cx)))
        .child(hint(scope_example(self.mouse, self.source, self.replace)).text_color(rgb(TEXT)))
        .child(
            row()
                .gap_3()
                .justify_between()
                .flex_wrap()
                .child(wrapping_note(note))
                .when(self.show_layout, |v| {
                    v.child(hint(t!("binding_editor.marked")).text_color(rgb(GOOD)))
                }),
        )
    }

    fn pick_source(&mut self, source: u16) {
        if device_source(self.mouse, source) {
            self.source = source;
            self.menu = None;
        }
    }

    fn action_card(&self, cx: &mut Context<Self>) -> gpui::Div {
        let current = self
            .profile
            .bindings
            .iter()
            .find(|b| b.source == self.source && b.shifted == self.shifted)
            .map(|b| b.action);
        let mut card = card(t!("binding_editor.action", keys::name(self.source)));
        if current.is_none() && self.profile.bindings.len() >= MAX_BINDINGS {
            return card.child(warning(t!("binding_editor.full")));
        }
        let key = |key| {
            Action::Key(Chord {
                key,
                ..Default::default()
            })
        };
        let mut options = vec![
            (None, t!("binding_editor.default")),
            (Some(key(0x41)), t!("binding_editor.shortcut")),
            (Some(key(1)), t!("binding_editor.mouse")),
            (Some(key(0xb3)), t!("binding_editor.media")),
        ];
        let wheel = keys::wheel(self.source);
        let available: Vec<_> = self
            .profile
            .macros
            .iter()
            .filter(|m| !wheel || m.playback != Playback::WhileHeld)
            .collect();
        let preferred = self
            .profile
            .macros
            .get(self.active)
            .filter(|m| !wheel || m.playback != Playback::WhileHeld)
            .or_else(|| available.first().copied())
            .map(|m| Action::Macro(m.id));
        if preferred.is_some() {
            options.push((preferred, t!("binding_editor.macro")));
        }
        if !self.shifted && !wheel {
            options.push((Some(Action::Layer), t!("binding_editor.hold_layer")));
            options.push((Some(Action::ToggleLayer), t!("binding_editor.toggle_layer")));
        }
        let physical = self.mouse && !wheel && (!self.replace || !keys::mouse_key(self.source));
        let dpi = if !physical {
            None
        } else if self.device.instance.is_empty() && cx.has_global::<crate::host::Preview>() {
            Some(100..=18000)
        } else {
            ngine_core::dpi_shift::options(&self.device)
        };
        if physical || matches!(current, Some(Action::Gesture(_))) {
            options.push((
                Some(Action::Gesture(Gesture::default())),
                t!("binding_editor.gesture"),
            ));
        }
        let preferred_dpi = dpi
            .as_ref()
            .map(|r| 400u16.clamp(*r.start(), *r.end()))
            .unwrap_or(400);
        if dpi.is_some() || matches!(current, Some(Action::DpiShift(_))) {
            options.push((Some(Action::DpiShift(preferred_dpi)), "DPI Shift"));
        }
        options.extend([
            (Some(Action::NextProfile), t!("binding_editor.next")),
            (Some(Action::PreviousProfile), t!("binding_editor.previous")),
            (Some(Action::Stop), t!("binding_editor.stop")),
        ]);
        if !self.mouse || keys::mouse_key(self.source) {
            options.push((Some(Action::Disabled), t!("binding_editor.disable")));
        }
        let selected = match current {
            Some(Action::Key(chord)) => Some(key(match chord.key {
                k if keys::mouse_key(k) => 1,
                0xad..=0xb7 => 0xb3,
                _ => 0x41,
            })),
            Some(Action::Macro(_)) => preferred,
            Some(Action::Gesture(_)) => Some(Action::Gesture(Gesture::default())),
            Some(Action::DpiShift(_)) => Some(Action::DpiShift(preferred_dpi)),
            _ => current,
        };
        card = card.child(tiles(
            "bind-action",
            selected,
            &options,
            cx,
            move |view, action, cx| {
                if selected != action {
                    view.bind(action, cx);
                }
            },
        ));
        match current {
            Some(Action::Key(chord)) => {
                card = card.child(self.chord_controls(chord, cx, Action::Key));
            }
            Some(Action::Gesture(gesture)) => {
                card = card.child(self.gesture_controls(gesture, cx));
            }
            Some(Action::DpiShift(value)) if physical => {
                card = card.child(self.dpi_controls(value, dpi, cx));
            }
            Some(Action::ToggleLayer) => card = card.child(hint(t!("binding_editor.toggle_hint"))),
            Some(Action::Macro(id)) => {
                let ids: Vec<_> = available.iter().map(|m| m.id).collect();
                card = card.child(
                    row()
                        .gap_2()
                        .child(div().min_w_0().flex_1().child(select(
                            "bind-macro",
                            "",
                            action_name(Action::Macro(id), &self.profile),
                            available.iter().map(|m| macro_title(m).into()).collect(),
                            self,
                            cx,
                            move |view, i, cx| view.bind(Some(Action::Macro(ids[i])), cx),
                        )))
                        .child(button(
                            "bind-edit",
                            t!("binding_editor.edit"),
                            true,
                            cx,
                            move |view, cx| {
                                if let Some(i) = view.profile.macros.iter().position(|m| m.id == id)
                                {
                                    view.open_macro(i);
                                    if crate::in_hub(cx) {
                                        crate::macro_page::open_device(view.device.clone(), cx);
                                    }
                                }
                            },
                        )),
                );
            }
            Some(Action::Layer) => card = card.child(hint(t!("binding_editor.layer_hint"))),
            Some(Action::Disabled) => card = card.child(hint(t!("profiles.invalid_block"))),
            _ => {}
        }
        if self.mouse && !wheel && !physical {
            card = card.child(hint(t!("binding_editor.physical_mouse")));
        }
        if matches!(
            current,
            Some(Action::ToggleLayer | Action::Layer | Action::DpiShift(_) | Action::Gesture(_))
        ) {
            card = card.child(hint(t!("binding_editor.running")));
        }
        if available.is_empty() {
            card = card.child(button_with(
                "bind-create",
                Icon::Plus,
                t!("binding_editor.create_bind"),
                self.profile.macros.len() < MAX_MACROS,
                cx,
                |view, cx| {
                    view.new_macro(true, cx);
                    if crate::in_hub(cx) {
                        crate::macro_page::open_device(view.device.clone(), cx);
                    }
                },
            ));
        }
        if crate::in_hub(cx) {
            card = card.child(button_with(
                "bind-library",
                Icon::Record,
                t!("binding_editor.macros"),
                true,
                cx,
                |view, cx| crate::macro_page::open_device(view.device.clone(), cx),
            ));
        }
        card
    }

    fn split(&self) -> bool {
        self.show_layout && self.width >= if self.mouse { 970. } else { 1120. }
    }

    fn assignments(&self, cx: &mut Context<Self>) -> gpui::Div {
        let entity = cx.weak_entity();
        let ruler = gpui::canvas(
            move |bounds, _, cx| {
                let width = f32::from(bounds.size.width);
                if entity
                    .upgrade()
                    .is_some_and(|e| (e.read(cx).width - width).abs() >= 1.)
                {
                    cx.defer(move |cx| {
                        let _ = entity.update(cx, |editor, cx| {
                            editor.width = width;
                            cx.notify();
                        });
                    });
                }
            },
            |_, _, _, _| {},
        )
        .absolute()
        .size_full();
        let split = self.split();
        let mut bindings = column().relative().gap_3().child(ruler).child(
            div()
                .flex()
                .gap_3()
                .when(!split, |v| v.flex_col())
                .when(split, |v| v.items_start())
                .child(self.source_card(cx).min_w_0().when(split, |v| v.flex_1()))
                .child(
                    self.action_card(cx)
                        .when(split, |v| v.flex_none().w(gpui::px(362.))),
                ),
        );
        let rows: Vec<_> = self
            .profile
            .bindings
            .iter()
            .filter(|b| b.shifted == self.shifted)
            .map(|binding| {
                let source = binding.source;
                let title = format!(
                    "{}  →  {}",
                    keys::name(source),
                    action_name(binding.action, &self.profile)
                );
                tile_content(
                    format!("bind-saved-{source}"),
                    div().min_w_0().truncate().child(title),
                    self.source == source,
                    cx,
                    move |view, _| view.pick_source(source),
                )
            })
            .collect();
        if !rows.is_empty() {
            bindings = bindings.child(
                card(t!("binding_editor.layer_list", rows.len()))
                    .child(row().gap_2().flex_wrap().children(rows)),
            );
        }
        bindings.children(self.axes(cx))
    }
}

/// Opis stoi w zawijanym wierszu obok stanu warstwy. Bez zgody na zwężenie
/// długi tekst zostaje w jednej linii i wychodzi poza ramkę.
fn wrapping_note(text: &'static str) -> gpui::Div {
    hint(text).min_w_0()
}

impl Render for Editor {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let hub = crate::in_hub(cx);
        if hub {
            self.show_macros = crate::macro_page::editing(cx);
        }
        if self.library.is_some() {
            self.show_macros = true;
        }
        let tabs = local_tabs(
            "bind-page",
            self.show_macros,
            [
                (false, t!("binding_editor.assignments"), Icon::Buttons),
                (true, t!("binding_editor.macros"), Icon::Record),
            ],
            cx,
            |view, macros, cx| {
                view.show_macros = macros;
                view.confirm_delete = false;
                view.finish(cx);
                view.field = None;
            },
        );
        column()
            .min_w_0()
            .gap_3()
            .track_focus(&self.focus)
            .on_key_down(cx.listener(|view, event, _, cx| {
                if view.field_key(event, cx) {
                    cx.stop_propagation();
                }
            }))
            .when(!hub && self.library.is_none(), |v| v.child(tabs))
            .child(if self.show_macros {
                self.macros(cx)
            } else {
                self.assignments(cx)
            })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use ngine_core::bindings::Invalid;

    #[test]
    fn a_long_note_may_shrink_to_the_card_and_is_not_cut() {
        let mut note = wrapping_note(t!("binding_editor.keypad_hint"));
        let style = note.style();
        assert_eq!(style.min_size.width, Some(gpui::px(0.).into()));
        assert_eq!(style.text.white_space, None);
        assert_eq!(style.text.text_overflow, None);
    }

    #[test]
    fn replacing_mouse_buttons_never_swallows_the_keypad() {
        for key in [0x7c, 0x41] {
            assert_eq!(
                scope_example(true, key, true),
                scope_example(true, key, false)
            );
            assert_ne!(
                scope_example(true, key, true),
                scope_example(false, key, true)
            );
        }
        for key in [5, WHEEL_UP, WHEEL_DOWN] {
            assert_ne!(
                scope_example(true, key, true),
                scope_example(true, key, false)
            );
        }
    }

    #[test]
    fn default_restores_one_layer_without_touching_the_other() {
        let mut profile = Profile {
            name: "test".into(),
            ..Default::default()
        };
        assign(&mut profile, 6, false, Some(Action::Layer));
        assign(&mut profile, 5, false, Some(Action::PreviousProfile));
        assign(&mut profile, 5, true, Some(Action::NextProfile));
        assign(&mut profile, 5, false, Some(Action::Stop));
        assert_eq!(profile.bindings.len(), 3);
        assert_eq!(profile.bindings[1].action, Action::Stop);
        assign(&mut profile, 5, false, None);
        assert_eq!(profile.bindings.len(), 2);
        assert_eq!(profile.bindings[1].action, Action::NextProfile);
        assert!(profile.validate(true, false).is_ok());
    }

    #[test]
    fn the_pause_key_and_the_only_left_click_cannot_be_blocked() {
        let mut profile = Profile {
            name: "test".into(),
            ..Default::default()
        };
        assign(&mut profile, 0x7b, false, Some(Action::Disabled));
        assert!(profile.bindings.is_empty());
        assign(&mut profile, 1, false, Some(Action::Disabled));
        assert_eq!(profile.validate(true, true), Err(Invalid::LeftClick));
    }
}
