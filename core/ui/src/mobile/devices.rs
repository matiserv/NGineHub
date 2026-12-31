//! Device commands are re-authorized against the live connection. Streams and
//! calibration handles stay off GPUI, even when cancellation sends a HID packet.
use super::*;
use crate::device_panel::restore;
use ngine_core::{
    device::{Identity, Magnetic, Origin, Setting, Storage, history::History},
    gamepad::{self, Motor, Tuning, Undo},
};
use std::{sync::Mutex, time::Instant};

mod art;
mod live;
pub(super) use art::{art_field, render};

#[derive(Default, Clone)]
pub(super) struct Sessions(Arc<Mutex<HashMap<String, Entry>>>);

#[derive(Default)]
struct Entry {
    generation: u64,
    caps: Capabilities,
    history: Vec<Checkpoint>,
    live: Option<live::Running>,
    notice: Option<(String, &'static str)>,
}
#[derive(Default, Clone, Copy)]
struct Capabilities {
    travel: bool,
    calibration: bool,
    pad: bool,
    motors: &'static [Motor],
    tunings: &'static [Tuning],
    undo: Option<Undo>,
    blocked: Option<&'static str>,
}

impl Capabilities {
    fn of(c: &dyn Connection) -> Self {
        let pad = c.gamepad();
        Self {
            travel: c.can_preview_travel(),
            calibration: c.can_calibrate(),
            pad: pad.is_some(),
            motors: pad.map_or(&[], |p| p.motors()),
            tunings: pad.map_or(&[], |p| p.tunings()),
            undo: pad.and_then(|p| p.undo()),
            blocked: pad.and_then(|p| p.tuning_blocked()),
        }
    }

    fn add(self, item: &mut Item, s: &Settings, rights: &Access) {
        if s.identity == Identity::Unknown {
            return;
        }
        if rights.control {
            if self.travel {
                let keys = magnetic_keys(s);
                if let Some(first) = keys.first() {
                    item.select(
                        "travel-key",
                        t!("device.travel"),
                        first,
                        keys.iter().map(|&k| (k, Magnetic::key(k))),
                        true,
                    );
                    item.action("travel", t!("device.magnetic.preview"), true, true);
                }
            }
            if self.pad {
                item.action("watch", t!("pad.test"), true, true);
                for (i, m) in self.motors.iter().enumerate() {
                    item.action(
                        &format!("motor-{i}"),
                        &format!("{} · {}", t!("pad.motors"), m.label()),
                        true,
                        true,
                    );
                }
            }
        }
        if !rights.hardware {
            return;
        }
        if s.can_restore_factory && s.notice.is_none() {
            item.action("factory-reset", t!("device.factory"), true, true);
        }
        if self.calibration {
            item.field(
                "calibration-hint",
                t!("device.calibration"),
                "read",
                t!("device.calibration.hint"),
                true,
                false,
            );
            item.action("calibrate", t!("device.calibration.start"), true, true);
        }
        if let Some(blocked) = self.blocked {
            item.field("tune-hint", t!("pad.tune"), "read", blocked, true, false);
            return;
        }
        for (i, tuning) in self.tunings.iter().enumerate() {
            item.field(
                &format!("tuning-{i}"),
                tuning.label(),
                "read",
                tuning.hint(),
                true,
                false,
            );
            item.action(&format!("tune-{i}"), tuning.label(), true, true);
        }
        if let Some(undo) = self.undo {
            item.field("undo-hint", undo.label(), "read", undo.hint(), true, false);
            item.action("undo-tuning", undo.label(), true, true);
        }
    }
}

fn magnetic_keys(s: &Settings) -> Vec<u16> {
    let mut keys: Vec<_> = s
        .visible_controls()
        .filter_map(|(control, _)| match control {
            Setting::Magnetic(id, _) => Some(id),
            _ => None,
        })
        .collect();
    keys.sort_unstable();
    keys.dedup();
    keys
}

/// Only summaries cross to the UI thread. A token binds a restore to the
/// exact base and resulting draft, never to a movable index in the journal.
struct Checkpoint {
    action: String,
    base: String,
    at: u64,
    changed: Vec<Setting>,
    skipped: usize,
}

impl Checkpoint {
    fn of(base: &str, p: &restore::Earlier) -> Self {
        let id = version(&(base, p.at, model::settings_version(&p.wanted), p.skipped));
        Self {
            action: format!("restore-{id}"),
            base: base.into(),
            at: p.at,
            changed: p.changed.clone(),
            skipped: p.skipped,
        }
    }

    fn show(&self, item: &mut Item, n: usize) {
        if item.version != self.base {
            return;
        }
        let name = format!("#{} · {}", n + 1, restore::ago(self.at));
        let changes = restore::listed(self.changed.iter().map(|k| k.label()), 4);
        let text = if self.skipped == 0 {
            changes
        } else {
            format!(
                "{} · {}",
                changes,
                t!("device.restore_skipped", self.skipped)
            )
        };
        item.field(
            &format!("history-{n}"),
            &format!("{} · {name}", t!("device.earlier")),
            "read",
            text,
            true,
            false,
        );
        item.action(
            &self.action,
            &format!("{} · {name}", t!("device.restore")),
            true,
            true,
        );
    }
}

fn can_restore(s: &Settings, access: &Access) -> bool {
    access.hardware
        && (s.storage == Storage::Device || (s.can_restore_factory && access.control))
        && s.origin == Origin::Device
        && s.identity != Identity::Unknown
        && !s.unsaved
        && !s.is_empty()
}

fn earlier(d: &Hardware, s: &Settings, access: &Access) -> Vec<restore::Earlier> {
    if !can_restore(s, access) {
        return vec![];
    }
    let Some(history) = History::open(d.element, &d.instance) else {
        return vec![];
    };
    restore::earlier(&history.points(), s, d.handle.as_ref())
}

fn selected(
    points: Vec<restore::Earlier>,
    s: &Settings,
    a: &Action,
    access: &Access,
) -> Result<restore::Earlier> {
    if !can_restore(s, access) {
        return Err(Failure::Denied);
    }
    if s.notice.is_some() && a.changes.get("acknowledge") != Some(&Value::Bool(true)) {
        return Err(Failure::Denied);
    }
    if a.changes.len() != usize::from(s.notice.is_some()) {
        return Err(Failure::Invalid);
    }
    let base = model::settings_version(s);
    if a.version != base {
        return Err(Failure::Conflict);
    }
    points
        .into_iter()
        .find(|p| Checkpoint::of(&base, p).action == a.action)
        .ok_or(Failure::Conflict)
}

pub(super) fn decorate(
    item: &mut Item,
    s: &Settings,
    tools: &Sessions,
    req: &Request,
    generation: u64,
) {
    let caps = {
        let mut map = tools.0.lock().unwrap();
        let Some(entry) = map.get_mut(&item.id).filter(|e| e.generation == generation) else {
            return;
        };
        if let Some(running) = &mut entry.live {
            running.show(item, req);
            return;
        }
        if let Some((phone, text)) = &entry.notice
            && phone == &req.phone_id
        {
            item.read("diagnostic", t!("mobile_devices.tools"), text);
        }
        if can_restore(s, &req.access) {
            for (n, point) in entry.history.iter().enumerate() {
                point.show(item, n);
            }
        }
        entry.caps
    };
    for (i, (label, text)) in s.details.iter().enumerate() {
        item.field(&format!("detail-{i}"), label, "read", text, true, false);
    }
    let storage = match s.storage {
        Storage::Device => t!("device.stored"),
        Storage::UntilReconnected => t!("device.temporary"),
    };
    item.field(
        "storage",
        t!("mobile_devices.storage"),
        "read",
        storage,
        true,
        false,
    );
    if s.origin != Origin::Device && s.notice.is_none() {
        item.read("notice", t!("mobile_devices.tools"), t!("device.assumed"));
    }
    caps.add(item, s, &req.access);
}

pub(super) struct ResultData {
    id: String,
    generation: u64,
    caps: Capabilities,
    history: Vec<Checkpoint>,
    settings: Settings,
    reload: bool,
    reply: Value,
}

fn remember(d: &Hardware, before: &Settings) -> Result {
    if before.storage == Storage::Device || before.can_restore_factory {
        let history = History::open(d.element, &d.instance).ok_or(Failure::Unavailable)?;
        history.remember(before).map_err(|_| Failure::Unavailable)?;
    }
    Ok(())
}

pub(super) fn act(
    item: &Item,
    hardware: Option<Hardware>,
    req: &Request,
    a: &Action,
    tools: &Sessions,
) -> Outcome {
    item.check(a)?;
    access(req)?;
    if !req.access.permits(&a.target) {
        return Err(Failure::Denied);
    }
    let restoring = a.action.starts_with("restore-");
    if !restoring
        && !matches!(a.action.as_str(), "save" | "apply" | "travel")
        && !a.changes.is_empty()
    {
        return Err(Failure::Invalid);
    }
    if let Some(command) = live::command(tools, req, a)? {
        // A live stream may already hold the only available handle.
        return command.wait();
    }
    let d = hardware
        .filter(|d| d.id == a.target)
        .ok_or(Failure::Unavailable)?;
    let lease = device::exclusive(&d.instance).map_err(|_| Failure::Unavailable)?;
    access(req)?;
    let before = d.handle.read().map_err(|_| Failure::Unavailable)?;
    let caps = Capabilities::of(d.handle.as_ref());
    let mut settings = before;
    let mut reload = false;
    let mut reply = json!({"status":"applied","message":t!("mobile.inspect")});
    if a.action != "inspect" {
        if model::settings_version(&settings) != a.version {
            return Ok(Response::UpdatedBase(
                d.id,
                d.generation,
                Box::new(settings),
                Failure::Conflict,
            ));
        }
        if restoring || matches!(a.action.as_str(), "save" | "apply") {
            if (settings.storage == Storage::Device && !req.access.hardware)
                || (settings.storage != Storage::Device && !req.access.control)
            {
                return Err(Failure::Denied);
            }
            let point = if restoring {
                Some(selected(
                    earlier(&d, &settings, &req.access),
                    &settings,
                    a,
                    &req.access,
                )?)
            } else {
                None
            };
            access(req)?;
            remember(&d, &settings)?;
            let result = if let Some(point) = &point {
                model::write_settings(d.handle.as_ref(), &settings, &point.wanted, || req.active())
            } else {
                model::apply_controls(d.handle.as_ref(), &settings, a, || req.active())
            };
            let (after, succeeded) = match result {
                Ok(after) => (after, true),
                Err(Failure::Unknown) => {
                    access(req)?;
                    let after = d.handle.read().map_err(|_| Failure::Unknown)?;
                    (after, false)
                }
                Err(e) => return Err(e),
            };
            reply = if let Some(point) = &point {
                let mut report = model::restore_report(&settings, &after, &point.wanted);
                if point.skipped > 0 && report["status"] == "verified" {
                    report["status"] = "partial".into();
                }
                report
            } else {
                model::write_report(&settings, &after, a)
            };
            let message = match reply["status"].as_str() {
                Some("verified") if succeeded => t!("mobile.verified"),
                Some("partial") => t!("mobile_devices.partial"),
                _ => {
                    reply["status"] = "unconfirmed".into();
                    t!("mobile.unknown")
                }
            };
            reply["message"] = message.into();
            settings = after;
            reload = true;
        } else {
            // Validate capabilities again: a receiver can change its model
            // and a controller can become unavailable between two requests.
            let mut fresh = Item::new(&d.id, "device", "", "");
            fresh.version = model::settings_version(&settings);
            caps.add(&mut fresh, &settings, &req.access);
            fresh.check(a)?;
            access(req)?;
            match a.action.as_str() {
                "factory-reset" => {
                    remember(&d, &settings)?;
                    access(req)?;
                    let after = d.handle.restore_factory().map_err(|_| Failure::Unknown)?;
                    if after.identity != settings.identity
                        || after.origin != Origin::Device
                        || after.unsaved
                    {
                        return Ok(Response::UpdatedBase(
                            d.id,
                            d.generation,
                            Box::new(after),
                            Failure::Unknown,
                        ));
                    }
                    settings = after;
                    reload = true;
                    reply = json!({"status":"verified","message":t!("mobile.verified")});
                }
                "undo-tuning" => {
                    if gamepad::is_game_likely() {
                        return Err(Failure::Unavailable);
                    }
                    d.handle
                        .gamepad()
                        .ok_or(Failure::Unavailable)?
                        .undo_tuning()
                        .map_err(|_| Failure::Unknown)?;
                    reload = true;
                    reply = json!({"status":"applied","message":t!("pad.tune.reset.done")});
                }
                action if action.starts_with("motor-") => {
                    if gamepad::is_game_likely() {
                        return Err(Failure::Unavailable);
                    }
                    let motor = member(action, caps.motors)?;
                    d.handle
                        .gamepad()
                        .ok_or(Failure::Unavailable)?
                        .pulse(motor)
                        .map_err(|_| Failure::Unavailable)?;
                    reply = json!({"status":"applied","message":motor.label()});
                }
                _ => return live::start(tools, d, req, a, &settings, caps, lease),
            }
        }
    }
    let base = model::settings_version(&settings);
    let history = earlier(&d, &settings, &req.access)
        .iter()
        .map(|p| Checkpoint::of(&base, p))
        .collect();
    let data = ResultData {
        id: d.id,
        history,
        generation: d.generation,
        caps: Capabilities::of(d.handle.as_ref()),
        settings,
        reload,
        reply,
    };
    Ok(Response::Device(Box::new(data)))
}

fn member<T: Copy>(action: &str, options: &[T]) -> Result<T> {
    action
        .rsplit_once('-')
        .and_then(|(_, idx)| idx.parse::<usize>().ok())
        .and_then(|idx| options.get(idx))
        .copied()
        .ok_or(Failure::Invalid)
}

pub(super) fn finish(data: ResultData, req: Request, cx: &mut App) {
    if data.generation == cx.global::<Inventory>().generation {
        let b = cx.global_mut::<Bridge>();
        {
            let mut map = b.tools.0.lock().unwrap();
            let entry = map.entry(data.id.clone()).or_default();
            entry.generation = data.generation;
            entry.caps = data.caps;
            entry.history = data.history;
            entry.notice = None;
        }
        b.cache.insert(data.id, data.settings);
    }
    if data.reload {
        crate::device_panel::reload(cx);
    }
    req.respond(200, data.reply);
}

#[cfg(test)]
mod tests {
    use super::*;
    struct Mouse;

    fn mouse(dpi: u32) -> Settings {
        Settings::new(Storage::Device, Origin::Device).with(
            Setting::DpiStage(1),
            device::Input::range(dpi, 100..=16000, 50, device::Unit::Dpi),
        )
    }

    impl Connection for Mouse {
        fn read(&self) -> std::result::Result<Settings, device::Error> {
            Ok(mouse(400))
        }
        fn write(
            &self,
            _: &Settings,
            wanted: &Settings,
        ) -> std::result::Result<Settings, device::Error> {
            Ok(wanted.clone())
        }
    }

    #[test]
    fn checkpoint_matches_bank_and_exact_draft_even_if_history_is_reordered() {
        let dir = tempfile::tempdir().unwrap();
        let history = History::at(dir.path().join("mouse.json"), "unit".into());
        let mut other = mouse(500);
        other.physical_profile = Some(2);
        history.remember(&other).unwrap();
        history.remember(&mouse(800)).unwrap();
        let now = Mouse.read().unwrap();
        let points = || restore::earlier(&history.points(), &now, &Mouse);
        assert_eq!(points().len(), 1);
        let mut item = Item::new("x", "device", "", "");
        item.version = model::settings_version(&now);
        let point = Checkpoint::of(&item.version, &points()[0]);
        point.show(&mut item, 0);
        assert_eq!(item.actions[0]["confirm"], true);
        let mut a = Action {
            id: String::new(),
            target: item.id.clone(),
            version: item.version.clone(),
            action: point.action,
            changes: Default::default(),
        };
        item.check(&a).unwrap();
        history.remember(&mouse(1200)).unwrap();
        assert_eq!(points().len(), 2);
        assert!(matches!(
            selected(points(), &now, &a, &Access::default()),
            Err(Failure::Denied)
        ));
        assert!(matches!(
            selected(vec![], &now, &a, &Access::full()),
            Err(Failure::Conflict)
        ));
        let p = selected(points(), &now, &a, &Access::full()).unwrap();
        assert_eq!(p.wanted, mouse(800));
        assert_eq!(
            model::write_settings(&Mouse, &now, &p.wanted, || false),
            Err(Failure::Denied)
        );
        let confirmed = model::write_settings(&Mouse, &now, &p.wanted, || true).unwrap();
        assert_eq!(
            model::restore_report(&now, &confirmed, &p.wanted)["status"],
            "verified"
        );
        assert_eq!(
            model::restore_report(&now, &now, &p.wanted)["status"],
            "unconfirmed"
        );
        a.changes.insert("profile".into(), "2".into());
        assert!(matches!(
            selected(points(), &now, &a, &Access::full()),
            Err(Failure::Invalid)
        ));
    }

    #[test]
    fn checkpoints_require_known_readback_and_acknowledgement() {
        let mut now = mouse(400);
        now.notice = Some("warning");
        let p = device::history::Point::of(&mouse(800)).unwrap();
        let points = || restore::earlier(std::slice::from_ref(&p), &now, &Mouse);
        let base = model::settings_version(&now);
        let mut a = Action {
            id: String::new(),
            target: "one".into(),
            action: Checkpoint::of(&base, &points()[0]).action,
            version: base,
            changes: Default::default(),
        };
        assert!(matches!(
            selected(points(), &now, &a, &Access::full()),
            Err(Failure::Denied)
        ));
        a.changes.insert("acknowledge".into(), true.into());
        assert!(selected(points(), &now, &a, &Access::full()).is_ok());
        now.origin = Origin::Assumed;
        assert!(!can_restore(&now, &Access::full()));
        now.origin = Origin::Device;
        now.identity = Identity::Unknown;
        assert!(!can_restore(&now, &Access::full()));
    }

    #[test]
    fn tool_actions_require_control_or_hardware_grants_and_known_unit() {
        let caps = Capabilities {
            travel: true,
            calibration: true,
            pad: true,
            motors: &[Motor::Weak],
            tunings: &[Tuning::Range],
            ..Default::default()
        };
        let mut s = Settings::new(Storage::Device, Origin::Device).with(
            Setting::Magnetic(4, Magnetic::Rapid),
            device::Input::Toggle(false),
        );
        s.can_restore_factory = true;
        let check = |s: &Settings, rights: &Access| {
            let mut item = Item::new("x", "device", "", "");
            caps.add(&mut item, s, rights);
            item.actions
                .into_iter()
                .map(|a| a["id"].as_str().unwrap().to_owned())
                .collect::<Vec<_>>()
        };
        assert!(check(&s, &Access::default()).is_empty());
        assert_eq!(
            check(
                &s,
                &Access {
                    control: true,
                    ..Default::default()
                }
            ),
            ["travel", "watch", "motor-0"]
        );
        assert_eq!(
            check(
                &s,
                &Access {
                    hardware: true,
                    ..Default::default()
                }
            ),
            ["factory-reset", "calibrate", "tune-0"]
        );
        s.identity = Identity::Unknown;
        assert!(check(&s, &Access::full()).is_empty());
    }
}
