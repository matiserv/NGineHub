//! Kroki są jawne. Nowe dopisujemy na końcu, wybrany edytujemy na miejscu.
use super::*;

fn remove(profile: &mut Profile, index: usize) {
    let removed = profile.macros.remove(index);
    profile
        .bindings
        .retain(|b| b.action != Action::Macro(removed.id));
}

fn label(step: Step) -> String {
    match step {
        Step::Tap(k) => keys::name(k),
        Step::Down(k) => format!("↓ {}", keys::name(k)),
        Step::Up(k) => format!("↑ {}", keys::name(k)),
        Step::Delay(ms) => format!("{ms} ms"),
    }
}

/// Podgląd osi czasu jednego przebiegu, bez uruchamiania silnika ani zdarzeń Windows.
fn timeline(steps: &[Step]) -> (u32, Vec<String>) {
    let mut time = 0u32;
    let mut actions = Vec::new();
    for &step in steps {
        if let Step::Delay(ms) = step {
            time = time.saturating_add(ms);
        } else {
            actions.push(format!("{time} ms  ·  {}", label(step)));
        }
    }
    (time, actions)
}

impl Editor {
    pub(super) fn open_macro(&mut self, index: usize) {
        self.active = index;
        self.show_macros = true;
        self.confirm_delete = false;
        self.preview = false;
        self.recording = None;
        self.field = None;
        self.selected = None;
        self.pending = Step::Tap(0x41);
    }

    pub(super) fn new_macro(&mut self, bind: bool, cx: &mut Cx) {
        if self.profile.macros.len() >= MAX_MACROS {
            return;
        }
        let id = self.profile.next_macro_id();
        self.profile.macros.push(Macro {
            id,
            name: t!("binding_editor.number", id),
            playback: Playback::Once,
            steps: vec![],
        });
        if bind {
            assign(
                &mut self.profile,
                self.source,
                self.shifted,
                Some(Action::Macro(id)),
            );
        }
        self.open_macro(self.profile.macros.len() - 1);
        self.changed(cx);
    }

    fn update_macro(&mut self, cx: &mut Cx, edit: impl FnOnce(&mut Macro)) {
        if let Some(item) = self.profile.macros.get_mut(self.active) {
            edit(item);
            self.changed(cx);
        }
    }

    pub(super) fn macros(&self, cx: &mut Cx) -> gpui::Div {
        let items = &self.profile.macros;
        let add = button_with(
            "macro-new",
            Icon::Plus,
            t!("binding_editor.new"),
            items.len() < MAX_MACROS,
            cx,
            |view, cx| view.new_macro(false, cx),
        );
        let Some(item) = items.get(self.active) else {
            return card_with(t!("binding_editor.macros"), add)
                .child(hint(t!("binding_editor.empty")));
        };
        let mut settings = panel_box().child(
            row()
                .gap_2()
                .child(div().min_w_0().flex_1().child(select(
                    "macro-list",
                    "",
                    macro_title(item),
                    items.iter().map(|m| macro_title(m).into()).collect(),
                    self,
                    cx,
                    |view, index, _| view.open_macro(index),
                )))
                .child(add)
                .child(icon_button(
                    "macro-delete",
                    Icon::Trash,
                    t!("binding_editor.delete"),
                    true,
                    cx,
                    |view, _| view.confirm_delete = true,
                )),
        );
        let mut assigned = self
            .profile
            .bindings
            .iter()
            .filter(|b| b.action == Action::Macro(item.id));
        if self.confirm_delete {
            return settings
                .child(warning(t!("binding_editor.confirm", assigned.count())))
                .child(
                    row()
                        .gap_2()
                        .child(button(
                            "macro-cancel",
                            t!("binding_editor.cancel"),
                            true,
                            cx,
                            |view, _| view.confirm_delete = false,
                        ))
                        .child(button_with(
                            "macro-remove",
                            Icon::Trash,
                            t!("binding_editor.delete"),
                            true,
                            cx,
                            |view, cx| {
                                remove(&mut view.profile, view.active);
                                view.open_macro(view.active.saturating_sub(1));
                                view.changed(cx);
                            },
                        )),
                );
        }
        let on_wheel = assigned.any(|b| keys::wheel(b.source));
        let mut playback = vec![
            (Playback::Once, t!("binding_editor.once")),
            (Playback::Repeat(2), t!("binding_editor.repeat")),
            (Playback::Toggle, t!("binding_editor.toggle")),
        ];
        if !on_wheel {
            playback.push((Playback::WhileHeld, t!("binding_editor.held")));
        }
        if let Some(mode) = self.library {
            playback.retain(|(p, _)| {
                *p == Playback::Once
                    || (mode == super::super::Library::Repeat && !matches!(p, Playback::Repeat(_)))
            });
        }
        let current = match item.playback {
            Playback::Repeat(_) => Playback::Repeat(2),
            other => other,
        };
        settings = settings
            .child(labeled(
                t!("binding_editor.name"),
                text_field(
                    format!("macro-name-{}", item.id),
                    &item.name,
                    t!("binding_editor.name"),
                    self,
                    cx,
                    |view, name, cx| {
                        view.update_macro(cx, |m| m.name = name.chars().take(60).collect())
                    },
                ),
            ))
            .when(playback.len() > 1, |v| {
                v.child(tiles(
                    "macro-play",
                    current,
                    &playback,
                    cx,
                    move |view, play, cx| {
                        if play != current {
                            view.update_macro(cx, |m| m.playback = play);
                        }
                    },
                ))
            });
        if let Playback::Repeat(n) = item.playback {
            settings = settings.child(stepper(
                "macro-repeat",
                t!("binding_editor.count"),
                n as i32,
                (1, 100),
                cx,
                |view, value, cx| {
                    view.update_macro(cx, |m| m.playback = Playback::Repeat(value as u16))
                },
            ));
        }
        if on_wheel {
            settings = settings.child(hint(t!("binding_editor.wheel_note")));
        }
        if !item.steps.is_empty() && !item.valid() {
            settings = settings.child(warning(t!("profiles.invalid_step")));
        }
        column()
            .gap_3()
            .child(settings)
            .child(self.sequence(item, cx))
    }

    fn sequence(&self, item: &Macro, cx: &mut Cx) -> gpui::Div {
        let steps = &item.steps;
        let count = steps.len();
        let chips: Vec<_> = steps
            .iter()
            .enumerate()
            .map(|(i, &step)| {
                tile(
                    format!("macro-step-{i}"),
                    format!("{} · {}", i + 1, label(step)),
                    self.selected == Some(i),
                    cx,
                    move |view, _| view.selected = Some(i),
                )
            })
            .collect();
        let preview = button_with(
            "macro-preview",
            Icon::Play,
            t!("binding_editor.test"),
            count > 0,
            cx,
            |view, _| view.preview = !view.preview,
        );
        let mut sequence = card_with(t!("binding_editor.steps", count, MAX_STEPS), preview)
            .child(self.record_control(count, cx))
            .child(hint(t!("binding_editor.tip")))
            .child(row().gap_2().flex_wrap().children(chips));
        if self.preview && count > 0 {
            let (time, events) = timeline(steps);
            sequence = sequence
                .child(hint(t!("binding_editor.simulation", time)))
                .child(
                    row()
                        .flex_wrap()
                        .gap_3()
                        .children(events.into_iter().map(hint)),
                );
        }
        if self.recording.is_none() {
            sequence = sequence.child(divider()).child(self.step_editor(steps, cx));
        }
        sequence
    }

    fn set_step(&mut self, step: Step, cx: &mut Cx) {
        if let Some(index) = self.selected {
            self.update_macro(cx, |m| m.steps[index] = step);
        } else {
            self.pending = step;
        }
    }

    fn step_editor(&self, steps: &[Step], cx: &mut Cx) -> gpui::Div {
        let index = self.selected.filter(|&i| i < steps.len());
        let step = index.map_or(self.pending, |i| steps[i]);
        let space = steps.len() < MAX_STEPS;
        let mut bar = row().gap_2().flex_wrap();
        if let Some(i) = index {
            bar = bar.child(hint(t!("binding_editor.editing", i + 1)));
            for (id, icon, title, to) in [
                (
                    "macro-earlier",
                    Icon::Left,
                    t!("binding_editor.earlier"),
                    i.checked_sub(1),
                ),
                (
                    "macro-later",
                    Icon::Right,
                    t!("binding_editor.later"),
                    (i + 1 < steps.len()).then_some(i + 1),
                ),
            ] {
                bar = bar.child(icon_button(
                    id,
                    icon,
                    title,
                    to.is_some(),
                    cx,
                    move |view, cx| {
                        if let Some(to) = to {
                            view.selected = Some(to);
                            view.update_macro(cx, |m| m.steps.swap(i, to));
                        }
                    },
                ));
            }
            bar = bar
                .child(icon_button(
                    "macro-copy",
                    Icon::Copy,
                    t!("binding_editor.copy"),
                    space,
                    cx,
                    move |view, cx| {
                        view.selected = Some(i + 1);
                        view.update_macro(cx, |m| m.steps.insert(i + 1, step));
                    },
                ))
                .child(icon_button(
                    "macro-cut",
                    Icon::Trash,
                    t!("binding_editor.remove"),
                    true,
                    cx,
                    move |view, cx| {
                        view.selected = None;
                        view.update_macro(cx, |m| {
                            m.steps.remove(i);
                        });
                    },
                ))
                .child(button_with(
                    "macro-new-step",
                    Icon::Plus,
                    t!("binding_editor.new_step"),
                    space,
                    cx,
                    |view, _| view.selected = None,
                ));
        } else {
            bar = bar.child(hint(t!("binding_editor.new_step")));
        }
        let key = match step {
            Step::Tap(key) | Step::Down(key) | Step::Up(key) => key,
            Step::Delay(_) => 0x41,
        };
        let held = if keys::wheel(key) { 0x41 } else { key };
        let kinds = [
            (Step::Tap(key), t!("binding_editor.tap")),
            (Step::Down(held), t!("binding_editor.down")),
            (Step::Up(held), t!("binding_editor.up")),
            (
                if matches!(step, Step::Delay(_)) {
                    step
                } else {
                    Step::Delay(100)
                },
                t!("binding_editor.delay"),
            ),
        ];
        let mut fields = column().gap_2().child(bar).child(tiles(
            "macro-type",
            step,
            &kinds,
            cx,
            |view, step, cx| view.set_step(step, cx),
        ));
        if let Step::Delay(ms) = step {
            let mut presets = row().flex_wrap().gap_2();
            for value in [20, 50, 100, 250, 500, 1000, 5000] {
                presets = presets.child(tile(
                    format!("macro-ms-{value}"),
                    format!("{value} ms"),
                    ms == value,
                    cx,
                    move |view, cx| view.set_step(Step::Delay(value), cx),
                ));
            }
            fields = fields.child(presets).child(labeled(
                "ms",
                text_field(
                    "macro-delay",
                    &ms.to_string(),
                    "1 – 60000",
                    self,
                    cx,
                    |view, value, cx| {
                        if let Ok(n) = value.trim().parse::<u32>() {
                            view.set_step(Step::Delay(n.clamp(1, 60000)), cx);
                        }
                    },
                ),
            ));
        } else {
            fields = fields.child(keys::picker(
                "macro-key",
                key,
                |k| valid_output(k) && (!keys::wheel(k) || matches!(step, Step::Tap(_))),
                self,
                cx,
                move |view, key, cx| {
                    view.set_step(
                        match step {
                            Step::Down(_) => Step::Down(key),
                            Step::Up(_) => Step::Up(key),
                            _ => Step::Tap(key),
                        },
                        cx,
                    )
                },
            ));
        }
        if index.is_none() {
            fields = fields.child(button_with(
                "macro-add",
                Icon::Plus,
                t!("binding_editor.add"),
                space,
                cx,
                move |view, cx| view.update_macro(cx, |m| m.steps.push(step)),
            ));
        }
        fields
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn deletion_only_removes_references_to_the_deleted_macro() {
        let mut profile = Profile::default();
        for id in [5, 9] {
            profile.macros.push(Macro {
                id,
                name: id.to_string(),
                playback: Playback::Once,
                steps: vec![Step::Tap(0x41)],
            });
        }
        assign(&mut profile, 5, false, Some(Action::Macro(5)));
        assign(&mut profile, 5, true, Some(Action::Macro(5)));
        assign(&mut profile, 6, false, Some(Action::Macro(9)));
        remove(&mut profile, 0);
        assert_eq!(profile.bindings.len(), 1);
        assert_eq!(profile.bindings[0].action, Action::Macro(9));
        assert_eq!(profile.macros[0].id, 9);
    }

    #[test]
    fn preview_timestamps_include_only_explicit_delays() {
        let (time, lines) = timeline(&[
            Step::Tap(0x41),
            Step::Delay(200),
            Step::Tap(0x42),
            Step::Delay(100),
        ]);
        assert_eq!(time, 300);
        assert_eq!(lines.len(), 2);
        assert!(lines[0].starts_with("0 ms"));
        assert!(lines[1].starts_with("200 ms"));
    }
}
