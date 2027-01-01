//! The one-level Pulsefire commands have no readback. The HID writer records a
//! baseline only after every packet of the regular Motion order succeeded.
use super::{HidDevice, Link, Target, Task, send};
use crate::{
    devices::Model,
    protocol::{self, Command, Motion, Packet, Protocol},
};
use ngine_core::{
    device::Error,
    dpi_shift::{self, Source},
};
use std::{
    sync::{
        Arc, Weak,
        mpsc::{Sender, channel},
    },
    time::Duration,
};

pub(super) enum Order {
    Press(u16, Weak<()>),
    Release(Sender<()>),
    Forget,
    Asleep,
}

fn maximum(model: &Model) -> Option<u16> {
    match (model.protocol, model.memory) {
        (Protocol::Universal | Protocol::Radio, None) => model.max_dpi,
        _ => None,
    }
}

fn release(tasks: &Sender<Task>) -> Result<(), Error> {
    let (done, reply) = channel();
    tasks
        .send(Task::Shift(Order::Release(done)))
        .map_err(|_| Error::Unavailable)?;
    reply
        .recv_timeout(Duration::from_secs(1))
        .map_err(|_| Error::Unavailable)
}

pub(super) fn publish(links: &[Link]) {
    dpi_shift::register(
        crate::INTEGRATION.id,
        links.iter().filter_map(|link| {
            let max = maximum(link.target.model)?;
            let tasks = link.tasks.clone()?;
            let source = Source::new(200..=max, move |dpi, held| {
                let owner = Arc::new(());
                tasks
                    .send(Task::Shift(Order::Press(dpi, Arc::downgrade(&owner))))
                    .map_err(|_| Error::Unavailable)?;
                let connected = held.wait();
                drop(owner);
                if connected {
                    release(&tasks)?;
                }
                Ok(())
            })
            .session(link.session);
            Some((link.target.instance.to_string(), source))
        }),
    );
}

pub(super) fn shutdown(links: &[Link]) {
    publish(&[]);
    for link in links {
        if maximum(link.target.model).is_some()
            && let Some(tasks) = &link.tasks
        {
            let _ = release(tasks);
        }
    }
}

#[derive(Default)]
pub(super) struct State {
    base: Option<Motion>,
    shifted: bool,
}

impl State {
    pub(super) fn applied(&mut self, value: Option<Motion>) {
        self.base = value;
        self.shifted = false;
    }

    fn packet(&mut self, model: &Model, dpi: Option<u16>) -> Option<Packet> {
        let mut motion = self.base?;
        if let Some(requested) = dpi {
            let max = maximum(model)?;
            if self.shifted || !(200..=max).contains(&requested) {
                return None;
            }
            let target = ((requested + 25) / 50) * 50;
            if target == motion.dpi {
                return None;
            }
            motion.dpi = target;
        } else if !self.shifted {
            return None;
        }
        // Universal carries the original report rate. For Radio the first
        // packet alone updates the value of the already selected single level.
        let packet = protocol::packets(model, Command::Motion(motion))
            .into_iter()
            .next()?;
        self.shifted = dpi.is_some();
        Some(packet)
    }

    pub(super) fn handle(&mut self, order: Order, target: &Target, device: Option<&HidDevice>) {
        let _traffic = target.exclusive();
        let requested = match &order {
            Order::Press(dpi, owner) if owner.strong_count() > 0 => Some(*dpi),
            Order::Press(..) => return,
            Order::Asleep => {
                self.applied(None);
                return;
            }
            Order::Forget | Order::Release(_) => None,
        };
        if let Some(packet) = self.packet(target.model, requested) {
            if !target.alive() || !device.is_some_and(|handle| send(handle, &packet).is_ok()) {
                // Never reopen an old device path to restore a failed transfer.
                self.applied(None);
                return;
            }
            // A tap can queue the restore immediately. A receiver drops
            // back-to-back packets, so use the normal Motion writer interval.
            std::thread::sleep(target.model.protocol.pause());
        }
        match order {
            Order::Forget => self.applied(None),
            Order::Release(done) => {
                let _ = done.send(());
            }
            _ => {}
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    const BASE: Motion = Motion {
        dpi: 1600,
        rate: 500,
    };

    #[test]
    fn dpi_shift_uses_a_successful_motion_and_preserves_rate() {
        let model = protocol::named("Pulsefire Haste 2");
        let mut shift = State::default();
        assert!(shift.packet(model, Some(420)).is_none());
        shift.applied(Some(BASE));
        let packet = shift.packet(model, Some(420)).unwrap();
        assert_eq!(&packet.bytes()[..9], &[0x32, 1, 0, 0, 16, 1, 0, 7, 0]);
        assert!(shift.packet(model, Some(800)).is_none());
        assert_eq!(shift.packet(model, None).unwrap().bytes()[7], 31);
        assert!(shift.packet(model, None).is_none());
    }

    #[test]
    fn dpi_shift_has_no_commit_or_stage_commands_and_manual_changes_win() {
        let mut shift = State::default();
        for model in crate::models::MODELS {
            if maximum(model).is_none() {
                continue;
            }
            shift.applied(Some(BASE));
            let packet = shift.packet(model, Some(400)).unwrap();
            match model.protocol {
                Protocol::Radio => assert_eq!(packet.bytes(), [0, 0xd3, 2, 0, 2, 8, 0]),
                Protocol::Universal => assert!(packet.bytes().starts_with(&[0x32, 1, 0, 0, 16])),
                _ => panic!("unexpected protocol"),
            }
            shift.applied(Some(Motion { dpi: 1200, ..BASE }));
            assert!(shift.packet(model, None).is_none());
            shift.applied(None);
            assert!(shift.packet(model, Some(400)).is_none());
        }
        assert!(maximum(protocol::named("Pulsefire Saga Pro")).is_none());
    }
}
