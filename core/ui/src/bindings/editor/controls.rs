//! Shortcut controls shared by ordinary keys and the four gesture directions.
use super::*;
use std::ops::RangeInclusive;

impl Editor {
    pub(super) fn chord_controls(
        &self,
        chord: Chord,
        cx: &mut Cx,
        action: impl Fn(Chord) -> Action + Copy + 'static,
    ) -> gpui::Div {
        let mut modifiers = row().gap_2().flex_wrap();
        for (i, (name, active)) in [
            ("Ctrl", chord.ctrl),
            ("Alt", chord.alt),
            ("Shift", chord.shift),
            ("Win", chord.win),
        ]
        .into_iter()
        .enumerate()
        {
            modifiers = modifiers.child(tile(
                format!("bind-mod-{i}"),
                name,
                active,
                cx,
                move |view, cx| {
                    let mut updated = chord;
                    let flag = match i {
                        0 => &mut updated.ctrl,
                        1 => &mut updated.alt,
                        2 => &mut updated.shift,
                        _ => &mut updated.win,
                    };
                    *flag = !active;
                    view.bind(Some(action(updated)), cx);
                },
            ));
        }
        column()
            .gap_2()
            .child(keys::picker(
                "bind-key",
                chord.key,
                valid_output,
                self,
                cx,
                move |view, key, cx| view.bind(Some(action(Chord { key, ..chord })), cx),
            ))
            .child(modifiers.child(hint(keys::shortcut(chord))))
    }

    pub(super) fn gesture_controls(&self, gesture: Gesture, cx: &mut Cx) -> gpui::Div {
        let selected = self.direction;
        let mut directions = row().gap_2().flex_wrap();
        for (i, direction) in direction_names().into_iter().enumerate() {
            let name = gesture.outputs[i]
                .map(keys::shortcut)
                .unwrap_or_else(|| "—".into());
            directions = directions.child(tile(
                format!("bind-direction-{i}"),
                format!("{direction} · {name}"),
                selected == i,
                cx,
                move |view, _| {
                    view.menu = None;
                    view.direction = i;
                },
            ));
        }
        let update = move |value| {
            let mut next = gesture;
            next.outputs[selected] = value;
            Action::Gesture(next)
        };
        let mut controls = column()
            .gap_2()
            .child(hint(t!("binding_editor.gesture_hint")))
            .child(directions);
        if let Some(chord) = gesture.outputs[selected] {
            controls = controls.child(self.chord_controls(chord, cx, move |c| update(Some(c))));
        }
        let on = gesture.outputs[selected].is_some();
        let span = f32::from(Gesture::MAX - Gesture::MIN);
        controls
            .child(button(
                "bind-direction-enable",
                if on {
                    t!("binding_editor.direction_off")
                } else {
                    t!("binding_editor.direction_on")
                },
                !on || gesture.outputs.iter().flatten().count() > 1,
                cx,
                move |view, cx| {
                    let next = if on {
                        None
                    } else {
                        Gesture::default().outputs[selected]
                    };
                    view.bind(Some(update(next)), cx);
                },
            ))
            .child(slider(
                "bind-distance",
                t!("binding_editor.distance"),
                f32::from(gesture.distance - Gesture::MIN) / span,
                gesture.distance.to_string(),
                ACCENT,
                self,
                cx,
                move |view, at, cx| {
                    let distance = Gesture::MIN + (at.clamp(0., 1.) * span).round() as u16;
                    view.bind(
                        Some(Action::Gesture(Gesture {
                            distance,
                            ..gesture
                        })),
                        cx,
                    );
                },
            ))
    }

    pub(super) fn dpi_controls(
        &self,
        value: u16,
        range: Option<RangeInclusive<u16>>,
        cx: &mut Cx,
    ) -> gpui::Div {
        let mut controls = column().gap_2();
        let Some(range) = range else {
            return controls.child(warning(t!("binding_editor.dpi_unavailable", value)));
        };
        let (low, high) = range.into_inner();
        let span = f32::from(high - low).max(1.);
        if ngine_core::dpi_shift::single_stage(&self.device) {
            controls = controls.child(hint(t!("binding_editor.dpi_stage")));
        }
        if !(low..=high).contains(&value) {
            controls = controls.child(warning(t!("binding_editor.dpi_unavailable", value)));
        }
        let mut presets = row().gap_2().flex_wrap();
        for dpi in [400, 800, 1200, 1600] {
            if (low..=high).contains(&dpi) {
                presets = presets.child(tile(
                    format!("bind-dpi-{dpi}"),
                    dpi.to_string(),
                    value == dpi,
                    cx,
                    move |view, cx| view.bind(Some(Action::DpiShift(dpi)), cx),
                ));
            }
        }
        controls
            .child(hint(t!("binding_editor.dpi_hint")))
            .child(presets)
            .child(slider(
                "bind-dpi",
                format!("{low} – {high} DPI"),
                f32::from(value.clamp(low, high) - low) / span,
                value.to_string(),
                ACCENT,
                self,
                cx,
                move |view, at, cx| {
                    let dpi = low
                        .saturating_add((at.clamp(0., 1.) * span).round() as u16)
                        .min(high);
                    view.bind(Some(Action::DpiShift(dpi)), cx);
                },
            ))
            .child(stepper(
                "bind-dpi-fine",
                "DPI",
                i32::from(value),
                (i32::from(low), i32::from(high)),
                cx,
                |view, dpi, cx| view.bind(Some(Action::DpiShift(dpi as u16)), cx),
            ))
    }
}
