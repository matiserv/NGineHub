//! Skrót przechwytuje wyłącznie aktywne pole. Utrata fokusu lub przejście
//! do innego okna kończy sesję, tak samo jak w edytorze makr.
use super::Panel;
use gpui::{Context, FocusHandle, KeyDownEvent, Subscription, Window};
use ngine_core::driving::{Action, Shortcut};

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Goal {
    /// Klawisz albo kombinacja dla przycisku kierownicy, w pierwszej albo
    /// drugiej warstwie.
    Button(u8, bool),
    /// To samo dla przycisku innego urządzenia: jego numer, zestaw M, przycisk
    /// i druga warstwa.
    Key(String, u8, u8, bool),
    /// Klawisz dla przycisku w edytowanym profilu z pamięci myszy.
    Press(u8, bool),
}

pub struct Capture {
    pub goal: Goal,
    focus: FocusHandle,
    armed: Option<(Subscription, Subscription)>,
    #[cfg(windows)]
    _pause: Option<ngine_core::bindings::RecordingPause>,
}

impl Panel {
    pub fn capture(&mut self, goal: Goal, cx: &mut Context<Self>) {
        self.capture = Some(Capture {
            goal,
            focus: cx.focus_handle(),
            armed: None,
            #[cfg(windows)]
            _pause: ngine_core::bindings::begin_recording(),
        });
        cx.notify();
    }

    pub fn shortcut_focus(&mut self, window: &mut Window, cx: &mut Context<Self>) -> FocusHandle {
        let Some(capture) = self.capture.as_mut() else {
            return self.focus.clone();
        };
        if capture.armed.is_none() {
            let focus = &capture.focus;
            let blur = cx.on_blur(focus, window, |p, _, cx| {
                p.capture = None;
                cx.notify();
            });
            let activation = cx.observe_window_activation(window, |p, w, cx| {
                if !w.is_window_active() {
                    p.capture = None;
                    cx.notify();
                }
            });
            crate::bindings::register_focus(focus, cx);
            window.focus(focus, cx);
            capture.armed = Some((blur, activation));
        }
        capture.focus.clone()
    }
    pub fn shortcut(
        &mut self,
        event: &KeyDownEvent,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> bool {
        let Some(capture) = self.capture.as_ref().filter(|c| c.focus.is_focused(window)) else {
            return false;
        };
        window.prevent_default();
        if event.is_held {
            return true;
        }
        let stroke = &event.keystroke;
        if matches!(stroke.key.as_str(), "escape" | "f12") {
            self.capture = None;
        } else if !stroke.modifiers.platform
            && let Some(key) = crate::bindings::virtual_key(&stroke.key)
        {
            let goal = capture.goal.clone();
            self.capture = None;
            let m = stroke.modifiers;
            self.assign(
                &goal,
                Some(Action::Key(Shortcut {
                    key,
                    ctrl: m.control,
                    shift: m.shift,
                    alt: m.alt,
                })),
                cx,
            );
        }
        cx.notify();
        true
    }
}
