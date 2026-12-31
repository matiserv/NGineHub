//! Mobile projections of shared hub and ScreenNGine models. Never serialize
//! Preferences, Layout, diagnostic logs or hardware instance strings to LAN.
pub(super) mod backups;
mod displays;
mod extensions;
mod management;
mod power;
mod rules;
use super::*;
use crate::{login, screens::gallery, status, update};
use ngine_core::{
    alerts::{Preferences, Rule, Trigger},
    config::Rgb,
    screen::{self, Display, Kind, Layout, Widget},
    telemetry::{Metric, Snapshot},
};

const APP_VERSION: &str = env!("CARGO_PKG_VERSION");

fn manage(g: &Access) -> bool {
    g.hub && g.devices.is_empty()
}

fn toggle(card: &mut Item, key: &str, label: &str, value: bool, advanced: bool) {
    card.field(key, label, "toggle", value, advanced, true);
}

fn changes_saved(ok: bool) -> Outcome {
    if ok {
        saved()
    } else {
        Err(Failure::Unavailable)
    }
}

struct UpdateStatus {
    checking: bool,
    release: Option<update::Release>,
    label: String,
}
impl Global for UpdateStatus {}

// Only an explicit user action can initiate a public release metadata check.
// Installation and OS approvals remain local to the PC.
fn check_updates(cx: &mut App) -> Outcome {
    if cx.try_global::<UpdateStatus>().is_some_and(|s| s.checking) {
        return Err(Failure::Unavailable);
    }
    cx.set_global(UpdateStatus {
        checking: true,
        release: None,
        label: t!("hub.update.checking").to_owned(),
    });
    cx.spawn(async move |cx| {
        let result = cx
            .background_executor()
            .spawn(async { update::check() })
            .await;
        let release = if let Ok(update::Status::Available(r)) = &result {
            Some(r.clone())
        } else {
            None
        };
        let label = match result {
            Ok(update::Status::Current) => t!("hub.update.current").to_owned(),
            Ok(update::Status::Empty) => t!("hub.update.empty").to_owned(),
            Ok(update::Status::Available(release)) => {
                t!("hub.update.available", release.version).to_string()
            }
            Err(_) => t!("hub.update.error").to_owned(),
        };
        cx.update(|cx| {
            cx.set_global(UpdateStatus {
                checking: false,
                release,
                label,
            })
        });
    })
    .detach();
    requested()
}

fn hub_card(cx: &App) -> Item {
    let mut card = Item::new(
        "hub",
        "hub",
        "NGineHub",
        t!("hub.about.version", APP_VERSION).to_string(),
    );
    let update = cx.try_global::<UpdateStatus>();
    if let Some(update) = update {
        card.read("release", t!("hub.update.check"), &update.label);
    }
    let scanning = cx.global::<Inventory>().scanning;
    if !scanning {
        card.action("rescan", t!("mobile.rescan"), false, false);
    }
    if !update.is_some_and(|s| s.checking) {
        card.action("updates", t!("hub.update.check"), false, false);
    }
    #[cfg(windows)]
    if update.is_some_and(|s| s.release.is_some()) {
        card.action("install", t!("mobile_system.install"), false, true);
    }
    card.version = version(&(APP_VERSION, scanning, update.map(|s| &s.label)));
    card
}

fn entries(cx: &App) -> &'static [crate::Integration] {
    cx.try_global::<login::Registry>().map_or(&[], |r| r.0)
}

fn startup_entries(
    registry: &'static [crate::Integration],
) -> impl Iterator<Item = &'static crate::Integration> {
    let audio = crate::sound::owner(registry).filter(|a| !registry.iter().any(|e| e.id == a.id));
    registry.iter().chain(audio)
}

// One independently versioned switch per startup target. Use the same
// transaction and rollback rules as the PC, including a shared host.
fn startup(cx: &App, entry: Option<&crate::Integration>, writable: bool) -> Item {
    let (id, name, on, available) = if let Some(entry) = entry {
        let unlocked = !(entry.isolated)();
        let on = unlocked && login::enabled(entry, cx);
        let available = unlocked && (on || entry.startup.map_or(writable, |s| s.available()));
        (
            format!("hub-login-{}", token(entry.id)),
            entry.name,
            on,
            available,
        )
    } else {
        let on = status::STARTUP.enabled();
        ("hub-login".to_owned(), "NGineHub", on, writable || on)
    };
    let mut card = Item::new(id, "hub", name, t!("hub.startup"));
    card.version = version(&(on, available));
    toggle(&mut card, "login", t!("hub.startup"), on, false);
    if available {
        card.action("apply", t!("mobile.apply"), false, true);
    } else {
        card.read_only();
    }
    card
}

fn alerts(prefs: &Preferences) -> Item {
    let mut card = Item::new("hub-alerts", "hub", t!("alerts.tab"), t!("alerts.where"));
    card.version = version(&(
        prefs.background,
        prefs.title_bar,
        prefs.tray,
        prefs.bluetooth_battery,
    ));
    toggle(
        &mut card,
        "bluetooth",
        t!("charge.bluetooth"),
        prefs.bluetooth_battery,
        true,
    );
    toggle(
        &mut card,
        "background",
        t!("alerts.background"),
        prefs.background,
        false,
    );
    toggle(
        &mut card,
        "title",
        t!("alerts.title_bar"),
        prefs.title_bar,
        true,
    );
    use ngine_core::alerts::TrayStyle;
    let selected = match prefs.tray {
        TrayStyle::Off => "off",
        TrayStyle::Level => "level",
        TrayStyle::Percent => "percent",
    };
    card.select(
        "tray",
        t!("alerts.tray"),
        selected,
        [
            ("off", t!("alerts.tray.off")),
            ("level", t!("alerts.tray.battery")),
            ("percent", t!("alerts.tray.number")),
        ],
        true,
    );
    card.action("apply", t!("mobile.apply"), false, false);
    card
}

fn boolean(v: &Value) -> Result<bool> {
    v.as_bool().ok_or(Failure::Invalid)
}
fn integer(v: &Value) -> Result<u16> {
    v.as_u64()
        .and_then(|n| n.try_into().ok())
        .ok_or(Failure::Invalid)
}
fn selected(v: &Value) -> Result<usize> {
    v.as_str()
        .and_then(|s| s.parse().ok())
        .ok_or(Failure::Invalid)
}

fn diagnostics(cx: &App) -> Item {
    let inventory = cx.global::<Inventory>();
    let mut card = Item::new(
        "hub-diagnostics",
        "hub",
        t!("mobile.reports"),
        t!("hub.about.version", APP_VERSION).to_string(),
    );
    card.read("devices", t!("hub.devices.group"), inventory.reports.len());
    card.read(
        "rgb",
        "RGB",
        inventory
            .reports
            .iter()
            .filter(|r| r.device.shared_rgb)
            .count(),
    );
    // Report only the public model names already used by the desktop support
    // form. In particular, do not append USB addresses, paths, or trace logs.
    for (i, r) in inventory.reports.iter().enumerate() {
        card.read(
            &format!("device{i}"),
            r.entry.name,
            crate::report::public_name(r.entry.id, &r.device),
        );
    }
    card.version = inventory.generation.to_string();
    card
}

pub(super) fn ui_items(cx: &App, g: &Access, out: &mut Vec<Item>) {
    if g.control && g.devices.is_empty() {
        displays::refresh(cx);
    }
    if g.reports && g.devices.is_empty() {
        out.push(diagnostics(cx));
    }
    if !manage(g) {
        return;
    }
    out.push(hub_card(cx));
    management::items(cx, g, out);
    let Some(state) = cx.try_global::<status::Status>() else {
        return;
    };
    let writable = state.outside && !state.broken;
    let can_start = writable && status::STARTUP.available();
    out.push(startup(cx, None, can_start));
    if writable {
        let prefs = &state.preferences;
        out.push(alerts(prefs));
        for rule in &prefs.rules {
            out.push(rules::Editor::new(cx, g, rule).card(rule, false));
        }
        if prefs.rules.len() < 256 {
            let rule = Rule::new(Trigger::BatteryBelow(10));
            out.push(rules::Editor::new(cx, g, &rule).card(&rule, true));
        }
    }
    // Audio can own a separate startup target without a standalone module card.
    for entry in startup_entries(entries(cx)).filter(|e| !entries(cx).iter().any(|m| m.id == e.id))
    {
        out.push(startup(cx, Some(entry), can_start));
    }
}

pub(super) fn ui_act(cx: &mut App, req: &Request, a: &Action) -> Outcome {
    if !manage(&req.access) {
        return Err(Failure::Denied);
    }
    if a.target == "hub" {
        hub_card(cx).check(a)?;
        access(req)?;
        match a.action.as_str() {
            "rescan" => {
                Inventory::refresh(cx);
                return requested();
            }
            "updates" => return check_updates(cx),
            #[cfg(windows)]
            "install" => {
                let release = cx
                    .global::<UpdateStatus>()
                    .release
                    .clone()
                    .ok_or(Failure::Conflict)?;
                cx.set_global(crate::home::PendingUpdate(release));
                cx.global::<crate::Navigation>().home();
                cx.refresh_windows();
                return requested();
            }
            _ => return Err(Failure::Denied),
        }
    }
    let state = cx
        .try_global::<status::Status>()
        .ok_or(Failure::Unavailable)?;
    let writable = state.outside && !state.broken;
    let registry = entries(cx);
    if a.target.starts_with("hub-module-") || a.target.starts_with("hub-backup-") {
        return management::act(cx, req, a);
    }
    if a.target.starts_with("hub-login") {
        let entry = if a.target == "hub-login" {
            None
        } else {
            Some(
                startup_entries(registry)
                    .find(|e| format!("hub-login-{}", token(e.id)) == a.target)
                    .ok_or(Failure::Denied)?,
            )
        };
        startup(cx, entry, writable && status::STARTUP.available()).check(a)?;
        let on = boolean(a.changes.get("login").ok_or(Failure::Invalid)?)?;
        access(req)?;
        let ok = if let Some(e) = entry {
            login::set(e, registry, on, cx)
        } else {
            login::set_hub(on, cx)
        };
        if !ok {
            return Err(Failure::Unavailable);
        }
        cx.refresh_windows();
        return saved();
    }
    if !writable {
        return Err(Failure::Unavailable);
    }
    let prefs = &state.preferences;
    if a.target == "hub-alerts" {
        alerts(prefs).check(a)?;
        let mut bluetooth = prefs.bluetooth_battery;
        let (mut background, mut title, mut tray) = (prefs.background, prefs.title_bar, prefs.tray);
        use ngine_core::alerts::TrayStyle;
        for (key, v) in &a.changes {
            match key.as_str() {
                "background" => background = boolean(v)?,
                "bluetooth" => bluetooth = boolean(v)?,
                "title" => title = boolean(v)?,
                "tray" => {
                    tray = match v.as_str() {
                        Some("off") => TrayStyle::Off,
                        Some("level") => TrayStyle::Level,
                        Some("percent") => TrayStyle::Percent,
                        _ => return Err(Failure::Invalid),
                    }
                }
                _ => return Err(Failure::Invalid),
            }
        }
        access(req)?;
        return changes_saved(status::edit(cx, |p| {
            p.background = background;
            p.bluetooth_battery = bluetooth;
            p.title_bar = title;
            p.tray = tray;
        }));
    }
    let new = a.target == "hub-alert-new";
    let rule = if new {
        if prefs.rules.len() >= 256 || prefs.rules.iter().any(|r| r.id == u32::MAX) {
            return Err(Failure::Unavailable);
        }
        Rule::new(Trigger::BatteryBelow(10))
    } else {
        prefs
            .rules
            .iter()
            .find(|r| format!("hub-alert-{}", r.id) == a.target)
            .cloned()
            .ok_or(Failure::Denied)?
    };
    let editor = rules::Editor::new(cx, &req.access, &rule);
    editor.card(&rule, new).check(a)?;
    if matches!(a.action.as_str(), "test" | "remove") && !a.changes.is_empty() {
        return Err(Failure::Invalid);
    }
    if a.action == "test" {
        access(req)?;
        let notice = crate::preferences::alerts::preview(&rule, cx);
        if !status::show(&notice, cx.global::<crate::Navigation>(), cx) {
            return Err(Failure::Unavailable);
        }
        return requested();
    }
    let changed = if a.action == "remove" {
        rule
    } else {
        editor.patch(rule, a)?
    };
    access(req)?;
    changes_saved(status::edit(cx, |p| {
        if new {
            p.add(changed);
        } else if a.action == "remove" {
            p.rules.retain(|r| r.id != changed.id);
        } else if let Some(old) = p.rules.iter_mut().find(|r| r.id == changed.id) {
            *old = changed;
        }
    }))
}

fn metrics() -> Item {
    let now = Snapshot::sample(Metric::ALL);
    let mut card = Item::new(
        "monitor-pc",
        "monitor",
        t!("osd.monitor"),
        t!("screenui.missing"),
    );
    for m in Metric::ALL {
        let value = now.reading(m).map_or_else(|| "—".to_owned(), |r| r.text);
        card.read(&format!("{m:?}"), m.label(), value);
    }
    card.version = version(&card.fields);
    card
}

pub(super) fn items(g: &Access, out: &mut Vec<Item>) {
    if !g.devices.is_empty() {
        return;
    }
    extensions::items(g, out);
    power::items(g, out);
    if g.reports {
        out.push(metrics());
    }
    let catalog = displays::inputs();
    for (id, name, display) in screen::displays() {
        let card = match screen::read_saved(&id) {
            Ok(saved) => {
                if manage(g) && g.control {
                    let backup = backups::screen_item(&id, &name, saved.as_ref());
                    if !backup.actions.is_empty() {
                        out.push(backup);
                    }
                }
                panel(&id, &name, display, saved.as_ref(), g, &catalog)
            }
            Err(_) => Item::new(screen_id(&id), "screen", name, t!("screenui.damaged")),
        };
        out.push(card);
    }
}

fn screen_id(id: &str) -> String {
    format!("screen-{}", token(id))
}

fn paint([r, g, b]: [u8; 3]) -> String {
    model::color(Rgb(r, g, b))
}
fn color(v: &Value) -> Result<[u8; 3]> {
    let Rgb(r, g, b) = model::parse_color(v).ok_or(Failure::Invalid)?;
    Ok([r, g, b])
}

fn layers(layout: &Layout) -> Vec<Value> {
    layout
        .widgets
        .iter()
        .enumerate()
        .map(|(i, w)| {
            // Widget.text may be an absolute video path or an RGB key. Geometry
            // is the only representation of these private layers on a phone.
            json!({
                "id":i.to_string(), "label":format!("{} · {}",i+1,gallery::title(w.kind)),
                "x":f64::from(w.x)/1000.0, "y":f64::from(w.y)/1000.0,
                "width":f64::from(w.width)/1000.0, "height":f64::from(w.height)/1000.0,
                "color":paint(w.color),
            })
        })
        .collect()
}

fn coordinate(v: &Value, size: bool) -> Result<u16> {
    let n = v
        .as_f64()
        .filter(|n| (0.0..=1.0).contains(n))
        .ok_or(Failure::Invalid)?;
    let n = (n * 1000.).round() as u16;
    if (size && n == 0) || (!size && n >= 1000) {
        return Err(Failure::Invalid);
    }
    Ok(n)
}

fn arrange(layout: &mut Layout, value: &Value) -> Result {
    let points = value.as_array().ok_or(Failure::Invalid)?;
    if points.len() != layout.widgets.len() {
        return Err(Failure::Invalid);
    }
    for (i, (w, p)) in layout.widgets.iter_mut().zip(points).enumerate() {
        if p["id"].as_str().and_then(|id| id.parse::<usize>().ok()) != Some(i) {
            return Err(Failure::Invalid);
        }
        w.x = coordinate(&p["x"], false)?;
        w.y = coordinate(&p["y"], false)?;
        w.width = coordinate(&p["width"], true)?;
        w.height = coordinate(&p["height"], true)?;
        w.color = color(&p["color"])?;
    }
    Ok(())
}

// Media is a separate, validated upload. The catalog cannot construct a
// file path on the PC or enable SDK content.
fn addable(d: Display, engine: bool) -> impl Iterator<Item = Kind> {
    gallery::kinds(d, engine).filter(|k| *k != Kind::Media)
}

#[cfg(test)]
pub(super) fn screen_card(
    id: &str,
    name: &str,
    d: Display,
    saved: Option<&Layout>,
    g: &Access,
) -> Item {
    panel(id, name, d, saved, g, &displays::Inputs::default())
}

fn panel(
    id: &str,
    name: &str,
    d: Display,
    saved: Option<&Layout>,
    g: &Access,
    inputs: &displays::Inputs,
) -> Item {
    let engine = inputs.engines.contains(id);
    let initial = screen::initial(id);
    let l = saved.unwrap_or(&initial);
    let upload = screen::upload_only(id);
    let mut card = Item::new(
        screen_id(id),
        "screen",
        name,
        format!("ScreenNGine · {} × {}", d.width, d.height),
    );
    // Include existence as well as contents. A newly created default file
    // also conflicts with an edit based on a previously missing layout.
    card.version = version(&(saved, d, upload, engine));
    if upload {
        card.read(
            "transfer",
            t!("screenui.display_settings"),
            t!("screenui.transfer_hint"),
        );
    } else {
        toggle(&mut card, "enabled", t!("mobile.enabled"), l.enabled, false);
    }
    card.range(
        "brightness",
        t!("screenui.brightness"),
        l.brightness.into(),
        [0, 100, 1],
        "%",
        false,
    );
    card.select(
        "page",
        t!("mobile.page"),
        l.active_page,
        (0..l.page_count()).filter_map(|index| {
            let p = l.page(index)?;
            let name = if !g.control || p.name.is_empty() {
                format!("{} {}", t!("mobile.page"), index + 1)
            } else {
                format!("{} · {}", index + 1, p.name)
            };
            Some((index, name))
        }),
        false,
    );
    if !g.control {
        card.read_only();
        return card;
    }
    card.field("frame", t!("screenui.preview"), "render", "", false, false);
    card.field(
        "page-name",
        t!("oled.page.name"),
        "text",
        &l.page_name,
        true,
        true,
    );
    card.select(
        "rotation",
        t!("screenui.orientation"),
        l.rotation,
        [0, 90, 180, 270].map(|n| (n, format!("{n}°"))),
        true,
    );
    card.field(
        "background",
        t!("screenui.background"),
        "color",
        paint(l.background),
        true,
        true,
    );
    if !upload {
        toggle(
            &mut card,
            "notifications",
            t!("screenui.notify"),
            l.notifications,
            true,
        );
        toggle(
            &mut card,
            "shift",
            t!("screenui.shift"),
            l.burn_in_shift,
            true,
        );
        card.range(
            "blank",
            t!("screenui.blank"),
            l.blank_after.into(),
            [0, 1440, 1],
            "min",
            true,
        );
    }
    if !l.widgets.is_empty() {
        let positions = layers(l);
        let options = positions
            .iter()
            .enumerate()
            .map(|(i, v)| (i, v["label"].as_str().unwrap_or_default()));
        card.select(
            "layer",
            t!("osd.widgets"),
            l.widgets.len() - 1,
            options,
            true,
        );
        let f = card.field(
            "layout",
            t!("screenui.layout"),
            "grid",
            positions,
            true,
            true,
        );
        f["aspect"] = json!(if matches!(l.rotation, 90 | 270) {
            f64::from(d.height) / f64::from(d.width)
        } else {
            f64::from(d.width) / f64::from(d.height)
        });
        f["resize"] = true.into();
        for (i, w) in l.widgets.iter().enumerate() {
            if let Kind::Instrument(part) = w.kind {
                if part == screen::Instrument::Battery {
                    let mut options =
                        vec![(String::new(), t!("screenui.native_battery").to_owned())];
                    options.extend(
                        inputs
                            .batteries
                            .iter()
                            .map(|(key, name)| (token(key), name.clone())),
                    );
                    let current = if w.text.is_empty() {
                        String::new()
                    } else {
                        token(&w.text)
                    };
                    if options.iter().all(|(id, _)| id != &current) {
                        options.push((current.clone(), t!("screenui.offline").to_owned()));
                    }
                    card.select(
                        &format!("battery-{i}"),
                        &format!("{} · {}", i + 1, t!("oled.item.battery")),
                        current,
                        options,
                        true,
                    );
                } else if let Some(source) = part.source() {
                    let choices = gallery::sensors(engine);
                    if let Some(index) = choices.iter().position(|s| *s == source) {
                        card.select(
                            &format!("source-{i}"),
                            &format!("{} · {}", i + 1, t!("oled.item.value")),
                            index,
                            choices.into_iter().enumerate().map(|(i, s)| (i, s.name())),
                            true,
                        );
                    }
                }
            }
            if w.kind == Kind::Text {
                card.field(
                    &format!("text-{i}"),
                    &format!("{} · {}", i + 1, t!("screenui.text")),
                    "text",
                    &w.text,
                    true,
                    true,
                );
            }
        }
    }
    if gallery::has_room(&l.widgets, Kind::Text) {
        card.select(
            "widget",
            t!("screenui.new"),
            0,
            addable(d, engine)
                .enumerate()
                .map(|(i, k)| (i, gallery::title(k))),
            true,
        );
    }
    if l.page_count() < screen::MAX_PAGES {
        let views = screen::views(d, engine);
        if !views.is_empty() {
            card.select(
                "template",
                t!("screenui.group.views"),
                0,
                views.iter().enumerate().map(|(i, p)| (i, &p.name)),
                true,
            );
            card.action("template", t!("screenui.group.views"), true, false);
        }
    }
    card.action("apply", t!("mobile.apply"), false, false);
    if upload && g.hardware {
        card.action("transfer", t!("screenui.transfer"), false, true);
        if screen::has_clock(id) {
            card.action("clock", t!("screenui.show_clock"), true, true);
        }
    }
    if gallery::has_room(&l.widgets, Kind::Text) {
        card.action("add", t!("screenui.new"), true, false);
        if gallery::has_room(&l.widgets, Kind::Media) {
            card.action("import", t!("screenui.media"), true, true);
            card.actions.last_mut().unwrap()["upload"] = "image/*,video/*".into();
        }
    }
    if !l.widgets.is_empty() {
        if l.widgets.len() > 1 {
            card.action("front", t!("screenui.up"), true, false);
        }
        card.action("remove", t!("screenui.delete"), true, true);
    }
    if l.page_count() < screen::MAX_PAGES {
        card.action("page-new", t!("oled.page.add"), true, false);
        card.action("page-copy", t!("oled.page.copy"), true, false);
    }
    if l.page_count() > 1 {
        if l.active_page > 0 {
            card.action("left", t!("oled.page.left"), true, false);
        }
        if l.active_page + 1 < l.page_count() {
            card.action("right", t!("oled.page.right"), true, false);
        }
        card.action("page-delete", t!("oled.page.delete"), true, true);
    }
    card
}

#[cfg(test)]
pub(super) fn edited(l: Layout, d: Display, a: &Action) -> Result<Layout> {
    edit_screen(l, d, a, false, &displays::Inputs::default())
}

fn edit_screen(
    mut l: Layout,
    d: Display,
    a: &Action,
    engine: bool,
    inputs: &displays::Inputs,
) -> Result<Layout> {
    let mut page = l.active_page;
    let mut widget = 0;
    let mut template = 0;
    let mut layer = l.widgets.len().saturating_sub(1);
    for (key, v) in &a.changes {
        match key.as_str() {
            "enabled" => l.enabled = boolean(v)?,
            "brightness" => l.brightness = integer(v)?.try_into().map_err(|_| Failure::Invalid)?,
            "page" => page = selected(v)?,
            "page-name" => l.page_name = v.as_str().ok_or(Failure::Invalid)?.trim().to_owned(),
            "rotation" => l.rotation = selected(v)?.try_into().map_err(|_| Failure::Invalid)?,
            "background" => l.background = color(v)?,
            "notifications" => l.notifications = boolean(v)?,
            "shift" => l.burn_in_shift = boolean(v)?,
            "blank" => l.blank_after = integer(v)?,
            "layout" => arrange(&mut l, v)?,
            "layer" => layer = selected(v)?,
            "widget" => widget = selected(v)?,
            "template" => template = selected(v)?,
            key if key.starts_with("source-") || key.starts_with("battery-") => {
                let (kind, index) = key.split_once('-').ok_or(Failure::Invalid)?;
                let index = index.parse::<usize>().map_err(|_| Failure::Invalid)?;
                let w = l.widgets.get_mut(index).ok_or(Failure::Invalid)?;
                let Kind::Instrument(part) = w.kind else {
                    return Err(Failure::Denied);
                };
                if kind == "battery" && part == screen::Instrument::Battery {
                    w.text = if v == "" {
                        String::new()
                    } else {
                        inputs
                            .batteries
                            .iter()
                            .find(|(k, _)| token(k) == *v)
                            .ok_or(Failure::Conflict)?
                            .0
                            .clone()
                    };
                } else if kind == "source"
                    && part.source().is_some()
                    && part != screen::Instrument::Battery
                {
                    let source = gallery::sensors(engine)
                        .into_iter()
                        .nth(selected(v)?)
                        .ok_or(Failure::Invalid)?;
                    w.kind = Kind::Instrument(part.with_source(source));
                } else {
                    return Err(Failure::Denied);
                }
            }
            _ => {
                let i = key
                    .strip_prefix("text-")
                    .and_then(|s| s.parse::<usize>().ok())
                    .ok_or(Failure::Invalid)?;
                let w = l
                    .widgets
                    .get_mut(i)
                    .filter(|w| w.kind == Kind::Text)
                    .ok_or(Failure::Denied)?;
                w.text = v.as_str().ok_or(Failure::Invalid)?.to_owned();
            }
        }
    }
    // A draft edits the original canvas. Never apply coordinates from a
    // previous page to a newly selected one, even when layer counts match.
    if page != l.active_page
        && !matches!(a.action.as_str(), "apply" | "transfer" | "frame" | "import")
    {
        return Err(Failure::Invalid);
    }
    let ok = match a.action.as_str() {
        "apply" | "transfer" | "frame" | "import" => l.select_page(page),
        "clock" => a.changes.is_empty(),
        "page-new" => l.add_page(String::new()),
        "page-copy" => l.duplicate_page(l.page_name.clone()),
        "page-delete" => l.remove_page(),
        "left" => l.active_page > 0 && l.move_page(l.active_page - 1),
        "right" => l.move_page(l.active_page + 1),
        "template" => {
            let p = screen::views(d, engine)
                .into_iter()
                .nth(template)
                .ok_or(Failure::Invalid)?;
            if !l.add_page(p.name) {
                return Err(Failure::Invalid);
            }
            l.widgets = p.widgets;
            l.background = p.background;
            true
        }
        "add" => {
            let kind = addable(d, engine).nth(widget).ok_or(Failure::Invalid)?;
            let mut w = gallery::fresh(kind, d);
            if kind == Kind::Instrument(screen::Instrument::Battery)
                && let [only] = inputs.batteries.as_slice()
            {
                w.text.clone_from(&only.0);
            }
            gallery::insert(&mut l.widgets, w);
            true
        }
        "remove" | "front" if layer < l.widgets.len() => {
            let w = l.widgets.remove(layer);
            if a.action == "front" {
                l.widgets.push(w);
            }
            true
        }
        _ => return Err(Failure::Denied),
    };
    if !ok || !l.valid() {
        return Err(Failure::Invalid);
    }
    Ok(l)
}

fn screen_draft(
    req: &Request,
    a: &Action,
    preview: bool,
) -> Result<(String, Display, Option<Layout>, Layout)> {
    let g = &req.access;
    if !g.control || !g.devices.is_empty() {
        return Err(Failure::Denied);
    }
    let (id, name, d) = screen::displays()
        .into_iter()
        .find(|(id, _, _)| screen_id(id) == a.target)
        .ok_or(Failure::Unavailable)?;
    let previous = screen::read_saved(&id).map_err(|_| Failure::Unavailable)?;
    let inputs = displays::inputs();
    let mut card = panel(&id, &name, d, previous.as_ref(), g, &inputs);
    if preview {
        if a.action != "frame" {
            return Err(Failure::Invalid);
        }
        card.action("frame", "", false, false);
    }
    card.check(a)?;
    let next = edit_screen(
        previous.clone().unwrap_or_else(|| screen::initial(&id)),
        d,
        a,
        inputs.engines.contains(&id),
        &inputs,
    )?;
    access(req)?;
    Ok((id, d, previous, next))
}

pub(super) fn render(req: &Request, a: &Action) -> Outcome {
    let (_, d, _, next) = screen_draft(req, a, true)?;
    displays::preview(req, &next, d)
}

pub(super) fn act(req: &Request, a: &Action) -> Outcome {
    if a.target.starts_with("screen-backup-") {
        return backups::screen_act(req, a);
    }
    if a.target.starts_with("integration-power-") {
        return power::act(req, a);
    }
    if a.target.starts_with("extension-") {
        return extensions::act(req, a);
    }
    let g = &req.access;
    let (id, d, previous, mut next) = screen_draft(req, a, false)?;
    if matches!(a.action.as_str(), "transfer" | "clock") {
        if !g.hardware || !screen::upload_only(&id) {
            return Err(Failure::Denied);
        }
        if a.action == "clock" {
            screen::sync_clock(&id).map_err(|_| Failure::Unknown)?;
        } else {
            // Validate and render only the already saved layout. A transfer
            // never implicitly stores a draft as if the PC had confirmed it.
            if !a.changes.is_empty() {
                return Err(Failure::Invalid);
            }
            let frame = displays::frame(req, &next, d, false)?;
            access(req)?;
            if screen::read_saved(&id).map_err(|_| Failure::Unavailable)? != previous {
                return Err(Failure::Conflict);
            }
            access(req)?;
            screen::upload(&id, d, &next, frame).map_err(|_| Failure::Unknown)?;
        }
        return Ok(Response::Message("applied", t!("screenui.sent")));
    }
    let mut media = if a.action == "import" {
        Some(displays::import(req, &mut next, d)?)
    } else {
        None
    };
    if !screen::displays()
        .iter()
        .any(|(key, _, display)| *key == id && *display == d)
    {
        return Err(Failure::Unavailable);
    }
    access(req)?;
    if !screen::save_if_unchanged(&id, previous.as_ref(), &next)
        .map_err(|_| Failure::Unavailable)?
    {
        return Err(Failure::Conflict);
    }
    if let Some(media) = media.as_mut() {
        media.commit();
    }
    saved()
}

#[cfg(test)]
mod tests {
    use super::*;

    const PANEL: Display = Display {
        width: 128,
        height: 32,
        round: false,
        mono: true,
    };

    fn change(item: &Item, action: &str, changes: Value) -> Action {
        Action {
            id: "21fa8251-b39d-4c04-b0c6-5673bb5dbb39".into(),
            target: item.id.clone(),
            version: item.version.clone(),
            changes: changes.as_object().unwrap().clone(),
            action: action.into(),
        }
    }

    #[test]
    fn scoped_access_never_includes_global_screen_or_startup_operations() {
        let mut grant = Access::full();
        assert!(manage(&grant));
        grant.devices.push("one".into());
        assert!(!manage(&grant));
        let mut list = vec![];
        items(&grant, &mut list);
        assert!(list.is_empty());
    }

    #[test]
    fn read_only_phone_cannot_see_canvas_contents_or_submit_changes() {
        let l = Layout {
            page_name: "private-title".into(),
            ..Layout::default()
        };
        let card = screen_card("private-id", "OLED", PANEL, Some(&l), &Access::default());
        let serialized = serde_json::to_string(&card).unwrap();
        assert!(!serialized.contains("private-"));
        assert!(card.fields.iter().all(|field| field["writable"] == false));
        assert!(card.actions.is_empty());
        assert_eq!(
            card.check(&change(&card, "apply", json!({"enabled":true}))),
            Err(Failure::Denied)
        );
    }

    #[test]
    fn geometry_never_exposes_media_or_enables_local_sdk() {
        let media = Widget {
            text: r"C:\private\clip.gif".into(),
            ..Widget::new(Kind::Media)
        };
        let rgb = Widget {
            text: "private-rgb".into(),
            ..Widget::new(Kind::Rgb)
        };
        let l = Layout {
            widgets: vec![media, rgb],
            ..Layout::default()
        };
        let card = screen_card("private-screen", "OLED", PANEL, Some(&l), &Access::full());
        assert!(!serde_json::to_string(&card).unwrap().contains("private"));
        let mut points = layers(&l);
        points[0]["x"] = json!(0.124);
        points[0]["width"] = json!(0.871);
        points[0]["text"] = json!("new media");
        let a = change(&card, "apply", json!({"layout":points,"rotation":"90"}));
        card.check(&a).unwrap();
        let next = edited(l.clone(), PANEL, &a).unwrap();
        assert_eq!(next.widgets[0].x, 124);
        assert_eq!(next.widgets[0].width, 871);
        assert_eq!(next.widgets[0].text, l.widgets[0].text);
        assert_eq!(next.widgets[1], l.widgets[1]);
        assert_eq!(next.rotation, 90);
        for attack in [
            json!({"text-0":"other"}),
            json!({"app_content":true}),
            json!({"media":"other"}),
            json!({"text-1":"other"}),
        ] {
            assert_eq!(
                card.check(&change(&card, "apply", attack)),
                Err(Failure::Denied)
            );
        }
    }

    #[test]
    fn screen_renders_validated_drafts_without_exposing_a_mutating_frame_action() {
        let layout = Layout {
            widgets: vec![Widget::new(Kind::Text)],
            ..Layout::default()
        };
        let mut card = screen_card("example", "OLED", PANEL, Some(&layout), &Access::full());
        let draft = change(&card, "frame", json!({"text-0":"draft","brightness":34}));
        assert_eq!(card.check(&draft), Err(Failure::Denied));
        assert!(
            card.fields
                .iter()
                .any(|f| f["key"] == "frame" && f["kind"] == "render")
        );
        assert!(
            card.actions
                .iter()
                .any(|a| a["id"] == "import" && a["upload"] == "image/*,video/*")
        );
        assert_eq!(
            card.check(&change(&card, "import", json!({"path":"x"}))),
            Err(Failure::Denied)
        );
        card.action("frame", "", false, false);
        card.check(&draft).unwrap();
        let valid = edited(layout.clone(), PANEL, &draft).unwrap();
        assert_eq!(valid.widgets[0].text, "draft");
        assert_ne!(layout.widgets[0].text, "draft");
        let preview = screen::Renderer::default().render_example(&valid, PANEL);
        assert_eq!((preview.width, preview.height), (PANEL.width, PANEL.height));
        let mut changed = layout.clone();
        changed.widgets = vec![Widget::new(Kind::Media); 4];
        let full = screen_card("example", "OLED", PANEL, Some(&changed), &Access::full());
        assert!(!full.actions.iter().any(|a| a["id"] == "import"));
    }

    #[test]
    fn screen_widget_catalog_and_placement_follow_studio_and_hide_hardware_ids() {
        let d = Display {
            mono: false,
            ..PANEL
        };
        let list = addable(d, false).collect::<Vec<_>>();
        assert_eq!(
            list,
            gallery::kinds(d, false)
                .filter(|k| *k != Kind::Media)
                .collect::<Vec<_>>()
        );
        assert!(list.iter().any(|k| matches!(k, Kind::Motion(_))));
        assert!(!addable(PANEL, true).any(|k| k == Kind::Gradient));
        let layout = Layout {
            widgets: vec![Widget::new(Kind::Text)],
            ..Layout::default()
        };
        let inputs = displays::Inputs {
            batteries: vec![("private-hwid".into(), "Example".into())],
            ..Default::default()
        };
        let item = panel(
            "example",
            "OLED",
            d,
            Some(&layout),
            &Access::full(),
            &inputs,
        );
        let index = list.iter().position(|k| *k == Kind::Gradient).unwrap();
        let change = change(&item, "add", json!({"widget":index.to_string()}));
        item.check(&change).unwrap();
        let updated = edit_screen(layout, d, &change, false, &inputs).unwrap();
        assert_eq!(updated.widgets[0], gallery::fresh(Kind::Gradient, d));
        let layout = Layout {
            widgets: vec![Widget::new(Kind::Instrument(screen::Instrument::Battery))],
            ..Layout::default()
        };
        let item = panel(
            "example",
            "OLED",
            d,
            Some(&layout),
            &Access::full(),
            &inputs,
        );
        assert!(
            !serde_json::to_string(&item)
                .unwrap()
                .contains("private-hwid")
        );
    }

    #[test]
    fn invalid_layer_dimensions_and_duplicate_ids_reject_the_whole_draft() {
        let l = Layout {
            widgets: vec![Widget::default(), Widget::default()],
            ..Layout::default()
        };
        for (key, value) in [
            ("id", json!("0")),
            ("x", json!(1.)),
            ("y", json!(-0.2)),
            ("height", json!(0)),
            ("width", json!(2)),
            ("color", json!("#abc")),
        ] {
            let mut pts = layers(&l);
            pts[1][key] = value;
            assert_eq!(arrange(&mut l.clone(), &json!(pts)), Err(Failure::Invalid));
        }
    }

    #[test]
    fn page_switch_never_applies_a_draft_to_another_page() {
        let mut l = Layout {
            app_content: true,
            ..Layout::default()
        };
        assert!(l.add_page("Second".into()));
        l.widgets.push(Widget::new(Kind::Text));
        let card = screen_card("one", "OLED", PANEL, Some(&l), &Access::full());
        let a = change(
            &card,
            "apply",
            json!({"page":"0","text-0":"draft","brightness":46}),
        );
        card.check(&a).unwrap();
        let next = edited(l, PANEL, &a).unwrap();
        assert_eq!(next.active_page, 0);
        assert_eq!(next.widgets[0], Widget::default());
        assert_eq!(next.page(1).unwrap().widgets[0].text, "draft");
        assert_eq!(next.brightness, 46);
        assert!(next.app_content);
        let fresh = screen_card("one", "OLED", PANEL, Some(&next), &Access::full());
        assert_eq!(fresh.check(&a), Err(Failure::Conflict));
    }

    #[test]
    fn alerts_change_only_the_declared_fields() {
        let mut original = Rule::new(Trigger::BatteryAbove(77));
        original.program = "private".into();
        original.text = "private".into();
        original.light = ngine_core::alerts::Light::Scene(15);
        let grant = Access {
            control: true,
            hub: true,
            ..Default::default()
        };
        let editor = rules::Editor {
            g: &grant,
            devices: vec![],
            scenes: &[],
        };
        let card = editor.card(&original, false);
        assert!(!serde_json::to_string(&card).unwrap().contains("private"));
        let a = change(
            &card,
            "apply",
            json!({"percent":94,"repeat":25,"sound":false}),
        );
        card.check(&a).unwrap();
        let next = editor.patch(original.clone(), &a).unwrap();
        assert_eq!(
            next,
            Rule {
                trigger: Trigger::BatteryAbove(94),
                repeat_minutes: 25,
                sound: false,
                ..original
            }
        );
        assert_eq!(
            card.check(&change(&card, "apply", json!({"percent":0}))),
            Err(Failure::Invalid)
        );
        assert_eq!(
            card.check(&change(&card, "apply", json!({"program":"other"}))),
            Err(Failure::Denied)
        );
    }

    #[test]
    fn alert_editor_cannot_schedule_screen_sampling() {
        let grant = Access::full();
        let mut scene = ngine_core::scenes::Scene {
            id: 8,
            name: "Desktop-only".into(),
            profile: Default::default(),
        };
        scene.profile.screen = true;
        let scenes = [scene];
        let editor = rules::Editor {
            g: &grant,
            devices: vec![],
            scenes: &scenes,
        };
        let mut rule = Rule::new(Trigger::Connected);
        let item = editor.card(&rule, true);
        assert!(
            !serde_json::to_string(&item)
                .unwrap()
                .contains("Desktop-only")
        );
        let add = change(&item, "create", json!({"light":"8"}));
        assert_eq!(item.check(&add), Err(Failure::Invalid));
        assert_eq!(editor.patch(rule.clone(), &add), Err(Failure::Denied));
        rule.light = ngine_core::alerts::Light::Scene(8);
        rule.on = false;
        let existing = editor.card(&rule, false);
        assert!(existing.actions.is_empty());
        assert!(existing.fields.iter().all(|f| f["writable"] == false));
        let enable = change(&existing, "apply", json!({"enabled":true}));
        assert_eq!(editor.patch(rule, &enable), Err(Failure::Denied));
    }

    #[test]
    fn alert_conditions_match_desktop_and_use_only_authorized_opaque_targets() {
        use ngine_core::{
            alerts::{Light, Target},
            scenes::Scene,
        };
        let grant = Access::full();
        let scenes = [Scene {
            id: 19,
            name: "Blue".into(),
            profile: Default::default(),
        }];
        let device = Target {
            key: "private-hid".into(),
            name: "Rival #2".into(),
        };
        let mut editor = rules::Editor {
            g: &grant,
            devices: vec![device.clone()],
            scenes: &scenes,
        };
        let rule = Rule::new(Trigger::BatteryAbove(76));
        let item = editor.card(&rule, false);
        assert!(
            !serde_json::to_string(&item)
                .unwrap()
                .contains("private-hid")
        );
        let a = change(
            &item,
            "apply",
            json!({"when":"below","device":token(&device.key),"light":"19","seconds":"30","text":"Battery!"}),
        );
        item.check(&a).unwrap();
        let edited = editor.patch(rule.clone(), &a).unwrap();
        assert_eq!(edited.trigger, Trigger::BatteryBelow(76));
        assert_eq!(edited.device, Some(device));
        assert_eq!(edited.light, Light::Scene(19));
        assert_eq!(edited.light_seconds, 30);
        assert_eq!(edited.text, "Battery!");
        for bad in [
            json!({"device":"private-hid"}),
            json!({"light":"0"}),
            json!({"seconds":"42"}),
        ] {
            assert_eq!(
                item.check(&change(&item, "apply", bad)),
                Err(Failure::Invalid)
            );
        }
        let event = change(
            &item,
            "apply",
            json!({"when":"program","event":" finish ","program":"OBS"}),
        );
        item.check(&event).unwrap();
        assert!(
            editor
                .patch(rule.clone(), &event)
                .unwrap()
                .hears("obs", "finish")
        );
        let missing = change(&item, "apply", json!({"when":"program","event":"  "}));
        assert_eq!(editor.patch(rule.clone(), &missing), Err(Failure::Invalid));
        editor.devices.clear();
        assert_eq!(editor.card(&rule, false).check(&a), Err(Failure::Conflict));
        let restricted = Access {
            hub: true,
            ..Default::default()
        };
        editor.g = &restricted;
        let locked = editor.card(&edited, false);
        assert!(locked.actions.is_empty());
        assert!(!serde_json::to_string(&locked).unwrap().contains("Battery!"));
        let allowed = editor.card(&rule, false);
        assert_eq!(
            allowed.check(&change(&allowed, "apply", json!({"light":"off"}))),
            Err(Failure::Denied)
        );
    }
}
