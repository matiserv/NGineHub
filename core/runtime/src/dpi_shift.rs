//! Temporary mouse sensitivity for a physical input binding. Only a driver
//! with an explicit volatile protocol opts in. A DPI slider is not sufficient.
use crate::{
    bindings::Device,
    device::{Connection, Error, Identity, Input, Origin, Setting, Settings, Storage, Unit, Value},
};
use std::{
    collections::HashMap,
    ops::RangeInclusive,
    sync::{
        Arc, LazyLock, Mutex, Weak,
        atomic::{AtomicBool, Ordering},
        mpsc::{self, Receiver, Sender, SyncSender, TryRecvError},
    },
    thread::{self, JoinHandle},
    time::Duration,
};

#[cfg(test)]
mod tests;

type Run = dyn Fn(u16, &Held) -> Result<(), Error> + Send + Sync;

/// One passive scan supplies a new set of eligible USB parents. The callback
/// runs only on a press, never in the raw input hook or while painting.
pub struct Source {
    range: RangeInclusive<u16>,
    run: Arc<Run>,
    single_stage: bool,
    session: u64,
}

impl Source {
    pub fn new(
        range: RangeInclusive<u16>,
        run: impl Fn(u16, &Held) -> Result<(), Error> + Send + Sync + 'static,
    ) -> Self {
        Self {
            range,
            run: Arc::new(run),
            single_stage: false,
            session: 0,
        }
    }

    /// Only a single software-controlled level can be restored unambiguously.
    pub fn require_single_stage(mut self) -> Self {
        self.single_stage = true;
        self
    }

    /// Dropping an engine's old connection must invalidate even an identical
    /// USB path and capability range on its next scan.
    pub fn session(mut self, session: u64) -> Self {
        self.session = session;
        self
    }

    /// A single current resolution or a device that reports only the active
    /// level. Never edits the stored list, linked axes or Windows pointer speed.
    pub fn live(range: RangeInclusive<u16>, connection: Arc<dyn Connection>) -> Self {
        Self::new(range, move |dpi, held| {
            shift(connection.as_ref(), dpi, held)
        })
    }
}

/// Owned by the input worker. Dropping this on release, focus loss or profile
/// switch wakes the device worker even when there is no further input.
#[must_use]
pub struct Hold {
    _release: Sender<()>,
    _owner: Arc<()>,
}

pub struct Held {
    release: Receiver<()>,
    connected: Arc<AtomicBool>,
    stopping: Arc<AtomicBool>,
}

impl Held {
    pub fn down(&self) -> bool {
        self.connected.load(Ordering::Acquire)
            && !self.stopping.load(Ordering::Acquire)
            && matches!(self.release.try_recv(), Err(TryRecvError::Empty))
    }

    /// Returns false if the original USB session has gone away. In that case
    /// even a matching instance on a subsequent scan must not receive a write.
    pub fn wait(&self) -> bool {
        while self.down() {
            let _ = self.release.recv_timeout(Duration::from_millis(100));
        }
        self.connected.load(Ordering::Acquire)
    }
}

struct Worker {
    queue: SyncSender<(u16, Receiver<()>)>,
    thread: JoinHandle<()>,
    stopping: Arc<AtomicBool>,
}

struct Entry {
    source: Source,
    connected: Arc<AtomicBool>,
    worker: Option<Worker>,
    owner: Weak<()>,
}

impl Drop for Entry {
    fn drop(&mut self) {
        self.connected.store(false, Ordering::Release);
    }
}

impl Entry {
    fn start(&mut self) -> Option<&Worker> {
        if self.worker.is_none() {
            let (queue, tasks) = mpsc::sync_channel(1);
            let connected = self.connected.clone();
            let stopping = Arc::new(AtomicBool::new(false));
            let stop = stopping.clone();
            let run = self.source.run.clone();
            let thread = thread::Builder::new()
                .name("DPI Shift".into())
                .spawn(move || {
                    for (dpi, release) in tasks {
                        let held = Held {
                            release,
                            connected: connected.clone(),
                            stopping: stop.clone(),
                        };
                        if held.down()
                            && let Err(error) = run(dpi, &held)
                        {
                            crate::trace::error("DPI Shift", error.message());
                        }
                    }
                })
                .ok()?;
            self.worker = Some(Worker {
                queue,
                thread,
                stopping,
            });
        }
        self.worker.as_ref()
    }
}

static DEVICES: LazyLock<Mutex<HashMap<Device, Entry>>> = LazyLock::new(Mutex::default);

/// Publish a complete snapshot, including an empty one after disconnection.
/// A duplicated instance is ambiguous, not another candidate to fall back to.
pub fn register(provider: &str, sources: impl IntoIterator<Item = (String, Source)>) {
    if !cfg!(windows) {
        return;
    }
    let mut next = HashMap::new();
    for (instance, source) in sources {
        if instance.len() == 32 && instance.bytes().all(|b| b.is_ascii_hexdigit()) {
            let key = Device {
                provider: provider.to_owned(),
                instance,
                mouse: true,
            };
            next.entry(key)
                .and_modify(|v| *v = None)
                .or_insert(Some(source));
        }
    }
    let mut devices = DEVICES.lock().unwrap_or_else(|e| e.into_inner());
    devices.retain(|d, entry| {
        d.provider != provider
            || next
                .get(d)
                .and_then(Option::as_ref)
                .is_some_and(|s| s.range == entry.source.range && s.session == entry.source.session)
    });
    for (device, source) in next {
        if let Some(source) = source {
            devices.entry(device).or_insert_with(|| Entry {
                source,
                connected: Arc::new(AtomicBool::new(true)),
                worker: None,
                owner: Weak::new(),
            });
        }
    }
}

pub fn options(device: &Device) -> Option<RangeInclusive<u16>> {
    Some(DEVICES.lock().ok()?.get(device)?.source.range.clone())
}

pub fn single_stage(device: &Device) -> bool {
    DEVICES
        .lock()
        .ok()
        .is_some_and(|d| d.get(device).is_some_and(|e| e.source.single_stage))
}

pub fn press(device: &Device, dpi: u16) -> Option<Hold> {
    let mut devices = DEVICES.lock().ok()?;
    let entry = devices.get_mut(device)?;
    if entry.owner.upgrade().is_some() || !entry.source.range.contains(&dpi) {
        return None;
    }
    let (release, rx) = mpsc::channel();
    entry.start()?.queue.try_send((dpi, rx)).ok()?;
    let owner = Arc::new(());
    entry.owner = Arc::downgrade(&owner);
    Some(Hold {
        _release: release,
        _owner: owner,
    })
}

/// Called only at binding worker shutdown. Do not exit the process with a
/// pending restore, and never wait for USB while holding the registry mutex.
pub fn drain() {
    let workers: Vec<_> = DEVICES
        .lock()
        .unwrap_or_else(|e| e.into_inner())
        .values_mut()
        .filter_map(|e| e.worker.take())
        .collect();
    for worker in workers {
        worker.stopping.store(true, Ordering::Release);
        drop(worker.queue);
        let _ = worker.thread.join();
    }
}

fn live_key(state: &Settings) -> Result<Setting, Error> {
    if state.storage != Storage::UntilReconnected
        || state.origin != Origin::Device
        || state.identity == Identity::Unknown
    {
        return Err(Error::Unavailable);
    }
    let level = match state.number(Setting::ActiveDpiStage) {
        Some(n @ 1..=255) => n as u8,
        // A live table with an invalid mask or the sniper slot selected
        // must never be treated as a single, freely editable resolution.
        None if state.number(Setting::DpiStageCount).is_none()
            && state.input(Setting::DpiStage(2)).is_none()
            && state.input(Setting::DpiStageColour(1)).is_none() =>
        {
            1
        }
        _ => return Err(Error::Unavailable),
    };
    if let Some(count) = state.number(Setting::DpiStageCount) {
        if !(1..=255).contains(&count)
            || u32::from(level) > count
            || state.not_reported.contains(&Setting::ActiveDpiStage)
            || state.not_reported.contains(&Setting::DpiStageCount)
        {
            return Err(Error::Unavailable);
        }
        // A stage change preserves all X/Y values. A manual selection during
        // the hold must not leave a modified (now inactive) slot behind.
        if count > 1 {
            return Ok(Setting::ActiveDpiStage);
        }
    }
    let key = Setting::DpiStage(level);
    if state.input(Setting::DpiStageVertical(level)).is_some()
        || state.not_reported.contains(&key)
        || state.number(key).is_none()
    {
        return Err(Error::Unavailable);
    }
    Ok(key)
}

fn nearest(input: &Input, dpi: u16) -> Option<u32> {
    let requested = u32::from(dpi);
    match input {
        Input::Range {
            min,
            max,
            step,
            unit: Unit::Dpi,
            ..
        } if *step > 0 && (*min..=*max).contains(&requested) => {
            let count = ((requested - min) + step / 2) / step;
            Some(min + count.min((max - min) / step) * step)
        }
        Input::Choice { options, .. } => options
            .iter()
            .map(|option| option.value)
            .min_by_key(|n| n.abs_diff(requested)),
        _ => None,
    }
}

fn same_target(snapshot: &Settings, current: &Settings, key: Setting) -> bool {
    live_key(current) == Ok(key)
        && current.identity == snapshot.identity
        && snapshot.same_profile(current)
        && current.dpi_slots == snapshot.dpi_slots
        && current.input(key) == snapshot.input(key)
        && (key != Setting::ActiveDpiStage
            || current
                .changed_from(snapshot)
                .into_iter()
                .chain(snapshot.changed_from(current))
                .all(|k| {
                    !matches!(
                        k,
                        Setting::DpiStage(_)
                            | Setting::DpiStageVertical(_)
                            | Setting::DpiStageCount
                    )
                }))
}

fn shift(device: &dyn Connection, dpi: u16, held: &Held) -> Result<(), Error> {
    let before = device.read()?;
    let key = live_key(&before)?;
    let input = before.input(key).ok_or(Error::Unavailable)?;
    let target = if key == Setting::ActiveDpiStage {
        let count = before
            .number(Setting::DpiStageCount)
            .ok_or(Error::Unavailable)?;
        (1..=count)
            .filter_map(|level| {
                let x = before.number(Setting::DpiStage(level as u8))?;
                let y = before
                    .number(Setting::DpiStageVertical(level as u8))
                    .unwrap_or(x);
                (x == y).then_some((level, x.abs_diff(dpi.into())))
            })
            .min_by_key(|(_, diff)| *diff)
            .map(|(level, _)| level)
    } else {
        nearest(input, dpi)
    }
    .ok_or(Error::Unavailable)?;
    let old = input.value();
    if old == Value::Number(target) {
        return Ok(());
    }
    let mut shifted = before.clone();
    if !shifted.set(key, Value::Number(target)) || shifted.changed_from(&before) != [key] {
        return Err(Error::Unavailable);
    }
    if !held.down() {
        return Ok(());
    }
    // A SET may reach the mouse just before a read-back timeout. Only keep
    // ownership if a fresh read confirms this exact change and profile.
    let read = match device.write(&before, &shifted) {
        Err(Error::NotConfirmed) => device.read()?,
        result => result?,
    };
    if !same_target(&shifted, &read, key) {
        return Err(Error::NotConfirmed);
    }
    if !held.wait() {
        return Ok(());
    }
    let now = device.read()?;
    if !same_target(&read, &now, key) {
        return Ok(());
    }
    // Patch the fresh snapshot, not an old copy of unrelated settings.
    let mut restore = now.clone();
    if !restore.set(key, old) || restore.changed_from(&now) != [key] {
        return Err(Error::ChangedMeanwhile);
    }
    if held.connected.load(Ordering::Acquire) {
        device.write(&now, &restore)?.confirm(&now, &restore)?;
    }
    Ok(())
}
