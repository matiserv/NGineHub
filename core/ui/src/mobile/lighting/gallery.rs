use super::*;
use crate::lighting::reel;
use ngine_core::{
    config::{Axis, Palette, Tint},
    desk::{
        Favorites,
        script::{Library as Scripts, Program},
    },
    game::{Title, Trigger},
    i18n::label,
};
use std::sync::Mutex;

pub(super) fn modes(target: Target) -> Vec<(SyncMode, String)> {
    let mut list: Vec<_> = (0..=catalogue::GAME)
        .flat_map(|n| catalogue::group(n, target))
        .map(|(m, name)| (m, name.to_owned()))
        .collect();
    if target != Target::Group && !matches!(target, Target::Device { still: true }) {
        programs(|entries| {
            for entry in &entries.entries {
                if let Ok(p) = &entry.program {
                    let mode = SyncMode::Script(p.script());
                    if !list.iter().any(|(m, _)| *m == mode) {
                        list.push((mode, entry.title()));
                    }
                }
            }
        });
    }
    list
}

fn programs<T>(f: impl FnOnce(&Scripts) -> T) -> T {
    use std::{
        sync::LazyLock,
        time::{Duration, Instant},
    };
    static CACHE: LazyLock<Mutex<(Scripts, Option<Instant>)>> = LazyLock::new(Default::default);
    let mut scripts = CACHE.lock().unwrap();
    if scripts
        .1
        .is_none_or(|last| last.elapsed() >= Duration::from_millis(450))
    {
        scripts.0.refresh();
        scripts.1 = Some(Instant::now());
    }
    f(&scripts.0)
}
pub(super) fn source(mode: SyncMode) -> Option<String> {
    let SyncMode::Script(id) = mode else {
        return None;
    };
    programs(|s| {
        s.entries
            .iter()
            .find(|e| e.program.as_ref().is_ok_and(|p| p.script() == id))
            .map(|e| e.source.clone())
    })
    .or_else(|| id.load().ok())
}
pub(super) fn program(mode: SyncMode) -> Option<Arc<Program>> {
    let SyncMode::Script(script) = mode else {
        return None;
    };
    programs(|s| {
        s.entries
            .iter()
            .filter_map(|e| e.program.as_ref().ok())
            .find(|p| p.script() == script)
            .cloned()
    })
    .or_else(|| Some(Arc::new(Program::parse(&script.load().ok()?).ok()?)))
}
pub(super) fn choose(p: &SyncProfile, target: Target, raw: &Value) -> Result<SyncMode> {
    modes(target)
        .into_iter()
        .map(|(m, _)| m)
        .chain([p.mode])
        .find(|m| version(m) == *raw)
        .ok_or(Failure::Invalid)
}
/// Generate each distinct set of visible controls just once per card. Rules
/// are evaluated in order, so the APK needs no knowledge of effect families.
fn parameters(
    p: &SyncProfile,
    script: Option<&Program>,
    target: Target,
    single: bool,
    animated_image: bool,
) -> Vec<String> {
    let params = catalogue::parameters(
        p,
        script.map(Program::uses),
        animated_image,
        single,
        matches!(target, Target::Device { still: true }),
    );
    let mut keys: Vec<String> = [
        ("brightness", params.brightness),
        ("color", params.color),
        ("accent", params.accent),
        ("background", params.background),
        ("backgroundAccent", params.animated_background),
        ("backgroundSpeed", params.animated_background),
        ("backgroundBrightness", params.animated_background),
        ("backdrop", params.animated_background),
        ("reverse", params.reverse),
        ("speed", params.speed),
        ("size", params.size),
        ("axis", params.axis),
        ("palette", params.palette),
        ("tint", params.tint),
        ("intensity", params.intensity),
    ]
    .into_iter()
    .filter(|(_, show)| *show)
    .map(|(k, _)| k.into())
    .collect();
    if p.mode == SyncMode::Game {
        keys.extend(["source", "view", "title"].map(String::from));
        match p.game_view {
            View::Level => (),
            View::Low => keys.push("threshold".into()),
            View::Action => keys.push("trigger".into()),
            View::Lighting => keys.push("average".into()),
        }
    }
    if let Some(script) = script {
        keys.extend((0..script.knobs().len()).map(|n| format!("knob{n}")));
    }
    keys
}

pub(super) fn options(i: &mut Item, p: &SyncProfile, target: Target, single: bool) -> Vec<String> {
    let mut local_modes = Vec::new();
    let mut catalog = modes(target);
    if !catalog.iter().any(|(m, _)| *m == p.mode) {
        catalog.push((p.mode, catalogue::effect_name(p.mode).to_owned()));
    }
    let favorites = Favorites::load();
    let mut marked = Vec::new();
    let mut knobs = 0;
    let mut choices = Vec::new();
    let mut layouts: Vec<Vec<String>> = vec![];
    let animated_image = p.image_id != 0
        && !p.screen
        && target == Target::Studio
        && ngine_core::desk::media::Clip::animated(p.image_id).unwrap_or(false);
    let own = version(&Palette::Own);
    let original = version(&Tint::Original);
    for (mode, name) in catalog {
        let id = version(&mode);
        if catalogue::local_only(mode) {
            local_modes.push(id.clone());
        }
        let starred = favorites.contains(mode);
        if starred {
            marked.push(id.clone())
        }
        let script = program(mode);
        let mut profile = SyncProfile { mode, ..*p };
        let mut defaults = json!({});
        if mode == SyncMode::Game && p.mode != mode {
            profile = *p;
            game::choose(&mut profile);
            defaults["source"] = version(&profile.game_source).into();
            defaults["view"] = version(&profile.game_view).into();
        }
        let mut labels = Vec::new();
        let mut controls = json!({});
        if let Some(program) = &script {
            knobs = knobs.max(program.knobs().len());
            let positions = program.defaults();
            for (n, knob) in program.knobs().iter().enumerate() {
                let key = format!("knob{n}");
                labels.push(knob.label().to_owned());
                defaults[&key] = json!((positions[n] * 100.).round() as u32);
                controls[&key] =
                    json!({"toggle":knob.toggle,"from":knob.value(0.),"to":knob.value(1.)});
            }
        }
        let visible =
            |p: &SyncProfile| parameters(p, script.as_deref(), target, single, animated_image);
        let mut rules = Vec::new();
        let views = if mode == SyncMode::Game {
            &game::VIEWS[..]
        } else {
            std::slice::from_ref(&profile.game_view)
        };
        for &view in views {
            for (tint, palette) in [
                (Tint::Original, Palette::Own),
                (Tint::Original, Palette::Rainbow),
                (Tint::Dual, Palette::Own),
            ] {
                let mut sample = SyncProfile {
                    tint,
                    palette,
                    game_view: view,
                    ..profile
                };
                if !matches!(target, Target::Device { .. }) {
                    sample.route.enabled = false;
                }
                let keys = visible(&sample);
                let layout = layouts.iter().position(|k| *k == keys).unwrap_or_else(|| {
                    layouts.push(keys);
                    layouts.len() - 1
                });
                let mut when = json!({});
                if mode == SyncMode::Game {
                    when["view"] = version(&view).into()
                }
                if tint == Tint::Original {
                    when["tint"] = json!(original);
                    if palette == Palette::Own {
                        when["palette"] = json!(own)
                    }
                }
                rules.push(json!({"when":when,"layout":layout}));
            }
        }
        choices.push(json!({"id":id,"label":name,"favorite":starred,"fields":visible(&profile),"knobs":labels,
            "defaults":defaults,"controls":controls,"rules":rules}));
    }
    i.field(
        "frame",
        t!("lights.map_preview"),
        "render",
        "",
        false,
        false,
    );
    let marked_options: Value = choices
        .iter()
        .map(|o| json!({"id":o["id"],"label":o["label"]}))
        .collect();
    let selector = i.field(
        "effect",
        t!("mobile.effect"),
        "effects",
        version(&p.mode),
        false,
        true,
    );
    selector["layouts"] = layouts.into();
    selector["options"] = choices.into();
    i.field(
        "favorites",
        t!("studio.favorites"),
        "list",
        marked,
        true,
        true,
    )["options"] = marked_options;
    for (n, value) in p.knobs.iter().take(knobs).enumerate() {
        i.range(
            &format!("knob{n}"),
            &format!("{} {}", t!("mobile.effect"), n + 1),
            (value * 100.).round() as u32,
            [0, 100, 1],
            "%",
            true,
        );
    }
    local_modes
}
pub(super) struct StarUpdate {
    before: Favorites,
    visible: Vec<SyncMode>,
    selected: Vec<SyncMode>,
}
pub(super) fn stars(i: &Item, a: &Action, target: Target) -> Result<Option<StarUpdate>> {
    let Some(value) = a.changes.get("favorites") else {
        return Ok(None);
    };
    let visible: Vec<_> = modes(target).into_iter().map(|(m, _)| m).collect();
    let wanted = selection(value, visible.iter().map(version))?;
    let selected = visible
        .iter()
        .copied()
        .filter(|m| wanted.contains(&version(m)))
        .collect::<Vec<_>>();
    let current = Favorites::load();
    let old = i
        .fields
        .iter()
        .find(|f| f["key"] == "favorites")
        .ok_or(Failure::Denied)?;
    if visible.iter().any(|m| {
        current.contains(*m)
            != old["value"]
                .as_array()
                .is_some_and(|v| v.contains(&Value::String(version(m))))
    }) {
        return Err(Failure::Conflict);
    }
    Ok(Some(StarUpdate {
        before: current,
        visible,
        selected,
    }))
}
pub(super) fn finish_stars(update: Option<StarUpdate>, a: &Action, done: Outcome) -> Outcome {
    let response = done?;
    let Some(StarUpdate {
        mut before,
        visible,
        selected,
    }) = update
    else {
        return Ok(response);
    };
    let saved = if Favorites::load() != before {
        Err(Failure::Conflict)
    } else {
        before
            .set_visible(&visible, &selected)
            .map_err(|_| Failure::Unavailable)
    };
    if let Err(failure) = saved {
        if a.changes.len() == 1 && a.action == "apply" {
            return Err(failure);
        }
        let fields: serde_json::Map<String, Value> = a
            .changes
            .keys()
            .map(|k| {
                (
                    k.clone(),
                    json!(if k == "favorites" {
                        "unconfirmed"
                    } else {
                        "saved"
                    }),
                )
            })
            .collect();
        return Ok(Response::Json(
            json!({"status":"partial","message":t!("mobile_devices.partial"),"fields":fields}),
        ));
    }
    Ok(response)
}
fn axes() -> [(Axis, &'static str); 4] {
    [
        (Axis::Across, t!("lights.across")),
        (Axis::Up, t!("lights.upward")),
        (Axis::Diagonal, t!("lights.diagonal")),
        (Axis::Center, t!("lights.center")),
    ]
}
pub(super) fn extra(i: &mut Item, p: &SyncProfile, target: Target, local_modes: &[String]) {
    i.select(
        "palette",
        t!("mobile.palette"),
        version(&p.palette),
        Palette::ALL.iter().map(|(v, n)| (version(v), label(n))),
        true,
    );
    i.select(
        "tint",
        t!("mobile.tint"),
        version(&p.tint),
        Tint::options().map(|(v, n)| (version(&v), n)),
        true,
    );
    i.select(
        "axis",
        t!("lights.direction"),
        version(&p.axis),
        axes().map(|(v, n)| (version(&v), n)),
        true,
    );
    i.field(
        "title",
        t!("hub.sync.game_title"),
        "text",
        p.game_title.as_str(),
        true,
        true,
    );
    i.field(
        "average",
        t!("hub.sync.game_average"),
        "toggle",
        p.game_average,
        true,
        true,
    );
    i.select(
        "trigger",
        t!("hub.sync.game_trigger"),
        version(&p.game_trigger),
        Trigger::ALL.map(|v| (version(&v), game::trigger_name(v))),
        true,
    );
    for f in &mut i.fields {
        if !matches!(
            f["key"].as_str(),
            Some("frame" | "enabled" | "effect" | "favorites" | "override" | "members" | "name")
        ) {
            f["dependent"] = true.into();
        }
    }
    if !matches!(target, Target::Device { .. }) {
        i.field(
            "pathEnabled",
            t!("hub.path.enabled"),
            "toggle",
            p.route.enabled,
            true,
            true,
        );
        i.range(
            "pathWidth",
            t!("hub.path.width"),
            (p.route.width * 100.).round() as u32,
            [0, 100, 1],
            "%",
            true,
        );
        let path=[("start",t!("hub.path.start"),p.route.start),("end",t!("hub.path.end"),p.route.end)].map(|(id,name,v)|json!({"id":id,"label":name,"x":v.x/WIDTH*0.9,"y":v.y/HEIGHT*0.9,"width":0.1,"height":0.1}));
        i.field("route", t!("hub.path.enabled"), "grid", path, true, true);
    }
    let backgrounds = |test: fn(Backdrop) -> bool| {
        let values = Backdrop::ALL
            .into_iter()
            .filter(|(b, _)| test(*b))
            .map(|(b, _)| version(&b))
            .collect::<Vec<_>>();
        json!({"key":"backdrop","values":values})
    };
    for field in &mut i.fields {
        let rule = match field["key"].as_str() {
            Some("axis") if !matches!(target, Target::Device { .. }) => {
                json!({"key":"pathEnabled","values":[false]})
            }
            Some("route" | "pathWidth") => json!({"key":"pathEnabled","values":[true]}),
            Some("backgroundSpeed") => backgrounds(Backdrop::animated),
            Some("backgroundAccent") => {
                backgrounds(|b| !matches!(b, Backdrop::Still | Backdrop::Spectrum))
            }
            Some("background") if !matches!(target, Target::Device { still: true }) => {
                let mut rule = backgrounds(|b| b != Backdrop::Spectrum);
                // Local-only effects may still use the base color without a backdrop.
                if !local_modes.is_empty() {
                    rule["except"] = json!({"key":"effect","values":local_modes});
                }
                rule
            }
            _ => continue,
        };
        field["showIf"] = rule;
    }
}
pub(super) fn patch(p: &mut SyncProfile, k: &str, v: &Value) -> Result {
    match k {
        "favorites" => {}
        "palette" => {
            p.palette = Palette::ALL
                .iter()
                .map(|(v, _)| *v)
                .find(|m| version(m) == *v)
                .ok_or(Failure::Invalid)?
        }
        "tint" => {
            p.tint = Tint::options()
                .into_iter()
                .map(|(v, _)| v)
                .find(|m| version(m) == *v)
                .ok_or(Failure::Invalid)?
        }
        "axis" => {
            p.axis = axes()
                .into_iter()
                .map(|(v, _)| v)
                .find(|m| version(m) == *v)
                .ok_or(Failure::Invalid)?
        }
        "average" => p.game_average = v == true,
        "title" => {
            let title = v.as_str().ok_or(Failure::Invalid)?.trim();
            p.game_title = Title::from(title);
            if !title.is_empty() && p.game_title.as_str().is_empty() {
                return Err(Failure::Invalid);
            }
        }
        "trigger" => {
            p.game_trigger = Trigger::ALL
                .into_iter()
                .find(|m| version(m) == *v)
                .ok_or(Failure::Invalid)?
        }
        "pathWidth" => p.route.width = v.as_u64().ok_or(Failure::Invalid)? as f32 / 100.,
        "pathEnabled" => p.route.enabled = v == true,
        "route" => {
            let points = v
                .as_array()
                .filter(|l| l.len() == 2)
                .ok_or(Failure::Invalid)?;
            for (id, point) in [("start", &mut p.route.start), ("end", &mut p.route.end)] {
                let pin = points
                    .iter()
                    .find(|p| p["id"] == id)
                    .ok_or(Failure::Invalid)?;
                let position = |k: &str| {
                    pin[k]
                        .as_f64()
                        .filter(|v| (0.0..=1.0).contains(v))
                        .map(|v| (v as f32 / 0.9).min(1.))
                        .ok_or(Failure::Invalid)
                };
                point.x = position("x")? * WIDTH;
                point.y = position("y")? * HEIGHT;
            }
        }
        key if key.starts_with("knob") => {
            let index = key[4..].parse::<usize>().map_err(|_| Failure::Invalid)?;
            if program(p.mode).is_none_or(|script| index >= script.knobs().len()) {
                return Err(Failure::Invalid);
            }
            p.knobs[index] = v.as_u64().ok_or(Failure::Invalid)? as f32 / 100.;
        }
        _ => return Err(Failure::Invalid),
    }
    Ok(())
}

pub(super) fn animation(mut p: SyncProfile, tile: bool) -> Outcome {
    let script = program(p.mode);
    // Never transport a live desktop frame. Image previews use only a saved RGB source.
    let clip = if p.mode == SyncMode::Image && !p.screen && p.image_id != 0 {
        ngine_core::desk::media::Clip::load(p.image_id).ok()
    } else {
        None
    };
    p.enabled = true;
    let animated = p.animated() || clip.as_ref().is_some_and(|c| c.len() > 1);
    let (size, count) = if tile { ((92, 48), 8) } else { ((184, 96), 14) };
    let pics = (0..if animated { count } else { 1 })
        .map(|n| {
            let seconds = 3. + n as f32 * 0.14;
            let mut img = if tile && p.mode != SyncMode::Image {
                if let Some(program) = &script {
                    reel::script_pixels(program, seconds, size)
                } else {
                    reel::tile_pixels(p.mode, seconds, size)
                }
            } else {
                reel::profile_pixels(p, seconds, size, clip.as_ref(), script.as_deref())
            };
            for pixel in img.pixels_mut() {
                pixel.0.swap(0, 2)
            }
            img
        })
        .collect();
    frames(pics, 140)
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn gallery_tiles_match_pc_bgra_pixels_and_the_animation_really_moves() {
        for mode in [
            SyncMode::Solid,
            SyncMode::Rainbow,
            SyncMode::Effect(ngine_core::config::Effect::Usage),
        ] {
            let p = SyncProfile {
                mode,
                ..Default::default()
            };
            let Response::Json(result) = animation(p, true).unwrap() else {
                panic!()
            };
            let mut desktop = reel::tile_pixels(mode, 3., (92, 48));
            for pixel in desktop.pixels_mut() {
                pixel.0.swap(0, 2)
            }
            let Response::Json(first) = frames(vec![desktop], 140).unwrap() else {
                panic!()
            };
            assert_eq!(result["frames"][0], first["frames"][0]);
            if mode == SyncMode::Rainbow {
                assert_ne!(result["frames"][0], result["frames"][3]);
            }
            if mode == SyncMode::Solid {
                assert_eq!(result["frames"].as_array().unwrap().len(), 1);
            }
        }
    }
    #[test]
    fn studio_device_and_group_share_effect_ids_and_filter_unsupported_sources() {
        let studio = modes(Target::Studio);
        let common = modes(Target::Device { still: false });
        let group = modes(Target::Group);
        for &(mode, ref label) in &studio {
            if catalogue::available(mode, Target::Device { still: false }) {
                assert!(common.contains(&(mode, label.clone())));
            }
            if catalogue::available(mode, Target::Group) {
                assert!(group.contains(&(mode, label.clone())));
            }
        }
        assert!(
            group
                .iter()
                .all(|(m, _)| !matches!(m, SyncMode::Image | SyncMode::Script(_)))
        );
        assert!(
            modes(Target::Device { still: true })
                .iter()
                .all(|(m, _)| !m.animated())
        );
    }

    /// Rebuild the synthetic Android QA variant from desktop pixels only.
    #[cfg(debug_assertions)]
    #[test]
    #[ignore = "set NGINEAPP_QA_SAMPLES to an unused JSON file in the QA assets directory"]
    fn export_android_gallery_samples() {
        use ngine_core::{
            config::Effect,
            desk::{Ambient, Impact},
        };
        let mut data = json!({});
        for (n, mode) in [
            SyncMode::Rainbow,
            SyncMode::Ambient(Ambient::Silk),
            SyncMode::Impact(Impact::Prism),
            SyncMode::Effect(Effect::Ocean),
            SyncMode::Effect(Effect::Aurora),
            SyncMode::Impact(Impact::Spiral),
            SyncMode::Ambient(Ambient::Eclipse),
            SyncMode::Effect(Effect::Lava),
        ]
        .into_iter()
        .enumerate()
        {
            let p = SyncProfile {
                mode,
                enabled: true,
                brightness: 1.,
                ..Default::default()
            };
            let Response::Json(mut strip) = animation(p, true).unwrap() else {
                panic!()
            };
            use ngine_core::i18n::{Language, language, preview_language};
            let previous = language();
            for lang in Language::ALL {
                preview_language(lang);
                strip["labels"][lang.code()] = catalogue::effect_name(mode).into();
            }
            preview_language(previous);
            strip["label"] = strip["labels"]["pl"].clone();
            if n == 0 {
                data["tile"] = strip.clone();
                let Response::Json(frame) = animation(p, false).unwrap() else {
                    panic!()
                };
                data["frame"] = frame;
            }
            data[format!("qa{}", n + 1)] = strip;
        }
        let path = std::env::var_os("NGINEAPP_QA_SAMPLES").unwrap();
        serde_json::to_writer(std::fs::File::create_new(path).unwrap(), &data).unwrap();
    }
}
