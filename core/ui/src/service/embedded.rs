//! A single hardware owner shared by the device panel, notifications and
//! lighting. Only the host talks to the desktop and schedules deferred saves.
use super::*;
use crate::{Collect, Navigation, Reading};
use async_channel::Sender;
use gpui::{Entity, Global, QuitMode, Task};
use ngine_core::{
    desk::{ProfileCache, SyncProfile},
    layout::{Layout, LayoutCache},
    lights::{Looks, LooksCache},
};
use std::{sync::Arc, time::Duration};

mod tray;

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Update {
    Unchanged,
    Changed,
    Save,
}

#[derive(Clone, Copy, Default, PartialEq, Eq)]
pub struct TrayState {
    pub connected: bool,
    pub muted: Option<bool>,
    pub can_toggle: bool,
    pub battery: Option<(u8, bool)>,
}

/// In-process device workers own their protocol and receive ordinary data
/// events. No window handle or render callback is available to the worker.
pub trait DeviceService: Sized + 'static {
    type Event: Send + 'static;
    fn integration() -> &'static Integration;
    fn create(events: Sender<Self::Event>) -> Self;
    fn devices(service: Option<&Self>) -> Vec<Device>;
    fn batteries(&self) -> Vec<Reading>;
    fn status(&self) -> TrayState;
    fn toggle_mute() -> Self::Event;
    fn sync(profile: SyncProfile, layout: Arc<Layout>) -> Self::Event;
    fn looks(looks: Looks) -> Self::Event;
    fn handle(&mut self, event: Self::Event) -> Update;
    fn flush(&mut self);
    fn shutdown(&mut self);
}

struct Worker<S> {
    driver: S,
    pending: Option<Task<()>>,
}
struct Session<S: 'static>(Entity<Worker<S>>);
impl<S: 'static> Global for Session<S> {}

fn service<S: DeviceService>(cx: &App) -> Option<&S> {
    cx.try_global::<Session<S>>()
        .map(|session| &session.0.read(cx).driver)
}

pub fn devices<S: DeviceService>(cx: &App) -> Vec<Device> {
    S::devices(service::<S>(cx))
}

pub fn mount<S: DeviceService>(
    integration: &'static Integration,
    tab: Option<&str>,
    cx: &mut App,
) -> crate::panel::PanelView {
    device_panel::mount_from(
        integration,
        devices::<S>,
        tab,
        Vec::new(),
        cx,
    )
}

pub fn batteries<S: DeviceService>(cx: &App) -> Collect {
    let readings = service::<S>(cx).map(S::batteries).unwrap_or_default();
    Box::new(move || Box::new(readings.into_iter()))
}

pub fn start<S: DeviceService>(nav: Navigation, cx: &mut App) {
    if cx.has_global::<Session<S>>() {
        return;
    }
    let entry = S::integration();
    let (events, inbox) = async_channel::unbounded();
    let mut tray = tray::Tray::new::<S>(entry, nav.clone(), events.clone())
        .inspect_err(|error| ngine_core::trace::error("service tray", error))
        .ok();
    if tray.is_some() {
        cx.set_quit_mode(QuitMode::Explicit);
    } else {
        nav.show(entry.id);
    }
    let worker = cx.new(|_| Worker {
        driver: S::create(events.clone()),
        pending: None,
    });
    watch_lighting::<S>(events, cx);
    cx.set_global(Session(worker.clone()));
    cx.on_app_quit(|cx| {
        let worker = cx.global::<Session<S>>().0.clone();
        worker.update(cx, |worker, _| {
            worker.pending = None;
            worker.driver.shutdown();
        });
        std::future::ready(())
    })
    .detach();
    cx.spawn(async move |cx| {
        while let Ok(event) = inbox.recv().await {
            worker.update(cx, |worker, cx| {
                match worker.driver.handle(event) {
                    Update::Unchanged => return,
                    Update::Save => {
                        // Dropping the previous GPUI task cancels its timer.
                        worker.pending = Some(cx.spawn(async move |worker, cx| {
                            cx.background_executor()
                                .timer(Duration::from_millis(400))
                                .await;
                            let _ = worker.update(cx, |worker, _| worker.driver.flush());
                        }));
                    }
                    Update::Changed => {}
                }
                cx.notify();
                if let Some(tray) = &mut tray {
                    tray.update(worker.driver.status());
                }
            });
        }
    })
    .detach();
}

fn watch_lighting<S: DeviceService>(events: Sender<S::Event>, cx: &App) {
    let executor = cx.background_executor().clone();
    cx.background_executor()
        .spawn(async move {
            let mut last = SyncProfile::default();
            let mut looks = Looks::new();
            let mut saved = LooksCache::default();
            let mut layout = Arc::new(Layout::default());
            let mut layouts = LayoutCache::default();
            let mut cache = ProfileCache::default();
            while !events.is_closed() {
                if *saved.current() != looks {
                    looks.clone_from(saved.current());
                    if events.send(S::looks(looks.clone())).await.is_err() {
                        break;
                    }
                }
                let current = cache.current();
                let changed = current.enabled && layouts.current() != layout.as_ref();
                if current != last || changed {
                    if changed {
                        layout = Arc::new(layouts.current().clone());
                    }
                    if events.send(S::sync(current, layout.clone())).await.is_err() {
                        break;
                    }
                    last = current;
                }
                executor.timer(Duration::from_millis(250)).await;
            }
        })
        .detach();
}
