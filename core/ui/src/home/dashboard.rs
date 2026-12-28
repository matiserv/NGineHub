//! User-owned dashboard. Only presentation preferences live here. Pinning
//! never starts a driver and stores neither a serial number nor a device name.
use super::*;
use ngine_core::telemetry::{History, Metric, Snapshot};
use ngine_core::{
    adapters::interface_key,
    desk::{SyncClock, SyncFrame, SyncProfile},
    layout::Layout,
};
use serde::{Deserialize, Serialize};
use std::{
    collections::HashMap,
    fs::{self, File},
    io::{self, Read, Write},
    path::{Path, PathBuf},
    rc::Rc,
};

mod tiles;
mod view;

const MAX_WIDGETS: usize = 16;
const MAX_BYTES: u64 = 16 * 1024;
const VERSION: u8 = 1;

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
enum Kind {
    Lighting,
    Batteries,
    Actions,
    Devices,
    Pinned(String),
    Metric(Metric),
}

impl Kind {
    const STANDARD: [Self; 4] = [
        Self::Lighting,
        Self::Batteries,
        Self::Actions,
        Self::Devices,
    ];

    fn valid(&self) -> bool {
        match self {
            Self::Pinned(id) => {
                id.len() == 32
                    && id
                        .bytes()
                        .all(|c| c.is_ascii_hexdigit() && !c.is_ascii_uppercase())
            }
            _ => true,
        }
    }

    fn key(provider: &str, instance: Option<&str>) -> Option<String> {
        let instance = instance.filter(|id| !id.trim().is_empty())?;
        if provider.trim().is_empty() {
            return None;
        }
        Some(interface_key(&format!("{provider}\0{instance}")))
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct Widget {
    kind: Kind,
    /// With no explicit resize, use a responsive default. A manual width
    /// survives temporarily shrinking the window to fewer columns.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    span: Option<u8>,
}

impl Widget {
    fn new(kind: Kind) -> Self {
        Self { kind, span: None }
    }

    fn span(&self, columns: usize) -> usize {
        let default = match self.kind {
            Kind::Devices => 3,
            Kind::Actions if columns == 2 => 2,
            _ => 1,
        };
        usize::from(self.span.unwrap_or(default)).min(columns)
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct Grid {
    version: u8,
    /// Only the suggested battery card disappears when no reading exists.
    #[serde(default)]
    auto_battery: bool,
    widgets: Vec<Widget>,
}

impl Default for Grid {
    fn default() -> Self {
        Self {
            version: VERSION,
            auto_battery: true,
            widgets: Kind::STANDARD.into_iter().map(Widget::new).collect(),
        }
    }
}

#[derive(Clone)]
enum Edit {
    Add(Kind),
    Move(usize, usize),
    Resize(usize, u8),
    Remove(usize),
    Reset,
}

impl Grid {
    fn valid(&self) -> bool {
        self.version == VERSION
            && self.widgets.len() <= MAX_WIDGETS
            && self.widgets.iter().enumerate().all(|(i, widget)| {
                widget.span.is_none_or(|span| (1..=3).contains(&span))
                    && widget.kind.valid()
                    && !self.widgets[..i]
                        .iter()
                        .any(|other| other.kind == widget.kind)
            })
    }

    fn can_add(&self, kind: &Kind) -> bool {
        self.widgets.len() < MAX_WIDGETS
            && kind.valid()
            && !self.widgets.iter().any(|w| w.kind == *kind)
    }

    fn edit(&mut self, edit: Edit) {
        let n = self.widgets.len();
        let battery = |index: usize| {
            self.widgets
                .get(index)
                .is_some_and(|w| w.kind == Kind::Batteries)
        };
        let explicit = match &edit {
            Edit::Move(from, to) => from != to && *to < n && battery(*from),
            Edit::Resize(index, span) => (1..=3).contains(span) && battery(*index),
            Edit::Remove(index) => battery(*index),
            Edit::Add(kind) => *kind == Kind::Batteries && self.can_add(kind),
            _ => false,
        };
        if explicit {
            self.auto_battery = false;
        }
        match edit {
            Edit::Add(kind) if self.can_add(&kind) => self.widgets.push(Widget::new(kind)),
            Edit::Move(from, to) if from < n && to < n => {
                let widget = self.widgets.remove(from);
                self.widgets.insert(to, widget);
            }
            Edit::Resize(i, span) if i < n && (1..=3).contains(&span) => {
                self.widgets[i].span = Some(span)
            }
            Edit::Remove(i) if i < n => {
                self.widgets.remove(i);
            }
            Edit::Reset => *self = Self::default(),
            _ => {}
        }
    }

    fn hide_battery(&self, editing: bool, readings: usize) -> bool {
        !editing && self.auto_battery && readings == 0
    }

    fn metrics(&self) -> impl Iterator<Item = Metric> + '_ {
        self.widgets.iter().filter_map(|widget| match widget.kind {
            Kind::Metric(m) => Some(m),
            _ => None,
        })
    }

    fn path() -> io::Result<PathBuf> {
        Ok(ngine_platform::data_dir()?.join("dashboard.json"))
    }

    fn read(path: &Path) -> io::Result<Self> {
        let file = match File::open(path) {
            Err(e) if e.kind() == io::ErrorKind::NotFound => return Ok(Self::default()),
            result => result?,
        };
        let mut data = Vec::new();
        file.take(MAX_BYTES + 1).read_to_end(&mut data)?;
        if data.len() as u64 > MAX_BYTES {
            return Err(io::ErrorKind::InvalidData.into());
        }
        let grid: Self = serde_json::from_slice(&data)?;
        if !grid.valid() {
            return Err(io::ErrorKind::InvalidData.into());
        }
        Ok(grid)
    }

    fn save(&self, path: &Path, expected: &Grid) -> io::Result<()> {
        if !self.valid() {
            return Err(io::ErrorKind::InvalidInput.into());
        }
        let parent = path.parent().ok_or(io::ErrorKind::InvalidInput)?;
        fs::create_dir_all(parent)?;
        let guard = File::create(path.with_extension("lock"))?;
        guard.try_lock().map_err(io::Error::from)?;
        if Self::read(path)? != *expected {
            return Err(io::ErrorKind::AlreadyExists.into());
        }
        let mut temp = tempfile::NamedTempFile::new_in(parent)?;
        temp.write_all(&serde_json::to_vec_pretty(self)?)?;
        temp.as_file().sync_all()?;
        temp.persist(path).map_err(|e| e.error)?;
        Ok(())
    }
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Stage {
    Loading,
    Ready,
    ReadFailed,
    Saving,
    WriteFailed,
    Conflict,
    Saved,
}

/// Keep only the two small layouts across navigation. Storing a weak
/// reference lets the old view and its telemetry requests go away.
struct Pending {
    saved: Grid,
    draft: Grid,
    stage: Stage,
    owner: gpui::WeakEntity<Home>,
    ticket: Rc<()>,
}

impl gpui::Global for Pending {}

fn forget(cx: &mut App) {
    if cx.has_global::<Pending>() {
        cx.remove_global::<Pending>();
    }
}

pub(crate) fn dirty(_view: &gpui::AnyView, cx: &App) -> bool {
    cx.try_global::<Pending>()
        .is_some_and(|pending| pending.stage != Stage::Saving)
}

pub(crate) fn discard(view: &gpui::AnyView, cx: &mut App) {
    if !dirty(view, cx) {
        return;
    }
    forget(cx);
    if let Ok(home) = view.clone().downcast::<Home>() {
        home.update(cx, |home, _| {
            home.dashboard.draft = None;
            home.dashboard.stage = Stage::Ready;
        });
    }
}

pub(super) struct Dashboard {
    saved: Grid,
    draft: Option<Grid>,
    stage: Stage,
    preview: Option<SyncFrame>,
    readings: Snapshot,
    history: HashMap<Metric, History>,
    monitoring: bool,
    /// Następna klatka podglądu RGB jest już zamówiona.
    moving: bool,
}

impl Dashboard {
    #[cfg(debug_assertions)]
    pub(super) fn preview_dashboard(
        &mut self,
        edit: bool,
        sample: Option<(Snapshot, SyncProfile, Layout)>,
    ) {
        if let Some((readings, profile, layout)) = sample {
            self.readings = readings;
            self.preview = Some(SyncFrame::new(profile, layout, Vec::new(), 0));
            if self.draft.is_some() {
                return;
            }
            for (index, metric) in [Metric::CpuLoad, Metric::GpuLoad, Metric::Ram]
                .into_iter()
                .enumerate()
            {
                self.saved
                    .widgets
                    .insert(3 + index, Widget::new(Kind::Metric(metric)));
            }
        }
        if edit && self.draft.is_none() {
            self.draft = Some(self.saved.clone());
        }
    }

    pub(super) fn new(isolated: bool, cx: &mut Context<Home>) -> Self {
        let mut dashboard = Self {
            saved: Grid::default(),
            draft: None,
            stage: Stage::Ready,
            preview: None,
            readings: Snapshot::default(),
            history: HashMap::new(),
            monitoring: false,
            moving: false,
        };
        if cx.has_global::<Pending>() {
            let owner = cx.weak_entity();
            let pending = cx.global_mut::<Pending>();
            pending.owner = owner;
            dashboard.saved = pending.saved.clone();
            dashboard.draft = Some(pending.draft.clone());
            dashboard.stage = pending.stage;
        }
        if isolated {
            dashboard.preview = Some(SyncFrame::new(
                SyncProfile::default(),
                Layout::default(),
                Vec::new(),
                0,
            ));
        } else {
            dashboard.load(cx);
        }
        dashboard
    }

    fn load(&mut self, cx: &mut Context<Home>) {
        // Never rebase an unsaved draft on a newer file. Save compares the
        // original snapshot even after the user visited another panel.
        let reload = self.draft.is_none();
        if reload {
            self.stage = Stage::Loading;
        }
        cx.spawn(async move |home, cx| {
            let (grid, rgb) = cx
                .background_spawn(async move {
                    let grid = reload.then(|| Grid::path().and_then(|path| Grid::read(&path)));
                    let rgb = SyncProfile::load().ok().zip(Layout::load().ok());
                    (grid, rgb)
                })
                .await;
            let _ = home.update(cx, |home, cx| {
                let board = &mut home.dashboard;
                board.preview =
                    rgb.map(|(profile, layout)| SyncFrame::new(profile, layout, Vec::new(), 0));
                match grid {
                    Some(Ok(grid)) => {
                        board.saved = grid;
                        board.stage = Stage::Ready;
                    }
                    Some(Err(_)) => board.stage = Stage::ReadFailed,
                    None => {}
                }
                cx.notify();
            });
        })
        .detach();
    }

    fn grid(&self) -> &Grid {
        self.draft.as_ref().unwrap_or(&self.saved)
    }

    fn remember(&self, cx: &mut Context<Home>) {
        let Some(draft) = self.draft.as_ref().filter(|draft| **draft != self.saved) else {
            forget(cx);
            return;
        };
        let pending = Pending {
            saved: self.saved.clone(),
            draft: draft.clone(),
            stage: self.stage,
            owner: cx.weak_entity(),
            ticket: Rc::new(()),
        };
        cx.set_global(pending);
    }

    fn sample(&mut self, snapshot: Snapshot) {
        let grid = self.draft.as_ref().unwrap_or(&self.saved);
        for metric in grid.metrics() {
            self.history
                .entry(metric)
                .or_default()
                .observe(&snapshot, metric);
        }
        self.readings = snapshot;
    }
}

impl Home {
    /// Mapa świateł pokazuje tę samą chwilę efektu co urządzenia.
    fn animate(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        const PAUSE: std::time::Duration = std::time::Duration::from_millis(33);
        let isolated = self.isolated;
        let shown = self.dashboard.grid();
        let shown = shown.widgets.iter().any(|w| w.kind == Kind::Lighting);
        let Some(preview) = &mut self.dashboard.preview else {
            return;
        };
        if !shown || !preview.profile.enabled || !preview.animated() {
            return;
        }
        // GPUI zwalnia zegar razem z wejściem i dźwiękiem po zejściu ze strony.
        let clock = window.use_keyed_state("dashboard-clock", cx, |_, _| {
            std::cell::RefCell::new(SyncClock::default())
        });
        let mut clock = clock.read(cx).borrow_mut();
        let frame = if isolated {
            Some(clock.frame_for(preview.profile))
        } else {
            clock.frame()
        };
        match frame {
            Some(frame) => *preview = frame,
            None => preview.profile.enabled = false,
        }
        drop(clock);
        if !std::mem::replace(&mut self.dashboard.moving, true) {
            crate::motion::after(PAUSE, window, cx, |home, cx| {
                home.dashboard.moving = false;
                cx.notify();
            });
        }
    }

    fn monitor(&mut self, cx: &mut Context<Self>) {
        let board = &mut self.dashboard;
        let grid = board.draft.as_ref().unwrap_or(&board.saved);
        board
            .history
            .retain(|metric, _| grid.metrics().any(|m| m == *metric));
        if self.isolated || board.monitoring || grid.metrics().next().is_none() {
            return;
        }
        board.monitoring = true;
        cx.spawn(async move |home, cx| {
            loop {
                let Ok(metrics) = home.update(cx, |home, _| {
                    let metrics: Vec<_> = home.dashboard.grid().metrics().collect();
                    if metrics.is_empty() {
                        home.dashboard.monitoring = false;
                        home.dashboard.readings = Snapshot::default();
                    }
                    metrics
                }) else {
                    break;
                };
                if metrics.is_empty() {
                    break;
                }
                let readings = cx
                    .background_spawn(async move { Snapshot::sample(metrics) })
                    .await;
                if home
                    .update(cx, |home, cx| {
                        home.dashboard.sample(readings);
                        cx.notify();
                    })
                    .is_err()
                {
                    break;
                }
                cx.background_executor()
                    .timer(std::time::Duration::from_secs(1))
                    .await;
            }
        })
        .detach();
    }

    fn edit(&mut self, change: Edit, cx: &mut Context<Self>) {
        if self.dashboard.stage != Stage::Saving
            && let Some(grid) = &mut self.dashboard.draft
        {
            grid.edit(change);
            self.expanded = None;
            self.dashboard.remember(cx);
        }
    }

    fn save_dashboard(&mut self, cx: &mut Context<Self>) {
        let board = &mut self.dashboard;
        let Some(next) = board.draft.clone() else {
            return;
        };
        if board.stage == Stage::Saving || !next.valid() {
            return;
        }
        if self.isolated || next == board.saved {
            forget(cx);
            board.saved = next;
            board.draft = None;
            board.stage = Stage::Ready;
            return;
        }
        board.stage = Stage::Saving;
        board.remember(cx);
        let ticket = cx.global::<Pending>().ticket.clone();
        let expected = board.saved.clone();
        cx.spawn(async move |_, cx| {
            let result = cx
                .background_spawn(async move { next.save(&Grid::path()?, &expected) })
                .await;
            cx.update(|cx| {
                let Some(pending) = cx
                    .try_global::<Pending>()
                    .filter(|p| Rc::ptr_eq(&p.ticket, &ticket))
                else {
                    return;
                };
                let owner = pending.owner.clone();
                let stage = match result {
                    Ok(()) => Stage::Saved,
                    Err(e) if e.kind() == io::ErrorKind::AlreadyExists => Stage::Conflict,
                    Err(_) => Stage::WriteFailed,
                };
                if stage == Stage::Saved {
                    forget(cx);
                } else {
                    cx.global_mut::<Pending>().stage = stage;
                }
                // This may be a newly mounted Home or no Home at all.
                let _ = owner.update(cx, |home, cx| {
                    let board = &mut home.dashboard;
                    board.stage = stage;
                    if stage == Stage::Saved
                        && let Some(grid) = board.draft.take()
                    {
                        board.saved = grid;
                    }
                    cx.notify();
                });
            });
        })
        .detach();
    }
}

fn columns(width: f32) -> usize {
    if width >= 1320. {
        3
    } else if width >= 970. {
        2
    } else {
        1
    }
}

#[cfg(test)]
mod tests;
