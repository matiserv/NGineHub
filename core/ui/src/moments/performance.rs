//! Live recorder diagnostics stay available after switching back to the Hub.
use super::*;
use ngine_core::{i18n::decimal, moments::Performance};

fn metrics(items: [(&'static str, String, u32); 4]) -> Div {
    row()
        .gap_3()
        .flex_wrap()
        .children(items.map(|(label, value, color)| {
            column()
                .flex_1()
                .min_w(px(126.))
                .gap_1()
                .child(hint(label))
                .child(
                    card_title(value)
                        .font_family(DISPLAY)
                        .text_color(rgb(color)),
                )
        }))
}

fn status(reading: &Performance, live: bool) -> Div {
    if reading.overloaded && live {
        badge(t!("moments.perf_overload"), WARNING)
    } else if reading.fps_tenths.is_none() {
        badge(t!("moments.perf_short"), TEXT_DIM)
    } else {
        badge(
            t!("moments.perf_events", reading.overload_events),
            if reading.overload_events > 0 {
                WARNING
            } else {
                GOOD
            },
        )
    }
}

impl Clips {
    pub(super) fn performance(&self, cx: &mut Context<Self>) -> Option<Div> {
        let (game, p) = self.state.performance.as_ref()?;
        let live = matches!(self.state.status, Status::Buffering | Status::Saving);
        let heading = if live {
            t!("moments.perf_live")
        } else {
            t!("moments.perf_last")
        };
        let mut panel = panel_box().gap_3().child(
            row()
                .gap_2()
                .flex_wrap()
                .child(card_title(heading))
                .child(hint(game.name()).min_w_0().truncate())
                .child(div().flex_1())
                .child(hint(format!(
                    "{} · {}",
                    games::quality(game.high),
                    library::clock(p.elapsed_ms)
                )))
                .child(status(p, live)),
        );
        let fps = p
            .fps_tenths
            .map_or_else(|| "—".into(), |v| decimal(v as f32 / 10., 1));
        let rate = p.bitrate_kbps.map_or_else(
            || "—".into(),
            |v| format!("{} Mb/s", decimal(v as f32 / 1000., 2)),
        );
        let delay = p
            .latency_ms
            .map_or_else(|| "—".into(), |v| format!("{v} ms"));
        let memory = format!("{} MiB", decimal(p.buffer_bytes as f32 / 1_048_576., 1));
        panel = panel
            .child(divider())
            .child(metrics([
                (
                    t!("moments.perf_rate"),
                    format!("{fps} / {}", p.target_fps),
                    if p.overloaded { WARNING } else { CHAT },
                ),
                (t!("moments.perf_encoded"), p.encoded.to_string(), TEXT),
                (
                    t!("moments.perf_missed"),
                    p.dropped.to_string(),
                    if p.dropped == 0 { TEXT } else { WARNING },
                ),
                (t!("moments.perf_repeat"), p.repeated.to_string(), TEXT),
            ]))
            .child(metrics([
                (t!("moments.perf_delay"), delay, TEXT),
                (t!("moments.perf_pending"), p.pending.to_string(), TEXT),
                (t!("moments.perf_bitrate"), rate, TEXT),
                (t!("moments.perf_buffer"), memory, TEXT),
            ]))
            .child(hint(t!("moments.perf_help")));
        if p.overload_events > 0 {
            if game.high {
                let path = game.path.clone();
                let class = game.class.clone();
                panel = panel.child(
                    row()
                        .gap_3()
                        .child(warning(t!("moments.perf_lower")).min_w_0().flex_1())
                        .child(button_with(
                            "moments-suggest-lower",
                            Icon::Gear,
                            t!("moments.perf_try"),
                            true,
                            cx,
                            move |v, cx| {
                                // Only open a draft. The user must confirm the new profile.
                                if let Some(game) = v.state.config.games.iter().find(|g| {
                                    g.path == path && g.class == class && g.high && g.enabled
                                }) {
                                    let mut draft = game.clone();
                                    draft.high = false;
                                    v.edit(draft, String::new(), cx);
                                }
                            },
                        )),
                );
            } else {
                panel = panel.child(warning(t!("moments.perf_reduce")));
            }
        }
        Some(panel)
    }
}
