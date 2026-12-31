use super::*;
use gpui::{ObjectFit, img};
use ngine_core::i18n::decimal;
use std::collections::HashMap;

pub(super) const PAGE_SIZE: usize = 24;

/// Preserve the most recent game/session order even if saves finished out of order.
fn groups(clips: &[Clip], pinned: bool, limit: usize) -> Vec<Vec<&Clip>> {
    let mut positions = HashMap::new();
    let mut list: Vec<Vec<&Clip>> = Vec::new();
    for clip in clips
        .iter()
        .filter(|clip| !pinned || clip.pinned)
        .take(limit)
    {
        let i = *positions
            .entry((&clip.game, clip.session))
            .or_insert_with(|| {
                list.push(Vec::new());
                list.len() - 1
            });
        list[i].push(clip);
    }
    list
}

pub(super) fn clock(ms: u64) -> String {
    let sec = ms / 1000;
    format!("{:02}:{:02}", sec / 60, sec % 60)
}

pub(super) fn date(ms: u64) -> String {
    platform::local_time(ms).map_or_else(
        || "—".to_string(),
        |[y, m, d, h, min]| format!("{y:04}-{m:02}-{d:02} · {h:02}:{min:02}"),
    )
}

fn size(bytes: u64) -> String {
    let (unit, scale) = if bytes < (1 << 30) {
        ("MB", 1 << 20)
    } else {
        ("GB", 1 << 30)
    };
    format!("{} {unit}", decimal(bytes as f32 / scale as f32, 1))
}

pub(super) fn marker_label(marker: &ngine_core::moments::Marker) -> &str {
    if marker.kind == Kind::Other
        && let Some(topic) = marker.topic()
    {
        return topic;
    }
    action(marker.kind).0
}

pub(super) fn action(kind: Kind) -> (&'static str, u32) {
    match kind {
        Kind::Kill => (t!("hub.sync.game_kill"), ACCENT),
        Kind::Death => (t!("hub.sync.game_death"), DANGER),
        Kind::Assist => (t!("hub.sync.game_assist"), GOOD),
        Kind::Manual => (t!("moments.hotkey_mark"), CHAT),
        Kind::Other => (t!("moments.other_event"), ACCENT),
    }
}

impl Clips {
    pub(super) fn library(&self, cx: &mut Context<Self>) -> Div {
        let clips = &self.state.clips;
        let total = clips
            .iter()
            .map(|clip| clip.bytes)
            .fold(0, u64::saturating_add);
        let count = clips.iter().filter(|clip| clip.pinned).count();
        let filters = row()
            .gap_2()
            .flex_wrap()
            .child(tile(
                "moments-all",
                format!("{} · {}", t!("moments.all"), clips.len()),
                !self.pinned,
                cx,
                |v, _| v.filter(false),
            ))
            .child(tile(
                "moments-pinned",
                format!("{} · {count}", t!("moments.pinned")),
                self.pinned,
                cx,
                |v, _| v.filter(true),
            ))
            .child(div().flex_1())
            .child(hint(format!(
                "{} / {} GB",
                size(total),
                self.state.config.limit_gb
            )))
            .child(icon_button(
                "library-refresh",
                Icon::Refresh,
                t!("hub.rgb.refresh"),
                true,
                cx,
                |v, _| {
                    v.notice = None;
                    if let Some(controller) = &v.controller {
                        controller.refresh()
                    }
                },
            ));
        let mut body = column().gap_4().child(filters);
        if let Some(status) = self.export_status() {
            body = body.child(status);
        }
        let selected = groups(clips, self.pinned, self.shown);
        if selected.is_empty() {
            return body.child(
                panel_box()
                    .gap_3()
                    .py_8()
                    .items_center()
                    .child(icon(
                        if self.pinned { Icon::Star } else { Icon::Film },
                        30.,
                        ACCENT,
                    ))
                    .child(card_title(if self.pinned {
                        t!("moments.pinned")
                    } else {
                        t!("moments.empty")
                    }))
                    .child(hint(t!("moments.empty_help")))
                    .when(clips.is_empty(), |d| {
                        d.child(button_with(
                            "clips-first",
                            Icon::Gamepad,
                            t!("moments.games"),
                            true,
                            cx,
                            |v, cx| v.select(Tab::Games, cx),
                        ))
                    }),
            );
        }
        for group in selected {
            let first = group[0];
            let mut session = panel_box().gap_3().child(
                row()
                    .gap_2()
                    .child(icon(Icon::Gamepad, 21., ACCENT))
                    .child(card_title(first.game.clone()).min_w_0().truncate())
                    .child(div().flex_1())
                    .child(hint(date(first.created_ms)).flex_none()),
            );
            for clip in group {
                session = session.child(divider()).child(self.clip(clip, cx));
            }
            body = body.child(session);
        }
        let matching = if self.pinned { count } else { clips.len() };
        if matching > self.shown {
            body = body.child(row().justify_center().child(button_with(
                "more-clips",
                Icon::Down,
                t!("moments.more"),
                true,
                cx,
                |v, _| v.shown += PAGE_SIZE,
            )));
        }
        body
    }

    fn filter(&mut self, pinned: bool) {
        self.pinned = pinned;
        self.shown = PAGE_SIZE;
        self.confirm_clip = None;
    }

    fn clip(&self, clip: &Clip, cx: &mut Context<Self>) -> Div {
        let id = &clip.id;
        let mut poster = row()
            .relative()
            .flex_none()
            .w(px(176.))
            .h(px(99.))
            .rounded_md()
            .overflow_hidden()
            .justify_center()
            .bg(rgb(BACKGROUND))
            .child(icon(Icon::Film, 34., TRACK));
        if self.controller.is_some() {
            poster = poster.child(
                img(clip.poster.clone())
                    .absolute()
                    .top_0()
                    .left_0()
                    .size_full()
                    .object_fit(ObjectFit::Cover),
            );
        }
        poster = poster.child(
            div()
                .absolute()
                .bottom_1()
                .right_1()
                .bg(faded(BACKGROUND, 0.86))
                .px_1p5()
                .py_0p5()
                .rounded_sm()
                .text_xs()
                .font_family(MONO_FONT)
                .child(clock(clip.duration_ms)),
        );
        let movie = clip.movie.clone();
        let folder = movie.parent().map(|p| p.to_owned());
        let target = id.clone();
        let open = id.clone();
        let pinned = clip.pinned;
        let to_remove = id.clone();
        let actions = row()
            .gap_1p5()
            .flex_wrap()
            .child(button_with(
                format!("play-{id}"),
                Icon::Play,
                t!("moments.play_edit"),
                true,
                cx,
                move |v, _| {
                    v.open_player(&open);
                },
            ))
            .child(icon_button(
                format!("open-{id}"),
                Icon::External,
                t!("moments.external"),
                self.controller.is_some(),
                cx,
                move |v, _| {
                    v.notice = (!platform::play(&movie)).then(|| t!("moments.open_error"));
                },
            ))
            .child(toggle_icon(
                format!("pin-{id}"),
                if pinned { Icon::StarFull } else { Icon::Star },
                if pinned {
                    t!("moments.unpin")
                } else {
                    t!("moments.pin")
                },
                pinned,
                cx,
                move |v, _| {
                    if let Some(controller) = &v.controller {
                        controller.pin(&target, !pinned);
                    } else if let Some(clip) = std::sync::Arc::make_mut(&mut v.state.clips)
                        .iter_mut()
                        .find(|c| c.id == target)
                    {
                        clip.pinned = !pinned;
                    }
                },
            ))
            .child(icon_button(
                format!("folder-{id}"),
                Icon::Folder,
                t!("scripts.folder"),
                self.controller.is_some(),
                cx,
                move |v, _| {
                    v.notice = (!folder.as_deref().is_some_and(platform::folder))
                        .then(|| t!("moments.open_error"));
                },
            ))
            .child(icon_button(
                format!("delete-{id}"),
                Icon::Trash,
                t!("profiles.delete"),
                self.state.exporting.as_ref() != Some(id),
                cx,
                move |v, _| v.confirm_clip = Some(to_remove.clone()),
            ));
        let tags = clip.markers.iter().map(|m| {
            let color = action(m.kind).1;
            let action = marker_label(m);
            badge(format!("{} · {action}", clock(m.at_ms)), color)
        });
        let info = column()
            .min_w_0()
            .flex_1()
            .gap_2()
            .child(
                row()
                    .gap_2()
                    .flex_wrap()
                    .child(hint(date(clip.created_ms)))
                    .child(hint(size(clip.bytes)))
                    .when(clip.edited, |d| d.child(badge(t!("moments.edited"), CHAT)))
                    .when(self.state.last_saved.as_ref() == Some(id), |d| {
                        d.child(hint(t!("moments.saved")).text_color(rgb(GOOD)))
                    }),
            )
            .child(row().flex_wrap().gap_1p5().children(tags))
            .child(actions);
        let mut entry = column()
            .gap_2()
            .child(row().gap_4().child(poster).child(info));
        if self.confirm_clip.as_ref() == Some(id) {
            let target = id.clone();
            entry = entry.child(
                banner(t!("moments.confirm_delete")).flex_wrap().child(
                    row()
                        .gap_2()
                        .child(button(
                            format!("cancel-delete-{id}"),
                            t!("profiles.cancel"),
                            true,
                            cx,
                            |v, _| v.confirm_clip = None,
                        ))
                        .child(button_with(
                            format!("confirm-delete-{id}"),
                            Icon::Trash,
                            t!("profiles.delete"),
                            true,
                            cx,
                            move |v, _| {
                                if v.confirm_clip.as_ref() == Some(&target) {
                                    if let Some(controller) = &v.controller {
                                        controller.delete(&target);
                                    } else {
                                        std::sync::Arc::make_mut(&mut v.state.clips)
                                            .retain(|c| c.id != target);
                                    }
                                }
                                v.confirm_clip = None;
                            },
                        )),
                ),
            );
        }
        entry
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn sessions_keep_game_identity_and_limit_only_applies_after_filtering() {
        let clip = |game: &str, session, pinned| Clip {
            id: format!("{game}{session}"),
            game: game.into(),
            session,
            created_ms: 0,
            duration_ms: 10_000,
            bytes: 0,
            markers: vec![],
            tracks: vec![],
            edited: false,
            pinned,
            movie: Default::default(),
            poster: Default::default(),
        };
        let items = [
            clip("a", 1, false),
            clip("b", 1, true),
            clip("a", 2, true),
            clip("a", 1, true),
        ];
        let grouped = groups(&items, false, 4);
        assert_eq!(
            grouped,
            vec![vec![&items[0], &items[3]], vec![&items[1]], vec![&items[2]]]
        );
        assert_eq!(groups(&items, true, 1), vec![vec![&items[1]]]);
        assert_eq!(clock(76_000), "01:16");
    }
}
