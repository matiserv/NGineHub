//! Wspólny wybór źródła, wyniku skrótu i pojedynczego kroku.
use super::*;
use crate::stage::{self, Cap, Press};
use gpui::{AnyElement, SharedString, px};
use ngine_core::{device::MouseButton, keys::vk_name};

pub(super) fn wheel(key: u16) -> bool {
    matches!(key, WHEEL_UP | WHEEL_DOWN)
}

pub(super) use ngine_core::bindings::mouse_key;

/// Rysunek klawiatury nie ma przycisków myszy, więc nie musi ich odróżniać.
struct Diagram {
    selected: u16,
    assigned: [bool; WHEEL_DOWN as usize + 1],
}

impl Diagram {
    fn new(selected: u16, shifted: bool, bindings: &[Binding]) -> Self {
        let mut assigned = [false; WHEEL_DOWN as usize + 1];
        for binding in bindings {
            if binding.shifted == shifted && device_source(true, binding.source) {
                assigned[binding.source as usize] = true;
            }
        }
        Self { selected, assigned }
    }

    fn state(&self, key: u16) -> Cap {
        let selected = device_source(true, key) && self.selected == key;
        let marked = self.assigned.get(key as usize).copied().unwrap_or(false);
        Cap {
            enabled: device_source(true, key),
            selected,
            marked,
            light: if marked { GOOD_RGB } else { stage::UNLIT },
        }
    }

    fn cap(&self, key: u16, text: SharedString, cx: &mut Cx) -> AnyElement {
        let state = self.state(key);
        let id = SharedString::from(format!("bind-input-{key}"));
        let element = row().enabled_id(id, state.enabled, cx);
        state
            .render(element, div().min_w_0().truncate().child(text), true)
            .h(px(32.))
            .min_w(px(44.))
            .px_3()
            .text_size(px(12.))
            .when(state.enabled, |v| {
                v.on_click(cx.listener(move |view, _, _, cx| {
                    view.pick_source(key);
                    cx.notify();
                }))
            })
            .into_any_element()
    }

    fn list(&self, keys: impl IntoIterator<Item = u16>, cx: &mut Cx) -> gpui::Div {
        row().flex_wrap().gap_2().children(
            keys.into_iter()
                .map(|key| self.cap(key, name(key).into(), cx)),
        )
    }

    // Dostępne sygnały Windows w wybranej kategorii, bez sugerowania
    // fizycznego układu ani liczby klawiszy konkretnego urządzenia.
    fn fallback(&self, cx: &mut Cx) -> AnyElement {
        column()
            .gap_2()
            .child(hint(t!("device.layout_missing")))
            .child(self.list(category_keys(self.selected), cx))
            .into_any_element()
    }

    fn board(&self, scene: stage::Scene, keyboard: stage::Keyboard, cx: &mut Cx) -> AnyElement {
        keyboard.render(
            &scene,
            "bind-cap",
            |key| Cap {
                light: keyboard.colours[key.hid as usize],
                ..self.state(key.vk)
            },
            Press::Pick,
            cx,
            |view, key, _, _| view.pick_source(key.vk),
        )
    }

    fn pointing_device(&self, scene: stage::Scene, cx: &mut Cx) -> AnyElement {
        let (spots, unplaced) = self.mouse_inputs(|button| scene.artwork?.button(button));
        if spots.is_empty() {
            return self.fallback(cx);
        }
        let picture = stage::scene(
            "bind-mouse",
            scene,
            spots,
            Some(self.selected),
            cx,
            |view, key, _| view.pick_source(key),
        );
        column()
            .gap_2()
            .child(picture)
            .children((!unplaced.is_empty()).then(|| self.list(unplaced, cx)))
            .into_any_element()
    }

    fn mouse_inputs(
        &self,
        position: impl Fn(MouseButton) -> Option<stage::Place>,
    ) -> (Vec<stage::Hotspot<u16>>, Vec<u16>) {
        use MouseButton::*;
        let mut spots = Vec::new();
        let mut unplaced = Vec::new();
        for (key, button) in [
            (1, Left),
            (2, Right),
            (4, Middle),
            (5, Back),
            (6, Forward),
            (WHEEL_UP, WheelUp),
            (WHEEL_DOWN, WheelDown),
        ] {
            let Some(place) = position(button) else {
                unplaced.push(key);
                continue;
            };
            let state = self.state(key);
            spots.push(stage::Hotspot {
                target: key,
                enabled: state.enabled,
                place,
                label: name(key).into(),
                value: if state.marked {
                    t!("binding_editor.marked")
                } else {
                    ""
                }
                .into(),
                colour: state.marked.then_some(GOOD_RGB),
            });
        }
        (spots, unplaced)
    }
}

fn category_keys(selected: u16) -> impl Iterator<Item = u16> {
    (1..=WHEEL_DOWN).filter(move |&key| {
        (device_source(true, key) || key == 0x7b) && group(key) == group(selected)
    })
}

// Skróty do popularnych sygnałów paneli MMO. Rzeczywisty klawisz zależy od
// profilu w pamięci myszy. Pozostałe wartości można wybrać z listy.
const SIDE_KEYS: [u16; 24] = [
    0x31, 0x32, 0x33, 0x34, 0x35, 0x36, 0x37, 0x38, 0x39, 0x30, 0xbd, 0xbb, 0x7c, 0x7d, 0x7e, 0x7f,
    0x80, 0x81, 0x82, 0x83, 0x84, 0x85, 0x86, 0x87,
];

pub(super) fn diagram(panel: &Editor, cx: &mut Cx) -> gpui::Div {
    let map = Diagram::new(panel.source, panel.shifted, &panel.profile.bindings);
    // Two 18px insets and borders, plus the 12px stage insets. The inspector
    // occupies 362px and a 12px gap only when the editor has room for both.
    let width = (panel.width - 62. - if panel.split() { 374. } else { 0. }).max(480.);
    let drawing = if panel.mouse && !mouse_key(panel.source) {
        map.list(SIDE_KEYS, cx).into_any_element()
    } else {
        match crate::device_panel::binding_scene(&panel.device, width, cx) {
            Some((scene, Some(keys))) if !keys.keys.is_empty() => map.board(scene, keys, cx),
            Some((scene, None)) if panel.mouse => map.pointing_device(scene, cx),
            _ => map.fallback(cx),
        }
    };
    div().bg(rgb(BACKGROUND)).rounded_lg().p_3().child(drawing)
}

pub(super) fn name(key: u16) -> String {
    match key {
        0 => t!("steel.macro.unselected"),
        1 => t!("life.mouse.left"),
        2 => t!("life.mouse.right"),
        4 => t!("life.mouse.middle"),
        5 => t!("life.mouse.back"),
        6 => t!("life.mouse.forward"),
        WHEEL_UP => t!("binding_editor.wheel_up"),
        WHEEL_DOWN => t!("binding_editor.wheel_down"),
        0x13 => "Pause",
        0x2c => "PrtSc",
        0x5d => "Menu",
        0x91 => "Scroll Lock",
        0xa6 => t!("binding_editor.back"),
        0xa7 => t!("binding_editor.forward"),
        0xa8 => t!("binding_editor.refresh"),
        0xa9 => t!("binding_editor.stop_page"),
        0xaa => t!("binding_editor.search"),
        0xab => t!("binding_editor.favorites"),
        0xac => t!("binding_editor.home"),
        0xad => t!("life.media.mute"),
        0xae => t!("life.media.down"),
        0xaf => t!("life.media.up"),
        0xb0 => t!("life.media.next"),
        0xb1 => t!("life.media.previous"),
        0xb2 => t!("binding_editor.stop_media"),
        0xb3 => t!("life.media.play_pause"),
        0xb4 => t!("binding_editor.mail"),
        0xb5 => t!("binding_editor.player"),
        0xb6 => "App 1",
        0xb7 => "App 2",
        0xdf => "OEM 8",
        0xe2 => "OEM 102",
        _ => return vk_name(key),
    }
    .into()
}

pub(super) fn shortcut(chord: Chord) -> String {
    let mut keys = Vec::new();
    for (enabled, label) in [
        (chord.ctrl, "Ctrl"),
        (chord.alt, "Alt"),
        (chord.shift, "Shift"),
        (chord.win, "Win"),
    ] {
        if enabled {
            keys.push(label);
        }
    }
    let key = name(chord.key);
    keys.push(&key);
    keys.join(" + ")
}

fn group(key: u16) -> &'static str {
    match key {
        _ if mouse_key(key) => t!("binding_editor.mouse"),
        0x41..=0x5a => t!("binding_editor.letters"),
        0x30..=0x39 | 0xba..=0xe2 => t!("binding_editor.symbols"),
        0x60..=0x6f | 0x90 => t!("binding_editor.numpad"),
        0x70..=0x87 => "F1 – F24",
        0x21..=0x28 | 0x2d | 0x2e => t!("binding_editor.navigation"),
        0xa6..=0xac => t!("binding_editor.browser"),
        0xad..=0xb7 => t!("binding_editor.media"),
        _ => t!("binding_editor.special"),
    }
}

pub(super) fn picker<P: WidgetHost>(
    id: &str,
    current: u16,
    allow: impl Fn(u16) -> bool,
    panel: &P,
    cx: &mut Context<P>,
    pick: impl Fn(&mut P, u16, &mut Context<P>) + Copy + 'static,
) -> gpui::Div {
    // Grupy powstają z tej samej walidowanej listy co klawisze. Zmiana
    // grupy wybiera pierwszy dostępny klawisz, również dla źródła myszy.
    let mut groups = Vec::new();
    let mut keys = Vec::new();
    for key in (0..=WHEEL_DOWN).filter(|k| (*k != 0 || current == 0) && allow(*k)) {
        let label = group(key);
        if !groups.iter().any(|&(title, _)| title == label) {
            groups.push((label, key));
        }
        if label == group(current) {
            keys.push(key);
        }
    }
    let mut fields = row().gap_2();
    if groups.len() > 1 {
        fields = fields.child(div().flex_1().min_w_0().child(select(
            format!("{id}-group"),
            "",
            group(current),
            groups.iter().map(|(title, _)| (*title).into()).collect(),
            panel,
            cx,
            move |view, i, cx| {
                if let Some((_, key)) = groups.get(i) {
                    pick(view, *key, cx)
                }
            },
        )));
    }
    fields.child(div().flex_1().min_w_0().child(select(
        id.to_owned(),
        "",
        name(current),
        keys.iter().map(|&key| name(key).into()).collect(),
        panel,
        cx,
        move |view, i, cx| {
            if let Some(key) = keys.get(i) {
                pick(view, *key, cx)
            }
        },
    )))
}

#[cfg(test)]
mod tests {
    use super::*;

    use std::collections::HashSet;

    #[test]
    fn mouse_keypad_uses_unique_keyboard_codes_including_f13_to_f24() {
        assert_eq!(SIDE_KEYS.into_iter().collect::<HashSet<_>>().len(), 24);
        for vk in SIDE_KEYS {
            assert!(device_source(true, vk) && !mouse_key(vk));
            assert!(!name(vk).is_empty());
        }
        assert_eq!(name(0x7c), "F13");
        assert_eq!(name(0x87), "F24");
    }

    #[test]
    fn layers_mark_only_their_own_assignments() {
        let bindings = [
            Binding {
                source: 5,
                shifted: false,
                action: Action::Layer,
            },
            Binding {
                source: 6,
                shifted: true,
                action: Action::NextProfile,
            },
        ];
        let base = Diagram::new(6, false, &bindings);
        let shifted = Diagram::new(6, true, &bindings);
        assert_eq!(base.selected, shifted.selected);
        assert!(base.assigned[5] && !base.assigned[6]);
        assert_eq!(base.state(6).light, stage::UNLIT);
        assert!(shifted.state(6).selected && shifted.state(6).marked);
        assert_eq!(shifted.state(6).light, GOOD_RGB);
        assert!(shifted.assigned[6] && !shifted.assigned[5]);
    }

    #[test]
    fn bindings_use_the_same_geometry_as_lights_and_keep_fn_unavailable() {
        let map = Diagram::new(0x57, false, &[]);
        for full in [false, true] {
            let layout = stage::board_layout(Some(&ngine_core::lights::Shape::Keys { full }));
            let mut hids = HashSet::new();
            for key in layout.iter().map(|placed| placed.key) {
                assert!(hids.insert(key.hid), "{}", key.name);
                let state = map.state(key.vk);
                assert_eq!(state.enabled, device_source(true, key.vk));
                assert_eq!(state.selected, key.vk == 0x57);
            }
            assert!(hids.contains(&240)); // Fn
            assert!(hids.contains(&0x1a)); // W
            assert_eq!(hids.contains(&89), full); // Num 1
            assert!(!map.state(0).enabled);
            assert!(!map.state(0x7b).enabled);
        }
    }

    #[test]
    fn no_layout_inferred_from_case_size_unmapped_or_invalid_leds() {
        use ngine_core::lights::{Board, Shape, Spot};
        assert!(stage::board_layout(None).is_empty());
        let board = |spot| Shape::board(Board::TENKEYLESS, [spot]);
        let point = Spot::new(0.35, 0.4);
        assert!(stage::board_layout(Some(&board(point))).is_empty());
        assert!(stage::board_layout(Some(&board(Spot::new(f32::NAN, 0.2).under(26)))).is_empty());
        let keys = stage::board_layout(Some(&board(point.under(26))));
        assert_eq!(keys.len(), 1);
        assert_eq!(keys[0].key.vk, 0x57);
    }

    #[test]
    fn buttons_without_coordinates_remain_in_the_list_only() {
        let map = Diagram::new(5, false, &[]);
        let (spots, all) = map.mouse_inputs(|_| None);
        assert!(spots.is_empty());
        assert_eq!(all, category_keys(5).collect::<Vec<_>>());
        let (spots, remaining) =
            map.mouse_inputs(|b| (b == MouseButton::Back).then_some(stage::Place::left(0.1, 0.5)));
        assert_eq!(spots.len(), 1);
        assert_eq!(spots[0].target, 5);
        assert!(!remaining.contains(&5));
        assert_eq!(remaining.len() + 1, all.len());
        assert!(remaining.contains(&1) && map.state(1).enabled);
        assert!(category_keys(0x41).all(|key| (0x41..=0x5a).contains(&key)));
        for key in (1..=WHEEL_DOWN).filter(|key| device_source(true, *key)) {
            assert!(category_keys(key).any(|code| code == key));
        }
    }
}
