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
    std::thread::spawn(move || {
        // Maksymalnie jedno zlecenie w kolejce. Po przekroczeniu terminu
        // silnik nie wykona zaległego kroku np. po wybudzeniu komputera.
        let _ = chatmix::serve(|request| {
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
                .recv()
                .unwrap_or_else(|_| Reply::fail(Error::Unavailable, None))
        });
    });
}

impl Query {
    pub fn execute(&self, config: &mut Config, dial: (u8, u8)) -> Reply {
        if Instant::now() >= self.deadline {
            return Reply::fail(Error::Timeout, None);
        }
        apply(config, dial, self.request)
    }

    pub fn respond(self, reply: Reply) {
        let _ = self.response.try_send(reply);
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
            query.execute(&mut config, (100, 100)).error,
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
