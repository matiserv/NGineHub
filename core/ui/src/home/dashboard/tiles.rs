use super::*;
use gpui::{PathBuilder, canvas, linear_color_stop, linear_gradient, point, relative};

fn title(icon_id: Icon, text: &'static str) -> gpui::Div {
    row()
        .gap_2()
        .child(icon(icon_id, 18., TEXT_DIM))
        .child(card_title(text).min_w_0().truncate())
}

impl Home {
    pub(super) fn devices_widget(
        &self,
        slot: usize,
        items: &[DeviceItem],
        loading: bool,
        area: f32,
        cx: &mut Context<Self>,
    ) -> gpui::Div {
        let mut group = column().gap_3().child(
            row()
                .gap_2()
                .child(card_title(t!("hub.devices.title")))
                .child(hint(items.len().to_string())),
        );
        if items.is_empty() {
            let text = if loading {
                t!("hub.rgb.read")
            } else {
                t!("hub.devices.empty")
            };
            return group.child(
                panel_box()
                    .items_center()
                    .py_8()
                    .gap_3()
                    .child(icon(Icon::Grid, 32., TEXT_DIM))
                    .child(hint(text))
                    .when(!loading, |v| {
                        v.child(button_with(
                            "integrations",
                            Icon::Plus,
                            t!("hub.more.title"),
                            true,
                            cx,
                            |home, _| home.nav.integrations(),
                        ))
                    }),
            );
        }
        let count = (((area + 16.) / 356.).floor() as usize).clamp(1, 3);
        let generation = cx.global::<Inventory>().generation;
        for (row_index, row_items) in items.chunks(count).enumerate() {
            let expanded = self.expanded.is_some_and(|(scan, parent, index)| {
                scan == generation && parent == slot && index / count == row_index
            });
            let mut line = div().flex().gap_4().when(expanded, |v| v.items_start());
            for (i, item) in row_items.iter().enumerate() {
                line = line.child(self.item(slot, row_index * count + i, item, cx));
            }
            for _ in row_items.len()..count {
                line = line.child(div().flex_1());
            }
            group = group.child(line);
        }
        group
    }

    pub(super) fn lighting_widget(&self, width: f32, cx: &mut Context<Self>) -> gpui::Div {
        let mut card = panel_box().flex_1().gap_2().p_4().child(
            row()
                .justify_between()
                .gap_2()
                .child(title(Icon::Lamp, t!("studio.title")))
                .child(icon_button(
                    "dashboard-studio",
                    Icon::Right,
                    t!("studio.title"),
                    true,
                    cx,
                    |home, _| home.nav.shared_rgb(),
                )),
        );
        let Some(frame) = &self.dashboard.preview else {
            return card.child(hint(t!("charge.missing")));
        };
        let profile = frame.profile;
        let scale = ((width - 72.) / ngine_core::layout::WIDTH).clamp(1.5, 3.8);
        let board = row()
            .spatial_id("dashboard-layout", cx)
            .justify_center()
            .rounded_lg()
            .py_1()
            .bg(linear_gradient(
                110.,
                linear_color_stop(faded(hex(profile.color), 0.17), 0.),
                linear_color_stop(faded(hex(profile.accent), 0.17), 1.),
            ))
            .cursor_pointer()
            .hover(|style| style.bg(rgb(RAISED)))
            .tooltip(|_, cx| tooltip(t!("layout.title").into(), cx))
            .on_click(cx.listener(|home, _, _, _| home.nav.edit_layout()))
            .child(crate::studio::sync_preview(frame, scale));
        let state = if profile.enabled {
            t!("hub.dashboard.rgb_on")
        } else {
            t!("hub.dashboard.rgb_off")
        };
        card = card.child(board).child(
            row()
                .flex_wrap()
                .justify_between()
                .gap_2()
                .child(hint(state).text_color(rgb(if profile.enabled { GOOD } else { TEXT_DIM })))
                .child(hint(t!(
                    "hub.dashboard.brightness",
                    (profile.brightness * 100.).round() as u8
                ))),
        );
        card
    }

    pub(super) fn batteries_widget(
        &self,
        readings: &[crate::status::Shown],
        cx: &mut Context<Self>,
    ) -> gpui::Div {
        let mut card = panel_box().flex_1().gap_2().p_4().child(
            row()
                .justify_between()
                .gap_2()
                .child(title(Icon::Battery, t!("hub.dashboard.batteries")))
                .child(icon_button(
                    "dashboard-battery-settings",
                    Icon::Gear,
                    t!("hub.dashboard.batteries"),
                    true,
                    cx,
                    |home, _| home.nav.show_section(crate::host::SETTINGS, "Baterie"),
                )),
        );
        if readings.is_empty() {
            return card.child(
                column()
                    .flex_1()
                    .min_h(px(72.))
                    .gap_2()
                    .items_center()
                    .justify_center()
                    .child(icon(Icon::Battery, 26., TEXT_DIM))
                    .child(hint(t!("hub.dashboard.no_battery"))),
            );
        }
        if let [reading] = readings {
            let target = crate::status::report(&reading.key, cx);
            let tip = reading.text();
            return card.child(
                column()
                    .enabled_id("dashboard-single-battery", target.is_some(), cx)
                    .flex_1()
                    .min_h(px(120.))
                    .rounded_lg()
                    .gap_3()
                    .items_center()
                    .justify_center()
                    .when_some(target, |v, report| {
                        v.cursor_pointer()
                            .hover(|s| s.bg(rgb(RAISED)))
                            .on_click(cx.listener(move |home, _, _, _| home.nav.manage(&report)))
                    })
                    .tooltip(move |_, cx| tooltip(tip.clone().into(), cx))
                    .children(large_battery(reading.battery))
                    .child(
                        row()
                            .max_w_full()
                            .gap_2()
                            .child(icon(reading.kind.icon(), 18., TEXT_DIM))
                            .child(div().min_w_0().truncate().child(reading.name.clone())),
                    ),
            );
        }
        for (index, reading) in readings.iter().enumerate() {
            let target = crate::status::report(&reading.key, cx);
            let tip = reading.text();
            card = card.child(
                row()
                    .enabled_id(("dashboard-charge", index), target.is_some(), cx)
                    .min_w_0()
                    .h(px(36.))
                    .gap_2()
                    .px_1()
                    .rounded_md()
                    .when_some(target, |v, report| {
                        v.cursor_pointer()
                            .hover(|s| s.bg(rgb(RAISED)))
                            .on_click(cx.listener(move |home, _, _, _| home.nav.manage(&report)))
                    })
                    .tooltip(move |_, cx| tooltip(tip.clone().into(), cx))
                    .child(icon(reading.kind.icon(), 17., TEXT_DIM))
                    .child(
                        div()
                            .min_w_0()
                            .flex_1()
                            .truncate()
                            .child(reading.name.clone()),
                    )
                    .children(battery_indicator(Some(reading.battery))),
            );
        }
        card
    }

    pub(super) fn actions_widget(&self, width: f32, cx: &mut Context<Self>) -> gpui::Div {
        let card = panel_box()
            .flex_1()
            .gap_2()
            .p_4()
            .child(title(Icon::Bolt, t!("hub.dashboard.actions")).h(px(30.)));
        type Action = (Icon, &'static str, fn(&Navigation));
        let actions: [Action; 4] = [
            (Icon::Screen, t!("screenui.title"), Navigation::screens),
            (Icon::Gamepad, t!("game_profiles.title"), |nav| {
                nav.show(crate::game_profiles::PAGE)
            }),
            (Icon::Record, t!("binding_editor.macros"), |nav| {
                nav.show(crate::macro_page::PAGE)
            }),
            (Icon::Plus, t!("hub.more.title"), Navigation::integrations),
        ];
        let columns = if width >= 960. {
            4
        } else if width >= 530. {
            2
        } else {
            1
        };
        let mut links = div().grid().grid_cols(columns).gap_2();
        for (i, (symbol, label, action)) in actions.into_iter().enumerate() {
            links = links.child(
                row()
                    .spatial_id(("dashboard-action", i), cx)
                    .rounded_md()
                    .h(px(32.))
                    .gap_2()
                    .px_2()
                    .cursor_pointer()
                    .hover(|s| s.bg(rgb(RAISED)))
                    .on_click(cx.listener(move |home, _, _, _| action(&home.nav)))
                    .child(icon(symbol, 17., TEXT_DIM))
                    .child(div().min_w_0().flex_1().truncate().child(label))
                    .child(icon(Icon::Right, 15., TEXT_DIM)),
            );
        }
        card.child(links)
    }

    pub(super) fn metric_widget(&self, metric: Metric) -> gpui::Div {
        let reading = self.dashboard.readings.reading(metric);
        let progress = reading
            .as_ref()
            .and_then(|r| r.fraction)
            .filter(|v| v.is_finite());
        let trace = reading
            .as_ref()
            .and_then(|_| self.dashboard.history.get(&metric))
            .filter(|history| history.values().len() >= 2);
        let value = reading.map(|r| r.text).unwrap_or_else(|| "—".into());
        panel_box()
            .flex_1()
            .gap_3()
            .p_4()
            .child(title(Icon::Graph, metric.label()))
            .child(
                row()
                    .gap_5()
                    .child(
                        div()
                            .font_family(DISPLAY)
                            .font_weight(FontWeight::SEMIBOLD)
                            .text_size(px(32.))
                            .child(value),
                    )
                    .when_some(trace, |row, history| row.child(sparkline(history, metric))),
            )
            .when_some(progress, |v, fraction| {
                v.child(
                    div()
                        .rounded_full()
                        .h(px(5.))
                        .w_full()
                        .bg(rgb(TRACK))
                        .child(
                            div()
                                .rounded_full()
                                .h_full()
                                .w(relative(fraction.clamp(0., 1.)))
                                .bg(rgb(ACCENT)),
                        ),
                )
            })
    }
}

/// A relative trace for temperatures and FPS. Only percentages use a
/// fixed 0–100 scale, shared with the level indicator below.
fn heights(history: &History, metric: Metric) -> Vec<f32> {
    let values = history.values();
    let (low, range) = history.scale(metric);
    values
        .iter()
        .map(|value| ((value - low) / range).clamp(0., 1.) as f32)
        .collect()
}

fn sparkline(history: &History, metric: Metric) -> impl IntoElement {
    let points = heights(history, metric);
    canvas(
        |_, _, _| (),
        move |bounds, _, window, _| {
            let width = bounds.size.width;
            let height = bounds.size.height;
            if points.len() < 2 || width < px(8.) || height < px(8.) {
                return;
            }
            let mut line = PathBuilder::stroke(px(2.));
            let mut area = PathBuilder::fill();
            let bottom = bounds.origin.y + height;
            area.move_to(point(bounds.origin.x, bottom));
            for (i, value) in points.iter().enumerate() {
                let x = width * (i as f32 / (points.len() - 1) as f32);
                let pos = point(
                    bounds.origin.x + x,
                    bottom - px(2.) - (height - px(4.)) * *value,
                );
                area.line_to(pos);
                if i == 0 {
                    line.move_to(pos);
                } else {
                    line.line_to(pos);
                }
            }
            area.line_to(point(bounds.origin.x + width, bottom));
            area.close();
            if let Ok(path) = area.build() {
                window.paint_path(path, faded(ACCENT, 0.12));
            }
            if let Ok(path) = line.build() {
                window.paint_path(path, rgb(ACCENT));
            }
        },
    )
    .flex_1()
    .h(px(38.))
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn sparklines_use_real_samples_and_keep_temperature_variations_visible() {
        let start = std::time::Instant::now();
        let mut cpu = History::default();
        let mut temp = History::default();
        for (i, (load, celsius)) in [(0., 70.), (50., 70.), (100., 72.)].into_iter().enumerate() {
            let data = Snapshot {
                sampled: Some(start + std::time::Duration::from_secs(i as u64)),
                cpu: Some(load),
                gpu_temp: Some(celsius),
                ..Default::default()
            };
            cpu.observe(&data, Metric::CpuLoad);
            temp.observe(&data, Metric::GpuTemp);
        }
        assert_eq!(heights(&cpu, Metric::CpuLoad), vec![0., 0.5, 1.]);
        assert_eq!(heights(&temp, Metric::GpuTemp), vec![0.4, 0.4, 0.6]);
        temp.observe(&Snapshot::default(), Metric::GpuTemp);
        assert!(heights(&temp, Metric::GpuTemp).is_empty());
    }
}
