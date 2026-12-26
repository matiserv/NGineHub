//! Tylko zdarzenia aktywnego pola GPUI. Bez nasłuchiwania w tle, schowka
//! ani zapisu tekstu. Każdy skrót jest osobną, zbilansowaną grupą kroków.
use super::*;
use gpui::{
    FocusHandle, KeyDownEvent, Modifiers, MouseButton, MouseDownEvent, NavigationDirection,
    Subscription, WeakFocusHandle,
};
use std::time::Instant;

/// Powłoka może wyłączyć skróty nawigacji przed fazą obsługi zdarzeń
/// w polu. Słaby uchwyt nie utrzymuje przy życiu zamkniętego edytora.
struct RecordingFocus(WeakFocusHandle);
impl gpui::Global for RecordingFocus {}

pub(crate) fn recording(window: &Window, cx: &App) -> bool {
    window.is_window_active()
        && cx
            .try_global::<RecordingFocus>()
            .and_then(|state| state.0.upgrade())
            .is_some_and(|handle| handle.is_focused(window))
}

pub(super) struct Recording {
    focus: FocusHandle,
    last: Option<Instant>,
    #[cfg(windows)]
    _pause: Option<ngine_core::bindings::RecordingPause>,
    _blur: Subscription,
    _activation: Subscription,
}

pub(crate) fn register_focus(focus: &FocusHandle, cx: &mut App) {
    cx.set_global(RecordingFocus(focus.downgrade()));
}
pub(crate) fn virtual_key(key: &str) -> Option<u16> {
    let vk = match key {
        "backspace" => 8,
        "tab" => 9,
        "enter" => 13,
        "space" => 0x20,
        "pageup" => 0x21,
        "pagedown" => 0x22,
        "end" => 0x23,
        "home" => 0x24,
        "left" => 0x25,
        "up" => 0x26,
        "right" => 0x27,
        "down" => 0x28,
        "insert" => 0x2d,
        "delete" => 0x2e,
        "menu" => 0x5d,
        _ if key.len() == 1 => {
            let byte = key.as_bytes()[0];
            if byte.is_ascii_alphanumeric() {
                u16::from(byte.to_ascii_uppercase())
            } else {
                ngine_core::keys::KEYS.iter().find(|k| k.name == key)?.vk
            }
        }
        _ => {
            let n = key.strip_prefix('f')?.parse::<u16>().ok()?;
            if !(1..=24).contains(&n) {
                return None;
            }
            ngine_core::keys::extra_vk(n)
        }
    };
    valid_output(vk).then_some(vk)
}

fn mouse_vk(button: MouseButton) -> u16 {
    match button {
        MouseButton::Left => 1,
        MouseButton::Right => 2,
        MouseButton::Middle => 4,
        MouseButton::Navigate(NavigationDirection::Back) => 5,
        MouseButton::Navigate(NavigationDirection::Forward) => 6,
    }
}

fn append(steps: &mut Vec<Step>, key: u16, mods: Modifiers, delay: Option<u32>) -> bool {
    let held = [
        (mods.control, 0xa2),
        (mods.shift, 0xa0),
        (mods.alt, 0xa4),
        (mods.platform, 0x5b),
    ]
    .into_iter()
    .filter_map(|(on, vk)| on.then_some(vk));
    let needed = held.clone().count() * 2 + 1 + usize::from(delay.is_some());
    if steps.len() + needed > MAX_STEPS {
        return false;
    }
    if let Some(ms) = delay {
        steps.push(Step::Delay(ms.clamp(1, 60_000)));
    }
    steps.extend(held.clone().map(Step::Down));
    steps.push(Step::Tap(key));
    steps.extend(held.rev().map(Step::Up));
    true
}

impl Editor {
    pub(super) fn finish(&mut self, cx: &mut Cx) {
        if let Some(recording) = self.recording.take() {
            if cx
                .try_global::<RecordingFocus>()
                .is_some_and(|active| active.0 == recording.focus)
            {
                cx.remove_global::<RecordingFocus>();
            }
            cx.notify();
        }
    }

    fn start(&mut self, window: &mut Window, cx: &mut Cx) {
        self.field = None;
        self.menu = None;
        self.selected = None;
        let focus = cx.focus_handle();
        let blur = cx.on_blur(&focus, window, |view, _, cx| view.finish(cx));
        let activation = cx.observe_window_activation(window, |view, window, cx| {
            if !window.is_window_active() {
                view.finish(cx);
            }
        });
        register_focus(&focus, cx);
        window.focus(&focus, cx);
        self.recording = Some(Recording {
            focus,
            last: None,
            #[cfg(windows)]
            _pause: ngine_core::bindings::begin_recording(),
            _blur: blur,
            _activation: activation,
        });
        cx.notify();
    }

    fn accept_input(&mut self, window: &mut Window, cx: &mut Cx) -> bool {
        if !window.is_window_active()
            || !self
                .recording
                .as_ref()
                .is_some_and(|r| r.focus.is_focused(window))
        {
            self.finish(cx);
            return false;
        }
        window.prevent_default();
        cx.stop_propagation();
        true
    }

    fn record_mouse(&mut self, event: &MouseDownEvent, window: &mut Window, cx: &mut Cx) {
        if !event.first_mouse && self.accept_input(window, cx) {
            self.push_input(mouse_vk(event.button), event.modifiers, cx);
        }
    }

    fn record(&mut self, event: &KeyDownEvent, window: &mut Window, cx: &mut Cx) {
        if !self.accept_input(window, cx) {
            return;
        }
        let stroke = &event.keystroke;
        if matches!(stroke.key.as_str(), "escape" | "f12") {
            self.finish(cx);
            return;
        }
        if event.is_held {
            return;
        }
        let Some(key) = virtual_key(&stroke.key) else {
            return;
        };
        self.push_input(key, stroke.modifiers, cx);
    }

    // Obie klasy wejścia korzystają ze wspólnej osi czasu.
    fn push_input(&mut self, key: u16, modifiers: Modifiers, cx: &mut Cx) {
        let Some(recording) = &mut self.recording else {
            return;
        };
        let now = Instant::now();
        let delay = recording
            .last
            .map(|t| now.duration_since(t).as_millis().min(60_000) as u32);
        let steps = &mut self.profile.macros[self.active].steps;
        if !append(steps, key, modifiers, delay) {
            self.finish(cx);
            return;
        }
        recording.last = Some(now);
        if steps.len() == MAX_STEPS {
            self.finish(cx);
        }
        self.changed(cx);
    }

    pub(super) fn record_control(&self, count: usize, cx: &mut Cx) -> gpui::Div {
        if count >= MAX_STEPS {
            return div();
        }
        if let Some(capture) = &self.recording {
            // Wyłącznie ta powierzchnia przyjmuje kliknięcia. Stop i pozostałe
            // przyciski edytora nie dopisują kroków.
            let input = row()
                .track_focus(&capture.focus)
                .on_key_down(cx.listener(Self::record))
                .capture_any_mouse_down(cx.listener(Self::record_mouse))
                .on_scroll(cx.listener(|view, event: &gpui::ScrollEvent, window, cx| {
                    let dy = f32::from(event.delta.pixel_delta(window.line_height()).y);
                    if dy != 0. && view.accept_input(window, cx) {
                        view.push_input(
                            if dy > 0. { WHEEL_UP } else { WHEEL_DOWN },
                            event.modifiers,
                            cx,
                        );
                    }
                }))
                .flex_1()
                .min_w_0()
                .gap_2()
                .p_3()
                .rounded_md()
                .border_1()
                .border_color(rgb(ACCENT))
                .bg(faded(ACCENT, 0.1))
                .cursor_pointer()
                .child(icon(Icon::Record, 18., ACCENT))
                .child(
                    column()
                        .min_w_0()
                        .child(t!("binding_editor.recording"))
                        .child(hint(t!("binding_editor.click_here"))),
                );
            let stop = button_with(
                "macro-stop",
                Icon::Square,
                t!("binding_editor.finish"),
                true,
                cx,
                Self::finish,
            );
            return row()
                .gap_2()
                .on_mouse_down_out(cx.listener(|view, _, _, cx| view.finish(cx)))
                .child(input)
                .child(stop);
        }
        let button = action_style(
            row().spatial_id("macro-record", cx),
            Some(Icon::Record),
            Weight::Plain,
            true,
        )
        .on_click(cx.listener(|view, _, window, cx| view.start(window, cx)))
        .child(t!("binding_editor.record"));
        column()
            .gap_2()
            .child(button)
            .child(hint(t!("binding_editor.record_help")))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn macro_capture_filters_reserved_and_unknown_keys() {
        assert_eq!(virtual_key("a"), Some(0x41));
        assert_eq!(virtual_key("f24"), Some(0x87));
        assert_eq!(virtual_key("pageup"), Some(0x21));
        for key in ["f12", "f25", "escape", "unknown", ""] {
            assert_eq!(virtual_key(key), None);
        }
    }

    #[test]
    fn chords_are_atomic_and_modifiers_released_in_reverse_order() {
        let modifiers = Modifiers {
            control: true,
            shift: true,
            ..Default::default()
        };
        let mut steps = Vec::new();
        assert!(append(&mut steps, 0x41, modifiers, Some(99)));
        assert_eq!(
            steps,
            [
                Step::Delay(99),
                Step::Down(0xa2),
                Step::Down(0xa0),
                Step::Tap(0x41),
                Step::Up(0xa0),
                Step::Up(0xa2)
            ]
        );
        steps.resize(MAX_STEPS - 5, Step::Tap(0x41));
        let before = steps.clone();
        assert!(!append(&mut steps, 0x41, modifiers, Some(25)));
        assert_eq!(steps, before);
    }

    #[test]
    fn wheel_and_hub_shortcuts_are_recorded_as_one_balanced_action() {
        for vk in [WHEEL_UP, WHEEL_DOWN, 5, 6, 0x52, 0x74, 0x25] {
            let mut steps = Vec::new();
            assert!(append(
                &mut steps,
                vk,
                Modifiers {
                    control: true,
                    ..Default::default()
                },
                None
            ));
            assert_eq!(steps, [Step::Down(0xa2), Step::Tap(vk), Step::Up(0xa2)]);
        }
    }

    #[test]
    fn all_five_mouse_buttons_use_the_engine_codes() {
        let mut keys = Vec::new();
        for button in MouseButton::all() {
            let vk = mouse_vk(button);
            assert!(valid_output(vk) && keys::mouse_key(vk));
            keys.push(vk);
        }
        keys.sort_unstable();
        assert_eq!(keys, [1, 2, 4, 5, 6]);
        assert_eq!(
            mouse_vk(MouseButton::Navigate(NavigationDirection::Back)),
            5
        );
        assert_eq!(
            mouse_vk(MouseButton::Navigate(NavigationDirection::Forward)),
            6
        );
    }

    #[test]
    fn mixed_keyboard_and_mouse_steps_preserve_delays_and_modifiers() {
        let mut steps = Vec::new();
        let plain = Modifiers::default();
        let ctrl = Modifiers {
            control: true,
            ..plain
        };
        assert!(append(&mut steps, 0x41, plain, None));
        assert!(append(
            &mut steps,
            mouse_vk(MouseButton::Left),
            ctrl,
            Some(75)
        ));
        assert!(append(
            &mut steps,
            mouse_vk(MouseButton::Middle),
            plain,
            Some(0)
        ));
        assert!(append(&mut steps, 0x42, plain, Some(75_000)));
        assert_eq!(
            steps,
            [
                Step::Tap(0x41),
                Step::Delay(75),
                Step::Down(0xa2),
                Step::Tap(1),
                Step::Up(0xa2),
                Step::Delay(1),
                Step::Tap(4),
                Step::Delay(60_000),
                Step::Tap(0x42),
            ]
        );
    }
}
