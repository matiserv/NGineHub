//! One outstanding request per client. HID exchanges stay on the ordinary
//! keyboard queue, sharing its handle with the OLED, profile and RGB commands.
use super::{Command, Opened, Sender};
use ngine_core::analog::{Keys, Sample};
use ngine_core::device::Error;
use ngine_core::hid::{self, HidError, HidResult};
use ngine_core::ipc;
use std::sync::mpsc::{SyncSender, sync_channel};
use std::time::{Duration, Instant};
use steelngine_core::switches::axes::{self, FRAME, Sensors};

pub fn listen(keyboard: Sender<Command>) {
    let Ok(server) = ipc::Server::bind_to(axes::CHANNEL) else {
        return;
    };
    std::thread::spawn(move || {
        while let Ok((tx, rx)) = server.accept() {
            let keyboard = keyboard.clone();
            std::thread::spawn(move || client(tx, rx, keyboard));
        }
    });
}

type Answer = Result<(State, Option<Sample>), Error>;

struct State {
    instance: String,
    pid: u16,
    keys: Keys,
    // Changes on reopen, even for an identical unit on the same USB port.
    session: Option<(Instant, Sensors)>,
}

pub struct Query {
    state: State,
    reply: SyncSender<Answer>,
    expires: Instant,
}

fn client(mut tx: ipc::Sender, mut rx: ipc::Receiver, keyboard: Sender<Command>) {
    let Ok(Some((instance, pid, keys))) = rx.recv::<(String, u16, Keys)>() else {
        return;
    };
    let mut state = State {
        instance,
        pid,
        keys,
        session: None,
    };
    let (reply, result) = sync_channel(1);
    loop {
        let open = state.session.is_none();
        if !open && !matches!(rx.recv::<()>(), Ok(Some(()))) {
            return;
        }
        let limit = if open {
            Duration::from_millis(500)
        } else {
            FRAME
        };
        let request = Query {
            state,
            reply: reply.clone(),
            expires: Instant::now() + limit,
        };
        if keyboard.send(Command::Travel(Box::new(request))).is_err() {
            return;
        }
        // No retries or queued samples on a slow client. On expiry the
        // waiting query cannot trigger another scan for this connection.
        let answer = result
            .recv_timeout(limit)
            .unwrap_or(Err(Error::Unavailable));
        let sent = if open {
            tx.send(&answer.as_ref().map(|_| ()))
        } else {
            tx.send(&answer.as_ref().map(|(_, sample)| sample))
        };
        let (Ok(()), Ok((next, _))) = (sent, answer) else {
            return;
        };
        state = next;
    }
}

impl Query {
    pub(super) fn answer(
        mut self,
        opened: &Opened,
        pid: u16,
        connected: Instant,
        ready: Instant,
    ) -> HidResult<()> {
        let mut io_issue = None;
        let result = self.perform(opened, pid, connected, ready, &mut io_issue);
        let _ = self
            .reply
            .try_send(result.map(|sample| (self.state, sample)));
        // A late untagged response must never reach the next bank, a
        // settings request, or the ordinary HID trace. Retire this handle.
        io_issue.map_or(Ok(()), Err)
    }

    fn perform(
        &mut self,
        opened: &Opened,
        pid: u16,
        connected: Instant,
        ready: Instant,
        io_issue: &mut Option<HidError>,
    ) -> Result<Option<Sample>, Error> {
        if self.state.pid != pid || opened.instance.as_deref() != Some(&self.state.instance) {
            return Err(Error::Unavailable);
        }
        let device = &opened.device;
        let new = self.state.session.is_none();
        if new {
            let info = device.get_device_info().map_err(|_| Error::Unavailable)?;
            let caps = opened
                .path
                .to_str()
                .ok()
                .and_then(hid::report_shape)
                .ok_or(Error::Unavailable)?;
            if info.product_id() != pid
                || !axes::compatible(
                    info.vendor_id(),
                    pid,
                    info.usage_page(),
                    info.usage(),
                    &caps,
                )
            {
                return Err(Error::OtherModel);
            }
        }
        let wait = ready.saturating_duration_since(Instant::now());
        if !wait.is_zero() {
            std::thread::sleep(wait);
        }
        if Instant::now() >= self.expires {
            return if new {
                Err(Error::Unavailable)
            } else {
                Ok(None)
            };
        }
        let _streaming = ngine_core::trace::streaming();
        let expires = self.expires;
        let exchange = |report: &[u8; 65]| -> Result<[u8; 64], Error> {
            // An OLED update or an interrupted thread can eat the budget.
            // Never send the rest of a scan once its consumer has timed out.
            if Instant::now() >= expires {
                return Err(Error::Unavailable);
            }
            transaction(
                if new { 40 } else { 6 },
                || device.write(report).map(|_| ()),
                |data, ms| device.read_key_travel(data, ms),
            )
            .map_err(|err| {
                *io_issue = Some(err);
                Error::Unavailable
            })
        };
        let sample = match self.state.session.as_mut() {
            None => {
                let sensors = Sensors::open(self.state.keys, exchange)?;
                self.state.session = Some((connected, sensors));
                None
            }
            Some((session, sensors)) if *session == connected => Some(sensors.scan(exchange)?),
            _ => return Err(Error::Unavailable),
        };
        Ok(sample.filter(|_| Instant::now() <= self.expires))
    }
}

fn transaction(
    timeout_ms: i32,
    send: impl FnOnce() -> HidResult<()>,
    mut read: impl FnMut(&mut [u8; 64], i32) -> HidResult<usize>,
) -> HidResult<[u8; 64]> {
    let mut data = [0; 64];
    if read(&mut data, 0)? != 0 {
        return Err(HidError::HidApiErrorEmpty);
    }
    send()?;
    if read(&mut data, timeout_ms)? != data.len() {
        return Err(HidError::HidApiErrorEmpty);
    }
    Ok(data)
}

#[cfg(test)]
mod tests {
    use super::transaction;

    #[test]
    fn untagged_apex_replies_must_be_fresh_and_complete() {
        assert!(
            transaction(
                6,
                || unreachable!(),
                |_, ms| {
                    assert_eq!(ms, 0);
                    Ok(64)
                }
            )
            .is_err()
        );

        for length in [0, 28, 63, 64] {
            let mut sent = false;
            let mut times = Vec::new();
            let reply = transaction(
                6,
                || {
                    sent = true;
                    Ok(())
                },
                |out, ms| {
                    times.push(ms);
                    if ms == 0 {
                        return Ok(0);
                    }
                    out[28] = 45;
                    Ok(length)
                },
            );
            assert!(sent);
            assert_eq!(times, [0, 6]);
            if length == 64 {
                assert_eq!(reply.unwrap()[28], 45);
            } else {
                assert!(reply.is_err());
            }
        }
    }
}
