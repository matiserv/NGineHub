//! The only work on the UI thread is forwarding already published readings.
//! The observer sleeps with no foreground polling when the feature is off.
use super::{
    Power,
    content::{Display, Values},
    paint::{Line, Painter, Panel},
    performance::Monitor,
    placement,
};
use gpui::{App, Global};
use ngine_core::{
    moments::Controller,
    osd::{Layout, Settings, Widget},
    osd_sources,
};
use ngine_platform::moments::{self as platform, Hotkey, Window, overlay::Layer};
use std::sync::{Arc, Mutex, mpsc};
use std::time::{Duration, Instant};

const TICK: Duration = Duration::from_millis(150);
type Claim = Arc<Mutex<Option<(Window, Instant)>>>;

enum Message {
    Shutdown,
    Configure(Box<Settings>),
    Power(Vec<Power>),
    Saved(Window, String, String),
}

#[derive(Default, PartialEq, Eq, Clone, Copy)]
pub(super) struct Health {
    pub keys: [bool; 2],
    pub unavailable: bool,
    pub failed: bool,
}

pub(super) struct Runtime {
    pub settings: Settings,
    pub broken: bool,
    pub health: Health,
    sender: mpsc::Sender<Message>,
    worker: Option<std::thread::JoinHandle<()>>,
    claim: Claim,
}
impl Global for Runtime {}

impl Runtime {
    fn shutdown(&mut self) {
        // Let the observer release its own ETW session before process exit.
        if let Some(worker) = self.worker.take() {
            let _ = self.sender.send(Message::Shutdown);
            let _ = worker.join();
        }
    }
}

pub(crate) fn start(cx: &mut App) {
    if cx.has_global::<Runtime>() || cx.has_global::<crate::host::Preview>() || !crate::in_hub(cx) {
        return;
    }
    let loaded = Settings::load();
    let broken = loaded.is_err();
    let settings = loaded.unwrap_or_default();
    let (sender, rx) = mpsc::channel();
    let (tx, reports) = async_channel::unbounded();
    let claim = Claim::default();
    let worker_claim = claim.clone();
    let controller = crate::moments::observer(cx);
    let worker = std::thread::Builder::new()
        .name("overlay-observer".into())
        .spawn(move || supervise(rx, tx, worker_claim, controller))
        .ok();
    cx.set_global(Runtime {
        settings,
        broken,
        health: Health {
            failed: worker.is_none(),
            ..Default::default()
        },
        sender,
        worker,
        claim,
    });
    configure(cx);
    cx.on_app_quit(|cx| {
        cx.global_mut::<Runtime>().shutdown();
        std::future::ready(())
    })
    .detach();
    cx.spawn(async move |cx| {
        while let Ok(health) = reports.recv().await {
            cx.update(|cx| cx.global_mut::<Runtime>().health = health);
        }
    })
    .detach();
}

pub(super) fn configure(cx: &App) {
    let rt = cx.global::<Runtime>();
    *rt.claim.lock().unwrap() = None;
    let _ = rt
        .sender
        .send(Message::Configure(Box::new(rt.settings.clone())));
    battery_update(cx);
}

pub(crate) fn battery_update(cx: &App) {
    if let Some(rt) = cx.try_global::<Runtime>().filter(|v| v.settings.enabled) {
        let _ = rt.sender.send(Message::Power(crate::status::power(cx)));
    }
}

/// Claim only a confirmed save in the *current* game. If the OSD is
/// unavailable the independent clip notice or Windows toast can still run.
pub(crate) fn saved(cx: &App, window: &Window, title: &str, text: &str) -> bool {
    let Some(rt) = cx.try_global::<Runtime>().filter(|v| v.settings.enabled) else {
        return false;
    };
    if rt
        .claim
        .lock()
        .unwrap()
        .as_ref()
        .is_some_and(|(w, last)| w == window && last.elapsed() < Duration::from_secs(1))
        && platform::still_active(window)
    {
        return rt
            .sender
            .send(Message::Saved(window.clone(), title.into(), text.into()))
            .is_ok();
    }
    false
}

#[derive(Default)]
struct Keys {
    shortcuts: [Option<Hotkey>; 2],
    retry: Option<Instant>,
}
impl Keys {
    fn poll(&mut self, settings: &Settings, health: &mut Health, now: Instant) -> [bool; 2] {
        let keys = [settings.visibility_key, settings.performance_key];
        if self.retry.is_none_or(|t| t <= now) {
            for (i, key) in keys.into_iter().enumerate() {
                if key != 0 && self.shortcuts[i].is_none() {
                    self.shortcuts[i] = Hotkey::register_overlay(key);
                }
                health.keys[i] = key != 0 && self.shortcuts[i].is_none();
            }
            self.retry = Some(now + Duration::from_secs(5));
        }
        self.shortcuts
            .each_ref()
            .map(|hotkey| hotkey.as_ref().is_some_and(Hotkey::pressed))
    }
}

struct Session {
    target: Window,
    layout: Layout,
    hidden: bool,
    devices: osd_sources::Reader,
    display: Display,
    metrics: Option<Monitor>,
    rows: Vec<Line>,
    sample_at: Instant,
    last: Option<Panel>,
    revision: u64,
    painter: Painter,
    layer: Layer,
}

impl Session {
    fn suspend(&mut self) {
        self.layer.clear();
        self.metrics = None;
        self.rows.clear();
        self.display = Display::default();
        self.last = None;
    }

    fn new(target: Window, layout: Layout, now: Instant) -> Self {
        Self {
            target,
            layout,
            hidden: false,
            devices: Default::default(),
            display: Default::default(),
            metrics: None,
            rows: Vec::new(),
            sample_at: now,
            last: None,
            revision: 0,
            painter: Default::default(),
            layer: Default::default(),
        }
    }
    fn keys(&mut self, [visible, performance]: [bool; 2]) {
        if visible {
            if !self.layout.bar && !self.layout.performance {
                self.layout.bar = true;
                self.hidden = false;
            } else {
                self.hidden = !self.hidden;
            }
        }
        if performance {
            self.layout.performance = self.hidden || !self.layout.performance;
            self.hidden = false;
        }
        if self.hidden {
            self.suspend();
        } else if !self.layout.performance {
            self.metrics = None;
            self.rows.clear();
        }
    }

    fn present(
        &mut self,
        now: Instant,
        settings: &Settings,
        power: &[Power],
        recorder: Option<&Controller>,
    ) -> bool {
        let w = &self.target;
        let l = &self.layout;
        if !l.monitor.is_empty() && !platform::overlay::available(w, &placement(l)) {
            self.suspend();
            return false;
        }
        let devices = if l
            .widgets
            .iter()
            .any(|k| matches!(k, Widget::Profile | Widget::Microphone | Widget::ChatMix))
        {
            self.devices.sample_for(&w.path, l.microphone.as_deref())
        } else {
            Default::default()
        };
        let clips = recorder
            .filter(|_| l.widgets.contains(&Widget::Clips))
            .map(Controller::snapshot);
        let values = Values::live(devices, power, clips.as_ref(), w, l, now);
        if l.performance && now >= self.sample_at {
            let csv = settings.game(&w.path).and_then(|g| g.csv.as_deref());
            self.rows = self
                .metrics
                .get_or_insert_with(Monitor::default)
                .sample(l, w.pid, csv);
            self.sample_at = now + Duration::from_millis(500);
        }
        let panel = self.display.panel(l, values, &self.rows, now);
        if panel.lines.is_empty() {
            self.layer.clear();
            self.last = None;
            return true;
        }
        if self.last.as_ref() != Some(&panel) {
            self.revision = self.revision.wrapping_add(1);
            self.last = Some(panel);
        }
        let frame = self.last.as_ref().unwrap();
        let visible = self.layer.update(
            w,
            placement(l),
            frame.size(),
            self.revision,
            |width, height| self.painter.draw(frame, width, height).into_raw(),
        );
        if !visible {
            self.suspend();
        }
        visible
    }
}

fn supervise(
    rx: mpsc::Receiver<Message>,
    tx: async_channel::Sender<Health>,
    claim: Claim,
    controller: Option<Controller>,
) {
    let mut settings = Settings::default();
    let mut session: Option<Session> = None;
    let mut power = Vec::new();
    let mut keys = Keys::default();
    let mut health = Health::default();
    let mut reported = health;
    loop {
        let message = if settings.enabled {
            match rx.recv_timeout(TICK) {
                Ok(msg) => Some(msg),
                Err(mpsc::RecvTimeoutError::Disconnected) => break,
                Err(mpsc::RecvTimeoutError::Timeout) => None,
            }
        } else {
            let Ok(msg) = rx.recv() else { break };
            Some(msg)
        };
        let now = Instant::now();
        match message {
            Some(Message::Shutdown) => break,
            Some(Message::Configure(next)) => {
                settings = *next;
                keys = Keys::default();
                session = None;
                power.clear();
                health = Health::default();
            }
            Some(Message::Power(p)) => power = p,
            Some(Message::Saved(w, title, text)) => {
                if let Some(s) = session.as_mut().filter(|s| s.target == w && !s.hidden) {
                    s.display.saved(now, title, text);
                }
            }
            None => {}
        }
        if settings.enabled {
            let pressed = keys.poll(&settings, &mut health, now);
            let active = platform::active();
            if session.as_ref().map(|s| &s.target) != active.as_ref() {
                // Discard the sampler, alert baseline and last frame even if
                // the new foreground window has exactly the same title.
                session = None;
                if let Some(target) = active {
                    let game = settings.game(&target.path);
                    if game.is_some() || pressed.contains(&true) {
                        let mut layout = settings.layout(game).clone();
                        if game.is_none() {
                            layout.bar = false;
                            layout.performance = false;
                        }
                        session = Some(Session::new(target, layout, now));
                    }
                }
            }
            health.unavailable = false;
            let mut current = None;
            if let Some(s) = &mut session {
                s.keys(pressed);
                if !s.hidden {
                    health.unavailable = !s.present(now, &settings, &power, controller.as_ref());
                    if !health.unavailable && s.layout.widgets.contains(&Widget::Clips) {
                        current = Some((s.target.clone(), now));
                    }
                }
            }
            *claim.lock().unwrap() = current;
        }
        if reported != health {
            reported = health;
            if tx.try_send(health).is_err() {
                break;
            }
        }
    }
}
