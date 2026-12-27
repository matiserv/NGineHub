//! The Windows panel owns no microphone stream. Its short-lived worker
//! reads peak levels and keeps all COM objects off the GPUI thread.
use super::*;
use ngine_core::{
    adapters::container_id,
    audio::endpoints::{self, Change, Level, Target},
};
use std::time::Duration;

#[derive(Default)]
pub(super) struct Panel {
    rows: Vec<(String, Level)>,
    pending: Option<(Target, Change)>,
    error: bool,
    polling: bool,
}

fn unique<T: PartialEq>(physical: &[(T, String)], container: &T) -> Option<String> {
    let mut matched = physical.iter().filter(|(id, _)| id == container);
    let name = &matched.next()?.1;
    matched.next().is_none().then(|| name.clone())
}

impl Sound {
    pub(super) fn poll(&mut self, cx: &mut Context<Self>) {
        if self.windows.polling {
            return;
        }
        self.windows.polling = true;
        cx.spawn(async move |view, cx| {
            let mut generation = None;
            let mut physical = vec![];
            loop {
                let Ok(Some((change, inventory))) = view.update(cx, |v, cx| {
                    if v.tab != Tab::Windows {
                        v.windows.polling = false;
                        v.windows.pending = None;
                        return None;
                    }
                    let inventory = cx
                        .try_global::<Inventory>()
                        .filter(|i| generation != Some(i.generation))
                        .cloned();
                    Some((v.windows.pending.take(), inventory))
                }) else {
                    break;
                };
                if let Some(inventory) = inventory {
                    generation = Some(inventory.generation);
                    physical = cx
                        .background_spawn(async move {
                            inventory
                                .reports
                                .iter()
                                .filter(|r| {
                                    matches!(
                                        r.device.kind,
                                        DeviceKind::Speakers
                                            | DeviceKind::Headset
                                            | DeviceKind::Microphone
                                    )
                                })
                                .filter_map(|r| {
                                    Some((
                                        container_id(r.device.instance.as_deref()?)?,
                                        r.device.name.clone(),
                                    ))
                                })
                                .collect::<Vec<_>>()
                        })
                        .await;
                }
                let levels = cx
                    .background_spawn(async move { endpoints::query(change) })
                    .await;
                if view
                    .update(cx, |v, cx| {
                        match levels {
                            Err(_) => {
                                v.windows.error = true;
                                v.windows.rows.clear();
                            }
                            Ok(rows) => {
                                v.windows.rows = rows
                                    .into_iter()
                                    .map(|level| {
                                        let title = level
                                            .endpoint
                                            .container
                                            .and_then(|id| unique(&physical, &id))
                                            .map_or_else(
                                                || level.name.clone(),
                                                |name| format!("{name} · {}", level.name),
                                            );
                                        (title, level)
                                    })
                                    .collect()
                            }
                        }
                        cx.notify();
                    })
                    .is_err()
                {
                    break;
                }
                cx.background_executor()
                    .timer(Duration::from_millis(300))
                    .await;
            }
        })
        .detach();
    }

    pub(super) fn endpoints(&self, cx: &mut Context<Self>) -> gpui::Div {
        let mut page = panel_page().child(heading(t!("ports.audio"), t!("ports.help")));
        if self.windows.error {
            page = page.child(warning(t!("ports.error")));
        }
        if self.windows.rows.is_empty() {
            page = page.child(hint(t!("ports.none")));
        }
        for (i, (name, level)) in self.windows.rows.iter().enumerate() {
            let action = |what: Change| {
                let target = level.endpoint.clone();
                move |v: &mut Self, _: &mut Context<Self>| {
                    v.windows.error = false;
                    v.windows.pending = Some((target.clone(), what));
                }
            };
            let enabled = self.windows.pending.is_none();
            let label = if level.endpoint.input {
                t!("ports.input")
            } else {
                t!("ports.output")
            };
            let scope = |bit| match level.hardware {
                Some(mask) if mask & bit != 0 => t!("ports.hardware"),
                Some(_) => "Windows",
                None => "—",
            };
            let mut panel = card(format!("{} · {} · {}", i + 1, label, name))
                .child(hint(t!("ports.support", scope(1u32), scope(2), scope(4))))
                .child(
                    row()
                        .gap_2()
                        .flex_wrap()
                        .child(button(
                            format!("less/{i}"),
                            "−5",
                            enabled && level.volume > 0.,
                            cx,
                            action(Change::Adjust(-5)),
                        ))
                        .child(format!("{:.0}%", level.volume * 100.))
                        .child(button(
                            format!("more/{i}"),
                            "+5",
                            enabled && level.volume < 1.,
                            cx,
                            action(Change::Adjust(5)),
                        ))
                        .child(button(
                            format!("mute/{i}"),
                            if level.muted {
                                t!("ports.unmute")
                            } else {
                                t!("ports.mute")
                            },
                            enabled,
                            cx,
                            action(Change::Mute(!level.muted)),
                        ))
                        .child(button(
                            format!("main/{i}"),
                            if level.default {
                                t!("ports.main_on")
                            } else {
                                t!("ports.main")
                            },
                            enabled && !level.default,
                            cx,
                            action(Change::Default),
                        ))
                        .child(button(
                            format!("chat/{i}"),
                            if level.chat {
                                t!("ports.chat_on")
                            } else {
                                t!("ports.chat")
                            },
                            enabled && !level.chat,
                            cx,
                            action(Change::Communications),
                        )),
                );
            if let Some(peak) = level.peak {
                panel = panel.child(meter(20. * peak.max(0.001).log10(), GOOD));
            }
            page = page.child(panel);
        }
        page
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn ambiguous_container_never_implies_a_model() {
        let ids = [(1, "A".into()), (2, "B".into()), (2, "C".into())];
        assert_eq!(unique(&ids, &1).as_deref(), Some("A"));
        assert_eq!(unique(&ids, &2), None);
        assert_eq!(unique(&ids, &3), None);
    }
}
