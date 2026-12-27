//! Adapter API ChatMix. Wszystkie operacje przechodzą przez kolejkę silnika.
use crate::app::Event;
use ngine_core::chatmix::{self, Error, Reply, Request, Source, State};
use std::sync::mpsc::{Sender, SyncSender, sync_channel};
use std::time::{Duration, Instant};
use steelngine_core::config::{ChatMixSource, Config};

pub struct Query {
    request: Request,
    deadline: Instant,
    response: SyncSender<Reply>,
}

pub fn listen(events: Sender<Event>) {
    for internal in [false, true] {
        let events = events.clone();
        std::thread::spawn(move || {
            loop {
                // Maksymalnie jedno zlecenie w kolejce. Po przekroczeniu terminu
                // silnik nie wykona zaległego kroku np. po wybudzeniu komputera.
                let dispatch = |request| {
                    let (response, result) = sync_channel(1);
                    let query = Query {
                        request,
                        deadline: Instant::now() + Duration::from_secs(1),
                        response,
                    };
                    if events.send(Event::ChatMix(query)).is_err() {
                        return Reply::fail(Error::Unavailable, None);
                    }
                    result
                        .recv_timeout(Duration::from_secs(1))
                        .unwrap_or_else(|_| Reply::fail(Error::Unavailable, None))
                };
                let result = if internal {
                    chatmix::serve_internal(dispatch)
                } else {
                    chatmix::serve(dispatch)
                };
                if let Err(error) = result {
                    ngine_core::trace::error("ChatMix", format_args!("listener failed: {error}"));
                    std::thread::sleep(Duration::from_secs(1));
                }
            }
        });
    }
}

impl Query {
    pub fn execute(&self, config: &mut Config, dial: (u8, u8), lease: &mut Overlay) -> Reply {
        if Instant::now() >= self.deadline {
            return Reply::fail(Error::Timeout, None);
        }
        lease.apply(config, dial, self.request, Instant::now())
    }

    pub fn respond(self, reply: Reply) {
        let _ = self.response.try_send(reply);
    }
}

/// Only the audio engine owns this temporary value. Never put it in Config,
/// even while the user saves other changes or the host goes away.
#[derive(Default)]
pub(crate) struct Overlay(Option<(u64, i16, Instant)>);

impl Overlay {
    pub fn cancel(&mut self) {
        self.0 = None;
    }
    pub fn expired(&mut self, now: Instant) -> bool {
        if self.0.is_some_and(|(_, _, end)| now >= end) {
            self.cancel();
            true
        } else {
            false
        }
    }
    pub fn mix(&mut self, config: &Config, dial: (u8, u8)) -> (u8, u8) {
        if !config.audio_enabled || config.channels.mix_source != ChatMixSource::Slider {
            self.cancel();
        }
        self.expired(Instant::now());
        if let Some((_, balance, _)) = self.0 {
            let mut active = config.clone();
            active.channels.balance = balance;
            active.chatmix(dial)
        } else {
            config.chatmix(dial)
        }
    }
    fn apply(
        &mut self,
        config: &mut Config,
        dial: (u8, u8),
        request: Request,
        now: Instant,
    ) -> Reply {
        self.expired(now);
        if !config.audio_enabled || config.channels.mix_source != ChatMixSource::Slider {
            self.cancel();
        }
        let mut active = config.clone();
        if let Some((_, balance, _)) = self.0 {
            active.channels.balance = balance;
        }
        let deadline = now + Duration::from_secs(8);
        match request {
            Request::Temporary {
                owner,
                relative,
                value,
            } => {
                if self.0.is_some_and(|(id, _, _)| owner != id) {
                    return Reply::fail(Error::Unavailable, None);
                }
                let input = if relative {
                    Request::Step { delta: value }
                } else {
                    Request::Set { balance: value }
                };
                let reply = apply(&mut active, dial, input);
                if reply.ok {
                    self.0 = Some((owner, active.channels.balance, deadline));
                }
                reply
            }
            Request::Keep { owner } => {
                if let Some((id, _, end)) = &mut self.0
                    && *id == owner
                {
                    *end = deadline;
                }
                Reply::success(snapshot(&active, dial))
            }
            Request::End { owner } => {
                if self.0.is_some_and(|(id, _, _)| id == owner) {
                    self.cancel();
                }
                Reply::success(snapshot(
                    if self.0.is_some() { &active } else { config },
                    dial,
                ))
            }
            Request::Get {} | Request::Route {} => apply(&mut active, dial, request),
            _ => {
                let reply = apply(config, dial, request);
                if reply.ok {
                    self.cancel();
                }
                reply
            }
        }
    }
}

fn snapshot(config: &Config, dial: (u8, u8)) -> State {
    let (game, chat) = config.chatmix(dial);
    let source = match config.channels.mix_source {
        ChatMixSource::Slider => Source::Slider,
        ChatMixSource::Dial => Source::Dial,
    };
    let balance = match source {
        Source::Slider => config.channels.balance.clamp(-100, 100),
        Source::Dial => i16::from(chat) - i16::from(game),
    };
    State {
        audio_enabled: config.audio_enabled,
        source,
        balance,
        game,
        chat,
    }
}

fn apply(config: &mut Config, dial: (u8, u8), request: Request) -> Reply {
    let state = snapshot(config, dial);
    let output = config
        .channels
        .output
        .as_deref()
        .map(ngine_core::chatmix::route_key);
    let request = match request {
        Request::Guarded { expected, balance } if expected == state.balance => {
            Request::Set { balance }
        }
        Request::Guarded { .. } => return Reply::fail(Error::Unavailable, Some(state)),
        Request::Restore { expected, value } if expected == state.balance => {
            Request::Set { balance: value }
        }
        Request::Restore { .. } => return Reply::success(state),
        Request::Route {} => {
            let mut r = Reply::success(state);
            r.route = output;
            return r;
        }
        Request::Follow {
            route,
            relative,
            value,
        } if output == Some(route) => {
            if relative {
                Request::Step { delta: value }
            } else {
                Request::Set { balance: value }
            }
        }
        Request::Follow { .. } => return Reply::fail(Error::Unavailable, Some(state)),
        request => request,
    };
    match request.target(state) {
        Ok(Some(balance)) => {
            config.channels.balance = balance;
            Reply::success(snapshot(config, dial))
        }
        Ok(None) => Reply::success(state),
        Err(error) => Reply::fail(error, Some(state)),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn sdk_balance_expires_without_persisting_or_overriding_local_input() {
        let mut config = slider();
        config.channels.balance = -10;
        let mut lease = Overlay::default();
        let now = Instant::now();
        let set = Request::Temporary {
            owner: 7,
            relative: true,
            value: 30,
        };
        assert_eq!(
            lease
                .apply(&mut config, (100, 100), set, now)
                .state
                .unwrap()
                .balance,
            20
        );
        assert_eq!(config.channels.balance, -10);
        assert!(lease.expired(now + Duration::from_secs(8)));
        assert_eq!(lease.mix(&config, (100, 100)), config.chatmix((100, 100)));
        lease.apply(&mut config, (100, 100), set, now);
        lease.apply(&mut config, (100, 100), Request::Set { balance: 33 }, now);
        lease.apply(&mut config, (100, 100), Request::End { owner: 7 }, now);
        assert_eq!(config.channels.balance, 33);
        assert!(lease.0.is_none());
    }

    #[test]
    fn guarded_input_cannot_follow_a_stale_route_or_overwrite_a_manual_correction() {
        let mut c = slider();
        c.channels.output = Some("headset".into());
        let route = apply(&mut c, (100, 100), Request::Route {}).route.unwrap();
        let follow = Request::Follow {
            route,
            relative: false,
            value: 57,
        };
        assert!(apply(&mut c, (100, 100), follow).ok);
        c.channels.output = Some("other".into());
        assert!(!apply(&mut c, (100, 100), follow).ok);
        let stale = Request::Guarded {
            expected: 56,
            balance: -99,
        };
        assert!(!apply(&mut c, (100, 100), stale).ok);
        assert_eq!(c.channels.balance, 57);
        let fresh = Request::Guarded {
            expected: 57,
            balance: 57,
        };
        assert!(apply(&mut c, (100, 100), fresh).ok);
        let restore = Request::Restore {
            expected: 56,
            value: 0,
        };
        assert_eq!(
            apply(&mut c, (100, 100), restore).state.unwrap().balance,
            57
        );
        assert_eq!(
            apply(
                &mut c,
                (100, 100),
                Request::Restore {
                    expected: 57,
                    value: -1
                }
            )
            .state
            .unwrap()
            .balance,
            -1
        );
    }
    fn slider() -> Config {
        let mut config = Config::default();
        config.channels.mix_source = ChatMixSource::Slider;
        config.audio_enabled = true;
        config
    }

    #[test]
    fn consecutive_steps_saturate_and_reset_changes_only_the_balance() {
        let mut config = slider();
        let original = config.clone();
        for (request, balance, gains) in [
            (Request::Set { balance: -90 }, -90, (100, 10)),
            (Request::Step { delta: -20 }, -100, (100, 0)),
            (Request::Step { delta: 150 }, 50, (50, 100)),
            (Request::Step { delta: 1 }, 51, (49, 100)),
            (Request::Step { delta: 200 }, 100, (0, 100)),
            (Request::Center {}, 0, (100, 100)),
        ] {
            let state = apply(&mut config, (100, 0), request).state.unwrap();
            assert_eq!(state.balance, balance);
            assert_eq!((state.game, state.chat), gains);
            let mut expected = original.clone();
            expected.channels.balance = balance;
            assert_eq!(config, expected);
        }
    }

    #[test]
    fn disabled_and_hardware_modes_are_read_only() {
        for (active, error) in [(false, Error::AudioDisabled), (true, Error::HardwareDial)] {
            let mut config = slider();
            config.audio_enabled = active;
            config.channels.mix_source = ChatMixSource::Dial;
            let original = config.clone();
            let read = apply(&mut config, (72, 100), Request::Get {});
            assert_eq!(read.state.unwrap().balance, if active { 28 } else { 0 });
            for request in [
                Request::Set { balance: 42 },
                Request::Step { delta: 3 },
                Request::Center {},
            ] {
                assert_eq!(
                    apply(&mut config, (72, 100), request),
                    Reply::fail(error, read.state)
                );
                assert_eq!(config, original);
            }
        }
    }

    #[test]
    fn late_or_invalid_changes_are_not_applied() {
        let mut config = slider();
        let original = config.clone();
        let query = Query {
            request: Request::Step { delta: 2 },
            deadline: Instant::now(),
            response: sync_channel(1).0,
        };
        assert_eq!(
            query
                .execute(&mut config, (100, 100), &mut Overlay::default())
                .error,
            Some(Error::Timeout)
        );
        for request in [Request::Set { balance: -101 }, Request::Step { delta: 201 }] {
            assert_eq!(
                apply(&mut config, (100, 100), request).error,
                Some(Error::OutOfRange)
            );
        }
        assert_eq!(config, original);
    }
}
