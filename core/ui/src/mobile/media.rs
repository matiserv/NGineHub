mod sources;
use super::*;
use crate::osd::background::{self, Runtime};
use ngine_core::{
    moments::{self, Clip, Controller, Edit, Snapshot, Track},
    osd::{self, FrameMetric, Scope, Widget},
    telemetry::Metric,
};

pub(super) fn lookup(cx: &App, id: &str, g: &Access) -> Option<Clip> {
    if !g.clips {
        return None;
    }
    crate::moments::observer(cx)?
        .snapshot()
        .clips
        .iter()
        .find(|c| c.id == id)
        .cloned()
}
pub(super) fn open(clip: Clip) -> Option<std::fs::File> {
    moments::library::open_published(&moments::data_root().ok()?, &clip.id).ok()
}
fn recorder(s: &Snapshot) -> Item {
    let mut i = Item::new(
        "clip-recorder",
        "clips",
        "momentsNgine",
        crate::moments::label(s.status),
    );
    let c = &s.config;
    i.version = version(&(c, s.paused, s.mic_muted));
    i.read("buffer", t!("osd.buffer"), s.buffered_ms / 1000)["unit"] = "s".into();
    i.field(
        "muted",
        t!("mobile.mute"),
        "toggle",
        s.mic_muted,
        false,
        true,
    );
    i.field(
        "notify",
        t!("moments.notify"),
        "toggle",
        c.notifications,
        true,
        true,
    );
    i.field(
        "overlay",
        t!("moments.overlay"),
        "toggle",
        c.overlay,
        true,
        true,
    );
    i.range(
        "limit",
        t!("moments.limit"),
        c.limit_gb,
        [1, 1000, 1],
        "GB",
        true,
    );
    i.select(
        "shortcut",
        t!("moments.hotkey"),
        c.fkey,
        (1..=12).map(|k| (k, format!("F{k}"))),
        true,
    );
    i.field(
        "cleanup",
        t!("moments.cleanup"),
        "toggle",
        c.auto_delete,
        true,
        true,
    );
    i.action("consent", t!("mobile_system.configure"), true, true);
    if let Some((game, stats)) = &s.performance {
        let session = if s.status == moments::Status::Buffering {
            t!("moments.perf_live")
        } else {
            t!("moments.perf_last")
        };
        i.field("session", session, "read", game.name(), true, false);
        let rate = stats
            .fps_tenths
            .map(|rate| format!("{:.1}", rate as f64 / 10.))
            .unwrap_or_else(|| "—".into());
        i.field(
            "fps",
            t!("moments.perf_rate"),
            "read",
            format!("{rate} / {}", stats.target_fps),
            true,
            false,
        );
        for (key, label, count, unit) in [
            (
                "bitrate",
                t!("moments.perf_bitrate"),
                stats.bitrate_kbps.map(u64::from),
                "kb/s",
            ),
            (
                "latency",
                t!("moments.perf_delay"),
                stats.latency_ms.map(u64::from),
                "ms",
            ),
            (
                "dropped",
                t!("moments.perf_missed"),
                Some(stats.dropped),
                "",
            ),
            (
                "encoded",
                t!("moments.perf_encoded"),
                Some(stats.encoded),
                "",
            ),
            (
                "repeat",
                t!("moments.perf_repeat"),
                Some(stats.repeated),
                "",
            ),
        ] {
            i.field(key, label, "read", count, true, false)["unit"] = unit.into();
        }
    }
    if s.status == moments::Status::Buffering {
        i.action("record", t!("mobile.record"), false, false);
    }
    if s.paused {
        i.action("resume", t!("mobile.resume"), false, false)
    } else {
        i.action("pause", t!("mobile.pause"), false, false)
    }
    i.action("apply", t!("mobile.apply"), false, true);
    i
}
pub(super) fn game(c: &moments::Config, g: &moments::Game) -> Item {
    let mut i = Item::new(
        format!("clip-game-{}", version(&(&g.path, &g.class))),
        "game",
        g.name(),
        t!("moments.options"),
    );
    i.version = version(c);
    // Recording and audio-source consent can only be given on the desktop.
    i.read("enabled", t!("mobile.enabled"), g.enabled);
    if g.enabled {
        i.action("disable", t!("moments.disable"), false, true);
    }
    i.action("remove", t!("moments.remove"), true, true);
    i.range(
        "before",
        t!("moments.before"),
        g.before,
        [5, 60, 1],
        "s",
        false,
    );
    i.range(
        "after",
        t!("moments.after"),
        g.after,
        [1, 30, 1],
        "s",
        false,
    );
    i.select(
        "quality",
        t!("moments.quality"),
        g.high,
        [("false", "720p · 30 FPS"), ("true", "1080p · 60 FPS")],
        true,
    );
    for (key, label, on) in [
        ("kill", t!("hub.sync.game_kill"), g.kill),
        ("death", t!("hub.sync.game_death"), g.death),
        ("assist", t!("hub.sync.game_assist"), g.assist),
        ("other", t!("moments.other_event"), g.other),
    ] {
        i.field(key, label, "toggle", on, true, true);
    }
    for (enabled, key, label, value, stop) in [
        (
            g.sound,
            "game",
            t!("moments.game_level"),
            g.game_volume,
            t!("mobile_system.stop_game"),
        ),
        (
            g.discord,
            "discord",
            t!("moments.discord_level"),
            g.discord_volume,
            t!("mobile_system.stop_discord"),
        ),
        (
            g.microphone.is_some(),
            "mic",
            t!("moments.mic_level"),
            g.mic_volume,
            t!("mobile_system.stop_mic"),
        ),
    ] {
        if enabled {
            i.range(key, label, value, [0, 150, 1], "%", true);
            i.action(&format!("disable-{key}"), stop, true, true);
        }
    }
    i.action("apply", t!("mobile.apply"), false, true);
    i
}
// Revocation is one-way. Retain the game's identity, timings, volume and
// event rules so a later desktop opt-in doesn't require reconfiguration.
fn revoke(g: &mut moments::Game, a: &Action) -> Result {
    if !a.changes.is_empty() {
        return Err(Failure::Invalid);
    }
    match a.action.as_str() {
        "disable" if g.enabled => g.enabled = false,
        "disable-game" if g.sound => g.sound = false,
        "disable-mic" if g.microphone.is_some() => g.microphone = None,
        "disable-discord" if g.discord => g.discord = false,
        _ => return Err(Failure::Denied),
    }
    Ok(())
}
fn movie(c: &Clip, s: &Snapshot) -> Item {
    let mut i = Item::new(
        format!("clip-{}", c.id),
        "clips",
        &c.game,
        format!(
            "{} · {} s · {:.1} MB · {}",
            crate::moments::date(c.created_ms),
            c.duration_ms / 1000,
            c.bytes as f64 / 1e6,
            &c.id[..6]
        ),
    );
    i.field("poster", t!("screenui.preview"), "render", "", false, false);
    i.media = Some(c.id.clone());
    if !c.pinned && s.exporting.as_ref() != Some(&c.id) {
        i.action("delete", t!("moments.confirm_delete"), true, true);
    }
    i.version = version(&(c.id.as_str(), c.pinned, c.duration_ms, c.bytes));
    if c.pinned {
        i.action("unpin", t!("mobile.unpin"), false, true)
    } else {
        i.action("pin", t!("mobile.pin"), false, false)
    }
    if let Some(id) = &s.exporting {
        if *id == c.id {
            i.read("progress", t!("moments.export"), s.export_percent)["unit"] = "%".into();
        }
    } else if c.duration_ms > 0 && c.duration_ms <= 90000 {
        let d = c.duration_ms as u32;
        i.range(
            "start",
            t!("moments.trim_start"),
            0,
            [0, d, 100],
            "ms",
            true,
        );
        i.range("end", t!("moments.trim_end"), d, [0, d, 100], "ms", true);
        for (n, t) in c.tracks.iter().enumerate() {
            let label = match t {
                Track::Mix if c.tracks.len() > 1 => continue,
                Track::Mix => t!("moments.mix"),
                Track::Game => t!("moments.sound"),
                Track::Microphone => t!("moments.mic"),
                Track::Discord => "Discord",
            };
            i.range(&format!("gain-{n}"), label, 100, [0, 150, 1], "%", true);
        }
        i.action("export", t!("moments.export"), true, true);
    }
    i
}
pub(super) fn render(clips: &Controller, req: &Request, a: &Action) -> Outcome {
    if !req.access.clips || a.action != "poster" {
        return Err(Failure::Denied);
    }
    access(req)?;
    let snapshot = clips.snapshot();
    let clip = snapshot
        .clips
        .iter()
        .find(|c| a.target.strip_prefix("clip-") == Some(c.id.as_str()))
        .ok_or(Failure::Conflict)?;
    let mut item = movie(clip, &snapshot);
    item.action("poster", "", false, false);
    item.check(a)?;
    let root = moments::data_root().map_err(|_| Failure::Unavailable)?;
    let file = moments::library::open_poster(&root, &clip.id).map_err(|_| Failure::Unavailable)?;
    let mut decoder =
        image::ImageReader::with_format(std::io::BufReader::new(file), image::ImageFormat::Jpeg);
    let mut limits = image::Limits::default();
    limits.max_image_width = Some(4096);
    limits.max_image_height = Some(4096);
    limits.max_alloc = Some(48 * 1024 * 1024);
    decoder.limits(limits);
    let frame = decoder
        .decode()
        .map_err(|_| Failure::Unavailable)?
        .thumbnail(480, 270);
    access(req)?;
    super::frames(vec![frame.into_rgba8()], 0)
}
pub(super) fn items(clips: &Controller, out: &mut Vec<Item>) {
    let s = clips.snapshot();
    out.push(recorder(&s));
    out.extend(s.config.games.iter().map(|g| game(&s.config, g)));
    out.extend(s.clips.iter().rev().map(|c| movie(c, &s)));
}
pub(super) fn configure(
    controller: &Controller,
    before: moments::Config,
    next: moments::Config,
) -> Outcome {
    if !next.valid() {
        return Err(Failure::Invalid);
    }
    match controller.compare_config(before, next) {
        Some(true) => saved(),
        Some(false) => Err(Failure::Conflict),
        None => Err(Failure::Unknown),
    }
}
pub(super) fn consent(cx: &mut App, req: &Request, a: &Action) -> Outcome {
    if !req.access.clips || a.action != "consent" || !a.changes.is_empty() {
        return Err(Failure::Denied);
    }
    let clips = crate::moments::observer(cx).ok_or(Failure::Unavailable)?;
    recorder(&clips.snapshot()).check(a)?;
    access(req)?;
    cx.global::<crate::Navigation>()
        .show_section(crate::moments::PAGE, t!("moments.games"));
    requested()
}
pub(super) fn act(clips: &Controller, req: &Request, a: &Action) -> Outcome {
    if !req.access.clips {
        return Err(Failure::Denied);
    }
    let s = clips.snapshot();
    let mut next = s.config.clone();
    if a.target == "clip-backup" {
        return system::backups::recording_act(req, a, clips, s.config);
    }
    if a.target == "clip-recorder" {
        recorder(&s).check(a)?;
        access(req)?;
        if a.action != "apply" && !a.changes.is_empty() {
            return Err(Failure::Invalid);
        }
        match a.action.as_str() {
            "consent" => return Ok(Response::Ui),
            "record" => clips.mark(),
            "resume" => clips.pause(false),
            "pause" => clips.pause(true),
            "apply" => {
                let mut mute = None;
                for (k, v) in &a.changes {
                    match k.as_str() {
                        "muted" => mute = Some(v == true),
                        "limit" => next.limit_gb = number(v)?,
                        "cleanup" => next.auto_delete = v == true,
                        "notify" => next.notifications = v == true,
                        "overlay" => next.overlay = v == true,
                        "shortcut" => {
                            next.fkey = v
                                .as_str()
                                .and_then(|x| x.parse().ok())
                                .ok_or(Failure::Invalid)?
                        }
                        _ => return Err(Failure::Invalid),
                    }
                }
                if next != s.config {
                    configure(clips, s.config, next)?;
                }
                if let Some(m) = mute {
                    access(req)?;
                    clips.mute(m)
                } else {
                    return saved();
                }
            }
            _ => return Err(Failure::Invalid),
        }
    } else if a.target.starts_with("clip-game-") {
        let index = next
            .games
            .iter()
            .position(|g| a.target == format!("clip-game-{}", version(&(&g.path, &g.class))))
            .ok_or(Failure::Conflict)?;
        game(&s.config, &next.games[index]).check(a)?;
        if a.action == "remove" {
            if !a.changes.is_empty() {
                return Err(Failure::Invalid);
            }
            next.games.remove(index);
            access(req)?;
            return configure(clips, s.config, next);
        }
        let g = &mut next.games[index];
        if a.action != "apply" {
            revoke(g, a)?;
            access(req)?;
            return configure(clips, s.config, next);
        }
        for (k, v) in &a.changes {
            match k.as_str() {
                "before" => g.before = number(v)?,
                "after" => g.after = number(v)?,
                "quality" => g.high = v == "true",
                "kill" => g.kill = v == true,
                "death" => g.death = v == true,
                "assist" => g.assist = v == true,
                "other" => g.other = v == true,
                "game" => g.game_volume = number(v)?,
                "discord" => g.discord_volume = number(v)?,
                "mic" => g.mic_volume = number(v)?,
                _ => return Err(Failure::Invalid),
            }
        }
        access(req)?;
        return configure(clips, s.config, next);
    } else {
        let c = s
            .clips
            .iter()
            .find(|c| a.target.strip_prefix("clip-") == Some(c.id.as_str()))
            .ok_or(Failure::Conflict)?;
        movie(c, &s).check(a)?;
        access(req)?;
        if a.action == "export" {
            let mut edit = Edit::new(c);
            for (k, v) in &a.changes {
                match k.as_str() {
                    "start" => edit.start_ms = number(v)?.into(),
                    "end" => edit.end_ms = number(v)?.into(),
                    _ => {
                        let idx = k
                            .strip_prefix("gain-")
                            .and_then(|n| n.parse::<usize>().ok())
                            .ok_or(Failure::Invalid)?;
                        *edit.gains.get_mut(idx).ok_or(Failure::Invalid)? = number(v)?;
                    }
                }
            }
            if !edit.valid(c) {
                return Err(Failure::Invalid);
            }
            if !clips.export(&c.id, edit) {
                return Err(Failure::Unavailable);
            }
        } else if a.changes.is_empty() {
            if a.action == "delete" {
                clips.delete_unpinned(&c.id)
            } else {
                clips.pin(&c.id, a.action == "pin")
            }
        } else {
            return Err(Failure::Invalid);
        }
    }
    requested()
}
fn number(v: &Value) -> Result<u32> {
    v.as_u64()
        .and_then(|n| n.try_into().ok())
        .ok_or(Failure::Invalid)
}
fn choices<T: Copy + serde::Serialize>(
    i: &mut Item,
    key: &str,
    label: &str,
    values: &[T],
    all: impl Iterator<Item = (T, &'static str)>,
) {
    let values = values.iter().map(version).collect::<Vec<_>>();
    i.field(key, label, "list", values, true, true)["options"] = all
        .map(|(v, s)| json!({"id":version(&v),"label":s}))
        .collect();
}
fn picked<T: Copy + serde::Serialize>(v: &Value, all: &[T]) -> Result<Vec<T>> {
    v.as_array()
        .ok_or(Failure::Invalid)?
        .iter()
        .map(|id| {
            all.iter()
                .find(|&v| version(v) == *id)
                .copied()
                .ok_or(Failure::Invalid)
        })
        .collect()
}
const SCOPE: [Scope; 3] = [Scope::Pc, Scope::Game, Scope::Both];
pub(super) fn overlay(s: &osd::Settings, g: Option<&osd::Game>, grant: &Access) -> Item {
    let mut i = if let Some(g) = g {
        let name = g.path.file_stem().unwrap_or_default().to_string_lossy();
        let mut i = Item::new(
            format!("overlay-{}", version(&g.path)),
            "overlay",
            name,
            t!("osd.title"),
        );
        i.field(
            "override",
            t!("osd.override"),
            "toggle",
            g.layout.is_some(),
            true,
            true,
        );
        i
    } else {
        let mut i = Item::new("overlay", "overlay", t!("osd.title"), t!("osd.default"));
        i.field(
            "enabled",
            t!("osd.enable"),
            "toggle",
            s.enabled,
            false,
            grant.control || grant.hub,
        );
        i
    };
    i.version = version(s);
    let l = s.layout(g);
    if grant.hub {
        if let Some(game) = g {
            i.read("csv", t!("osd.csv"), game.csv.is_some());
            i.action("csv", t!("mobile_system.csv_pc"), true, true);
            if game.csv.is_some() {
                i.action("clear-csv", t!("osd.clear_csv"), true, true);
            }
            i.action("remove", t!("osd.remove"), true, true);
        } else {
            for (key, label, selected) in [
                ("visible-key", t!("osd.visible_key"), s.visibility_key),
                ("performance-key", t!("osd.perf_key"), s.performance_key),
            ] {
                i.select(
                    key,
                    label,
                    selected,
                    (0..=12).map(|key| {
                        (
                            key,
                            if key == 0 {
                                t!("osd.none").to_owned()
                            } else {
                                format!("Ctrl+Alt+F{key}")
                            },
                        )
                    }),
                    true,
                );
            }
            if s.games.len() < osd::MAX_GAMES {
                i.action("add", t!("mobile_system.exe_pc"), true, true);
            }
        }
        for (key, label, v) in [
            ("bar", t!("osd.strip"), l.bar),
            ("performance", t!("osd.perf"), l.performance),
            ("charts", t!("osd.graphs"), l.charts),
            ("contrast", t!("osd.contrast"), l.contrast),
            ("presentmon", t!("osd.pm"), l.presentmon),
        ] {
            i.field(key, label, "toggle", v, true, true);
        }
        i.select(
            "scope",
            t!("osd.usage"),
            version(&l.scope),
            SCOPE
                .into_iter()
                .zip([
                    t!("osd.scope_pc"),
                    t!("osd.scope_game"),
                    t!("osd.scope_both"),
                ])
                .map(|(k, n)| (version(&k), n)),
            true,
        );
        i.select(
            "gb",
            t!("osd.memory"),
            l.memory_gb,
            [("true", "GB"), ("false", "%")],
            true,
        );
        i.select(
            "corner",
            t!("osd.corner"),
            l.corner,
            [t!("osd.tl"), t!("osd.tr"), t!("osd.bl"), t!("osd.br")]
                .into_iter()
                .enumerate(),
            true,
        );
        i.range(
            "scale",
            t!("osd.scale"),
            l.scale.into(),
            [60, 200, 1],
            "%",
            true,
        );
        i.range(
            "opacity",
            t!("osd.opacity"),
            l.opacity.into(),
            [30, 100, 1],
            "%",
            true,
        );
        i.range(
            "margin",
            t!("osd.margin"),
            l.margin.into(),
            [0, 128, 1],
            "px",
            true,
        );
        i.range(
            "low",
            t!("osd.low_level"),
            l.low.into(),
            [1, 50, 1],
            "%",
            true,
        );
        choices(
            &mut i,
            "frames",
            t!("osd.frames"),
            &l.frames,
            FrameMetric::ALL.into_iter().zip([
                t!("osd.rates"),
                t!("osd.avgfps"),
                "1% low",
                t!("osd.low01"),
                t!("osd.mean"),
                "P99",
            ]),
        );
        choices(
            &mut i,
            "widgets",
            t!("osd.widgets"),
            &l.widgets,
            Widget::ALL.into_iter().zip([
                t!("osd.battery"),
                t!("osd.profile"),
                t!("osd.mic"),
                "ChatMix",
                t!("moments.title"),
            ]),
        );
        choices(
            &mut i,
            "metrics",
            t!("osd.perf"),
            &l.metrics,
            Metric::ALL.into_iter().map(|m| (m, m.label())),
        );
    }
    if grant.hub || grant.control {
        i.action("apply", t!("mobile.apply"), false, false);
    }
    i
}
pub(super) fn overlay_items(cx: &mut App, g: &Access, out: &mut Vec<Item>) {
    if !g.devices.is_empty() {
        return;
    }
    if g.hub {
        sources::refresh(cx);
    }
    let Some(r) = cx.try_global::<Runtime>().filter(|r| !r.broken) else {
        return;
    };
    let catalog = cx.try_global::<sources::Catalog>();
    let make = |game: Option<&osd::Game>| {
        let mut item = overlay(&r.settings, game, g);
        if g.hub
            && let Some(sources) = catalog
        {
            sources.fields(&mut item, r.settings.layout(game));
        }
        item
    };
    out.push(make(None));
    if g.hub {
        out.extend(r.settings.games.iter().map(|game| make(Some(game))));
    }
}
#[cfg(test)]
pub(super) fn patch_overlay(next: &mut osd::Settings, grant: &Access, a: &Action) -> Result {
    patch(next, grant, a, None)
}
fn patch(
    next: &mut osd::Settings,
    grant: &Access,
    a: &Action,
    catalog: Option<&sources::Catalog>,
) -> Result {
    if !grant.devices.is_empty() {
        return Err(Failure::Denied);
    }
    let index = if a.target == "overlay" {
        None
    } else {
        if !grant.hub {
            return Err(Failure::Denied);
        }
        Some(
            next.games
                .iter()
                .position(|g| format!("overlay-{}", version(&g.path)) == a.target)
                .ok_or(Failure::Conflict)?,
        )
    };
    let g = index.map(|n| &next.games[n]);
    let mut card = overlay(next, g, grant);
    let mut l = next.layout(g).clone();
    if grant.hub
        && let Some(sources) = catalog
    {
        sources.fields(&mut card, &l);
    }
    card.check(a)?;
    if a.action != "apply" {
        if !a.changes.is_empty() {
            return Err(Failure::Invalid);
        }
        match a.action.as_str() {
            "remove" => {
                next.games.remove(index.ok_or(Failure::Denied)?);
            }
            "clear-csv" => next.games[index.ok_or(Failure::Denied)?].csv = None,
            "add" | "csv" => (), // the user must choose a local path on the PC
            _ => return Err(Failure::Denied),
        }
        return Ok(());
    }
    for (k, v) in &a.changes {
        match k.as_str() {
            "enabled" => next.enabled = v == true,
            "override" => (),
            "visible-key" | "performance-key" => {
                let key = v
                    .as_str()
                    .and_then(|v| v.parse().ok())
                    .ok_or(Failure::Invalid)?;
                if k == "visible-key" {
                    next.visibility_key = key
                } else {
                    next.performance_key = key
                }
            }
            "monitor" | "battery" | "microphone" => {
                catalog.ok_or(Failure::Conflict)?.select(&mut l, k, v)?;
            }
            "scope" => {
                l.scope = SCOPE
                    .into_iter()
                    .find(|s| version(s) == *v)
                    .ok_or(Failure::Invalid)?
            }
            "bar" => l.bar = v == true,
            "performance" => l.performance = v == true,
            "charts" => l.charts = v == true,
            "gb" => l.memory_gb = v == "true",
            "presentmon" => l.presentmon = v == true,
            "contrast" => l.contrast = v == true,
            "corner" => {
                l.corner = v
                    .as_str()
                    .and_then(|v| v.parse().ok())
                    .ok_or(Failure::Invalid)?
            }
            "low" => l.low = number(v)? as u8,
            "opacity" => l.opacity = number(v)? as u8,
            "margin" => l.margin = number(v)? as u16,
            "scale" => l.scale = number(v)? as u16,
            "frames" => l.frames = picked(v, &FrameMetric::ALL)?,
            "widgets" => l.widgets = picked(v, &Widget::ALL)?,
            "metrics" => l.metrics = picked(v, &Metric::ALL)?,
            _ => return Err(Failure::Invalid),
        }
    }
    if let Some(n) = index {
        let inherit = a.changes.get("override").is_some_and(|v| v == false);
        if inherit && a.changes.len() > 1 {
            return Err(Failure::Invalid);
        }
        next.games[n].layout = (!inherit).then_some(l);
    } else {
        next.default_layout = l;
    }
    if !next.valid() {
        return Err(Failure::Invalid);
    }
    Ok(())
}
pub(super) fn overlay_act(cx: &mut App, req: &Request, a: &Action) -> Outcome {
    let r = cx
        .try_global::<Runtime>()
        .filter(|r| !r.broken)
        .ok_or(Failure::Unavailable)?;
    let mut next = r.settings.clone();
    patch(
        &mut next,
        &req.access,
        a,
        cx.try_global::<sources::Catalog>(),
    )?;
    if matches!(a.action.as_str(), "add" | "csv") {
        return sources::pick(cx, req, a, next);
    }
    access(req)?;
    next.save(&r.settings).map_err(|_| Failure::Conflict)?;
    cx.global_mut::<Runtime>().settings = next;
    background::configure(cx);
    saved()
}

#[cfg(test)]
mod tests {
    use super::*;
    fn action(item: &Item, action: &str, changes: Value) -> Action {
        Action {
            id: "x".into(),
            target: item.id.clone(),
            version: item.version.clone(),
            action: action.into(),
            changes: changes.as_object().unwrap().clone(),
        }
    }

    #[test]
    fn deletion_is_hidden_while_pinned_or_exporting_and_poster_is_render_only() {
        let mut s = Snapshot::default();
        let mut c = Clip {
            id: "a".repeat(32),
            game: "Game".into(),
            session: 1,
            created_ms: 1_700_000_000_000,
            duration_ms: 5_000,
            bytes: 1_000,
            markers: vec![],
            pinned: false,
            tracks: vec![Track::Game],
            edited: false,
            movie: r"C:\private\clip.mp4".into(),
            poster: r"C:\private\poster.jpg".into(),
        };
        let item = movie(&c, &s);
        assert!(
            item.fields
                .iter()
                .any(|f| f["key"] == "poster" && f["kind"] == "render" && f["writable"] == false)
        );
        assert!(!serde_json::to_string(&item).unwrap().contains("private"));
        assert_eq!(
            item.check(&action(&item, "poster", json!({}))),
            Err(Failure::Denied)
        );
        let delete = action(&item, "delete", json!({}));
        item.check(&delete).unwrap();
        c.pinned = true;
        assert_eq!(movie(&c, &s).check(&delete), Err(Failure::Denied));
        c.pinned = false;
        s.exporting = Some(c.id.clone());
        assert_eq!(movie(&c, &s).check(&delete), Err(Failure::Denied));
    }

    #[test]
    fn cleanup_requires_confirmation_and_source_selection_remains_local() {
        let s = Snapshot::default();
        let card = recorder(&s);
        assert!(
            card.actions
                .iter()
                .any(|a| a["id"] == "apply" && a["confirm"] == true)
        );
        card.check(&action(&card, "apply", json!({"cleanup":true})))
            .unwrap();
        card.check(&action(&card, "consent", json!({}))).unwrap();
        assert_eq!(
            card.check(&action(&card, "consent", json!({"microphone":"x"}))),
            Err(Failure::Denied)
        );
    }
}

#[cfg(test)]
mod recording_tests {
    use super::*;
    #[test]
    fn revocation_preserves_per_game_rules_and_cannot_reenable_sources() {
        let mut g = moments::Game::from_window(&ngine_platform::moments::Window {
            hwnd: 0,
            pid: 1,
            started: 0,
            path: std::env::temp_dir().join("game.exe"),
            class: "private".into(),
            title: String::new(),
        });
        g.folder = std::env::temp_dir();
        g.sound = true;
        g.discord = true;
        g.microphone = Some("private-input".into());
        let mut expected = g.clone();
        let card = |g: &moments::Game| {
            game(
                &moments::Config {
                    games: vec![g.clone()],
                    ..Default::default()
                },
                g,
            )
        };
        for id in ["disable-mic", "disable-game", "disable-discord", "disable"] {
            let i = card(&g);
            let mut action = Action {
                id: String::new(),
                target: i.id.clone(),
                version: i.version.clone(),
                action: id.to_owned(),
                changes: Default::default(),
            };
            i.check(&action).unwrap();
            action.changes.insert("game".to_owned(), json!(70));
            assert_eq!(revoke(&mut g, &action), Err(Failure::Invalid));
            action.changes.clear();
            revoke(&mut g, &action).unwrap();
            assert!(g.valid());
            assert_eq!(card(&g).check(&action), Err(Failure::Denied));
            assert_eq!(revoke(&mut g, &action), Err(Failure::Denied));
        }
        expected.enabled = false;
        expected.sound = false;
        expected.microphone = None;
        expected.discord = false;
        assert_eq!(g, expected);
        assert!(g.tracks().is_empty());
        assert!(!g.automatic());
    }
}
