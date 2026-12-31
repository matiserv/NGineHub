//! A single short-lived worker owns each diagnostic stream. No samples are
//! recorded. Revoke, disconnect, rescan, cancellation or expiry drops the
//! stream on this thread, including rollback of uncommitted stick calibration.
use super::*;
use gamepad::{Button, Buttons, Marks, Reach, State, Step};
use std::{
    sync::{
        Weak,
        mpsc::{self, Receiver, SyncSender},
    },
    time::Duration,
};

struct Command {
    version: String,
    action: String,
    deadline: Instant,
    response: SyncSender<Outcome>,
}

pub(super) struct Ticket(Receiver<Outcome>);
impl Ticket {
    pub(super) fn wait(self) -> Outcome {
        self.0
            .recv_timeout(Duration::from_secs(5))
            .unwrap_or(Err(Failure::Unknown))
    }
}

pub(super) struct Running {
    owner: String,
    touched: Instant,
    version: String,
    hardware: bool,
    commands: SyncSender<Command>,
    view: View,
}

impl Running {
    fn permitted(&self, req: &Request) -> bool {
        self.owner == req.phone_id
            && if self.hardware {
                req.access.hardware
            } else {
                req.access.control
            }
    }
    pub(super) fn show(&mut self, item: &mut Item, req: &Request) {
        item.read_only();
        if self.permitted(req) {
            self.touched = Instant::now();
            item.version = self.version.clone();
            self.view.show(item);
            item.action(
                "stop",
                if self.hardware {
                    t!("device.calibration.stop")
                } else {
                    t!("mobile_devices.stop")
                },
                false,
                false,
            );
        } else {
            item.read(
                "diagnostic",
                t!("mobile_devices.tools"),
                t!("mobile_devices.busy"),
            );
        }
    }
}

pub(super) fn command(tools: &Sessions, req: &Request, a: &Action) -> Result<Option<Ticket>> {
    let mut map = tools.0.lock().unwrap();
    let Some(run) = map.get_mut(&a.target).and_then(|e| e.live.as_mut()) else {
        return if matches!(a.action.as_str(), "stop" | "advance" | "keep") {
            Err(Failure::Conflict)
        } else {
            Ok(None)
        };
    };
    if !run.permitted(req) || !matches!(a.action.as_str(), "stop" | "advance" | "keep") {
        return Err(Failure::Denied);
    }
    if run.version != a.version {
        return Err(Failure::Conflict);
    }
    let (response, rx) = mpsc::sync_channel(1);
    run.commands
        .try_send(Command {
            version: a.version.clone(),
            action: a.action.clone(),
            deadline: Instant::now() + Duration::from_secs(2),
            response,
        })
        .map_err(|_| Failure::Unavailable)?;
    Ok(Some(Ticket(rx)))
}

enum Stream {
    Travel(Box<dyn device::KeyTravel>),
    Calibrate(Box<dyn device::Calibration>),
    Watch(Box<dyn gamepad::Live>),
    Tune(Box<dyn gamepad::Session>),
}

#[derive(Default, Clone)]
struct View {
    text: String,
    marks: Marks,
    supported: Buttons,
    tested: Buttons,
    sample: Option<State>,
    sticks: [Reach; 2],
    step: Option<Step>,
    lasts: bool,
    max: usize,
}

impl View {
    fn show(&self, item: &mut Item) {
        let instruction = match self.step {
            None => self.text.clone(),
            Some(Step::Release { sample, of }) => {
                let corner = [
                    t!("pad.corner.top_left"),
                    t!("pad.corner.top_right"),
                    t!("pad.corner.bottom_left"),
                    t!("pad.corner.bottom_right"),
                ][usize::from(sample.saturating_sub(1)) % 4];
                item.action("advance", t!("pad.tune.next"), false, false);
                format!("{sample}/{of} · {}", t!("pad.tune.release", corner))
            }
            Some(Step::Rotate) => {
                item.action("advance", t!("pad.tune.rotated"), false, false);
                t!("pad.tune.rotate").to_owned()
            }
            Some(Step::Check) => {
                let (hint, save) = if self.lasts {
                    (t!("pad.tune.check"), t!("pad.tune.keep"))
                } else {
                    (t!("pad.tune.check_for_now"), t!("pad.tune.keep_for_now"))
                };
                item.action("keep", save, false, true);
                hint.to_owned()
            }
        };
        item.read("diagnostic", t!("mobile_devices.tools"), instruction);
        let Some(state) = self.sample else { return };
        for (i, label) in [t!("pad.stick.left"), t!("pad.stick.right")]
            .into_iter()
            .enumerate()
        {
            if let Some(tilt) = state.sticks[i] {
                let reach = &self.sticks[i];
                let percent = reach.covered() * 100.;
                let coverage = reach.error().map_or_else(
                    || format!("{percent:.0}%"),
                    |err| t!("pad.stick.error", format!("{err:.1}")),
                );
                item.read(
                    &format!("stick-{i}"),
                    label,
                    format!("X {:.2}  Y {:.2} · {coverage}", tilt.x, tilt.y),
                );
            }
            if let Some(v) = state.triggers[i] {
                let trigger = [Button::LeftTrigger, Button::RightTrigger][i];
                item.read(
                    &format!("trigger-{i}"),
                    trigger.label(self.marks),
                    format!("{:.0}%", v * 100.),
                );
            }
        }
        let tested = Button::ALL
            .into_iter()
            .filter(|&b| self.supported.has(b))
            .map(|button| {
                let mark = if state.buttons.has(button) {
                    "●"
                } else if self.tested.has(button) {
                    "✓"
                } else {
                    "○"
                };
                format!("{mark}{}", button.label(self.marks))
            })
            .collect::<Vec<_>>()
            .join("  ");
        if !tested.is_empty() {
            item.read("buttons", t!("pad.topic.buttons"), tested);
        }
    }

    fn sample(&mut self, stream: &mut Stream) -> std::result::Result<bool, device::Error> {
        let state = match stream {
            Stream::Travel(t) => {
                if let Some(value) = t.percent()? {
                    self.text = format!("{} · {value}%", t!("device.travel"));
                }
                None
            }
            Stream::Calibrate(c) => {
                let remaining = c.remaining()?;
                if remaining.is_empty() {
                    return Ok(true);
                }
                self.max = self.max.max(remaining.len());
                let list = remaining
                    .iter()
                    .take(12)
                    .map(|k| Magnetic::key(*k))
                    .collect::<Vec<_>>()
                    .join(", ");
                self.text = t!(
                    "device.calibration.progress",
                    self.max - remaining.len(),
                    self.max,
                    list
                );
                None
            }
            Stream::Watch(w) => w.state()?,
            Stream::Tune(t) => t.state()?,
        };
        if let Some(state) = state {
            self.sample = Some(state);
            for (reach, tilt) in self.sticks.iter_mut().zip(state.sticks) {
                if let Some(tilt) = tilt {
                    reach.add(tilt)
                }
            }
            self.tested = self.tested.union(state.buttons);
            self.text = t!("pad.test.hint").to_owned();
        }
        Ok(false)
    }
}

pub(super) fn start(
    tools: &Sessions,
    d: Hardware,
    req: &Request,
    a: &Action,
    settings: &Settings,
    caps: Capabilities,
    lease: device::Exclusive,
) -> Outcome {
    let pad = d.handle.gamepad();
    let mut view = View::default();
    let mut max = Duration::from_secs(15 * 60);
    let mut delay = Duration::from_millis(32);
    let stream = match a.action.as_str() {
        "travel" => {
            if a.changes.keys().any(|k| k != "travel-key") {
                return Err(Failure::Invalid);
            }
            let keys = magnetic_keys(settings);
            let key = if let Some(value) = a.changes.get("travel-key") {
                value
                    .as_str()
                    .and_then(|k| k.parse().ok())
                    .filter(|k| keys.contains(k))
            } else {
                keys.first().copied()
            }
            .ok_or(Failure::Invalid)?;
            view.text = format!("{} · —", Magnetic::key(key));
            max = Duration::from_secs(10);
            Stream::Travel(
                d.handle
                    .preview_travel(key)
                    .map_err(|_| Failure::Unavailable)?,
            )
        }
        "calibrate" => {
            view.text = t!("device.calibration.waiting").into();
            delay = Duration::from_millis(240);
            Stream::Calibrate(d.handle.calibrate().map_err(|_| Failure::Unavailable)?)
        }
        "watch" => {
            let p = pad.ok_or(Failure::Unavailable)?;
            view.text = t!("pad.test.waiting").into();
            view.marks = p.marks();
            view.supported = p.buttons();
            max = Duration::from_secs(120);
            Stream::Watch(p.watch().map_err(|_| Failure::Unavailable)?)
        }
        op if op.starts_with("tune-") => {
            if gamepad::is_game_likely() {
                return Err(Failure::Unavailable);
            }
            let tuning = member(op, caps.tunings)?;
            let p = pad.ok_or(Failure::Unavailable)?;
            let session = p.tune(tuning).map_err(|_| Failure::Unavailable)?;
            view.marks = p.marks();
            view.step = Some(session.step());
            view.lasts = session.lasts();
            Stream::Tune(session)
        }
        _ => return Err(Failure::Invalid),
    };
    access(req)?;
    let (commands, rx) = mpsc::sync_channel(1);
    let version = token(&a.id);
    let hardware = matches!(stream, Stream::Calibrate(_) | Stream::Tune(_));
    let now = Instant::now();
    {
        let mut map = tools.0.lock().unwrap();
        let entry = map
            .get_mut(&d.id)
            .filter(|e| e.generation == d.generation && e.live.is_none())
            .ok_or(Failure::Conflict)?;
        entry.notice = None;
        entry.live = Some(Running {
            owner: req.phone_id.clone(),
            touched: now,
            commands,
            version: version.clone(),
            hardware,
            view: view.clone(),
        });
    }
    let active = req.session_active();
    let worker = Worker {
        version,
        rx,
        stream,
        view,
        tools: Arc::downgrade(&tools.0),
        id: d.id.clone(),
        delay,
        expires: now + max,
    };
    if std::thread::Builder::new()
        .name("mobile-diagnostic".into())
        .spawn(move || {
            let _lease = lease;
            worker.run(active)
        })
        .is_err()
    {
        if let Some(entry) = tools.0.lock().unwrap().get_mut(&d.id) {
            entry.live = None;
        }
        return Err(Failure::Unavailable);
    }
    Ok(Response::Message("applied", t!("mobile.applied")))
}

struct Worker {
    version: String,
    rx: Receiver<Command>,
    tools: Weak<Mutex<HashMap<String, Entry>>>,
    id: String,
    delay: Duration,
    expires: Instant,
    stream: Stream,
    view: View,
}

impl Worker {
    fn run(mut self, active: impl Fn() -> bool) {
        let mut notice = None;
        let mut done = None;
        while Instant::now() < self.expires && active() {
            let Some(tools) = self.tools.upgrade() else {
                break;
            };
            {
                let map = tools.lock().unwrap();
                let Some(run) = map.get(&self.id).and_then(|e| e.live.as_ref()) else {
                    break;
                };
                if run.touched.elapsed() > Duration::from_secs(18) {
                    break;
                }
            }
            drop(tools);
            let next = self.rx.recv_timeout(self.delay);
            if !active() || self.tools.strong_count() == 0 {
                break;
            }
            match next {
                Ok(command)
                    if command.version != self.version || Instant::now() > command.deadline =>
                {
                    let _ = command.response.send(Err(Failure::Conflict));
                }
                Ok(command) => {
                    if command.action == "stop" {
                        done = Some((
                            command.response,
                            Ok(Response::Message("applied", t!("mobile.applied"))),
                        ));
                        break;
                    }
                    let Stream::Tune(t) = &mut self.stream else {
                        let _ = command.response.send(Err(Failure::Denied));
                        continue;
                    };
                    if gamepad::is_game_likely() {
                        let _ = command.response.send(Err(Failure::Unavailable));
                        continue;
                    }
                    if command.action == "keep" && t.step() == Step::Check {
                        let Stream::Tune(t) = self.stream else {
                            unreachable!()
                        };
                        let lasting = t.lasts();
                        let result = t
                            .keep()
                            .map(|_| {
                                if lasting {
                                    Response::Message("saved", t!("pad.tune.kept"))
                                } else {
                                    Response::Message("applied", t!("pad.tune.kept_for_now"))
                                }
                            })
                            .map_err(|_| Failure::Unknown);
                        done = Some((command.response, result));
                        break;
                    }
                    if command.action != "advance" || t.step() == Step::Check {
                        let _ = command.response.send(Err(Failure::Denied));
                        continue;
                    }
                    match t.advance() {
                        Ok(step) => {
                            self.view.step = Some(step);
                            self.view.lasts = t.lasts();
                            self.view.sticks = Default::default();
                            self.version = token(&self.version);
                            if let Some(map) = self.tools.upgrade()
                                && let Some(run) = map
                                    .lock()
                                    .unwrap()
                                    .get_mut(&self.id)
                                    .and_then(|e| e.live.as_mut())
                            {
                                run.version = self.version.clone();
                                run.view = self.view.clone();
                            }
                            let _ = command
                                .response
                                .send(Ok(Response::Message("applied", t!("mobile.applied"))));
                        }
                        Err(_) => {
                            done = Some((command.response, Err(Failure::Unknown)));
                            break;
                        }
                    }
                }
                Err(mpsc::RecvTimeoutError::Disconnected) => break,
                Err(mpsc::RecvTimeoutError::Timeout) => {}
            }
            match self.view.sample(&mut self.stream) {
                Ok(false) => {}
                Ok(true) => {
                    notice = Some(t!("device.calibration.done"));
                    break;
                }
                Err(_) => {
                    notice = Some(t!("mobile.failed"));
                    break;
                }
            }
            if let Some(map) = self.tools.upgrade()
                && let Some(run) = map
                    .lock()
                    .unwrap()
                    .get_mut(&self.id)
                    .and_then(|e| e.live.as_mut())
            {
                run.view = self.view.clone();
            }
        }
        if let Some(map) = self.tools.upgrade()
            && let Some(entry) = map.lock().unwrap().get_mut(&self.id)
            && let Some(old) = entry.live.take()
        {
            entry.notice = notice.map(|msg| (old.owner, msg));
        }
        if let Some((tx, response)) = done {
            let _ = tx.send(response);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn only_a_checked_calibration_offers_commit() {
        for step in [
            Step::Release { sample: 2, of: 4 },
            Step::Rotate,
            Step::Check,
        ] {
            let view = View {
                step: Some(step),
                lasts: true,
                ..Default::default()
            };
            let mut item = Item::new("one", "device", "", "");
            view.show(&mut item);
            assert_eq!(item.actions.len(), 1);
            if step == Step::Check {
                assert_eq!(item.actions[0]["id"], "keep");
                assert_eq!(item.actions[0]["confirm"], true);
            } else {
                assert_eq!(item.actions[0]["id"], "advance");
            }
        }
    }

    #[test]
    fn revoke_cancels_the_stream_without_reading_another_sample() {
        use std::sync::atomic::{AtomicBool, Ordering};
        struct Probe(Arc<AtomicBool>);
        impl device::KeyTravel for Probe {
            fn percent(&mut self) -> std::result::Result<Option<u8>, device::Error> {
                panic!("sampled a revoked stream")
            }
        }
        impl Drop for Probe {
            fn drop(&mut self) {
                self.0.store(true, Ordering::SeqCst);
            }
        }
        let closed = Arc::new(AtomicBool::new(false));
        let tools = Sessions::default();
        let now = Instant::now();
        let (commands, rx) = mpsc::sync_channel(1);
        let id = "mouse".to_string();
        let running = Running {
            owner: "authorized".into(),
            touched: now,
            commands,
            version: "v1".into(),
            hardware: false,
            view: View::default(),
        };
        tools.0.lock().unwrap().insert(
            id.clone(),
            Entry {
                live: Some(running),
                ..Default::default()
            },
        );
        let worker = Worker {
            version: "v1".into(),
            rx,
            tools: Arc::downgrade(&tools.0),
            id: id.clone(),
            delay: Duration::ZERO,
            expires: now + Duration::from_secs(10),
            stream: Stream::Travel(Box::new(Probe(closed.clone()))),
            view: View::default(),
        };
        worker.run(|| false);
        assert!(closed.load(Ordering::SeqCst));
        assert!(tools.0.lock().unwrap()[&id].live.is_none());
    }
}
