//! Wspólny wybór źródła, wyniku skrótu i pojedynczego kroku.
use super::*;
use gpui::{AnyElement, SharedString, px, relative};
use ngine_core::keys::{KEYS, Key, WIDTH, vk_name};

pub(super) fn wheel(key: u16) -> bool {
    matches!(key, WHEEL_UP | WHEEL_DOWN)
}

pub(super) use ngine_core::bindings::mouse_key;

struct Diagram {
    selected: u16,
    assigned: [bool; WHEEL_DOWN as usize + 1],
}

impl Diagram {
    fn new(selected: u16, shifted: bool, bindings: &[Binding]) -> Self {
        let mut assigned = [false; WHEEL_DOWN as usize + 1];
        for binding in bindings {
            if binding.shifted == shifted && valid_source(binding.source) {
                assigned[binding.source as usize] = true;
            }
        }
        Self { selected, assigned }
    }

    fn cap(&self, key: u16, text: SharedString, on_image: bool, cx: &mut Cx) -> AnyElement {
        let enabled = valid_source(key);
        let selected = self.selected == key;
        let assigned = self.assigned[key as usize];
        let (border, ink, background) = if selected {
            (ACCENT, TEXT, 0x59331e)
        } else if assigned {
            (GOOD, GOOD, 0x16332c)
        } else {
            (TRACK, TEXT_DIM, RAISED)
        };
        // Mysz ma już podpisane przyciski po bokach rysunku. Klikalne pola
        // na nim nie tworzą drugiego punktu nawigacji dla tego samego VK.
        let id = SharedString::from(format!("bind-cap-{on_image}-{key}"));
        row()
            .enabled_id(id, enabled && !on_image, cx)
            .relative()
            .size_full()
            .justify_center()
            .rounded(px(5.))
            .bg(rgb(background))
            .border_1()
            .border_color(rgb(border))
            .text_color(rgb(ink))
            .text_size(px(if on_image { 10. } else { 11. }))
            .when(!enabled, |v| v.opacity(0.38))
            .when(enabled, |v| {
                v.cursor_pointer()
                    .hover(|s| s.border_color(rgb(TEXT)).text_color(rgb(TEXT)))
                    .on_click(cx.listener(move |view, _, _, cx| {
                        view.pick_source(key);
                        cx.notify();
                    }))
            })
            .child(div().min_w_0().truncate().child(text))
            .when(assigned, |v| {
                v.child(
                    div()
                        .absolute()
                        .bottom(px(1.))
                        .w(px(10.))
                        .h(px(2.))
                        .rounded_full()
                        .bg(rgb(GOOD)),
                )
            })
            .into_any_element()
    }

    fn keyboard(&self, cx: &mut Cx) -> gpui::Div {
        // Współrzędne rdzenia są podane w szerokościach klawisza. Ułamki
        // zachowują układ TKL przy zmianie rozmiaru okna i szerokości panelu.
        const HEIGHT: f32 = 26.;
        let caps: Vec<_> = keyboard_keys()
            .map(|key| {
                let label = match key.vk {
                    0x08 => "⌫".into(),
                    0x0d => "↵".into(),
                    0x20 => name(key.vk).into(),
                    0xa1 => "Shift".into(),
                    0xa3 => "Ctrl".into(),
                    0xa5 => "Alt".into(),
                    0x5c => "Win".into(),
                    _ => key.name.into(),
                };
                div()
                    .absolute()
                    .left(relative((key.x - key.width / 2.) / WIDTH))
                    .top(px(
                        key.row as f32 * HEIGHT + if key.row > 0 { 4. } else { 0. }
                    ))
                    .w(relative(key.width / WIDTH))
                    .h(px(HEIGHT))
                    .p(px(1.5))
                    .child(self.cap(key.vk, label, false, cx))
            })
            .collect();
        div()
            .relative()
            .flex_none()
            .w_full()
            .h(px(6. * HEIGHT + 4.))
            .children(caps)
    }

    fn mouse(&self, cx: &mut Cx) -> gpui::Div {
        let mut body = div().relative().flex_none().w(px(120.)).h(px(154.)).child(
            div()
                .absolute()
                .left(px(15.))
                .top(px(2.))
                .child(crate::device_art::device(
                    crate::DeviceKind::Mouse.art(),
                    90.,
                    150.,
                    TRACK,
                )),
        );
        let mut left = column().gap_3().flex_1().min_w_0();
        let mut right = column().gap_3().flex_1().min_w_0();
        for (key, glyph, [x, y, w, h]) in MOUSE_SPOTS {
            body = body.child(
                div()
                    .absolute()
                    .left(px(x))
                    .top(px(y))
                    .w(px(w))
                    .h(px(h))
                    .child(self.cap(key, glyph.into(), true, cx)),
            );
            if !valid_source(key) {
                continue;
            }
            let text = format!("{glyph}  ·  {}", name(key));
            let label = div()
                .h(px(32.))
                .child(self.cap(key, text.into(), false, cx));
            if matches!(key, WHEEL_UP | 5 | 6) {
                left = left.child(label);
            } else {
                right = right.child(label);
            }
        }
        row().gap_2().child(left).child(body).child(right)
    }

    fn keypad(&self, cx: &mut Cx) -> gpui::Div {
        let rows = SIDE_KEYS.chunks_exact(6).map(|keys| {
            row().gap_1().children(keys.iter().map(|&key| {
                div().flex_1().min_w_0().h(px(30.)).child(self.cap(
                    key,
                    name(key).into(),
                    false,
                    cx,
                ))
            }))
        });
        column().gap_1().children(rows)
    }
}

// Skróty do popularnych sygnałów paneli MMO. Rzeczywisty klawisz zależy od
// profilu w pamięci myszy. Pozostałe wartości można wybrać z listy.
const SIDE_KEYS: [u16; 24] = [
    0x31, 0x32, 0x33, 0x34, 0x35, 0x36, 0x37, 0x38, 0x39, 0x30, 0xbd, 0xbb, 0x7c, 0x7d, 0x7e, 0x7f,
    0x80, 0x81, 0x82, 0x83, 0x84, 0x85, 0x86, 0x87,
];

fn keyboard_keys() -> impl Iterator<Item = &'static Key> {
    KEYS.iter().filter(|key| !key.is_numpad() && key.vk != 0)
}

// Obszary na rysunku myszy 120 × 154. Środkowy przycisk i dwa
// kierunki obrotu rolki są osobnymi wejściami. Lewy pozostaje zablokowany.
const MOUSE_SPOTS: [(u16, &str, [f32; 4]); 7] = [
    (1, "1", [20., 16., 25., 35.]),
    (2, "2", [75., 16., 25., 35.]),
    (WHEEL_UP, "↑", [48., 0., 24., 20.]),
    (4, "3", [48., 22., 24., 26.]),
    (WHEEL_DOWN, "↓", [48., 50., 24., 20.]),
    (6, "X2", [4., 52., 27., 23.]),
    (5, "X1", [4., 77., 27., 23.]),
];

pub(super) fn diagram(panel: &Editor, cx: &mut Cx) -> gpui::Div {
    let map = Diagram::new(panel.source, panel.shifted, &panel.profile.bindings);
    div()
        .bg(rgb(BACKGROUND))
        .rounded_lg()
        .p_1()
        .child(if panel.mouse && !mouse_key(panel.source) {
            map.keypad(cx)
        } else if panel.mouse {
            map.mouse(cx)
        } else {
            map.keyboard(cx)
        })
}

pub(super) fn name(key: u16) -> String {
    match key {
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

pub(super) fn picker(
    id: &str,
    current: u16,
    allow: impl Fn(u16) -> bool,
    panel: &Editor,
    cx: &mut Cx,
    pick: impl Fn(&mut Editor, u16, &mut Cx) + Copy + 'static,
) -> gpui::Div {
    // Grupy powstają z tej samej walidowanej listy co klawisze. Zmiana
    // grupy wybiera pierwszy dostępny klawisz, również dla źródła myszy.
    let mut groups = Vec::new();
    let mut keys = Vec::new();
    for key in (1..=WHEEL_DOWN).filter(|k| allow(*k)) {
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
            move |view, i, cx| pick(view, groups[i].1, cx),
        )));
    }
    fields.child(div().flex_1().min_w_0().child(select(
        id.to_owned(),
        "",
        name(current),
        keys.iter().map(|&key| name(key).into()).collect(),
        panel,
        cx,
        move |view, i, cx| pick(view, keys[i], cx),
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
        assert!(shifted.assigned[6] && !shifted.assigned[5]);
    }

    #[test]
    fn keyboard_caps_fit_the_shared_tkl_grid_without_duplicate_ids() {
        let mut positions = [0.; 6];
        let mut seen = HashSet::new();
        for key in keyboard_keys() {
            assert!(seen.insert(key.vk), "{}", key.name);
            assert!(!mouse_key(key.vk));
            let end = &mut positions[key.row as usize];
            assert!(key.x - key.width / 2. >= *end, "{}", key.name);
            *end = key.x + key.width / 2.;
            assert!(*end <= WIDTH);
        }
        assert!(seen.contains(&0x57)); // W
        assert!(seen.contains(&0x7b) && !valid_source(0x7b)); // F12
        assert!(!seen.contains(&0) && !seen.contains(&0x61)); // Fn i Num 1
    }

    #[test]
    fn mouse_hotspots_are_disjoint_and_cover_all_assignable_buttons() {
        let mut seen = HashSet::new();
        for (i, (key, _, [x, y, w, h])) in MOUSE_SPOTS.into_iter().enumerate() {
            assert!(seen.insert(key) && mouse_key(key));
            assert!(x >= 0. && y >= 0. && x + w <= 120. && y + h <= 154.);
            for (_, _, [a, b, c, d]) in MOUSE_SPOTS.into_iter().take(i) {
                assert!(x + w <= a || a + c <= x || y + h <= b || b + d <= y);
            }
        }
        assert!(seen.contains(&1) && !valid_source(1));
        assert!(
            (1..=WHEEL_DOWN)
                .filter(|k| valid_source(*k) && mouse_key(*k))
                .all(|k| seen.contains(&k))
        );
    }
}
