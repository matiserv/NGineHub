//! One independent target per physical keyboard. No HID or driver calls
//! inside the keyboard hook, the UI thread, or the profile selection lock.
use super::{Device, Focus, Router, windows};
use crate::analog::{Feed, Frame, Status};
use ngine_platform::xbox::{Error, Pad};
use std::sync::{Arc, Mutex, atomic::Ordering, mpsc};
use std::thread;
use std::time::{Duration, Instant};

pub(super) struct Session {
    pub(super) device: Device,
    state: Arc<Mutex<Option<Status>>>,
    finished: mpsc::Receiver<()>,
}

impl Session {
    pub(super) fn status(&self) -> Option<Status> {
        *self.state.lock().unwrap()
    }
}

impl Drop for Session {
    fn drop(&mut self) {
        // A stalled driver must not hang the UI. The worker keeps its own
        // reference to service.lock until it finishes detaching the target.
        let _ = self.finished.recv_timeout(Duration::from_millis(100));
    }
}

pub(super) fn start(router: &Arc<Router>, owner: &Arc<std::fs::File>) -> Vec<Session> {
    router
        .targets
        .iter()
        .enumerate()
        .filter_map(|(i, (device, deck))| {
            if device.mouse || !deck.profiles.iter().any(|p| p.axes.is_some()) {
                return None;
            }
            let state = Arc::new(Mutex::new(None));
            let shared = state.clone();
            let control = router.clone();
            let lock = owner.clone();
            let (done, finished) = mpsc::channel();
            let task = thread::Builder::new()
                .name("analog-xbox".into())
                .spawn(move || {
                    run(&control, i, &shared);
                    drop(lock);
                    drop(done);
                });
            if task.is_err() {
                *state.lock().unwrap() = Some(Status::Unavailable);
            }
            Some(Session {
                device: device.clone(),
                state,
                finished,
            })
        })
        .collect()
}

fn selection(router: &Router, index: usize) -> (Focus, usize) {
    let (focus, selected) = {
        let state = router.state.lock().unwrap();
        (state.focus, state.slots[index].selected)
    };
    let active = !router.stale.load(Ordering::Acquire) && windows::foreground() == focus;
    (if active { focus } else { None }, selected)
}

fn output_error(err: Error) -> Status {
    match err {
        Error::NoBus => Status::NoBus,
        Error::Unavailable => Status::Unavailable,
    }
}

struct Output {
    pad: Pad,
    sent: Frame,
}

fn publish(
    sent: &mut Frame,
    current: Option<Frame>,
    send: impl FnOnce(Frame) -> Result<(), Error>,
) -> Result<(), Status> {
    let frame = current.unwrap_or_default();
    if *sent != frame {
        send(frame).map_err(output_error)?;
        *sent = frame;
    }
    Ok(())
}

impl Output {
    fn update(&mut self, current: Option<Frame>) -> Result<Status, Status> {
        publish(&mut self.sent, current, |frame| {
            self.pad.send(frame.sticks, frame.triggers)
        })?;
        self.pad.refresh().map_err(output_error)?;
        Ok(if current.is_some() {
            Status::Active(self.pad.backend(), self.pad.index())
        } else {
            Status::Waiting
        })
    }
}

fn pump(
    input: &Feed,
    output: &mut Option<Output>,
    active: impl FnOnce() -> bool,
) -> Result<Status, Status> {
    if output.is_none() {
        if !input.ready().map_err(|_| Status::Missing)? {
            return Ok(Status::Waiting);
        }
        let pad = Pad::attach().map_err(output_error)?;
        *output = Some(Output {
            pad,
            sent: Frame::default(),
        });
    }
    let current = input.current().map_err(|_| Status::Missing)?;
    // Both focus and the selected profile can change during driver startup.
    let pad = output.as_mut().unwrap();
    if !active() {
        pad.update(None)?;
        return Ok(Status::Paused(pad.pad.backend(), pad.pad.index()));
    }
    pad.update(current)
}

fn run(router: &Router, i: usize, state: &Mutex<Option<Status>>) {
    let (device, deck) = &router.targets[i];
    let mut previous = None;
    let mut output: Option<Output> = None;
    let mut feed: Option<Feed> = None;
    let mut retry = None;
    while !router.stopped.load(Ordering::Acquire) {
        let scope = selection(router, i);
        if previous != Some(scope) || retry.is_some_and(|due| Instant::now() >= due) {
            retry = None;
            previous = Some(scope);
            feed = None;
            if let Some(pad) = &mut output {
                match pad.update(None) {
                    Ok(_) => {
                        *state.lock().unwrap() =
                            Some(Status::Paused(pad.pad.backend(), pad.pad.index()))
                    }
                    Err(error) => {
                        output = None;
                        *state.lock().unwrap() = Some(error);
                    }
                }
            }
            let profile = &deck.profiles[scope.1];
            if scope.0.is_some() {
                // A game-linked profile may also be the fallback selection.
                // Its axes still require a matching foreground executable.
                let matches = profile.app.is_empty()
                    || windows::foreground_exe()
                        .is_some_and(|exe| exe.to_lowercase() == profile.app.to_lowercase());
                if let Some(map) = profile.axes.filter(|_| matches) {
                    match Feed::start(device, map, None) {
                        Ok(input) => feed = Some(input),
                        Err(_) => {
                            output = None;
                            *state.lock().unwrap() = Some(Status::Missing);
                            retry = Some(Instant::now() + Duration::from_secs(2));
                        }
                    }
                } else {
                    output = None;
                    *state.lock().unwrap() = None;
                }
            }
        }
        if let Some(input) = &feed {
            match pump(input, &mut output, || {
                !router.stopped.load(Ordering::Acquire) && selection(router, i) == scope
            }) {
                Ok(status @ Status::Paused(..)) => {
                    previous = None;
                    *state.lock().unwrap() = Some(status);
                }
                Ok(status) => *state.lock().unwrap() = Some(status),
                Err(error) => {
                    feed = None;
                    output = None;
                    *state.lock().unwrap() = Some(error);
                    let delay = if error == Status::NoBus { 10 } else { 2 };
                    retry = Some(Instant::now() + Duration::from_secs(delay));
                }
            }
        }
        thread::sleep(Duration::from_millis(if feed.is_some() { 4 } else { 25 }));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn stale_input_sends_one_neutral_frame_and_a_failed_write_can_be_retried() {
        let pushed = Frame {
            sticks: [0, 12345, 0, 0],
            triggers: [1, 200],
        };
        let mut sent = Frame::default();
        let mut frames = Vec::new();
        for value in [Some(pushed), Some(pushed), None, None, Some(pushed)] {
            publish(&mut sent, value, |f| {
                frames.push(f);
                Ok(())
            })
            .unwrap();
        }
        assert_eq!(frames, [pushed, Frame::default(), pushed]);
        assert_eq!(
            publish(&mut sent, None, |_| Err(Error::Unavailable)),
            Err(Status::Unavailable)
        );
        assert_eq!(sent, pushed);
        publish(&mut sent, None, |f| {
            frames.push(f);
            Ok(())
        })
        .unwrap();
        assert_eq!(frames.last(), Some(&Frame::default()));
    }
}
