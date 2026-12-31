//! One edit transaction per controller. A scan is not a second write and
//! no failed or unconfirmed device operation is automatically replayed.
use super::*;
use ngine_core::openrgb::Session;
use std::sync::Arc;

#[derive(Default)]
pub(super) enum Stage {
    #[default]
    Idle,
    Saving,
    Sending,
    Local,
    Strip,
    Confirmed,
    Failed,
    Conflict,
    Partial,
    Refresh(Verification),
}

pub(super) struct Verification {
    pub(super) family: Family,
    requested: Instant,
    expected: Vec<u32>,
    pub(super) persisted: bool,
    #[cfg(windows)]
    pub(super) resized: bool,
    pub(super) timed_out: bool,
}

impl Verification {
    fn new(family: Family, expected: Vec<u32>, persisted: bool) -> Self {
        Self {
            family,
            requested: Instant::now(),
            expected,
            persisted,
            #[cfg(windows)]
            resized: persisted,
            timed_out: false,
        }
    }

    fn result(&self, sampled: Instant, counts: &[u32]) -> Option<Stage> {
        (sampled >= self.requested).then(|| {
            if counts != self.expected {
                Stage::Failed
            } else if self.persisted {
                Stage::Confirmed
            } else {
                Stage::Partial
            }
        })
    }
}

impl Stage {
    pub(super) fn busy(&self) -> bool {
        matches!(self, Self::Saving | Self::Sending)
    }
    pub(super) fn blocked(&self) -> bool {
        self.busy() || matches!(self, Self::Conflict | Self::Refresh(..))
    }
}

enum Resize {
    Strip(String, Option<Lengths>, Lengths),
    Board(Arc<Session>, Family, Box<Digital>, SavedLengths, Vec<u32>),
}

pub(super) struct Save {
    resize: Option<Resize>,
    profile: String,
    base: Arc<argb::Config>,
    config: Option<argb::Config>,
}

impl Save {
    pub(super) fn commit(self) -> Stage {
        let mut result = match self.resize {
            Some(Resize::Strip(id, saved, next)) => match next.save_if_current(&id, saved) {
                Ok(true) => Stage::Strip,
                Ok(false) => return Stage::Conflict,
                Err(_) => return Stage::Failed,
            },
            Some(Resize::Board(session, family, map, saved, counts)) => {
                match session.resize_digital(&map, &saved, &counts) {
                    Ok(_) => Stage::Refresh(Verification::new(family, counts, true)),
                    Err(err) if err.kind() == std::io::ErrorKind::AlreadyExists => {
                        return Stage::Conflict;
                    }
                    Err(_) => return Stage::Refresh(Verification::new(family, counts, false)),
                }
            }
            None => Stage::Local,
        };
        if let Some(config) = self.config {
            match argb::save_if_current(&self.profile, &self.base, config) {
                Ok(true) => {}
                _ if matches!(result, Stage::Strip) => return Stage::Partial,
                _ if matches!(result, Stage::Refresh(_)) => {
                    if let Stage::Refresh(check) = &mut result {
                        check.persisted = false;
                    }
                }
                Ok(false) => return Stage::Conflict,
                Err(_) => return Stage::Failed,
            }
        }
        result
    }
}

impl Panel {
    pub(super) fn stage(&self, key: &str) -> &Stage {
        self.stage.get(key).unwrap_or(&Stage::Idle)
    }

    pub(super) fn check_scan(&mut self, key: &str, sampled: Instant, map: &Digital) {
        if let Some(Stage::Refresh(check)) = self.stage.get(key)
            && let Some(result) = check.result(sampled, &map.counts())
        {
            self.stage.insert(key.to_owned(), result);
        }
    }

    pub(super) fn prepare_save(&self, key: &str, cx: &App) -> Option<Save> {
        let draft = self.tuning.get(key)?;
        let entry = self.entries.get(key)?;
        if entry.map.profile_key(key) != draft.profile || draft.conflict {
            return None;
        }
        let mut resize = None;
        let mut local = draft.changed();
        if let Some(editor) = self.lengths.get(key).filter(|e| e.changed()) {
            let counts = editor.values()?;
            match &editor.target {
                Target::Native(id, ports, _) => {
                    if argb::ports(id).as_ref() != Some(ports) {
                        return None;
                    }
                    local = true;
                }
                Target::Razer(id, saved) => {
                    let inventory = cx.try_global::<crate::Inventory>()?;
                    if inventory.scanning
                        || !matches!(razer(inventory).as_slice(), [(current, _)] if *current == id)
                        || cx
                            .try_global::<Services>()
                            .and_then(|s| s.sessions.roster(Family::Razer))
                            .is_some_and(|r| r.session.attached())
                    {
                        return None;
                    }
                    let mut next = Lengths::default();
                    for (n, count) in next.channels.iter_mut().zip(counts) {
                        *n = count.try_into().ok()?;
                    }
                    resize = Some(Resize::Strip(id.clone(), *saved, next));
                }
                Target::Digital(family, revision, map, saved) => {
                    let roster = cx.try_global::<Services>()?.sessions.roster(*family)?;
                    let mut candidates = roster.devices.iter().filter(|d| d.key() == key);
                    if roster.session.attached()
                        || roster.revision != *revision
                        || candidates.next()?.digital.as_ref() != Some(map)
                        || candidates.next().is_some()
                    {
                        return None;
                    }
                    resize = Some(Resize::Board(
                        roster.session,
                        *family,
                        Box::new(map.clone()),
                        saved.clone(),
                        counts,
                    ));
                }
            }
        }
        Some(Save {
            resize,
            profile: draft.profile.to_owned(),
            base: draft.base.clone(),
            config: if local { Some(self.config(key)?) } else { None },
        })
    }
}

impl Settings {
    pub(super) fn discard_ports(&mut self, key: &str, cx: &mut Context<Self>) {
        if self.channels.stage(key).blocked()
            && !matches!(self.channels.stage(key), Stage::Conflict)
        {
            return;
        }
        self.channels.tuning.remove(key);
        self.channels.lengths.remove(key);
        self.channels.stage.remove(key);
        self.field = None;
        self.read_channels(cx);
    }

    /// The supervisor intentionally skips its normal notification when the
    /// scan is identical. Check the cached result once even in that case.
    pub(super) fn verify_ports(&mut self, key: String, cx: &mut Context<Self>) {
        let Some(Stage::Refresh(check)) = self.channels.stage.get_mut(&key) else {
            return;
        };
        check.timed_out = false;
        check.requested = Instant::now();
        let requested = check.requested;
        crate::hardware::rescan(check.family, cx);
        cx.spawn(async move |this, cx| {
            cx.background_executor()
                .timer(crate::openrgb::SURVEY_INTERVAL)
                .await;
            let _ = this.update(cx, |view, cx| {
                if let Some(Stage::Refresh(check)) = view.channels.stage.get_mut(&key)
                    && check.requested == requested
                {
                    check.timed_out = true;
                    if view.tab == Tab::Channels {
                        view.read_channels(cx);
                    }
                }
            });
        })
        .detach();
    }

    pub(super) fn save_counts(&mut self, key: &str, cx: &mut Context<Self>) {
        if self.channels.stage(key).blocked()
            || !self.channels.valid_argb(key)
            || !self.channels.dirty(key)
        {
            return;
        }
        let Some(job) = self.channels.prepare_save(key, cx) else {
            self.channels.stage.insert(key.to_owned(), Stage::Failed);
            return;
        };
        let strip = matches!(job.resize, Some(Resize::Strip(..)));
        let native = self
            .channels
            .lengths
            .get(key)
            .is_some_and(|e| matches!(e.target, Target::Native(..)));
        let sending = matches!(job.resize, Some(Resize::Board(..)));
        let key = key.to_owned();
        self.channels.stage.insert(
            key.clone(),
            if sending {
                Stage::Sending
            } else {
                Stage::Saving
            },
        );
        self.field = None;
        self.menu = None;
        cx.spawn(async move |this, cx| {
            let result = cx.background_spawn(async move { job.commit() }).await;
            let refresh_strip = strip && matches!(result, Stage::Strip | Stage::Partial);
            let _ = this.update(cx, |view, cx| {
                if matches!(
                    result,
                    Stage::Strip
                        | Stage::Local
                        | Stage::Refresh(Verification {
                            persisted: true,
                            ..
                        })
                ) {
                    view.channels.tuning.remove(&key);
                    if native {
                        crate::device_panel::reload(cx);
                    }
                }
                view.channels.stage.insert(key.clone(), result);
                if matches!(view.channels.stage(&key), Stage::Refresh(_)) {
                    view.verify_ports(key, cx);
                }
                if view.tab == Tab::Channels {
                    view.read_channels(cx);
                }
                cx.notify();
            });
            if refresh_strip {
                cx.update(|cx| crate::hardware::rescan(Family::Razer, cx));
            }
        })
        .detach();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_a_post_write_scan_unlocks_retry_or_confirms_the_result() {
        let mut check = Verification::new(Family::Gigabyte, vec![32, 60], true);
        let sent = check.requested;
        assert!(
            check
                .result(sent - Duration::from_secs(1), &[32, 60])
                .is_none()
        );
        assert!(matches!(
            check.result(sent, &[32, 60]),
            Some(Stage::Confirmed)
        ));
        assert!(matches!(check.result(sent, &[32, 30]), Some(Stage::Failed)));
        check.persisted = false;
        assert!(matches!(
            check.result(sent, &[32, 60]),
            Some(Stage::Partial)
        ));
        check.timed_out = true;
        assert!(Stage::Refresh(check).blocked());
        assert!(!Stage::Failed.blocked());
    }
}
