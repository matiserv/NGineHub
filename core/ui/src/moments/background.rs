//! Independent of the optional battery and macro icons. The recorder never
//! changes the host's close-to-tray policy or starts in isolated previews.
use super::{Controller, PAGE, Snapshot, Status, label};
use crate::{
    Navigation, host,
    tray::{self, Action, Icon, Menu, Tray},
};
use gpui::{App, Global};
use ngine_core::{
    i18n::{Language, language},
    t,
};
use std::time::Duration;

pub(super) struct Runtime {
    pub controller: Controller,
    pub snapshot: Snapshot,
}
impl Global for Runtime {}

const ID: &str = "momentsngine";

#[derive(PartialEq, Eq)]
struct TrayState {
    title: String,
    icon: Icon,
    paused: bool,
    language: Language,
    mic: Option<bool>,
}

#[derive(Default)]
struct Indicator {
    tray: Option<Tray>,
    previous: Option<TrayState>,
}

impl Indicator {
    fn update(&mut self, data: &Snapshot) -> anyhow::Result<()> {
        if !data.config.games.iter().any(|g| g.enabled) {
            self.tray = None;
            self.previous = None;
            return Ok(());
        }
        let mic = super::mic_state(data);
        let mut title = format!("momentsNgine · {}", label(data.status));
        if mic == Some(true) {
            title.push_str(" · ");
            title.push_str(t!("moments.muted"));
        }
        let paused = data.paused;
        let icon = Icon::Capture {
            recording: matches!(data.status, Status::Buffering | Status::Saving),
            paused,
        };
        let next = TrayState {
            title,
            icon,
            paused,
            language: language(),
            mic,
        };
        if self.previous.as_ref() == Some(&next) {
            return Ok(());
        }
        if self
            .previous
            .as_ref()
            .is_some_and(|s| s.paused != paused || s.language != next.language)
        {
            self.tray = None;
        }
        if let Some(tray) = &mut self.tray {
            tray.update(&next.title, icon)?;
        } else {
            self.tray = Some(Tray::new(ID, Menu::Moments { paused }, &next.title, icon)?);
        }
        if let Some(tray) = &self.tray {
            tray.microphone(mic.is_some(), mic.unwrap_or(false));
        }
        self.previous = Some(next);
        Ok(())
    }
}

fn notifications(
    previous: &Snapshot,
    data: &Snapshot,
    now: u64,
    mut popup: impl FnMut(&super::Candidate, &str, &str) -> bool,
    mut toast: impl FnMut(&'static str),
) {
    if data.paused {
        return;
    }
    let mut confirmed = false;
    for saved in data.confirmations.iter() {
        if now.saturating_sub(saved.at) > 3000
            || previous
                .confirmations
                .iter()
                .any(|old| old.clip == saved.clip)
            || !data.config.games.iter().any(|g| g.matches(&saved.window))
        {
            continue;
        }
        let Some(clip) = data
            .clips
            .iter()
            .find(|c| c.id == saved.clip && c.session == saved.session && !c.edited)
        else {
            continue;
        };
        // A combined clip has multiple distinct markers but only one save.
        // Use the same localized action label as the timeline and RGB.
        let title = match clip.markers.as_slice() {
            [mark] if mark.event_id != 0 => super::library::marker_label(mark),
            _ => "momentsNgine",
        };
        confirmed = true;
        let text = t!("moments.saved");
        if !popup(&saved.window, title, text) && data.config.notifications {
            toast(text);
        }
    }
    // Saving is already represented by the tray and hub. Never announce a
    // successful action before the MP4 has been committed to the library.
    if !confirmed
        && data.config.notifications
        && !data.config.overlay
        && data.status == Status::Buffering
        && !matches!(previous.status, Status::Saving | Status::Buffering)
    {
        toast(t!("moments.buffering"));
    }
}

pub(crate) fn start(cx: &mut App) {
    if cx.has_global::<Runtime>() || cx.has_global::<host::Preview>() || !crate::in_hub(cx) {
        return;
    }
    let controller = Controller::start();
    let nav = cx.global::<Navigation>().clone();
    let (tx, rx) = async_channel::unbounded();
    let listener = tray::listen(ID, move |action| {
        let _ = tx.try_send(action);
    });
    cx.set_global(Runtime {
        snapshot: controller.snapshot(),
        controller: controller.clone(),
    });
    cx.spawn({
        let nav = nav.clone();
        let recorder = controller.clone();
        async move |_| {
            while let Ok(command) = rx.recv().await {
                match command {
                    Action::Open => nav.show(PAGE),
                    Action::Pause => recorder.pause(true),
                    Action::Resume => recorder.pause(false),
                    Action::ToggleMic => {
                        if let Some(muted) = super::mic_state(&recorder.snapshot()) {
                            recorder.mute(!muted);
                        }
                    }
                    Action::Quit => nav.quit(),
                    _ => {}
                }
            }
        }
    })
    .detach();
    cx.spawn(async move |cx| {
        let _listener = listener;
        let mut indicator = Indicator::default();
        loop {
            let data = controller.snapshot();
            if let Err(e) = indicator.update(&data) {
                ngine_core::trace::error("moments-tray", e);
            }
            cx.update(|cx| {
                let previous = &cx.global::<Runtime>().snapshot;
                if *previous == data {
                    return;
                }
                if previous.config.overlay
                    && (!data.config.overlay
                        || data.paused
                        || data.config.games != previous.config.games)
                {
                    ngine_platform::moments::overlay::dismiss();
                }
                notifications(
                    previous,
                    &data,
                    ngine_core::moments::tick_ms(),
                    |w, title, message| {
                        crate::osd::saved(cx, w, title, message)
                            || (data.config.overlay
                                && super::overlay::show_clip_notification(w, title, message))
                    },
                    |message| {
                        let nav = nav.clone();
                        let _ = crate::toast::show("momentsNgine", message, false, move || {
                            nav.show_section(PAGE, t!("moments.library"));
                        });
                    },
                );
                cx.global_mut::<Runtime>().snapshot = data;
            });
            cx.background_executor()
                .timer(Duration::from_millis(400))
                .await;
        }
    })
    .detach();
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn one_confirmed_action_uses_one_destination_even_after_a_replay() {
        use ngine_core::moments::{Clip, Confirmation, Game, Kind, Marker};
        let window = super::super::Candidate {
            hwnd: 2,
            pid: 3,
            started: 81,
            class: "Game".into(),
            path: r"C:\Games\Unlisted.exe".into(),
            title: String::new(),
        };
        let mut state = Snapshot::default();
        state.config.games.push(Game::from_window(&window));
        state.config.notifications = true;
        state.config.overlay = true;
        let mut feed = ngine_core::moments::feed::Feed::default();
        feed.begin("unlisted", 9, 300);
        for _ in 0..4 {
            feed.append(81, "player.kill", 0);
        }
        assert_eq!(
            feed.items,
            [Marker {
                kind: Kind::Kill,
                router_session: 9,
                custom_topic: None,
                event_id: 81,
                at_ms: 300,
            }]
        );
        let old = state.clone();
        std::sync::Arc::make_mut(&mut state.confirmations).push_back(Confirmation {
            clip: "a".into(),
            window: window.clone(),
            session: 8,
            at: 400,
        });
        let count = |before: &Snapshot, data: &Snapshot, available: bool, now| {
            let (mut popups, mut toasts) = (0, 0);
            notifications(
                before,
                data,
                now,
                |w, title, text| {
                    assert_eq!(w, &window);
                    assert_eq!(title, t!("hub.sync.game_kill"));
                    assert_eq!(text, t!("moments.saved"));
                    popups += usize::from(available);
                    available
                },
                |_| toasts += 1,
            );
            (popups, toasts)
        };
        assert_eq!(count(&old, &state, true, 450), (0, 0));
        state.clips = vec![Clip {
            id: "a".into(),
            session: 8,
            game: "Unlisted".into(),
            edited: false,
            created_ms: 0,
            duration_ms: 500,
            bytes: 1,
            markers: feed.items,
            pinned: false,
            tracks: Vec::new(),
            movie: Default::default(),
            poster: Default::default(),
        }]
        .into();
        assert_eq!(count(&old, &state, true, 450), (1, 0));
        assert_eq!(count(&old, &state, false, 450), (0, 1));
        assert_eq!(count(&state, &state, true, 451), (0, 0));
        assert_eq!(count(&old, &state, true, 5000), (0, 0));
        state.config.games[0].enabled = false;
        assert_eq!(count(&old, &state, true, 450), (0, 0));
    }

    #[test]
    fn only_confirmed_files_can_trigger_saved_notifications() {
        let mut state = Snapshot::default();
        let previous = state.clone();
        state.status = Status::Buffering;
        let events = |old: &Snapshot, new: &Snapshot| {
            let mut messages = Vec::new();
            notifications(old, new, 100, |_, _, _| panic!(), |msg| messages.push(msg));
            messages
        };
        assert!(events(&previous, &state).is_empty());
        state.config.notifications = true;
        assert_eq!(events(&previous, &state), [t!("moments.buffering")]);
        let previous = state.clone();
        state.last_saved = Some("missing".into());
        assert!(events(&previous, &state).is_empty());
        state.status = Status::Saving;
        assert!(events(&previous, &state).is_empty());
    }
}
