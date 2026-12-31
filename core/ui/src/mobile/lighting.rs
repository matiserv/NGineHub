use super::*;
use crate::{lighting::game, preferences, remote};
use ngine_core::{
    desk::{Backdrop, SyncMode, SyncProfile, catalogue, studio::Library},
    game::{Source, View},
    layout::{Element, HEIGHT, Layout, Slot, WIDTH},
};

mod gallery;
mod local;
use catalogue::Target;
pub(super) use local::Local;

fn rgb_version(value: &impl serde::Serialize) -> String {
    version(&(value, ngine_core::desk::Favorites::load()))
}
pub(super) fn effect(i: &mut Item, p: &SyncProfile) {
    configure(i, p, Target::Studio, false);
}
fn configure(i: &mut Item, p: &SyncProfile, target: Target, single: bool) {
    if target == Target::Studio {
        i.field(
            "enabled",
            t!("mobile.enabled"),
            "toggle",
            p.enabled,
            false,
            true,
        );
    }
    let local_modes = gallery::options(i, p, target, single);
    for (key, label, v, advanced) in [
        ("color", t!("mobile.color"), p.color, false),
        ("accent", t!("mobile.accent"), p.accent, true),
        ("background", t!("hub.sync.base_color"), p.background, true),
        (
            "backgroundAccent",
            t!("lights.secondary"),
            p.background_accent,
            true,
        ),
    ] {
        i.field(key, label, "color", model::color(v), advanced, true);
    }
    for (key, label, v) in [
        ("brightness", t!("mobile.brightness"), p.brightness),
        ("speed", t!("mobile.speed"), p.speed),
        ("size", t!("lights.size"), p.size),
        ("intensity", t!("mobile.intensity"), p.intensity),
        (
            "backgroundSpeed",
            t!("hub.sync.back_speed"),
            p.background_speed,
        ),
        (
            "backgroundBrightness",
            t!("hub.sync.back_dim"),
            p.background_brightness,
        ),
    ] {
        i.range(
            key,
            label,
            (v * 100.).round() as u32,
            [0, 100, 1],
            "%",
            key != "brightness",
        );
    }
    i.field(
        "reverse",
        t!("mobile.reverse"),
        "toggle",
        p.reverse,
        true,
        true,
    );
    let backgrounds = [
        t!("hub.sync.still"),
        t!("hub.sync.gradient"),
        t!("hub.sync.breath"),
        t!("hub.sync.tide"),
        t!("hub.sync.spectrum"),
        t!("hub.sync.lights"),
    ];
    i.select(
        "backdrop",
        t!("hub.rgb.background"),
        version(&p.backdrop),
        Backdrop::ALL
            .into_iter()
            .zip(backgrounds)
            .map(|((v, _), n)| (version(&v), n)),
        true,
    );
    if !matches!(target, Target::Device { .. }) {
        i.select(
            "source",
            t!("hub.sync.game_source"),
            version(&p.game_source),
            game::SOURCES.map(|v| (version(&v), game::source_name(v))),
            true,
        );
        let views = i.field(
            "view",
            t!("hub.sync.game_view"),
            "select",
            version(&p.game_view),
            true,
            true,
        );
        views["fallback"] = version(&View::Lighting).into();
        views["options"] = game::VIEWS.into_iter().map(|view| {
            let sources: Vec<_> = game::SOURCES.into_iter().filter(|s| s.supports(view)).map(|s| version(&s)).collect();
            json!({"id":version(&view),"label":game::view_name(view),"showIf":{"key":"source","values":sources}})
        }).collect();
        i.range(
            "threshold",
            t!("hub.sync.game_threshold"),
            p.game_threshold.into(),
            [1, 100, 1],
            "%",
            true,
        );
    }
    gallery::extra(i, p, target, &local_modes);
}
pub(super) fn edit(p: &mut SyncProfile, a: &Action) -> Result {
    edit_for(p, a, Target::Studio)
}
fn edit_for(p: &mut SyncProfile, a: &Action, target: Target) -> Result {
    if let Some(raw) = a.changes.get("effect") {
        let next = gallery::choose(p, target, raw)?;
        if p.mode != next {
            if next == SyncMode::Game {
                game::choose(p);
            } else {
                p.mode = next;
            }
            if let Some(program) = gallery::program(next) {
                p.knobs = program.defaults()
            }
        }
    }
    // Process the source before an explicitly requested view, irrespective of JSON order.
    if let Some(raw) = a.changes.get("source") {
        let source = game::SOURCES
            .into_iter()
            .find(|m| version(m) == *raw)
            .ok_or(Failure::Invalid)?;
        game::set_source(p, source);
    }
    for (k, v) in &a.changes {
        let percent = || v.as_u64().unwrap_or_default() as f32 / 100.;
        let color = || model::parse_color(v).ok_or(Failure::Invalid);
        match k.as_str() {
            "enabled" => p.enabled = v == true,
            "effect" | "source" => {}
            "view" => {
                p.game_view = game::VIEWS
                    .into_iter()
                    .find(|m| version(m) == *v)
                    .ok_or(Failure::Invalid)?
            }
            "threshold" => p.game_threshold = v.as_u64().ok_or(Failure::Invalid)? as u8,
            "backdrop" => {
                p.backdrop = Backdrop::ALL
                    .into_iter()
                    .map(|(m, _)| m)
                    .find(|m| version(m) == *v)
                    .ok_or(Failure::Invalid)?
            }
            "color" => p.color = color()?,
            "accent" => p.accent = color()?,
            "background" => p.background = color()?,
            "backgroundAccent" => p.background_accent = color()?,
            "brightness" => p.brightness = percent(),
            "speed" => p.speed = percent(),
            "size" => p.size = percent(),
            "intensity" => p.intensity = percent(),
            "backgroundSpeed" => p.background_speed = percent(),
            "backgroundBrightness" => p.background_brightness = percent(),
            "reverse" => p.reverse = v == true,
            other => gallery::patch(p, other, v)?,
        }
    }
    if (p.mode == SyncMode::Game
        || a.changes.contains_key("source")
        || a.changes.contains_key("view"))
        && !p.game_source.supports(p.game_view)
    {
        return Err(Failure::Invalid);
    }
    Ok(())
}

fn slots(l: &Layout) -> Vec<(String, Slot)> {
    Element::ALL
        .into_iter()
        .flat_map(|e| l.slots(e))
        .enumerate()
        .map(|(idx, s)| (idx.to_string(), s))
        .collect()
}
pub(super) fn studio(b: &Library, out: &mut Vec<Item>) {
    let active = b.active();
    let l = &active.layout;
    let slots = slots(l);
    let mut item = Item::new("rgb-map", "rgb", t!("studio.profiles"), &active.name);
    item.version = version(b);
    item.select(
        "profile",
        t!("studio.profile"),
        active.id,
        b.profiles.iter().map(|p| (p.id, &p.name)),
        false,
    );
    item.field("name", t!("studio.name"), "text", "", true, true);
    item.field(
        "visible",
        t!("studio.title"),
        "list",
        slots
            .iter()
            .filter(|(_, slot)| l.get(*slot).visible)
            .map(|(id, _)| id)
            .collect::<Vec<_>>(),
        true,
        true,
    )["options"] = slots
        .iter()
        .map(|(id, slot)| json!({"id":id,"label":l.label(*slot)}))
        .collect();
    let points: Vec<_> = slots
        .iter()
        .filter_map(|(id, s)| {
            let p = l.get(*s);
            p.visible.then(|| {
                json!({
                    "id":id,"label":l.label(*s),"x":(p.x-p.width*0.5)/WIDTH,
                    "y":(p.y-p.height*0.5)/HEIGHT,"width":p.width/WIDTH,"height":p.height/HEIGHT
                })
            })
        })
        .collect();
    if !points.is_empty() {
        let layout = item.field("layout", t!("studio.title"), "grid", points, true, true);
        layout["resize"] = true.into();
        layout["aspect"] = json!(WIDTH / HEIGHT);
    }
    if !b.groups.is_empty() {
        item.field(
            "groups",
            t!("studio.groups"),
            "list",
            active.groups.iter().map(u32::to_string).collect::<Vec<_>>(),
            true,
            true,
        )["options"] = b
            .groups
            .iter()
            .map(|g| json!({"id":g.id.to_string(),"label":g.name}))
            .collect();
    }
    item.action("apply", t!("mobile.apply"), false, true);
    item.action("rename", t!("studio.rename"), true, true);
    if b.profiles.len() > 1 {
        item.action("delete", t!("studio.remove"), true, true);
    }
    item.action("new-profile", t!("mobile.create"), true, false);
    item.action("duplicate", t!("studio.duplicate"), true, false);
    item.action("new-group", t!("studio.new_group"), true, false);
    for group in &b.groups {
        let mut group_card = Item::new(
            format!("rgb-group-{}", group.id),
            "rgb",
            &group.name,
            t!("studio.groups"),
        );
        group_card.version = item.version.clone();
        let members: Vec<_> = slots
            .iter()
            .filter(|(_, s)| group.contains(l, *s))
            .map(|(id, _)| id)
            .collect();
        group_card.field("members", t!("studio.members"), "list", members, true, true)["options"] =
            slots
                .iter()
                .map(|(id, s)| json!({"id":id,"label":l.label(*s)}))
                .collect();
        group_card.field("name", t!("studio.name"), "text", &group.name, true, true);
        group_card.action("rename", t!("studio.rename"), true, true);
        group_card.action("delete", t!("studio.remove"), true, true);
        let mut led = Item::new(
            format!("rgb-led-{}", group.id),
            "rgb",
            &group.name,
            t!("mobile.effect"),
        );
        led.version = rgb_version(b);
        let profile = group_profile(b, group.id);
        led.field(
            "override",
            t!("mobile.groupEffect"),
            "toggle",
            active.effects.contains_key(&group.id),
            false,
            true,
        );
        configure(&mut led, &profile, Target::Group, false);
        led.action("apply", t!("mobile.apply"), false, true);
        out.push(led);
        group_card.action("apply", t!("mobile.apply"), true, true);
        out.push(group_card);
    }
    out.push(item);
}
#[derive(Clone)]
pub(super) struct Preview {
    owner: String,
    turn: u64,
    base: SyncProfile,
    current: SyncProfile,
}

/// Only restore the still-current temporary turn. A PC edit, a game or a
/// different phone may already own the lights by the time the timer wakes.
pub(crate) fn cancel_preview(owner: Option<&str>, cx: &mut App) {
    let slot = &mut cx.global_mut::<Bridge>().preview;
    if let Some(p) = slot.take_if(|p| owner.is_none_or(|id| p.owner == id))
        && remote::preview_turn(cx) == Some(p.turn)
    {
        remote::go_back(p.turn, cx);
    }
}

fn watch_preview(turn: u64, req: &Request, cx: &mut App) {
    let active = req.preview_active();
    cx.spawn(async move |cx| {
        loop {
            cx.background_executor()
                .timer(std::time::Duration::from_millis(250))
                .await;
            if !cx.update(|cx| {
                if remote::preview_turn(cx) != Some(turn) {
                    cx.global_mut::<Bridge>()
                        .preview
                        .take_if(|p| p.turn == turn);
                    return false;
                }
                if !active() {
                    cancel_preview(None, cx);
                    return false;
                }
                true
            }) {
                break;
            }
        }
    })
    .detach();
}

pub(super) struct Snapshot {
    owner: Option<String>,
    waiting: Option<SyncProfile>,
    scenes: Vec<ngine_core::scenes::Scene>,
    preview: Option<Preview>,
}

pub(super) fn snapshot(cx: &App, req: &Request) -> Option<Snapshot> {
    if !req.access.devices.is_empty() {
        return None;
    }
    let preview = cx
        .global::<Bridge>()
        .preview
        .as_ref()
        .filter(|preview| {
            preview.owner == req.phone_id && Some(preview.turn) == remote::preview_turn(cx)
        })
        .cloned();
    Some(Snapshot {
        owner: remote::lighting_program(cx),
        waiting: remote::lighting_program(cx).and_then(|_| remote::scenes(cx).waiting),
        scenes: remote::saved_looks(cx).to_vec(),
        preview,
    })
}

impl Snapshot {
    fn base(&self, live: SyncProfile) -> SyncProfile {
        self.preview
            .as_ref()
            .filter(|p| p.current == live)
            .map_or(live, |p| p.base)
    }
}

pub(super) fn scene_target(scene: &ngine_core::scenes::Scene, live: SyncProfile) -> SyncProfile {
    SyncProfile {
        enabled: true,
        pc: live.pc,
        ..scene.profile
    }
}

pub(super) fn scene_card(
    scene: &ngine_core::scenes::Scene,
    g: &Access,
    live: SyncProfile,
    p: SyncProfile,
    owner: Option<&str>,
    waiting: Option<SyncProfile>,
) -> Item {
    let mut i = Item::new(
        format!("scene-{}", scene.id),
        "scene",
        &scene.name,
        catalogue::effect_name(scene.profile.mode),
    );
    i.version = version(&(scene, waiting.unwrap_or(p)));
    i.read(
        "color",
        t!("mobile.color"),
        model::color(scene.profile.color),
    );
    let wanted = scene_target(scene, waiting.unwrap_or(live));
    i.read(
        "active",
        t!("mobile.activeScene"),
        live == wanted && owner.is_none(),
    );
    if let Some(name) = owner {
        i.read("owner", t!("mobile.overridden"), name);
        i.read("selected", t!("mobile.afterGame"), waiting == Some(wanted));
    }
    i.field(
        "frame",
        t!("lights.map_preview"),
        "render",
        "",
        false,
        false,
    );
    if g.profiles {
        i.field("name", t!("studio.name"), "text", &scene.name, true, true);
        i.action("rename", t!("studio.rename"), true, true);
        i.action("delete", t!("studio.remove"), true, true);
    }
    if g.control {
        i.action("activate", t!("mobile.activate"), false, false);
    }
    i
}

pub(super) fn items(snapshot: &Snapshot, g: &Access, out: &mut Vec<Item>) {
    let Ok(live) = SyncProfile::load() else {
        return;
    };
    let p = snapshot.base(live);
    let mut rgb = Item::new(
        "rgb-live",
        "rgb",
        t!("studio.title"),
        catalogue::effect_name(p.mode),
    );
    rgb.version = rgb_version(&p);
    effect(&mut rgb, &p);
    if let Some(name) = &snapshot.owner {
        rgb.read("owner", t!("mobile.overridden"), name);
    }
    if live.enabled
        && live.mode == SyncMode::Game
        && let Some(data) = ngine_core::game::filtered_sample(
            live.game_source,
            live.game_view,
            live.game_title,
            live.game_trigger,
        )
    {
        rgb.read(
            "activeSource",
            t!("hub.sync.game_source"),
            match data.source {
                Source::Chroma => "Razer Chroma",
                Source::GameSense => "GameSense",
                Source::Lightsync => "LIGHTSYNC",
                Source::Ngine => "NGine",
                Source::Auto => t!("hub.sync.game_auto"),
            },
        );
    }
    rgb.action("image", t!("hub.image.choose"), true, true);
    rgb.actions.last_mut().unwrap()["upload"] = "image/*".into();
    rgb.action("preview", t!("mobile.preview"), false, false);
    rgb.action("apply", t!("mobile.apply"), false, false);
    if snapshot.preview.as_ref().is_some_and(|p| p.current == live) {
        rgb.action("reset", t!("profiles.cancel"), false, false);
    }
    if !g.control {
        rgb.read_only()
    }
    out.push(rgb);
    let scenes = snapshot.scenes.as_slice();
    for scene in scenes {
        out.push(scene_card(
            scene,
            g,
            live,
            p,
            snapshot.owner.as_deref(),
            snapshot.waiting,
        ));
    }
    if g.profiles {
        let mut i = Item::new(
            "scene-new",
            "scene",
            t!("mobile.new_scene"),
            catalogue::effect_name(p.mode),
        );
        i.version = version(&(scenes, p));
        i.field("name", t!("mobile.name"), "text", "", false, true);
        i.action("create", t!("mobile.create"), false, false);
        out.push(i);
        if g.control
            && let Ok(b) = Library::load()
        {
            studio(&b, out);
        }
    }
}
fn selection(value: &Value, choices: impl Iterator<Item = String>) -> Result<Vec<String>> {
    let allowed = choices.collect::<Vec<_>>();
    let mut selected = Vec::new();
    for v in value.as_array().ok_or(Failure::Invalid)? {
        let key = v.as_str().ok_or(Failure::Invalid)?.to_string();
        if !allowed.contains(&key) || selected.contains(&key) {
            return Err(Failure::Invalid);
        }
        selected.push(key);
    }
    Ok(selected)
}
fn group_profile(b: &Library, id: u32) -> SyncProfile {
    let active = b.active();
    active.effects.get(&id).copied().unwrap_or_else(|| {
        if catalogue::available(active.sync.mode, Target::Group) {
            active.sync
        } else {
            SyncProfile::default()
        }
    })
}
fn new_name(a: &Action) -> Result<&str> {
    if a.changes.len() != 1 {
        return Err(Failure::Invalid);
    }
    a.changes
        .get("name")
        .and_then(Value::as_str)
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .ok_or(Failure::Invalid)
}
pub(super) fn update_studio(b: &mut Library, a: &Action) -> Result {
    if let Some(id) = a.target.strip_prefix("rgb-led-") {
        let id = id.parse::<u32>().map_err(|_| Failure::Invalid)?;
        if !b.groups.iter().any(|g| g.id == id) {
            return Err(Failure::Conflict);
        }
        let mut profile = group_profile(b, id);
        let mut draft = a.clone();
        let active = draft.changes.remove("override").is_none_or(|v| v == true);
        edit_for(&mut profile, &draft, Target::Group)?;
        if !catalogue::available(profile.mode, Target::Group) {
            return Err(Failure::Invalid);
        }
        let selected = b.active_mut();
        if active {
            profile.enabled = true;
            profile.pc = selected.sync.pc;
            selected.effects.insert(id, profile);
            if !selected.groups.contains(&id) {
                selected.groups.push(id)
            }
        } else {
            selected.effects.remove(&id);
        }
        return Ok(());
    }
    if matches!(a.action.as_str(), "delete" | "rename") {
        let deleting = a.action == "delete";
        if deleting && !a.changes.is_empty() {
            return Err(Failure::Invalid);
        }
        let success = if let Some(id) = a.target.strip_prefix("rgb-group-") {
            let id = id.parse().map_err(|_| Failure::Invalid)?;
            if deleting {
                b.remove_group(id)
            } else {
                b.rename_group(id, new_name(a)?)
            }
        } else {
            let id = b.active().id;
            if deleting {
                b.remove_profile(id)
            } else {
                b.rename_profile(id, new_name(a)?)
            }
        };
        return success.then_some(()).ok_or(Failure::Invalid);
    }
    let slots = slots(&b.active().layout);
    if let Some(id) = a.target.strip_prefix("rgb-group-") {
        let group = b
            .groups
            .iter()
            .find(|g| g.id.to_string() == id)
            .ok_or(Failure::Conflict)?;
        let id = group.id;
        if a.changes.len() != 1 {
            return Err(Failure::Invalid);
        }
        let wanted = selection(
            a.changes.get("members").ok_or(Failure::Invalid)?,
            slots.iter().map(|(i, _)| i.clone()),
        )?;
        let changes: Vec<_> = slots
            .into_iter()
            .filter(|(k, s)| group.contains(&b.active().layout, *s) != wanted.contains(k))
            .collect();
        for (_, s) in changes {
            if !b.toggle_member(id, s) {
                return Err(Failure::Invalid);
            }
        }
        return Ok(());
    }
    if a.action != "apply" {
        let name = a
            .changes
            .get("name")
            .and_then(Value::as_str)
            .ok_or(Failure::Invalid)?
            .trim();
        if a.changes.len() != 1 || name.is_empty() {
            return Err(Failure::Invalid);
        }
        match a.action.as_str() {
            "duplicate" => b.duplicate(name),
            "new-profile" => b.new_profile(name),
            "new-group" => b.add_group(name),
            _ => return Err(Failure::Invalid),
        }
        .ok_or(Failure::Invalid)?;
        return Ok(());
    }
    if let Some(v) = a.changes.get("profile") {
        if a.changes.len() != 1
            || !b.select(
                v.as_str()
                    .and_then(|v| v.parse().ok())
                    .ok_or(Failure::Invalid)?,
            )
        {
            return Err(Failure::Invalid);
        }
        return Ok(());
    }
    if a.changes.contains_key("name") {
        return Err(Failure::Invalid);
    }
    if let Some(v) = a.changes.get("groups") {
        let ids = selection(v, b.groups.iter().map(|g| g.id.to_string()))?;
        b.active_mut().groups = ids
            .iter()
            .map(|s| s.parse::<u32>().map_err(|_| Failure::Invalid))
            .collect::<Result<_>>()?;
    }
    if let Some(v) = a.changes.get("layout") {
        let l = &mut b.active_mut().layout;
        let mut visible: HashMap<_, _> = slots
            .into_iter()
            .filter(|(_, s)| l.get(*s).visible)
            .collect();
        for point in v.as_array().ok_or(Failure::Invalid)? {
            let s = visible
                .remove(point["id"].as_str().ok_or(Failure::Invalid)?)
                .ok_or(Failure::Invalid)?;
            let pos = |key: &str| {
                point[key]
                    .as_f64()
                    .filter(|v| (0.0..=1.0).contains(v))
                    .map(|v| v as f32)
                    .ok_or(Failure::Invalid)
            };
            if point.get("width").is_some() || point.get("height").is_some() {
                l.set_size(s, pos("width")? * WIDTH, pos("height")? * HEIGHT);
            }
            let p = l.get(s);
            l.move_to(
                s,
                pos("x")? * WIDTH + p.width * 0.5,
                pos("y")? * HEIGHT + p.height * 0.5,
            );
        }
        if !visible.is_empty() {
            return Err(Failure::Invalid);
        }
    }
    if let Some(v) = a.changes.get("visible") {
        let slots = self::slots(&b.active().layout);
        let selected = selection(v, slots.iter().map(|(id, _)| id.clone()))?;
        for (id, slot) in slots {
            b.active_mut()
                .layout
                .set_visible(slot, selected.contains(&id));
        }
    }
    Ok(())
}
pub(super) fn act(
    cx: &mut App,
    req: &Request,
    a: &Action,
    clip: Option<ngine_core::desk::media::Clip>,
) -> Outcome {
    let mut cards = Vec::new();
    let snapshot = snapshot(cx, req).ok_or(Failure::Denied)?;
    items(&snapshot, &req.access, &mut cards);
    let item = cards
        .into_iter()
        .find(|i| i.id == a.target)
        .ok_or(Failure::Denied)?;
    item.check(a)?;
    access(req)?;
    let live = SyncProfile::load().map_err(|_| Failure::Unavailable)?;
    let base = snapshot.base(live);
    let mut p = base;
    if snapshot.owner.is_some()
        && (a.action == "preview"
            || a.action == "image"
            || a.action == "reset"
            || a.action == "apply"
                && a.target.starts_with("rgb-")
                && !(a.changes.len() == 1 && a.changes.contains_key("favorites")))
    {
        return Ok(Response::Message("rejected", t!("mobile.overridden")));
    }
    let stars =
        if matches!(a.action.as_str(), "apply" | "image") && a.changes.contains_key("favorites") {
            gallery::stars(
                &item,
                a,
                if a.target == "rgb-live" {
                    Target::Studio
                } else {
                    Target::Group
                },
            )?
        } else {
            None
        };
    if stars.is_some() && a.changes.len() == 1 && a.action == "apply" {
        let result = gallery::finish_stars(stars, a, saved())?;
        crate::lighting::gallery::refresh_favorites(cx);
        return Ok(result);
    }
    let complete = |cx: &mut App, result: Outcome| -> Outcome {
        let refresh = stars.is_some();
        let reply = gallery::finish_stars(stars, a, result)?;
        if refresh {
            crate::lighting::gallery::refresh_favorites(cx)
        }
        Ok(reply)
    };
    match a.target.as_str() {
        "rgb-live" => {
            if rgb_version(&p) != a.version {
                return Err(Failure::Conflict);
            }
            if a.action != "reset" {
                edit(&mut p, a)?;
            }
            if a.action == "image" {
                let clip = clip.ok_or(Failure::Invalid)?;
                p.enabled = true;
                p.mode = SyncMode::Image;
                p.screen = false;
                p.image_id = std::time::SystemTime::now()
                    .duration_since(std::time::UNIX_EPOCH)
                    .unwrap_or_default()
                    .as_nanos() as u64;
                remote::apply_mobile_source(live, p, Some(&clip), None, cx)
                    .map_err(|_| Failure::Unavailable)?;
                return complete(cx, applied());
            }
            if a.action == "apply"
                && p.mode != live.mode
                && let SyncMode::Script(id) = p.mode
            {
                let source = gallery::source(SyncMode::Script(id)).ok_or(Failure::Invalid)?;
                p.enabled = true;
                remote::apply_mobile_source(live, p, None, Some(&source), cx)
                    .map_err(|_| Failure::Unavailable)?;
                return complete(cx, applied());
            }
            if p.mode == SyncMode::Image
                && !p.screen
                && (p.enabled || a.action == "preview")
                && p.image_id == 0
            {
                return Ok(Response::Message("rejected", t!("hub.image.choose")));
            }
            if a.action == "preview" {
                p.enabled = true;
            }
            let seconds = if a.action == "preview" { 10 } else { 0 };
            let current =
                remote::apply_mobile_rgb(seconds, live, p, cx).map_err(|_| Failure::Unavailable)?;
            let turn = remote::preview_turn(cx);
            cx.global_mut::<Bridge>().preview = turn.map(|turn| Preview {
                owner: req.phone_id.clone(),
                turn,
                base,
                current,
            });
            if let Some(turn) = turn {
                watch_preview(turn, req, cx);
            }
            complete(cx, applied())
        }
        "scene-new" => {
            let name = a
                .changes
                .get("name")
                .and_then(Value::as_str)
                .ok_or(Failure::Invalid)?
                .trim();
            if name.is_empty()
                || name.chars().count() > 60
                || remote::saved_looks(cx)
                    .iter()
                    .any(|s| s.name.eq_ignore_ascii_case(name))
            {
                return Err(Failure::Invalid);
            }
            if !remote::edit_scenes(cx, |scenes| {
                scenes
                    .keep(name, p)
                    .ok_or(std::io::ErrorKind::InvalidInput)?;
                scenes.save()
            }) {
                return Err(Failure::Unavailable);
            }
            saved()
        }
        id if id.starts_with("scene-") => {
            let id = id[6..].parse::<u32>().map_err(|_| Failure::Invalid)?;
            let wanted = snapshot
                .scenes
                .iter()
                .find(|scene| scene.id == id)
                .ok_or(Failure::Conflict)?;
            if version(&(wanted, snapshot.waiting.unwrap_or(base))) != a.version {
                return Err(Failure::Conflict);
            }
            if matches!(a.action.as_str(), "rename" | "delete") {
                let name = if a.action == "rename" {
                    let name = new_name(a)?;
                    if name.chars().count() > 60 {
                        return Err(Failure::Invalid);
                    }
                    Some(name)
                } else {
                    None
                };
                if name.is_none() && !a.changes.is_empty()
                    || name.is_some_and(|n| {
                        snapshot
                            .scenes
                            .iter()
                            .any(|s| s.id != id && s.name.eq_ignore_ascii_case(n))
                    })
                {
                    return Err(Failure::Invalid);
                }
                if !remote::edit_scenes(cx, |scenes| {
                    if let Some(name) = name {
                        scenes
                            .list
                            .iter_mut()
                            .find(|s| s.id == id)
                            .ok_or(std::io::ErrorKind::NotFound)?
                            .name = name.into();
                    } else {
                        scenes.list.retain(|s| s.id != id)
                    }
                    scenes.save()
                }) {
                    return Err(Failure::Unavailable);
                }
                return saved();
            }
            if !a.changes.is_empty() {
                return Err(Failure::Invalid);
            }
            if wanted.profile.screen && !snapshot.waiting.unwrap_or(live).screen {
                return Err(Failure::Denied);
            }
            let next = scene_target(wanted, live);
            if !catalogue::supported(&next) {
                return Err(Failure::Unavailable);
            }
            if snapshot.owner.is_some() {
                let waiting = snapshot.waiting.ok_or(Failure::Conflict)?;
                if next.screen && !waiting.screen {
                    return Err(Failure::Denied);
                }
                remote::choose_after_game(
                    cx,
                    live,
                    SyncProfile {
                        pc: waiting.pc,
                        ..next
                    },
                )
                .map_err(|_| Failure::Conflict)?;
                return Ok(Response::Message("saved", t!("mobile.afterGame")));
            }
            remote::apply_mobile_rgb(0, live, next, cx).map_err(|_| Failure::Unavailable)?;
            applied()
        }
        _ => {
            let mut b = Library::load().map_err(|_| Failure::Unavailable)?;
            let expected = if a.target.starts_with("rgb-led-") {
                rgb_version(&b)
            } else {
                version(&b)
            };
            if expected != a.version {
                return Err(Failure::Conflict);
            }
            update_studio(&mut b, a)?;
            access(req)?;
            if a.action == "apply" || a.action == "delete" {
                let next = &mut b.active_mut().sync;
                next.pc = p.pc;
                if next.screen && !p.screen || !preferences::supported(next) {
                    return Err(Failure::Denied);
                }
                remote::apply_studio(&mut b, cx)
            } else {
                b.save()
            }
            .map_err(|e| {
                if e.kind() == std::io::ErrorKind::WouldBlock {
                    Failure::Conflict
                } else {
                    Failure::Unavailable
                }
            })?;
            complete(cx, saved())
        }
    }
}

fn render_effect(item: &Item, mut p: SyncProfile, target: Target, a: &Action) -> Outcome {
    if item.version != a.version {
        return Err(Failure::Conflict);
    }
    if a.action == "tile" && a.changes.len() == 1 {
        p.mode = gallery::choose(&p, target, a.changes.get("effect").ok_or(Failure::Invalid)?)?;
        return gallery::animation(p, true);
    }
    if a.action != "frame" {
        return Err(Failure::Invalid);
    }
    if !a.changes.is_empty() {
        let mut draft = a.clone();
        draft.action = "apply".into();
        item.check(&draft)?;
        draft.changes.remove("override");
        edit_for(&mut p, &draft, target)?;
    }
    gallery::animation(p, false)
}

pub(super) fn render(snapshot: &Snapshot, req: &Request, a: &Action) -> Outcome {
    if !req.access.devices.is_empty() {
        return Err(Failure::Denied);
    }
    let live = SyncProfile::load().map_err(|_| Failure::Unavailable)?;
    let p = snapshot.base(live);
    if a.target == "rgb-live" {
        let mut item = Item::new("rgb-live", "rgb", "", "");
        item.version = rgb_version(&p);
        if a.action != "tile" && !a.changes.is_empty() && req.access.control {
            effect(&mut item, &p);
            item.action("apply", "", false, false);
        }
        return render_effect(&item, p, Target::Studio, a);
    }
    if let Some(id) = a.target.strip_prefix("scene-")
        && a.action == "frame"
        && a.changes.is_empty()
    {
        let scene = snapshot
            .scenes
            .iter()
            .find(|s| s.id.to_string() == id)
            .ok_or(Failure::Denied)?;
        if version(&(scene, snapshot.waiting.unwrap_or(p))) != a.version {
            return Err(Failure::Conflict);
        }
        return gallery::animation(scene.profile, false);
    }
    if let Some(id) = a.target.strip_prefix("rgb-led-")
        && req.access.control
        && req.access.profiles
    {
        let b = Library::load().map_err(|_| Failure::Unavailable)?;
        let group = b
            .groups
            .iter()
            .find(|g| g.id.to_string() == id)
            .ok_or(Failure::Denied)?;
        let p = group_profile(&b, group.id);
        let mut item = Item::new(&a.target, "rgb", "", "");
        item.version = rgb_version(&b);
        if a.action != "tile" && !a.changes.is_empty() {
            item.field("override", "", "toggle", true, false, true);
            configure(&mut item, &p, Target::Group, false);
            item.action("apply", "", false, false);
        }
        if a.action == "frame"
            && (a.changes.get("override") == Some(&Value::Bool(false))
                || a.changes.is_empty() && !b.active().effects.contains_key(&group.id))
        {
            if item.version != a.version {
                return Err(Failure::Conflict);
            }
            if !a.changes.is_empty() {
                let mut patch = a.clone();
                patch.action = "apply".into();
                item.check(&patch)?;
            }
            return gallery::animation(b.active().sync, false);
        }
        return render_effect(&item, p, Target::Group, a);
    }
    Err(Failure::Denied)
}
