//! Device-specific switches. A saved override follows the connector name
//! across changes in strip length, independently of its alias or color order.
use super::*;
use crate::rgb_outputs;
use ngine_core::lights::{aliases, outputs};
use std::collections::BTreeMap;

const PAGE: usize = 16;

#[derive(Default)]
pub(super) struct Panel {
    entries: BTreeMap<String, rgb_outputs::Entry>,
    names: BTreeMap<String, aliases::Names>,
    pages: BTreeMap<String, usize>,
    saving: bool,
}

impl Settings {
    pub(super) fn read_outputs(&mut self, cx: &mut Context<Self>) {
        self.outputs.entries = rgb_outputs::available(self.entries, cx);
        self.outputs.names = self
            .outputs
            .entries
            .keys()
            .filter_map(|key| aliases::load(key).ok().map(|names| (key.clone(), names)))
            .collect();
        cx.notify();
    }

    fn set_output(
        &mut self,
        device: String,
        update: Option<(String, bool)>,
        cx: &mut Context<Self>,
    ) {
        if self.outputs.saving {
            return;
        }
        self.outputs.saving = true;
        self.notice = None;
        cx.spawn(async move |this, cx| {
            let result = cx
                .background_spawn(async move {
                    outputs::save(
                        &device,
                        update.as_ref().map(|(id, value)| (id.as_str(), *value)),
                    )
                })
                .await;
            let _ = this.update(cx, |view, cx| {
                view.outputs.saving = false;
                if view.tab == Tab::Outputs && result.is_err() {
                    view.notice = Some(t!("lights.outputs_error"));
                }
                cx.notify();
            });
        })
        .detach();
    }

    pub(super) fn output_panel(&self, cx: &mut Context<Self>) -> gpui::Div {
        let data = outputs::current();
        let mut page = panel_page()
            .child(heading(t!("lights.outputs"), t!("lights.outputs_info")))
            .when_some(self.notice, |page, msg| page.child(warning(msg)));
        let enabled = !self.outputs.saving;
        for (i, (key, entry)) in self.outputs.entries.iter().enumerate() {
            let reset_key = key.clone();
            let reset = button(
                format!("rgb-default-{i}"),
                t!("lights.outputs_default"),
                enabled,
                cx,
                move |view, cx| view.set_output(reset_key.clone(), None, cx),
            );
            let ordinal = self
                .outputs
                .entries
                .values()
                .take(i)
                .filter(|e| e.name == entry.name)
                .count()
                + 1;
            let repeated = self
                .outputs
                .entries
                .values()
                .filter(|e| e.name == entry.name)
                .nth(1)
                .is_some();
            let title = if repeated {
                format!("{} #{ordinal}", entry.name)
            } else {
                entry.name.clone()
            };
            let mut group = card_with(title, reset);
            if entry.map.fusion {
                group = group.child(hint(if entry.map.logo.is_some() {
                    t!("lights.outputs_logo")
                } else {
                    t!("lights.outputs_fusion")
                }));
            }
            let ports: Vec<_> = entry.map.ports.iter().filter(|p| p.count > 0).collect();
            let pages = ports.len().div_ceil(PAGE).max(1);
            let current = self
                .outputs
                .pages
                .get(key)
                .copied()
                .unwrap_or_default()
                .min(pages - 1);
            if pages > 1 {
                let prev = key.clone();
                let next = key.clone();
                group = group.child(
                    row()
                        .gap_2()
                        .child(button(
                            format!("ports-prev-{i}"),
                            "−",
                            current > 0,
                            cx,
                            move |view, _| {
                                view.outputs
                                    .pages
                                    .insert(prev.clone(), current.saturating_sub(1));
                            },
                        ))
                        .child(hint(format!("{} / {}", current + 1, pages)))
                        .child(button(
                            format!("ports-next-{i}"),
                            "+",
                            current + 1 < pages,
                            cx,
                            move |view, _| {
                                view.outputs.pages.insert(next.clone(), current + 1);
                            },
                        )),
                );
            }
            for (j, p) in ports
                .into_iter()
                .enumerate()
                .skip(current * PAGE)
                .take(PAGE)
            {
                let on = entry.map.enabled(&data, key, p);
                let name = p.title(entry.map.logo == Some(p.start));
                let alias = self
                    .outputs
                    .names
                    .get(key)
                    .and_then(|names| names.get(&p.alias_id()));
                let label = alias.cloned().unwrap_or_else(|| name.clone());
                let note =
                    if entry.map.fusion && (alias.is_some() || entry.map.logo == Some(p.start)) {
                        t!("lights.channel_number", p.start + 1)
                    } else if alias.is_some() {
                        name
                    } else if p.count > 1 {
                        format!("{} LED", p.count)
                    } else {
                        String::new()
                    };
                let (device, output) = (key.clone(), p.id.clone());
                group = group.child(switch_enabled(
                    format!("port-{i}-{j}"),
                    label,
                    note,
                    on,
                    enabled,
                    cx,
                    move |view, cx| {
                        view.set_output(device.clone(), Some((output.clone(), !on)), cx)
                    },
                ));
            }
            page = page.child(group);
        }
        page.child(hint(t!("lights.outputs_hint")))
    }
}
