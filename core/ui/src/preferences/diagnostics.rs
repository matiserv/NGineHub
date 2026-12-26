//! Dziennik bieżącego procesu. Do bufora trafiają tylko kategorie i liczniki.
//! Nie przyjmujemy opisów błędów, nazw ani danych przekazanych przez urządzenia.

use super::*;
use crate::{DetectedDevice, Inventory};
use ngine_core::openrgb::StartError;
use std::collections::VecDeque;
use std::fmt::Write as _;
use std::sync::Mutex;

const HISTORY_LIMIT: usize = 20;
const REPORT_LIMIT: usize = 4096;
const ISSUE_FORM: &str = "https://github.com/matiserv/NGineHub/issues/new?template=bug_report.yml";

#[derive(Clone, Copy, Default, PartialEq)]
struct Devices {
    total: usize,
    rgb: usize,
}

impl Devices {
    fn count<'a>(devices: impl Iterator<Item = &'a DetectedDevice>) -> Self {
        let mut counts = Self::default();
        for device in devices {
            counts.total += 1;
            counts.rgb += usize::from(device.shared_rgb);
        }
        counts
    }

    fn inventory(inventory: &Inventory) -> Self {
        Self::count(inventory.reports.iter().map(|report| &report.device))
    }
}

#[derive(Clone, Copy, PartialEq)]
enum Event {
    Scan(Devices),
    Package(OpenRgbPackage),
    ServerReady,
    ServerFailed,
    PackageFailed,
    Sync { enabled: bool, pc: bool },
    EngineFailed,
    ControllerFailed,
    ExtensionFailed,
    NoTarget,
}

impl Event {
    fn describe(self) -> String {
        match self {
            Self::Scan(Devices { total, rgb }) => {
                format!("scan devices={total} rgb_candidates={rgb}")
            }
            Self::Package(state) => format!("openrgb package={state:?}"),
            Self::ServerReady => "openrgb server ready".into(),
            Self::ServerFailed => "openrgb server start failed".into(),
            Self::PackageFailed => "openrgb package error".into(),
            Self::Sync { enabled, pc } => format!("shared_rgb enabled={enabled} pc={pc}"),
            Self::EngineFailed => "rgb engine start failed".into(),
            Self::ControllerFailed => "rgb controller error".into(),
            Self::ExtensionFailed => "rgb extension error".into(),
            Self::NoTarget => "rgb target missing".into(),
        }
    }
}

struct Entry {
    last: Instant,
    event: Event,
    repeats: u16,
}

#[derive(Default)]
struct Journal(VecDeque<Entry>);

impl Journal {
    fn push(&mut self, event: Event, now: Instant) {
        if let Some(last) = self.0.back_mut()
            && last.event == event
        {
            last.last = now;
            last.repeats = last.repeats.saturating_add(1);
            return;
        }
        if self.0.len() == HISTORY_LIMIT {
            self.0.pop_front();
        }
        self.0.push_back(Entry {
            last: now,
            event,
            repeats: 1,
        });
    }

    fn append(&self, out: &mut String, now: Instant) {
        out.push_str("Recent events (oldest first, approximate age)\n");
        if self.0.is_empty() {
            out.push_str("none\n");
        }
        for entry in &self.0 {
            let age = match now.saturating_duration_since(entry.last).as_secs() {
                0..=9 => "<10s",
                10..=59 => "<1m",
                60..=299 => "<5m",
                300..=1799 => "<30m",
                _ => "30m+",
            };
            let _ = write!(out, "{age}  {}", entry.event.describe());
            if entry.repeats > 1 {
                let _ = write!(out, " (x{})", entry.repeats);
            }
            out.push('\n');
        }
    }
}

static JOURNAL: Mutex<Journal> = Mutex::new(Journal(VecDeque::new()));

fn record(event: Event) {
    if let Ok(mut log) = JOURNAL.lock() {
        log.push(event, Instant::now());
    }
}

/// Wykorzystujemy istniejące powiadomienia GPUI, bez timera i ponownych skanów.
pub(crate) fn monitor(cx: &mut App) {
    cx.observe_global::<Inventory>(|cx| {
        let inventory = cx.global::<Inventory>();
        if inventory.scanned && !inventory.scanning {
            record(Event::Scan(Devices::inventory(inventory)));
        }
    })
    .detach();
    cx.observe_global::<OpenRgbPackage>(|cx| {
        record(Event::Package(OpenRgbPackage::current(cx)));
    })
    .detach();
}

pub(crate) fn sync_changed(enabled: bool, pc: bool) {
    record(Event::Sync { enabled, pc });
}

pub(crate) fn openrgb_session(error: Option<&StartError>) {
    record(match error {
        Some(StartError::Package) => Event::PackageFailed,
        Some(StartError::Server) => Event::ServerFailed,
        None => Event::ServerReady,
    });
}

pub(crate) fn sync_error(support: RgbSupport, error: Status) {
    record(match error {
        Status::Missing => Event::NoTarget,
        Status::Failed => match support {
            RgbSupport::Controller(_) => Event::ControllerFailed,
            RgbSupport::External => Event::ExtensionFailed,
            RgbSupport::Engine(_) | RgbSupport::Embedded | RgbSupport::Direct(_) => {
                Event::EngineFailed
            }
        },
        // Błąd pakietu zgłosiła już sesja OpenRGB.
        Status::Starting | Status::Active | Status::Package => return,
    });
}

#[derive(Default)]
struct Snapshot {
    hub: bool,
    scanning: bool,
    devices: Option<Devices>,
    package: Option<OpenRgbPackage>,
    enabled: bool,
    pc: bool,
    workers: [usize; 6],
    extensions: usize,
    failed: usize,
    invalid: usize,
}

impl Snapshot {
    fn capture(settings: &Settings, cx: &App) -> Self {
        let mut data = Self {
            hub: crate::in_hub(cx),
            package: cx.try_global::<OpenRgbPackage>().copied(),
            enabled: settings.current.enabled,
            pc: settings.current.pc,
            ..Self::default()
        };
        if let Some(inventory) = cx.try_global::<Inventory>() {
            data.scanning = inventory.scanning;
            data.devices = inventory.scanned.then(|| Devices::inventory(inventory));
        }
        if let Some(services) = cx.try_global::<Services>() {
            for entry in settings.entries.iter().filter(|e| e.rgb.is_some()) {
                let index = match services.status(entry.id) {
                    None => 0,
                    Some(Status::Starting) => 1,
                    Some(Status::Active) => 2,
                    Some(Status::Missing) => 3,
                    Some(Status::Package) => 4,
                    Some(Status::Failed) => 5,
                };
                data.workers[index] += 1;
            }
        }
        let catalog = ngine_core::extensions::catalog();
        data.extensions = catalog.packages.iter().filter(|p| p.enabled).count();
        data.failed = catalog.packages.iter().filter(|p| p.failed).count();
        data.invalid = catalog.invalid;
        data
    }

    fn report(&self, log: &Journal, now: Instant) -> String {
        let mode = if self.hub { "hub" } else { "standalone" };
        let build = if cfg!(debug_assertions) {
            "debug"
        } else {
            "release"
        };
        let mut out = format!(
            "NGineHub diagnostics v1\napp={} build={build} target={}-{} mode={mode}\n",
            env!("CARGO_PKG_VERSION"),
            std::env::consts::OS,
            std::env::consts::ARCH
        );
        let _ = write!(out, "scanning={} ", self.scanning);
        match self.devices {
            Some(counts) => out.push_str(&Event::Scan(counts).describe()),
            None => out.push_str("scan pending"),
        }
        out.push('\n');
        out.push_str(
            &Event::Sync {
                enabled: self.enabled,
                pc: self.pc,
            }
            .describe(),
        );
        let [idle, starting, active, missing, package, failed] = self.workers;
        let _ = writeln!(
            out,
            "\nrgb_workers idle={idle} starting={starting} active={active} missing={missing} package_error={package} failed={failed}"
        );
        let _ = writeln!(
            out,
            "extensions enabled={} failed={} invalid={}",
            self.extensions, self.failed, self.invalid
        );
        match self.package {
            Some(state) => out.push_str(&Event::Package(state).describe()),
            None => out.push_str("openrgb not monitored"),
        }
        out.push_str("\n\n");
        log.append(&mut out, now);
        out.truncate(REPORT_LIMIT);
        out
    }
}

#[derive(Default)]
pub(super) struct Preview {
    text: Option<String>,
    copied: bool,
    cleared: bool,
}

impl Settings {
    fn prepare_report(&mut self, cx: &App) {
        let snapshot = Snapshot::capture(self, cx);
        let log = JOURNAL.lock().unwrap_or_else(|e| e.into_inner());
        self.diagnostics = Preview {
            text: Some(snapshot.report(&log, Instant::now())),
            ..Preview::default()
        };
    }

    pub(super) fn diagnostics_card(&self, cx: &mut Context<Self>) -> gpui::Div {
        let preview = &self.diagnostics;
        let refresh = preview.text.is_some();
        let actions = row()
            .gap_2()
            .flex_wrap()
            .child(button_with(
                "diagnostics-preview",
                if refresh { Icon::Refresh } else { Icon::Text },
                if refresh {
                    t!("diagnostics.refresh")
                } else {
                    t!("diagnostics.preview")
                },
                true,
                cx,
                |view, cx| view.prepare_report(cx),
            ))
            .child(primary(
                "diagnostics-copy",
                Icon::Copy,
                t!("diagnostics.copy"),
                cx,
                |view, cx| {
                    if view.diagnostics.text.is_none() {
                        view.prepare_report(cx);
                    }
                    if let Some(text) = &view.diagnostics.text {
                        cx.write_to_clipboard(gpui::ClipboardItem::new_string(text.clone()));
                        view.diagnostics.copied = true;
                    }
                },
            ))
            .child(button_with(
                "diagnostics-issue",
                Icon::External,
                t!("diagnostics.issue"),
                true,
                cx,
                |_, cx| cx.open_url(ISSUE_FORM),
            ))
            .child(button_with(
                "diagnostics-clear",
                Icon::Trash,
                t!("diagnostics.clear"),
                true,
                cx,
                |view, _| {
                    JOURNAL.lock().unwrap_or_else(|e| e.into_inner()).0.clear();
                    view.diagnostics = Preview {
                        cleared: true,
                        ..Preview::default()
                    };
                },
            ));
        card(t!("diagnostics.title"))
            .child(hint(t!("diagnostics.summary")))
            .child(actions)
            .children(preview.text.as_ref().map(|text| {
                crate::spatial::scroll(
                    "diagnostics-scroll",
                    div()
                        .id("diagnostics-text")
                        .max_h(px(210.))
                        .p_3()
                        .rounded_lg()
                        .bg(rgb(BACKGROUND))
                        .text_xs()
                        .line_height(px(18.))
                        .child(text.clone()),
                )
            }))
            .children(
                preview
                    .copied
                    .then(|| hint(t!("diagnostics.copied")).text_color(rgb(GOOD))),
            )
            .children(preview.cleared.then(|| hint(t!("diagnostics.cleared"))))
            .child(hint(t!("diagnostics.privacy")))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn report_and_history_never_include_device_strings() {
        let suspicious = crate::DetectedDevice {
            kind: crate::DeviceKind::Mouse,
            name: "private-name\nC:\\Users\\example\\game.exe".into(),
            instance: Some("USB#VID_1234&PID_BEEF#SERIAL_NUMBER".into()),
            shared_rgb: true,
        };
        let devices = Devices::count([&suspicious, &suspicious].into_iter());
        let now = Instant::now();
        let mut log = Journal::default();
        log.push(Event::Scan(devices), now);
        let data = Snapshot {
            devices: Some(devices),
            ..Snapshot::default()
        };
        let report = data.report(&log, now);
        assert_eq!(report.matches("devices=2 rgb_candidates=2").count(), 2);
        for token in [
            "private-name",
            "Users",
            "game.exe",
            "USB",
            "VID",
            "SERIAL_NUMBER",
            "BEEF",
        ] {
            assert!(!report.contains(token), "{token}");
        }
        assert!(!ISSUE_FORM.contains("body="));
        assert!(ISSUE_FORM.ends_with("/issues/new?template=bug_report.yml"));
    }

    #[test]
    fn journal_merges_neighbors_and_keeps_only_recent_events() {
        let now = Instant::now();
        let mut log = Journal::default();
        log.push(Event::ServerReady, now);
        log.push(Event::ServerReady, now + Duration::from_secs(30));
        let report = Snapshot::default().report(&log, now + Duration::from_secs(35));
        assert!(report.contains("<10s  openrgb server ready (x2)"));
        assert_eq!(log.0.len(), 1);
        for n in 0..HISTORY_LIMIT {
            log.push(
                Event::Scan(Devices {
                    total: usize::MAX,
                    rgb: n,
                }),
                now,
            );
        }
        let report = Snapshot::default().report(&log, now);
        assert_eq!(log.0.len(), HISTORY_LIMIT);
        assert!(!report.contains("server ready"));
        assert!(report.ends_with(&format!("rgb_candidates={}\n", HISTORY_LIMIT - 1)));
        assert!(report.len() <= REPORT_LIMIT);
    }

    #[test]
    fn copied_snapshot_does_not_change_with_later_events() {
        let now = Instant::now();
        let mut log = Journal::default();
        let data = Snapshot {
            hub: true,
            package: Some(OpenRgbPackage::Ready),
            workers: [1, 0, 3, 0, 0, 1],
            ..Snapshot::default()
        };
        log.push(Event::ServerFailed, now);
        let preview = data.report(&log, now);
        log.0.clear();
        let next = data.report(&log, now);
        assert!(preview.contains("openrgb server start failed"));
        assert!(!next.contains("server start failed"));
        assert!(next.contains("openrgb package=Ready"));
        assert!(next.contains("active=3"));
        assert!(next.contains("failed=1"));
    }
}
