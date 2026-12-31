//! Jeden dostawca LED SDK dla wszystkich profili i okien. Stan pochodzi z
//! Windows. Zamknięcie edytora podczas pytania UAC nie przerywa operacji.
use crate::widgets::{WidgetHost, column, switch_enabled, warning};
use gpui::{AnyElement, App, AppContext, Context, IntoElement, ParentElement, Styled};
use ngine_core::{game::Source, t};
use ngine_platform::lightsync::{self, Status};
use std::{
    io::{self, ErrorKind},
    time::{Duration, Instant},
};

#[derive(Clone, Copy, Default)]
struct State {
    status: Option<Status>,
    checked: Option<Instant>,
    reading: bool,
    changing: bool,
    failed: bool,
}

impl gpui::Global for State {}

impl State {
    fn current(cx: &App) -> Self {
        cx.try_global::<Self>().copied().unwrap_or_default()
    }

    fn on(self) -> bool {
        self.status.is_some_and(Status::owned)
    }

    fn enabled(self) -> bool {
        !self.changing
            && self.status != Some(Status::RecoveryRequired)
            && (self.on() || self.status.is_some_and(Status::can_enable))
    }

    fn note(self) -> &'static str {
        match self.status {
            _ if self.changing => t!("hub.sync.lightsync_ask"),
            None if self.checked.is_none() => t!("hub.sync.lightsync_check"),
            None => t!("hub.sync.lightsync_read_error"),
            Some(Status::Conflict) => t!("hub.sync.lightsync_conflict"),
            Some(Status::RecoveryRequired) => t!("hub.sync.lightsync_recovery"),
            Some(Status::Partial) => t!("hub.sync.lightsync_partial"),
            Some(Status::Update) => t!("hub.sync.lightsync_update"),
            Some(Status::GHub) => t!("hub.sync.lightsync_ghub"),
            Some(Status::OnWithBackup) => t!("hub.sync.lightsync_restore"),
            Some(Status::On) => t!("hub.sync.lightsync_on"),
            Some(Status::Off) => t!("hub.sync.lightsync_off"),
        }
    }

    fn finish(self, result: Option<io::Result<()>>, status: io::Result<Status>) -> Self {
        let status = status.ok();
        let failed = match result {
            Some(Err(error)) => error.kind() != ErrorKind::Interrupted,
            Some(Ok(())) => false,
            None => self.failed && status == self.status,
        };
        Self {
            status,
            checked: Some(Instant::now()),
            failed,
            ..Self::default()
        }
    }
}

fn run(change: Option<bool>, cx: &mut App) {
    let before = State::current(cx);
    if before.changing || (before.reading && change.is_none()) {
        return;
    }
    if let Some(on) = change
        && (!before.enabled() || before.on() == on)
    {
        return;
    }
    cx.set_global(State {
        reading: change.is_none(),
        changing: change.is_some(),
        ..before
    });
    cx.spawn(async move |cx| {
        let next = cx
            .background_spawn(async move {
                let result = change.map(lightsync::set);
                before.finish(result, lightsync::status())
            })
            .await;
        cx.update(|cx| {
            // Kliknięcie może wyprzedzić odczyt wykonany w tle. Pierwszeństwo
            // ma wynik operacji użytkownika, nawet gdy odczyt skończy się później.
            if change.is_none() {
                let current = State::current(cx);
                if !current.reading || current.checked != before.checked {
                    return;
                }
            }
            cx.set_global(next);
            if change.is_some() || before.checked.is_none() || before.status != next.status {
                cx.refresh_windows();
            }
        });
    })
    .detach();
}

pub(super) fn control<P: WidgetHost>(
    id: String,
    source: Source,
    cx: &mut Context<P>,
) -> Option<AnyElement> {
    if !matches!(source, Source::Auto | Source::Lightsync) {
        return None;
    }
    let state = State::current(cx);
    if state
        .checked
        .is_none_or(|at| at.elapsed() >= Duration::from_secs(5))
    {
        run(None, cx);
    }
    let on = state.on();
    let conflict = matches!(
        state.status,
        Some(Status::Conflict | Status::RecoveryRequired)
    );
    let unreadable = state.status.is_none() && state.checked.is_some();
    let show_warning = conflict || unreadable;
    let toggle = switch_enabled(
        id,
        t!("hub.sync.lightsync"),
        if show_warning { "" } else { state.note() },
        on,
        state.enabled(),
        cx,
        move |_, cx| run(Some(!on), cx),
    );
    let issue = if show_warning {
        state.note()
    } else if state.failed && !state.changing {
        t!("hub.sync.lightsync_failed")
    } else {
        return Some(toggle);
    };
    Some(
        column()
            .gap_1()
            .child(toggle)
            .child(warning(issue))
            .into_any_element(),
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_our_provider_can_be_removed_and_an_unknown_owner_blocks_changes() {
        let initial = State::default();
        assert!(!initial.enabled());
        let mut notes = std::collections::HashSet::from([initial.note()]);
        for (status, on, enabled) in [
            (Status::Off, false, true),
            (Status::GHub, false, true),
            (Status::On, true, true),
            (Status::OnWithBackup, true, true),
            (Status::Conflict, false, false),
            (Status::RecoveryRequired, true, false),
            (Status::Partial, true, true),
            (Status::Update, true, true),
        ] {
            let state = initial.finish(None, Ok(status));
            assert_eq!((state.on(), state.enabled()), (on, enabled));
            assert!(notes.insert(state.note()));
        }
        let error = initial.finish(None, Err(ErrorKind::PermissionDenied.into()));
        assert!(!error.enabled());
        assert!(notes.insert(error.note()));
    }

    #[test]
    fn ghub_can_be_selected_again_after_cancellation_or_restoration() {
        let ghub = State::default().finish(None, Ok(Status::GHub));
        assert_eq!(ghub.note(), t!("hub.sync.lightsync_ghub"));
        let waiting = State {
            changing: true,
            ..ghub
        };
        assert!(!waiting.enabled() && !waiting.on());
        let cancelled = waiting.finish(Some(Err(ErrorKind::Interrupted.into())), Ok(Status::GHub));
        assert!(cancelled.enabled() && !cancelled.on() && !cancelled.failed);
        let active = cancelled.finish(Some(Ok(())), Ok(Status::OnWithBackup));
        assert!(active.enabled() && active.on());
        assert_eq!(active.note(), t!("hub.sync.lightsync_restore"));
        let restored = active.finish(Some(Ok(())), Ok(Status::GHub));
        assert!(restored.enabled() && !restored.on() && !restored.failed);
        assert_eq!(restored.note(), ghub.note());
    }

    #[test]
    fn cancellation_and_failed_removal_keep_the_observed_windows_state() {
        let waiting = State {
            status: Some(Status::On),
            changing: true,
            ..State::default()
        };
        assert!(!waiting.enabled());
        let cancelled = waiting.finish(Some(Err(ErrorKind::Interrupted.into())), Ok(Status::On));
        assert!(cancelled.enabled() && cancelled.on() && !cancelled.failed);
        let failed = waiting.finish(Some(Err(ErrorKind::Other.into())), Ok(Status::Partial));
        assert!(failed.enabled() && failed.on() && failed.failed);
        let retried = failed.finish(Some(Ok(())), Ok(Status::Off));
        assert!(retried.enabled() && !retried.on() && !retried.failed);
    }
}
