//! Trusted hub side of NgineApp. All mutable routes are derived from the
//! current inventory and the granted capabilities, never from client paths.
mod audio;
mod channels;
mod devices;
mod images;
mod playback;
use images::{download, frames};
mod lighting;
mod media;
mod profiles;
mod system;
#[cfg(test)]
mod tests;
use crate::{Inventory, Report};
use gpui::{App, Global};
use ngine_core::{
    device::{self, Connection, Settings},
    mobile::{
        self, Access, Action, Call, Request, Server,
        model::{self, Failure, Item, Result, token},
    },
    t,
};
use serde_json::{Value, json};
use std::{collections::HashMap, net::Ipv4Addr, sync::Arc};

pub(crate) struct Bridge {
    pub server: Option<Server>,
    pub failed: bool,
    tools: devices::Sessions,
    playback: playback::Cache,
    locals: HashMap<String, Vec<lighting::Local>>,
    tx: async_channel::Sender<Request>,
    revision: u64,
    preview: Option<lighting::Preview>,
    cache: HashMap<String, Settings>,
    generation: u64,
}
impl Global for Bridge {}
pub(crate) fn switch(ip: Option<Ipv4Addr>, cx: &mut App) -> std::io::Result<()> {
    let b = cx.global_mut::<Bridge>();
    let next = ip.map(|ip| Server::start(ip, b.tx.clone())).transpose()?;
    mobile::configure(ip)?;
    b.server = next;
    b.failed = false;
    b.tools = Default::default();
    b.playback.clear();
    b.locals.clear();
    b.cache.clear();
    cancel_preview(None, cx);
    Ok(())
}
pub(crate) use lighting::cancel_preview;
pub(crate) fn start(cx: &mut App) {
    if cx.has_global::<Bridge>() {
        return;
    }
    let (tx, rx) = async_channel::bounded::<Request>(12);
    let initial =
        mobile::configured().and_then(|ip| ip.map(|ip| Server::start(ip, tx.clone())).transpose());
    cx.set_global(Bridge {
        failed: initial.is_err(),
        server: initial.ok().flatten(),
        tx,
        tools: Default::default(),
        playback: Default::default(),
        locals: Default::default(),
        revision: std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap_or_default()
            .as_micros() as u64,
        preview: None,
        cache: Default::default(),
        generation: 0,
    });
    cx.on_app_quit(|cx| {
        cancel_preview(None, cx);
        let b = cx.global_mut::<Bridge>();
        b.server = None;
        b.tx.close();
        std::future::ready(())
    })
    .detach();
    // A single consumer keeps writes in order across concurrent phones. HID,
    // named pipes and the recording library always run off the event loop.
    cx.spawn(async move |cx| {
        while let Ok(req) = rx.recv().await {
            if !req.active() {
                continue;
            }
            if let Call::Media(ref id) = req.call {
                let (clip, cache) = cx.update(|cx| {
                    (
                        media::lookup(cx, id, &req.access),
                        cx.global::<Bridge>().playback.clone(),
                    )
                });
                let timer = cx
                    .background_executor()
                    .timer(std::time::Duration::from_secs(8));
                cx.background_executor()
                    .spawn(async move {
                        match clip.and_then(|clip| cache.open(&req, clip)) {
                            Some(file) if req.active() => req.media(file),
                            _ => req.respond(404, json!({"error":"missing"})),
                        }
                        timer.await;
                        cache.expire();
                    })
                    .detach();
                continue;
            }
            let mut work = cx.update(|cx| collect(&req, cx));
            if matches!(req.call, Call::Render(_)) {
                cx.background_executor()
                    .spawn(async move {
                        match work.execute(&req) {
                            Ok(Response::Json(value)) => req.respond(200, value),
                            Err(Failure::Conflict) => req.respond(409, json!({"error":"conflict"})),
                            _ => req.respond(400, json!({"error":"invalid"})),
                        }
                    })
                    .detach();
                continue;
            }
            let Some((req, result)) = cx
                .background_executor()
                .spawn(async move {
                    match work.execute(&req) {
                        Ok(Response::State(items, revision)) => {
                            req.snapshot(revision, items);
                            None
                        }
                        Ok(Response::Json(value)) => {
                            req.respond(200, value);
                            None
                        }
                        result => Some((req, result)),
                    }
                })
                .await
            else {
                continue;
            };
            cx.update(|cx| finish(req, result, cx));
        }
    })
    .detach();
}

fn device_icon(element: ngine_core::layout::Element) -> &'static str {
    use ngine_core::layout::Element::*;
    match element {
        Mouse => "mouse",
        Keyboard => "keyboard",
        Headset => "headset",
        Gamepad | Wheel => "controller",
        Speakers | Microphone => "audio",
        Monitor => "display",
        Mousepad | Strip => "rgb",
        Motherboard => "motherboard",
        Ram => "ram",
        Fan => "fan",
        Gpu | Case => "other",
    }
}

fn id(r: &Report) -> String {
    token(&format!(
        "{}|{}|{}",
        r.entry.id,
        r.device.kind.id(),
        r.device.instance.as_deref().unwrap_or(&r.device.name)
    ))
}
fn devices(cx: &App) -> Vec<(String, crate::DeviceItem)> {
    crate::device_items(cx)
        .iter()
        .filter(|d| d.connected)
        .map(|d| (id(&d.report), d.clone()))
        .collect()
}
pub(super) fn candidates(cx: &App) -> Vec<(String, String)> {
    devices(cx)
        .into_iter()
        .map(|(id, d)| (id, d.name))
        .collect()
}

enum Response {
    State(Vec<Item>, u64),
    Device(Box<devices::ResultData>),
    Json(Value),
    Lights,
    Image(ngine_core::desk::media::Clip),
    Channels(channels::Report),
    RefreshProfiles,
    UpdatedBase(String, u64, Box<Settings>, Failure),
    Message(&'static str, &'static str),
    Ui,
}
type Outcome = Result<Response>;
fn saved() -> Outcome {
    Ok(Response::Message("saved", t!("mobile.saved")))
}
fn applied() -> Outcome {
    Ok(Response::Message("applied", t!("mobile.applied")))
}
fn requested() -> Outcome {
    Ok(Response::Message("applied", t!("mobile.requested")))
}
fn version(value: &impl serde::Serialize) -> String {
    token(&serde_json::to_string(value).expect("serializable settings"))
}
fn access(req: &Request) -> Result {
    req.active().then_some(()).ok_or(Failure::Denied)
}

struct Hardware {
    id: String,
    instance: String,
    generation: u64,
    element: ngine_core::layout::Element,
    handle: Arc<dyn Connection>,
}
struct Work {
    channels: Option<Result<channels::Job>>,
    locals: Vec<lighting::Local>,
    tools: devices::Sessions,
    art: Option<crate::DeviceItem>,
    revision: u64,
    items: Vec<Item>,
    device: Option<Hardware>,
    decks: Vec<(String, String, ngine_core::bindings::Device)>,
    input_devices: Vec<ngine_core::bindings::Device>,
    clips: Option<ngine_core::moments::Controller>,
    lighting: Option<lighting::Snapshot>,
}
fn collect(req: &Request, cx: &mut App) -> Work {
    let access = &req.access;
    let generation = cx.global::<Inventory>().generation;
    let render = if let Call::Render(ref a) = req.call {
        Some(a)
    } else {
        None
    };
    let registry =
        if render.is_some_and(|a| a.action != "art" && !a.target.starts_with("rgb-device-")) {
            vec![]
        } else {
            devices(cx)
        };
    let counts = registry.iter().fold(HashMap::new(), |mut m, (id, _)| {
        *m.entry(id.clone()).or_insert(0usize) += 1;
        m
    });
    let b = cx.global_mut::<Bridge>();
    b.revision = b.revision.wrapping_add(1);
    if b.generation != generation {
        b.generation = generation;
        b.tools = Default::default();
        b.cache.clear();
        b.locals.clear();
    }
    if matches!(&req.call, Call::Action(a) if a.target.starts_with("clip-")) {
        b.playback.clear();
    }
    let mut work = Work {
        channels: None,
        locals: Vec::new(),
        tools: b.tools.clone(),
        art: None,
        revision: b.revision,
        device: None,
        items: vec![],
        decks: vec![],
        input_devices: profiles::inputs(cx, req),
        clips: None,
        lighting: None,
    };
    let mut factories = HashMap::new();
    for (key, d) in registry {
        if !access.permits(&key) || counts[&key] != 1 {
            continue;
        }
        let local_id = format!("rgb-device-{key}");
        let need_lights = match &req.call {
            Call::State => true,
            Call::Action(a) | Call::Render(a) => a.target.starts_with(&local_id),
            _ => false,
        };
        if need_lights && !d.detection_only {
            if !cx.global::<Bridge>().locals.contains_key(&key) {
                let mut local = Vec::new();
                for report in &d.functions {
                    let Some(instance) =
                        report.device.instance.as_deref().filter(|s| !s.is_empty())
                    else {
                        continue;
                    };
                    if (report.entry.isolated)() {
                        continue;
                    }
                    let Some(factory) = report.entry.controls else {
                        continue;
                    };
                    let list = factories.entry(report.entry.id).or_insert_with(|| {
                        let mut list = factory(cx);
                        for dev in &mut list {
                            crate::wear::attach(dev, cx);
                        }
                        list
                    });
                    let mut matching = list
                        .iter()
                        .filter(|dev| dev.instance == instance && dev.kind == report.device.kind);
                    let Some(dev) = matching.next().filter(|_| matching.next().is_none()) else {
                        continue;
                    };
                    let target = if local.is_empty() {
                        local_id.clone()
                    } else {
                        format!("{local_id}-{}", token(report.device.kind.id()))
                    };
                    if let Some(card) =
                        lighting::Local::from_device(target, &d, dev, report.entry, cx)
                        && local.iter().all(|e: &lighting::Local| e.key != card.key)
                    {
                        local.push(card);
                    }
                }
                cx.global_mut::<Bridge>().locals.insert(key.clone(), local);
            }
            if let Some(cards) = cx.global::<Bridge>().locals.get(&key) {
                work.locals.extend(cards.iter().cloned())
            }
        }
        if let Some(a) = render {
            if a.target == key && a.action == "art" {
                work.art = Some(d);
            }
            continue;
        }
        let r = &d.report;
        let mut item = Item::new(&key, "device", &d.name, d.description());
        item.icon = Some(device_icon(r.device.kind.art()));
        devices::art_field(&mut item, &d);
        if let Some(b) = d.battery(cx) {
            item.read("battery", t!("osd.battery"), b.percent)["unit"] = "%".into();
            if let Some(charging) = b.charging {
                item.read("charging", t!("osd.charging"), charging);
            }
        }
        let instance = r.device.instance.as_deref().unwrap_or("");
        let inspectable =
            !instance.is_empty() && (r.entry.controls.is_some()) && !(r.entry.isolated)();
        if inspectable {
            if let Some(settings) = cx.global::<Bridge>().cache.get(&key) {
                let can_write = if settings.storage == device::Storage::Device {
                    access.hardware
                } else {
                    access.control
                };
                model::controls(&mut item, settings, can_write);
                devices::decorate(
                    &mut item,
                    settings,
                    &cx.global::<Bridge>().tools,
                    req,
                    generation,
                );
            }
            if !item.actions.iter().any(|op| op["id"] == "stop") {
                item.action("inspect", t!("mobile.inspect"), false, false);
            }
            if let Call::Action(ref a) = req.call
                && a.target == key
                && !matches!(a.action.as_str(), "stop" | "advance" | "keep")
                && item.check(a).is_ok()
                && let Some(factory) = r.entry.controls
            {
                let mut matching = factory(cx)
                    .into_iter()
                    .filter(|dev| dev.instance == instance && dev.kind == r.device.kind);
                if let Some(mut dev) = matching.next()
                    && matching.next().is_none()
                    && let Some(handle) = {
                        crate::wear::attach(&mut dev, cx);
                        dev.connection
                    }
                {
                    work.device = Some(Hardware {
                        id: key.clone(),
                        instance: instance.into(),
                        generation,
                        handle,
                        element: r.device.kind.art(),
                    });
                }
            }
        }
        if access.profiles
            && let Some(deck) = crate::bindings::device(r)
        {
            work.decks.push((key, d.name, deck));
        }
        work.items.push(item);
    }
    if access.clips && render.is_none_or(|a| a.target.starts_with("clip-")) {
        work.clips = crate::moments::observer(cx);
    }
    if matches!(req.call, Call::State)
        || render.is_some_and(|a| a.target.starts_with("rgb-") || a.target.starts_with("scene-"))
    {
        work.lighting = lighting::snapshot(cx, req);
    }
    if let Call::Action(a) = &req.call
        && a.target.starts_with("rgb-channel-")
    {
        work.channels = Some(channels::prepare(cx, req, a));
    }
    if matches!(req.call, Call::State) {
        channels::items(cx, access, &mut work.items);
        media::overlay_items(cx, access, &mut work.items);
        system::ui_items(cx, access, &mut work.items);
    }
    work
}

impl Work {
    fn execute(&mut self, req: &Request) -> Outcome {
        access(req)?;
        match &req.call {
            Call::State => {
                if let Some(snapshot) = &self.lighting {
                    lighting::items(snapshot, &req.access, &mut self.items);
                }
                for local in &self.locals {
                    local.add(&req.access, &mut self.items);
                }
                system::items(&req.access, &mut self.items);
                audio::items(&req.access, &mut self.items);
                if let Some(clips) = &self.clips {
                    media::items(clips, &mut self.items)
                }
                for (id, name, deck) in &self.decks {
                    profiles::items(id, name, deck, &req.access, &mut self.items);
                }
                Ok(Response::State(
                    std::mem::take(&mut self.items),
                    self.revision,
                ))
            }
            Call::Action(a) => {
                if let Some(job) = self.channels.take() {
                    return job?.execute(req);
                }
                if let Some(local) = self.locals.iter().find(|l| l.id == a.target) {
                    return local.run(req, a);
                }
                if a.target == "rgb-live" && a.action == "image" {
                    if !req.access.control || !req.access.devices.is_empty() {
                        return Err(Failure::Denied);
                    }
                    let (path, _) = req.upload().ok_or(Failure::Invalid)?;
                    return crate::preferences::media::decode(path)
                        .map(Response::Image)
                        .map_err(|_| Failure::Invalid);
                }
                if let Some(item) = self.items.iter().find(|i| i.id == a.target) {
                    return devices::act(item, self.device.take(), req, a, &self.tools);
                }
                if a.target.starts_with("profile-") || a.target.starts_with("macro-") {
                    return profiles::act(&self.decks, &self.input_devices, req, a);
                }
                if a.target.starts_with("clip-") {
                    return media::act(self.clips.as_ref().ok_or(Failure::Denied)?, req, a);
                }
                if a.target.starts_with("audio-") {
                    return audio::act(req, a);
                }
                if a.target.starts_with("screen-")
                    || a.target.starts_with("extension-")
                    || a.target.starts_with("integration-power-")
                {
                    return system::act(req, a);
                }
                Ok(Response::Ui)
            }
            Call::Render(a) => {
                if a.target.starts_with("audio-editor-eq-") {
                    return audio::render(req, a);
                }
                if a.target.starts_with("clip-") {
                    return media::render(self.clips.as_ref().ok_or(Failure::Denied)?, req, a);
                }
                if a.target.starts_with("screen-") {
                    return system::render(req, a);
                }
                if let Some(local) = self.locals.iter().find(|l| l.id == a.target) {
                    return local.run(req, a);
                }
                if let Some(d) = &self.art {
                    return devices::render(d, req, a);
                }
                lighting::render(self.lighting.as_ref().ok_or(Failure::Denied)?, req, a)
            }
            Call::Delta(_) | Call::Media(_) => Err(Failure::Invalid),
        }
    }
}

fn finish(req: Request, mut result: Outcome, cx: &mut App) {
    if !req.active() {
        return;
    }
    if let Ok(Response::Image(clip)) = result {
        let Call::Action(a) = &req.call else { return };
        result = lighting::act(cx, &req, a, Some(clip));
    }
    if matches!(result, Ok(Response::Ui))
        && let Call::Action(a) = &req.call
    {
        result = if a.target.starts_with("overlay") {
            media::overlay_act(cx, &req, a)
        } else if a.target == "clip-recorder" {
            media::consent(cx, &req, a)
        } else if a.target.starts_with("hub") {
            system::ui_act(cx, &req, a)
        } else {
            lighting::act(cx, &req, a, None)
        };
    }
    if let Ok(Response::UpdatedBase(id, generation, s, reason)) = result {
        if generation == cx.global::<Inventory>().generation {
            cx.global_mut::<Bridge>().cache.insert(id, *s);
        }
        result = Err(reason);
    }
    let (status, message) = match result {
        Ok(Response::UpdatedBase(..)) => unreachable!(),
        Ok(Response::State(..)) => unreachable!("snapshots are delivered off-thread"),
        Ok(Response::Json(value)) => return req.respond(200, value),
        Ok(Response::Image(_)) => unreachable!(),
        Ok(Response::Lights) => {
            crate::lighting::gallery::refresh_favorites(cx);
            crate::device_panel::reload(cx);
            ("saved", t!("mobile.saved"))
        }
        Ok(Response::Channels(report)) => return channels::finish(report, req, cx),
        Ok(Response::Device(data)) => return devices::finish(*data, req, cx),
        Ok(Response::RefreshProfiles) => {
            crate::bindings::refresh(cx, false);
            ("saved", t!("mobile.saved"))
        }
        Ok(Response::Message(status, message)) => (status, message),
        Err(Failure::Conflict) => ("conflict", t!("mobile.conflict")),
        Err(Failure::Denied) => ("rejected", t!("mobile.denied")),
        Err(Failure::Invalid) => ("rejected", t!("mobile.invalid")),
        Err(Failure::Unknown) => ("unconfirmed", t!("mobile.unknown")),
        _ => ("error", t!("mobile.failed")),
    };
    req.respond(200, json!({"status":status,"message":message}));
}
