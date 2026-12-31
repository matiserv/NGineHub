//! Scoped, local-only snapshots. The phone never sees files, privileged
//! settings or engine identifiers. Resolve every action from the live scope.
use super::*;
use crate::osd::background::{self, Runtime};
use ngine_core::{moments, openrgb::usb, osd, scenes::Scene};
use std::{
    collections::BTreeMap,
    path::{Path, PathBuf},
};
#[derive(serde::Serialize, serde::Deserialize, Debug, PartialEq)]
enum Backup {
    Alerts(Preferences),
    Overlay(osd::Settings),
    Startup {
        hub: bool,
        selected: BTreeMap<String, bool>,
    },
    Modules {
        usb: bool,
        active: BTreeMap<String, bool>,
    },
    Screen {
        key: String,
        layout: Option<Layout>,
    },
    Recording(moments::Config),
    Scenes(Vec<Scene>),
}

impl Backup {
    fn id(&self) -> String {
        match self {
            Self::Alerts(_) => "hub-backup-alerts".into(),
            Self::Overlay(_) => "hub-backup-overlay".into(),
            Self::Startup { .. } => "hub-backup-startup".into(),
            Self::Modules { .. } => "hub-backup-integrations".into(),
            Self::Screen { key, .. } => format!("screen-backup-{key}"),
            Self::Recording(_) => "clip-backup".into(),
            Self::Scenes(_) => "hub-backup-scenes".into(),
        }
    }
    fn path(&self) -> Result<PathBuf> {
        let root = ngine_platform::data_dir().map_err(|_| Failure::Unavailable)?;
        Ok(root.join("backups").join(format!("{}-v1.json", self.id())))
    }
    fn card(&self) -> Item {
        let title = match self {
            Self::Alerts(_) => t!("alerts.tab"),
            Self::Overlay(_) => t!("osd.title"),
            Self::Startup { .. } => t!("mobile_system.startup"),
            Self::Modules { .. } => t!("mobile_system.modules"),
            Self::Screen { .. } => t!("mobile_system.device"),
            Self::Recording(_) => t!("mobile_system.record"),
            Self::Scenes(_) => t!("mobile_system.profile"),
        };
        let mut item = Item::new(self.id(), "hub", title, t!("mobile_system.backup"));
        let metadata = self
            .path()
            .ok()
            .and_then(|path| path.metadata().ok())
            .filter(|m| m.is_file());
        let modified = metadata.as_ref().and_then(|m| m.modified().ok());
        item.version = version(&(self, modified, metadata.as_ref().map(|m| m.len())));
        item.action("backup", t!("mobile_system.create"), true, true);
        if metadata.is_some() {
            item.action("restore", t!("mobile_system.restore"), true, true);
        }
        item
    }
    fn write(&self, path: &Path) -> Result {
        let dir = path.parent().ok_or(Failure::Invalid)?;
        std::fs::create_dir_all(dir).map_err(|_| Failure::Unavailable)?;
        let mut file = tempfile::NamedTempFile::new_in(dir).map_err(|_| Failure::Unavailable)?;
        serde_json::to_writer(&mut file, self).map_err(|_| Failure::Unavailable)?;
        if file
            .as_file()
            .metadata()
            .map_err(|_| Failure::Unavailable)?
            .len()
            > 4 * 1024 * 1024
        {
            return Err(Failure::Invalid);
        }
        file.as_file()
            .sync_all()
            .map_err(|_| Failure::Unavailable)?;
        file.persist(path).map_err(|_| Failure::Unavailable)?;
        Ok(())
    }
    fn read(path: &Path) -> Result<Self> {
        use std::io::Read;
        let file = std::fs::File::open(path).map_err(|_| Failure::Unavailable)?;
        let mut bytes = vec![];
        file.take(4 * 1024 * 1024 + 1)
            .read_to_end(&mut bytes)
            .map_err(|_| Failure::Unavailable)?;
        if bytes.len() > 4 * 1024 * 1024 {
            return Err(Failure::Invalid);
        }
        serde_json::from_slice(&bytes).map_err(|_| Failure::Invalid)
    }

    fn stage(&self, req: &Request, a: &Action) -> Result<Option<Self>> {
        self.card().check(a)?;
        if !a.changes.is_empty() {
            return Err(Failure::Invalid);
        }
        let path = self.path()?;
        if a.action == "backup" {
            access(req)?;
            self.write(&path)?;
            return Ok(None);
        }
        let restored = Self::read(&path)?;
        self.card().check(a)?;
        access(req)?;
        Ok(Some(restored))
    }
}

fn snapshot(cx: &App, g: &Access, id: &str) -> Option<Backup> {
    let state = cx.try_global::<status::Status>()?;
    let writable = state.outside && !state.broken;
    match id {
        "hub-backup-alerts" if writable => {
            let mut p = state.preferences.clone();
            if !can_restore_alerts(g, &p) {
                return None;
            }
            p.login_integrations = None;
            p.rgbngine = false;
            Some(Backup::Alerts(p))
        }
        "hub-backup-overlay" => cx
            .try_global::<Runtime>()
            .filter(|r| !r.broken)
            .map(|r| Backup::Overlay(r.settings.clone())),
        "hub-backup-startup" if writable => Some(Backup::Startup {
            hub: status::STARTUP.enabled(),
            selected: startup_entries(entries(cx))
                .filter(|e| !(e.isolated)())
                .map(|e| (e.id.to_owned(), login::enabled(e, cx)))
                .collect(),
        }),
        "hub-backup-integrations" if writable && g.hardware => Some(Backup::Modules {
            usb: state.preferences.rgbngine,
            active: entries(cx)
                .iter()
                .filter(|e| !(e.isolated)())
                .map(|e| (e.id.to_owned(), login::allows(e.id)))
                .collect(),
        }),
        "hub-backup-scenes" if g.profiles && g.control && crate::remote::scenes_available(cx) => {
            Some(Backup::Scenes(crate::remote::saved_looks(cx).to_vec()))
        }
        "clip-backup" if g.clips => crate::moments::observer(cx)
            .map(|c| Backup::Recording(recording_copy(&c.snapshot().config))),
        _ => None,
    }
}

pub(super) fn ui_items(cx: &App, g: &Access, out: &mut Vec<Item>) {
    for id in [
        "hub-backup-alerts",
        "hub-backup-overlay",
        "hub-backup-startup",
        "hub-backup-integrations",
        "hub-backup-scenes",
        "clip-backup",
    ] {
        if let Some(b) = snapshot(cx, g, id) {
            out.push(b.card());
        }
    }
}

fn restore_startup(
    cx: &mut App,
    was: bool,
    hub: bool,
    previous: &BTreeMap<String, bool>,
    selected: &BTreeMap<String, bool>,
) -> Outcome {
    // Reject a different installation before the first write. Each operation
    // uses the desktop's own Run entry management and its shared host policy.
    if previous.keys().ne(selected.keys()) {
        return Err(Failure::Conflict);
    }
    let registry = entries(cx);
    let mut pending = Vec::new();
    let mut shared = std::collections::BTreeSet::new();
    let mut change_host = was != hub;
    for entry in startup_entries(registry) {
        if (entry.isolated)() {
            if entry.startup.is_none() && login::enabled(entry, cx) {
                shared.insert(entry.id.to_owned());
            }
            continue;
        }
        let on = *selected.get(entry.id).ok_or(Failure::Conflict)?;
        let old = *previous.get(entry.id).ok_or(Failure::Conflict)?;
        if let Some(startup) = entry.startup {
            if on != old {
                if on && !startup.available() {
                    return Err(Failure::Unavailable);
                }
                pending.push((entry, on));
            }
        } else {
            if on {
                shared.insert(entry.id.to_owned());
            }
            change_host |= old != on;
        }
    }
    if change_host && (hub || !shared.is_empty()) && !status::STARTUP.available() {
        return Err(Failure::Unavailable);
    }
    let rollback = |changed: usize, cx: &mut App| {
        let mut ok = true;
        for &(e, enabled) in pending[..changed].iter().rev() {
            ok &= login::set(e, registry, !enabled, cx);
        }
        cx.refresh_windows();
        if ok {
            Failure::Unavailable
        } else {
            Failure::Unknown
        }
    };
    for (i, &(entry, on)) in pending.iter().enumerate() {
        if !login::set(entry, registry, on, cx) {
            return Err(rollback(i, cx));
        }
    }
    if change_host && !login::set_shared(hub, shared, cx) {
        return Err(rollback(pending.len(), cx));
    }
    cx.refresh_windows();
    saved()
}

fn restore_modules(
    cx: &mut App,
    was: bool,
    usb: bool,
    previous: &BTreeMap<String, bool>,
    active: &BTreeMap<String, bool>,
) -> Outcome {
    if previous.keys().ne(active.keys()) || was != usb && !active.contains_key(usb::ID) {
        return Err(Failure::Conflict);
    }
    if was != usb {
        if !status::edit(cx, |p| p.rgbngine = usb) {
            return Err(Failure::Unavailable);
        }
        usb::set_enabled(usb);
    }
    for entry in entries(cx) {
        if let Some(&enable) = active.get(entry.id) {
            if enable {
                login::wake(entry.id, cx);
            } else {
                login::suspend(entry, cx);
            }
            if !usb && entry.id == usb::ID {
                crate::sync::suspend(entry, cx);
            }
        }
    }
    Inventory::refresh(cx);
    crate::device_panel::reload(cx);
    cx.refresh_windows();
    saved()
}

fn can_restore_alerts(g: &Access, p: &Preferences) -> bool {
    p.rules.iter().all(|rule| {
        (g.control || rule.light == ngine_core::alerts::Light::Keep)
            && (g.reports || rule.trigger != Trigger::Program)
    })
}
// A settings restore may keep a local capture rule or scene, but must
// never introduce, replace or reactivate one. Check both ends of the link.
fn preserve_capture<T: PartialEq>(
    current: &[T],
    copy: &[T],
    uses_screen: impl Fn(&T) -> bool,
) -> Result {
    if current
        .iter()
        .filter(|x| uses_screen(x))
        .eq(copy.iter().filter(|x| uses_screen(x)))
    {
        Ok(())
    } else {
        Err(Failure::Denied)
    }
}

fn merge_alerts(
    g: &Access,
    current: &Preferences,
    mut copy: Preferences,
    scenes: &[Scene],
) -> Result<Preferences> {
    if !can_restore_alerts(g, current) || !can_restore_alerts(g, &copy) {
        return Err(Failure::Denied);
    }
    if copy.rules.len() > 256
        || copy.rules.iter().enumerate().any(|(n, r)| {
            r.id == 0
                || r.id == u32::MAX
                || r.repeat_minutes > 1440
                || r.trigger.percent().is_some_and(|p| !(1..=100).contains(&p))
                || copy.rules[..n].iter().any(|other| other.id == r.id)
        })
    {
        return Err(Failure::Invalid);
    }
    preserve_capture(&current.rules, &copy.rules, |rule| {
        rules::uses_screen(rule, scenes)
    })?;
    copy.login_integrations = current.login_integrations.clone();
    copy.rgbngine = current.rgbngine;
    Ok(copy)
}

// A backup restores layout overrides. Executables and CSV inputs are picked
// locally on the PC. Never reattach a removed game or a previous log file.
fn merge_overlay(current: &osd::Settings, mut copy: osd::Settings) -> Result<osd::Settings> {
    if current.games.len() != copy.games.len() {
        return Err(Failure::Conflict);
    }
    let mut games = current.games.clone();
    for game in &mut games {
        let saved = copy.game(&game.path).ok_or(Failure::Conflict)?;
        game.layout.clone_from(&saved.layout);
    }
    copy.games = games;
    if !copy.valid() {
        return Err(Failure::Invalid);
    }
    Ok(copy)
}

pub(super) fn ui_act(cx: &mut App, req: &Request, a: &Action) -> Outcome {
    if !manage(&req.access) {
        return Err(Failure::Denied);
    }
    let state = snapshot(cx, &req.access, &a.target).ok_or(Failure::Conflict)?;
    let Some(restored) = state.stage(req, a)? else {
        return saved();
    };
    match (state, restored) {
        (Backup::Alerts(_), Backup::Alerts(copy)) => {
            let merged = merge_alerts(
                &req.access,
                &cx.global::<status::Status>().preferences,
                copy,
                crate::remote::saved_looks(cx),
            )?;
            changes_saved(status::edit(cx, |p| *p = merged))
        }
        (Backup::Overlay(expected), Backup::Overlay(copy)) => {
            let copy = merge_overlay(&expected, copy)?;
            copy.save(&expected).map_err(|_| Failure::Conflict)?;
            cx.global_mut::<Runtime>().settings = copy;
            background::configure(cx);
            cx.refresh_windows();
            saved()
        }
        (
            Backup::Startup {
                hub: was,
                selected: previous,
            },
            Backup::Startup { hub, selected },
        ) => restore_startup(cx, was, hub, &previous, &selected),
        (
            Backup::Modules {
                usb: was,
                active: previous,
            },
            Backup::Modules { usb, active },
        ) => restore_modules(cx, was, usb, &previous, &active),
        (Backup::Scenes(current), Backup::Scenes(scenes)) => {
            preserve_capture(&current, &scenes, |s| s.profile.screen)?;
            changes_saved(crate::remote::edit_scenes(cx, |list| {
                list.restore_library(scenes)
            }))
        }
        _ => Err(Failure::Invalid),
    }
}

// Store opaque game keys and editable options only. Never copy a path,
// a microphone ID, or any of the four per-window consent decisions.
fn recording_copy(config: &moments::Config) -> moments::Config {
    let mut copy = config.clone();
    // Rules must not reinstate automatic cleanup or a lower storage limit.
    copy.auto_delete = false;
    copy.limit_gb = moments::Config::default().limit_gb;
    for game in &mut copy.games {
        game.class = version(&(&game.path, &game.class));
        game.path.clear();
        game.folder.clear();
        game.enabled = false;
        game.microphone = None;
        game.discord = false;
        game.sound = false;
    }
    copy
}
fn merge_recording(
    current: &moments::Config,
    mut copy: moments::Config,
) -> Result<moments::Config> {
    if copy.games.len() != current.games.len() {
        return Err(Failure::Conflict);
    }
    copy.auto_delete = current.auto_delete;
    copy.limit_gb = current.limit_gb;
    for game in &mut copy.games {
        let live = current
            .games
            .iter()
            .find(|g| game.class == version(&(&g.path, &g.class)))
            .ok_or(Failure::Conflict)?;
        game.path.clone_from(&live.path);
        game.class.clone_from(&live.class);
        game.folder.clone_from(&live.folder);
        game.microphone.clone_from(&live.microphone);
        game.enabled = live.enabled;
        game.discord = live.discord;
        game.sound = live.sound;
    }
    if !copy.valid() {
        return Err(Failure::Invalid);
    }
    Ok(copy)
}
pub(in crate::mobile) fn recording_act(
    req: &Request,
    a: &Action,
    controller: &moments::Controller,
    current: moments::Config,
) -> Outcome {
    if !manage(&req.access) || !req.access.clips {
        return Err(Failure::Denied);
    }
    let Some(copy) = Backup::Recording(recording_copy(&current)).stage(req, a)? else {
        return saved();
    };
    let Backup::Recording(copy) = copy else {
        return Err(Failure::Invalid);
    };
    let next = merge_recording(&current, copy)?;
    access(req)?;
    media::configure(controller, current, next)
}

fn screen_copy(id: &str, current: Option<&Layout>) -> Backup {
    let mut layout = current.cloned();
    if let Some(l) = &mut layout {
        l.app_content = false;
    }
    Backup::Screen {
        key: token(id),
        layout,
    }
}

fn merge_screen(id: &str, current: Option<&Layout>, copy: Backup) -> Result<Layout> {
    let Backup::Screen {
        key,
        layout: Some(mut next),
    } = copy
    else {
        return Err(Failure::Invalid);
    };
    if key != token(id) || !next.valid() {
        return Err(Failure::Invalid);
    }
    if !next.media_available() {
        return Err(Failure::Unavailable);
    }
    next.app_content = current.is_some_and(|l| l.app_content);
    Ok(next)
}

pub(super) fn screen_item(id: &str, name: &str, l: Option<&Layout>) -> Item {
    let b = screen_copy(id, l);
    let mut card = b.card();
    card.title = format!("{} · {name}", card.title);
    if l.is_none() {
        card.actions.retain(|a| a["id"] == "restore");
    }
    card
}

pub(super) fn screen_act(req: &Request, a: &Action) -> Outcome {
    if !manage(&req.access) || !req.access.control {
        return Err(Failure::Denied);
    }
    let (id, name, d) = screen::displays()
        .into_iter()
        .find(|(id, _, _)| a.target == format!("screen-backup-{}", token(id)))
        .ok_or(Failure::Conflict)?;
    let current = screen::read_saved(&id).map_err(|_| Failure::Unavailable)?;
    screen_item(&id, &name, current.as_ref()).check(a)?;
    let b = screen_copy(&id, current.as_ref());
    let Some(copy) = b.stage(req, a)? else {
        return saved();
    };
    let next = merge_screen(&id, current.as_ref(), copy)?;
    if !screen::displays()
        .iter()
        .any(|(k, _, panel)| *k == id && *panel == d)
    {
        return Err(Failure::Conflict);
    }
    access(req)?;
    if !screen::save_if_unchanged(&id, current.as_ref(), &next).map_err(|_| Failure::Unavailable)? {
        return Err(Failure::Conflict);
    }
    saved()
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn overlay_restore_matches_games_by_path_and_keeps_current_csv_choices() {
        let dir = std::env::temp_dir();
        let game = |name: &str| osd::Game {
            path: dir.join(name),
            layout: None,
            csv: None,
        };
        let mut current = osd::Settings {
            games: vec![game("one.exe"), game("two.exe")],
            ..Default::default()
        };
        current.games[1].csv = Some(dir.join("current.csv"));
        let mut copy = current.clone();
        copy.games[0].csv = Some(dir.join("revoked.csv"));
        copy.games[1].csv = None;
        copy.games[1].layout = Some(osd::Layout::default());
        copy.games.reverse();
        let mut expected = current.clone();
        expected.games[1].layout = Some(osd::Layout::default());
        assert_eq!(merge_overlay(&current, copy.clone()), Ok(expected));
        current.games[1] = game("different.exe");
        assert_eq!(
            merge_overlay(&current, copy.clone()),
            Err(Failure::Conflict)
        );
        current.games.pop();
        assert_eq!(merge_overlay(&current, copy), Err(Failure::Conflict));
    }

    #[test]
    fn recording_restore_cannot_enable_cleanup_or_replace_storage_limit() {
        let previous = moments::Config {
            auto_delete: true,
            limit_gb: 1,
            ..Default::default()
        };
        let live = moments::Config {
            auto_delete: false,
            limit_gb: 80,
            ..Default::default()
        };
        assert!(!recording_copy(&previous).auto_delete);
        assert_eq!(merge_recording(&live, previous.clone()), Ok(live.clone()));
        assert_eq!(merge_recording(&previous, live), Ok(previous));
    }
    #[test]
    fn backup_round_trip_is_local_and_rejects_damaged_data() {
        let root = tempfile::tempdir().unwrap();
        let path = root.path().join("test.json");
        for s in [
            Backup::Overlay(osd::Settings::default()),
            Backup::Alerts(Preferences::default()),
            Backup::Screen {
                key: token("device"),
                layout: Some(Layout::default()),
            },
            Backup::Startup {
                hub: true,
                selected: [("a".to_owned(), true), ("b".to_owned(), false)].into(),
            },
            Backup::Modules {
                usb: false,
                active: [("a".to_owned(), true)].into(),
            },
            Backup::Recording(moments::Config::default()),
            Backup::Scenes(Vec::new()),
        ] {
            s.write(&path).unwrap();
            assert_eq!(Backup::read(&path).unwrap(), s);
        }
        std::fs::write(&path, b"{}").unwrap();
        assert_eq!(Backup::read(&path), Err(Failure::Invalid));
    }

    #[test]
    fn recording_backup_contains_no_consent_or_path_and_wont_restore_deleted_games() {
        let mut game = moments::Game::from_window(&ngine_platform::moments::Window {
            hwnd: 0,
            pid: 1,
            started: 0,
            path: std::env::temp_dir().join("private-path.exe"),
            class: "private-class".into(),
            title: String::new(),
        });
        game.folder = std::env::temp_dir().join("private-folder");
        game.sound = true;
        game.discord = true;
        game.microphone = Some("private-input".into());
        let mut current = moments::Config {
            games: vec![game],
            ..Default::default()
        };
        let mut backup = recording_copy(&current);
        assert!(!serde_json::to_string(&backup).unwrap().contains("private"));
        assert!(!backup.games[0].enabled && backup.games[0].tracks().is_empty());
        backup.games[0].enabled = true;
        backup.games[0].microphone = Some("other".into());
        backup.games[0].sound = true;
        let g = &mut current.games[0];
        g.enabled = false;
        g.sound = false;
        g.microphone = None;
        g.before = 17;
        let next = merge_recording(&current, backup.clone()).unwrap();
        current.games[0].before = 30;
        assert_eq!(next, current);
        current.games.clear();
        assert_eq!(merge_recording(&current, backup), Err(Failure::Conflict));
    }
    #[test]
    fn restoring_alerts_never_changes_usb_login_or_grants_control() {
        use ngine_core::alerts::Light;
        let current = Preferences {
            rgbngine: true,
            login_integrations: Some(["approved".into()].into()),
            ..Default::default()
        };
        let mut copy = Preferences::default();
        copy.rules[0].light = Light::Scene(7);
        let reduced = Access {
            hub: true,
            ..Default::default()
        };
        assert_eq!(
            merge_alerts(&reduced, &current, copy.clone(), &[]),
            Err(Failure::Denied)
        );
        let next = merge_alerts(&Access::full(), &current, copy.clone(), &[]).unwrap();
        assert!(next.rgbngine);
        assert_eq!(next.login_integrations, current.login_integrations);
        copy.rules.push(copy.rules[0].clone());
        assert_eq!(
            merge_alerts(&Access::full(), &current, copy, &[]),
            Err(Failure::Invalid)
        );
    }

    #[test]
    fn restore_keeps_local_screen_rules_without_creating_or_reactivating_them() {
        let grant = Access::full();
        let mut scene = Scene {
            id: 7,
            name: "Monitor".into(),
            profile: Default::default(),
        };
        let before = [scene.clone()];
        scene.profile.screen = true;
        let scenes = [scene];
        assert_eq!(
            preserve_capture(&before, &scenes, |s| s.profile.screen),
            Err(Failure::Denied)
        );
        preserve_capture(&scenes, &scenes, |s| s.profile.screen).unwrap();
        let mut local = Preferences::default();
        local.rules[0].light = ngine_core::alerts::Light::Scene(7);
        local.rules[0].on = false;
        let mut copy = local.clone();
        copy.background = !local.background;
        assert_eq!(
            merge_alerts(&grant, &local, copy.clone(), &scenes),
            Ok(copy.clone())
        );
        copy.rules[0].on = true;
        assert_eq!(
            merge_alerts(&grant, &local, copy.clone(), &scenes),
            Err(Failure::Denied)
        );
        assert_eq!(
            merge_alerts(&grant, &Preferences::default(), copy, &scenes),
            Err(Failure::Denied)
        );
    }

    #[test]
    fn screen_restore_is_per_display_and_preserves_local_sdk_decision() {
        let mut layout = Layout {
            app_content: true,
            ..Default::default()
        };
        let local = screen_copy("x", Some(&layout));
        assert!(
            !serde_json::to_string(&local)
                .unwrap()
                .contains("app_content")
        );
        assert_eq!(merge_screen("y", None, local), Err(Failure::Invalid));
        assert!(
            !merge_screen("x", None, screen_copy("x", Some(&layout)))
                .unwrap()
                .app_content
        );
        let copied = screen_copy("x", Some(&Layout::default()));
        assert!(
            merge_screen("x", Some(&layout), copied)
                .unwrap()
                .app_content
        );
        layout.widgets = vec![Widget {
            text: "//host/share/file.mp4".into(),
            ..Widget::new(Kind::Media)
        }];
        assert!(layout.add_page("Second".into()));
        assert_eq!(
            merge_screen("x", None, screen_copy("x", Some(&layout))),
            Err(Failure::Unavailable)
        );
    }
}
