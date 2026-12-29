//! A proposal is never a hardware snapshot. Only an explicit user choice can
//! reapply its changes, on top of a fresh read of the same model and bank.
use super::{Connection, Draft, Origin, Panel, Setting, Settings};
use ngine_core::device::Identity;
use std::rc::Rc;

#[derive(Clone)]
pub(super) struct Proposal {
    pub before: Rc<Settings>,
    pub edited: Rc<Settings>,
}

impl Proposal {
    pub fn from_draft(draft: &Draft) -> Option<Self> {
        (draft.edited != draft.stored).then(|| Self {
            before: draft.stored.clone(),
            edited: draft.edited.clone(),
        })
    }

    fn fits(&self, now: &Settings) -> bool {
        self.before.identity != Identity::Unknown
            && self.before.identity == now.identity
            && self.before.same_profile(now)
            && self.before.dpi_slots == now.dpi_slots
            && self.before.value(Setting::ActiveDpiStage).is_some()
                == now.value(Setting::ActiveDpiStage).is_some()
            && self.before.storage == now.storage
    }

    // Keep unrelated changes made by another application. Validate against
    // the current controls, including dependencies and the two DPI axes.
    fn stage(
        &self,
        now: &Settings,
        changed: &[Setting],
        connection: &dyn Connection,
    ) -> Option<Rc<Settings>> {
        let mut edited = now.clone();
        for &setting in changed {
            let value = self.edited.value(setting)?;
            if edited.value(setting) == Some(value) {
                continue;
            }
            if !edited.set(setting, value) {
                return None;
            }
            edited = connection.reshape_from(now, setting, edited);
        }
        let complete = changed
            .iter()
            .all(|&key| edited.value(key) == self.edited.value(key));
        let only_requested = edited
            .changed_from(now)
            .iter()
            .all(|key| changed.contains(key));
        (complete && only_requested && edited != *now).then(|| Rc::new(edited))
    }

    pub fn compare(self, now: &Settings, connection: &dyn Connection) -> Option<Review> {
        let mut review = Review::waiting(self);
        let proposal = &review.proposal;
        if !proposal.fits(now) {
            review.state = State::DifferentTarget;
        } else if !now.unsaved
            && !review.changed.is_empty()
            && review.changed.iter().all(|&key| {
                reported(now, key) && now.stored_value(key) == proposal.edited.value(key)
            })
        {
            // The read itself confirms the values. Do not retry the write.
            return None;
        } else {
            review.state = match proposal.stage(now, &review.changed, connection) {
                Some(edited) => State::Ready(edited),
                None => State::CannotApply,
            };
        }
        Some(review)
    }
}

pub(super) fn reported(now: &Settings, key: Setting) -> bool {
    now.origin == Origin::Device && !now.not_reported.contains(&key) && now.value(key).is_some()
}

pub(super) enum State {
    Waiting,
    DifferentTarget,
    CannotApply,
    Ready(Rc<Settings>),
}

pub(super) struct Review {
    pub proposal: Proposal,
    pub changed: Vec<Setting>,
    pub state: State,
    pub expanded: bool,
}

impl Review {
    pub fn waiting(proposal: Proposal) -> Self {
        Self {
            changed: proposal.edited.changed_from(&proposal.before),
            proposal,
            state: State::Waiting,
            expanded: false,
        }
    }
}

impl Panel {
    pub(super) fn remember_draft(&self) {
        if self.review.is_none() && self.cache.current(self.request_id) {
            self.cache
                .remember(self.draft.as_ref().and_then(Proposal::from_draft));
        }
    }

    pub(super) fn resolve_review(&mut self, load: bool) {
        if self.busy() || !self.cache.current(self.request_id) {
            return;
        }
        let Some(review) = self.review.as_ref() else {
            return;
        };
        if load {
            let (State::Ready(edited), Some(draft)) = (&review.state, &mut self.draft) else {
                return;
            };
            draft.edited = edited.clone();
        }
        self.review = None;
        self.remember_draft();
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::device_panel::Outcome;
    use ngine_core::device::{Error, Input, Profiles, Storage, Unit, Value};

    struct ReadOnly;
    impl Connection for ReadOnly {
        fn read(&self) -> Result<Settings, Error> {
            panic!("comparison must reuse the completed read");
        }

        fn write(&self, _: &Settings, _: &Settings) -> Result<Settings, Error> {
            panic!("comparison must never retry a write");
        }
    }

    const DPI: Setting = Setting::DpiStage(1);
    const SLEEP: Setting = Setting::SleepTime;

    fn mouse(dpi: u32, sleep: u32) -> Settings {
        Settings::new(Storage::Device, Origin::Device)
            .with(DPI, Input::range(dpi, 100..=8000, 100, Unit::Dpi))
            .with(SLEEP, Input::range(sleep, 0..=30, 1, Unit::MinutesOrOff))
            .with(Setting::MotionSync, Input::Toggle(false))
    }

    fn proposal() -> Proposal {
        Proposal {
            before: Rc::new(mouse(800, 5)),
            edited: Rc::new(mouse(1200, 15)),
        }
    }

    #[test]
    fn no_response_then_old_new_or_partial_read_never_replays_a_write() {
        let draft = proposal();
        let waiting = Review::waiting(draft.clone());
        assert!(matches!(waiting.state, State::Waiting));
        assert_eq!(waiting.changed.len(), 2);
        for (dpi, sleep, remaining) in [(800, 5, 2), (1200, 5, 1), (800, 15, 1), (1200, 15, 0)] {
            let mut now = mouse(dpi, sleep);
            assert!(now.set(Setting::MotionSync, Value::Toggle(true)));
            let result = draft.clone().compare(&now, &ReadOnly);
            if remaining == 0 {
                assert!(result.is_none());
                continue;
            }
            let State::Ready(edited) = result.unwrap().state else {
                panic!("no draft")
            };
            assert_eq!(edited.changed_from(&now).len(), remaining);
            assert_eq!(edited.number(DPI), Some(1200));
            assert_eq!(edited.number(SLEEP), Some(15));
            assert_eq!(edited.is_on(Setting::MotionSync), Some(true));
        }
    }

    #[test]
    fn cached_assumed_missing_or_unconfirmed_values_cannot_acknowledge_changes() {
        let draft = proposal();
        let matched = mouse(1200, 15);
        assert_eq!(Outcome::after_save(&matched, Some(&draft)), Outcome::Saved);
        for n in 0..6 {
            let mut now = matched.clone();
            match n {
                0 => now.origin = Origin::Remembered,
                1 => now.origin = Origin::Assumed,
                2 => now.not_reported.push(DPI),
                3 => now.unsaved = true,
                4 => now.persisted.push((SLEEP, Value::Number(5))),
                _ => now = now.without(SLEEP),
            }
            assert_eq!(Outcome::after_save(&now, Some(&draft)), Outcome::Sent);
            let result = draft.clone().compare(&now, &ReadOnly).unwrap();
            assert!(matches!(result.state, State::CannotApply));
            assert_eq!(result.proposal.edited, draft.edited);
        }
    }

    #[test]
    fn a_changed_target_or_range_cannot_inherit_the_draft() {
        for n in 0..6 {
            let mut now = mouse(800, 5);
            match n {
                0 => now.identity = Identity::Own("another model".into()),
                1 => now.identity = Identity::Unknown,
                2 => now.physical_profile = Some(2),
                3 => {
                    now.profiles = Some(Profiles {
                        active: 2,
                        count: 3,
                    })
                }
                4 => now.dpi_slots = vec![2],
                _ => {
                    now = now.with(
                        Setting::ActiveDpiStage,
                        Input::range(1, 1..=4, 1, Unit::Level),
                    )
                }
            }
            assert!(matches!(
                proposal().compare(&now, &ReadOnly).unwrap().state,
                State::DifferentTarget
            ));
        }
        let now = mouse(800, 5)
            .without(DPI)
            .with(DPI, Input::range(800, 100..=1000, 100, Unit::Dpi));
        assert!(matches!(
            proposal().compare(&now, &ReadOnly).unwrap().state,
            State::CannotApply
        ));
    }
}
