use super::*;

impl LengthsEditor {
    pub(super) fn budget_bar(&self) -> Option<gpui::Div> {
        let max = self.budget()?;
        let total = self.total();
        let usage = total.map_or_else(|| "—".to_string(), |v| v.to_string());
        let remaining = match total {
            Some(n) if n > max => warning(t!("argb.reduce", n - max)),
            Some(n) => hint(t!("argb.remaining", max - n)).text_color(rgb(GOOD)),
            None => warning(t!("argb.invalid")),
        };
        let ratio = total.map_or(0., |n| n as f32 / max.max(1) as f32).min(1.);
        let over = total.is_some_and(|n| n > max);
        Some(
            column()
                .gap_2()
                .child(
                    row()
                        .justify_between()
                        .gap_2()
                        .flex_wrap()
                        .child(remaining)
                        .child(card_title(format!("{usage} / {max} LED"))),
                )
                .child(
                    div()
                        .rounded_full()
                        .w_full()
                        .h(px(7.))
                        .bg(rgb(TRACK))
                        .child(
                            div()
                                .rounded_full()
                                .h_full()
                                .w(gpui::relative(ratio))
                                .bg(rgb(if over { WARNING } else { ACCENT })),
                        ),
                ),
        )
    }
}

impl Settings {
    pub(super) fn count_control(
        &self,
        key: &str,
        port: &Port,
        cx: &mut Context<Self>,
    ) -> gpui::Div {
        let field = self.channels.lengths.get(key).and_then(|editor| {
            editor
                .fields
                .iter()
                .enumerate()
                .find(|(_, f)| f.id == port.id)
                .map(|(i, f)| (f, editor.conflict.as_ref().and_then(|values| values.get(i))))
        });
        let Some((f, current)) = field else {
            return hint(format!("{} LED", port.count));
        };
        if f.min == f.max {
            return hint(t!("argb.size", f.saved)).text_color(rgb(GOOD));
        }
        let locked = self.channels.stage(key).blocked() || current.is_some();
        let base = format!("channel-count/{key}/{}", port.id);
        let (key, id) = (key.to_owned(), port.id.clone());
        let change = move |v: &mut Settings, value: String| {
            if !v.channels.stage(&key).blocked()
                && let Some(editor) = v.channels.lengths.get_mut(&key)
                && editor.conflict.is_none()
                && let Some(field) = editor.fields.iter_mut().find(|f| f.id == id)
            {
                field.draft = value;
                v.channels.stage.remove(&key);
            }
        };
        let input = change.clone();
        let value = if locked {
            row()
                .justify_center()
                .rounded_md()
                .h(px(34.))
                .bg(rgb(BACKGROUND))
                .child(f.draft.clone())
                .into_any_element()
        } else {
            text_field(
                base.clone(),
                &f.draft,
                "LED",
                self,
                cx,
                move |v, text, _| input(v, text),
            )
        };
        let adjust = |up: bool, cx: &mut Context<Self>| {
            let change = change.clone();
            let next = f.adjacent(up);
            icon_button(
                format!("{base}-{up}"),
                if up { Icon::Plus } else { Icon::Minus },
                if up {
                    t!("argb.add", f.step)
                } else {
                    t!("argb.subtract", f.step)
                },
                !locked && next.is_some(),
                cx,
                move |v, _| {
                    if let Some(n) = next {
                        v.field = None;
                        change(v, n.to_string());
                    }
                },
            )
        };
        let buttons = row()
            .gap_1()
            .flex_none()
            .child(adjust(false, cx))
            .child(div().w(px(65.)).child(value))
            .child(adjust(true, cx))
            .child(hint("LED"));
        let slider = div().min_w(px(95.)).flex_1();
        let slider = if let Some(n) = f.value()
            && !locked
            && f.intervals() > 0
        {
            let fraction = ((n - f.min) / f.step) as f32 / f.intervals() as f32;
            let f = f.clone();
            slider.child(track_step(
                format!("{base}-track"),
                fraction,
                1. / f.intervals() as f32,
                ACCENT,
                self,
                cx,
                move |v, at, _| {
                    v.field = None;
                    change(v, f.at(at).to_string());
                },
            ))
        } else {
            slider.child(div().rounded_full().h(px(4.)).bg(rgb(TRACK)))
        };
        column()
            .gap_1()
            .flex_grow(1.)
            .min_w(px(290.))
            .child(
                row()
                    .gap_3()
                    .child(slider)
                    .child(buttons)
                    .when(locked, |r| r.opacity(0.65)),
            )
            .child(match current {
                Some(n) => warning(t!("argb.compare", f.saved, n, &f.draft)),
                None if f.value().is_none() => warning(t!("argb.enter", f.range())),
                None => hint(f.range()),
            })
    }

    pub(super) fn argb_save(&self, key: &str, cx: &mut Context<Self>) -> Option<gpui::Div> {
        let data = &self.channels;
        let draft = data.tuning.get(key)?;
        let stage = data.stage(key);
        let editor = data.lengths.get(key);
        let conflict = draft.conflict
            || editor.is_some_and(|e| e.conflict.is_some())
            || matches!(stage, Stage::Conflict);
        let valid = data.valid_argb(key);
        let changed = data.dirty(key);
        let enabled = !stage.blocked() && valid && changed;
        let hardware =
            editor.is_some_and(|e| matches!(e.target, Target::Digital(..)) && e.changed());
        let text = if hardware {
            t!("device.argb.apply")
        } else {
            t!("argb.save")
        };
        let k = key.to_owned();
        let save = if enabled {
            primary(
                format!("channels-save-{key}"),
                Icon::Save,
                text,
                cx,
                move |v, cx| v.save_counts(&k, cx),
            )
        } else {
            button_with(
                format!("channels-save-{key}"),
                Icon::Save,
                text,
                false,
                cx,
                |_, _| {},
            )
        };
        let k = key.to_owned();
        let mut actions = row().gap_2().flex_wrap().child(save).child(button(
            format!("channels-undo-{key}"),
            if conflict {
                t!("argb.discard")
            } else {
                t!("device.undo")
            },
            (changed || conflict) && !stage.busy() && !matches!(stage, Stage::Refresh(..)),
            cx,
            move |v, cx| v.discard_ports(&k, cx),
        ));
        if editor.is_some_and(|e| {
            e.fields.iter().any(|f| f.min == 0 && f.max > 0)
                && e.fields.iter().all(|f| f.min == 0 || f.min == f.max)
        }) {
            let k = key.to_owned();
            actions = actions.child(button(
                format!("channels-zero-{key}"),
                t!("razer.strip.reset"),
                !stage.blocked() && !conflict,
                cx,
                move |v, _| {
                    if !v.channels.stage(&k).blocked() {
                        v.field = None;
                        v.channels.clear_lengths(&k);
                    }
                },
            ));
        }
        let mut footer = column().gap_2();
        let notice = match stage {
            Stage::Sending => Some(hint(t!("device.busy"))),
            Stage::Saving => Some(hint(t!("argb.saving"))),
            Stage::Local => Some(hint(t!("argb.saved")).text_color(rgb(GOOD))),
            Stage::Strip => Some(hint(t!("razer.strip.saved")).text_color(rgb(GOOD))),
            Stage::Confirmed => Some(hint(t!("argb.confirmed")).text_color(rgb(GOOD))),
            Stage::Refresh(check) if !check.timed_out => Some(hint(t!("device.refreshing"))),
            Stage::Refresh(_) => {
                let key = key.to_owned();
                actions = actions.child(button_with(
                    format!("channels-retry-{key}"),
                    Icon::Refresh,
                    t!("device.reload"),
                    true,
                    cx,
                    move |view, cx| view.verify_ports(key.clone(), cx),
                ));
                Some(warning(t!("device.argb.failed")))
            }
            Stage::Failed => Some(warning(t!("hub.save_error"))),
            Stage::Partial => Some(warning(t!("argb.partial"))),
            Stage::Conflict | Stage::Idle => None,
        };
        footer = footer.children(notice);
        if conflict {
            footer = footer.child(warning(t!("argb.conflict")));
        } else if !valid {
            footer = footer.child(warning(t!("argb.invalid")));
        } else if changed && !stage.blocked() {
            footer = footer.child(hint(t!("argb.draft")).text_color(rgb(ACCENT)));
        }
        Some(footer.child(actions))
    }
}
