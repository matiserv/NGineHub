//! Edit the existing input deck. Macro editing never executes a macro on demand.
use super::*;
use ngine_core::bindings::{self as b, Binding, Deck, Device, Macro, Playback, Profile, Step};
type Decks = [(String, String, Device)];
pub(super) fn profile(base: &str, name: &str, d: &Deck, i: usize) -> Item {
    let p = d.profiles.get(i);
    let mut item = Item::new(
        format!("profile-{base}-{i}"),
        "profile",
        p.map_or(t!("mobile.new_profile"), |p| &p.name),
        name,
    );
    item.version = version(d);
    item.field(
        "name",
        t!("mobile.name"),
        "text",
        p.map_or("", |p| &p.name),
        true,
        true,
    );
    item.field(
        "app",
        t!("mobile.app"),
        "text",
        p.map_or("", |p| &p.app),
        true,
        true,
    );
    item.field(
        "enabled",
        t!("mobile.enabled"),
        "toggle",
        d.enabled,
        false,
        true,
    );
    if p.is_some() {
        if i != d.selected || !d.enabled {
            item.action("activate", t!("mobile.activate"), false, false);
        }
        item.action("apply", t!("mobile.apply"), false, true);
        item.action("export", t!("profiles.export"), true, false);
        if d.profiles.len() > 1 {
            item.action("delete", t!("profiles.delete"), true, true);
        }
        if d.profiles.len() < b::MAX_PROFILES {
            item.action("copy", t!("mobile.copy"), true, false);
        }
    } else if d.profiles.len() < b::MAX_PROFILES {
        item.action("create", t!("mobile.create"), true, false);
        import_action(&mut item);
    }
    item
}
fn import_action(item: &mut Item) {
    item.action("import", t!("profiles.import"), true, true);
    item.actions.last_mut().unwrap()["upload"] = "application/json".into();
}

fn steps(m: &Macro) -> Value {
    b::expand_steps(
        &m.steps,
        |k| json!({"kind":"press","key":k.to_string()}),
        |k| json!({"kind":"release","key":k.to_string()}),
        |ms| json!({"kind":"delay","ms":ms}),
    )
    .into_iter()
    .collect()
}
pub(super) fn macro_item(base: &str, name: &str, d: &Deck, mouse: bool, m: Option<&Macro>) -> Item {
    let p = &d.profiles[d.selected];
    let mid = m.map_or(0, |m| m.id);
    let mut item = Item::new(
        format!("macro-{base}-{mid}"),
        "macro",
        m.map_or(t!("mobile.new_macro"), |m| &m.name),
        format!("{name} · {}", p.name),
    );
    item.version = version(d);
    item.field(
        "name",
        t!("mobile.name"),
        "text",
        m.map_or("", |m| &m.name),
        true,
        true,
    );
    let (play, count) = match m.map_or(Playback::Once, |m| m.playback) {
        Playback::Once => ("once", 1),
        Playback::WhileHeld => ("held", 1),
        Playback::Toggle => ("toggle", 1),
        Playback::Repeat(n) => ("repeat", u32::from(n)),
    };
    item.select(
        "play",
        t!("binding_editor.macro"),
        play,
        [
            ("once", t!("binding_editor.once")),
            ("repeat", t!("binding_editor.repeat")),
            ("held", t!("binding_editor.held")),
            ("toggle", t!("binding_editor.toggle")),
        ],
        true,
    );
    item.range(
        "count",
        t!("binding_editor.count"),
        count,
        [1, 100, 1],
        "",
        true,
    );
    item.fields.last_mut().unwrap()["showIf"] = json!({"key":"play","values":["repeat"]});
    let current = p
        .bindings
        .iter()
        .find(|f| !f.shifted && f.action == b::Action::Macro(mid))
        .map_or(0, |f| f.source);
    let allowed = (1..=b::WHEEL_DOWN)
        .filter(|k| {
            b::device_source(mouse, *k)
                && (*k == current || !p.bindings.iter().any(|f| f.source == *k && !f.shifted))
        })
        .map(|k| (k, crate::bindings::key_label(k)));
    item.select(
        "source",
        t!("mobile.source"),
        current,
        std::iter::once((0, t!("mobile.none").to_string())).chain(allowed),
        false,
    );
    let editor = item.field(
        "steps",
        t!("mobile.steps"),
        "steps",
        m.map_or_else(|| json!([]), steps),
        true,
        true,
    );
    editor["options"] = (1..b::WHEEL_UP)
        .filter(|k| b::valid_output(*k))
        .map(|k| json!({"id":k.to_string(),"label":crate::bindings::key_label(k)}))
        .collect();
    if m.is_some() {
        item.action("apply", t!("mobile.apply"), false, true);
        item.action("delete", t!("binding_editor.delete"), true, true);
        item.action("export", t!("profiles.export"), true, false);
    } else if p.macros.len() < b::MAX_MACROS {
        item.action("create", t!("mobile.create"), true, true);
        import_action(&mut item);
    }
    item
}
pub(super) fn items(
    base: &str,
    name: &str,
    device: &Device,
    access: &Access,
    items: &mut Vec<Item>,
) {
    let Ok(d) = device.load() else { return };
    let start = items.len();
    for i in 0..(d.profiles.len() + 1).min(b::MAX_PROFILES) {
        items.push(profile(base, name, &d, i))
    }
    items.push(assignments(base, name, &d, device.mouse));
    let macros = &d.profiles[d.selected].macros;
    for m in macros {
        items.push(macro_item(base, name, &d, device.mouse, Some(m)))
    }
    if macros.len() < b::MAX_MACROS {
        items.push(macro_item(base, name, &d, device.mouse, None))
    }
    if !access.devices.is_empty() {
        for item in &mut items[start..] {
            restrict(item, d.replace);
        }
    }
}

// Replacement intercepts the entire input class on Windows. A device-scoped
// phone may inspect/export such profiles, but cannot change the active hooks.
fn restrict(i: &mut Item, replace: bool) {
    if replace {
        for field in &mut i.fields {
            field["writable"] = false.into();
        }
        i.actions.retain(|a| a["id"] == "export");
        i.field(
            "scope",
            t!("profiles.title"),
            "read",
            t!("mobile_devices.global_profiles"),
            true,
            false,
        );
    } else {
        i.fields
            .retain(|f| f["key"] != "replace" && f["key"] != "policy");
        if let Some(output) = i.fields.iter_mut().find(|f| f["key"] == "output")
            && let Some(options) = output["options"].as_array_mut()
        {
            options.retain(|o| o["id"] != "disable");
        }
    }
}

fn parse_steps(v: &Value) -> Result<Vec<Step>> {
    let mut out = vec![];
    for s in v.as_array().ok_or(Failure::Invalid)? {
        let key = || {
            s["key"]
                .as_str()
                .and_then(|k| k.parse::<u16>().ok())
                .filter(|k| b::valid_output(*k))
                .ok_or(Failure::Invalid)
        };
        out.push(match s["kind"].as_str() {
            Some("press") => Step::Down(key()?),
            Some("release") => Step::Up(key()?),
            Some("delay") => Step::Delay(
                s["ms"]
                    .as_u64()
                    .and_then(|n| u32::try_from(n).ok())
                    .ok_or(Failure::Invalid)?,
            ),
            _ => return Err(Failure::Invalid),
        });
    }
    Ok(b::compact_steps(out))
}
pub(super) fn patch(d: &mut Deck, base: &str, name: &str, mouse: bool, a: &Action) -> Result {
    let (prefix, n) = a.target.rsplit_once('-').ok_or(Failure::Invalid)?;
    let fields = &a.changes;
    let text = |k: &str| {
        fields
            .get(k)
            .and_then(|v| v.as_str())
            .map(|s| s.trim().to_owned())
    };
    if a.target == format!("profile-{base}-bindings") {
        assignments(base, name, d, mouse).check(a)?;
        if let Some(replace) = fields.get("replace") {
            d.replace = replace == true;
        }
        if fields.len() != 1 || !fields.contains_key("replace") {
            assign(&mut d.profiles[d.selected], a)?;
        }
    } else if prefix == format!("profile-{base}") {
        let i = n.parse::<usize>().map_err(|_| Failure::Invalid)?;
        if i > d.profiles.len() {
            return Err(Failure::Invalid);
        }
        profile(base, name, d, i).check(a)?;
        if matches!(a.action.as_str(), "activate" | "copy" | "delete") && !fields.is_empty() {
            return Err(Failure::Invalid);
        }
        match a.action.as_str() {
            "activate" => {
                d.selected = i;
                d.enabled = true;
            }
            "delete" => {
                d.profiles.remove(i);
                if d.selected > i || d.selected == d.profiles.len() {
                    d.selected -= 1;
                }
            }
            "copy" => {
                let mut p = d.profiles[i].clone();
                p.name = d.unique_name(&p.name);
                p.app.clear();
                d.profiles.push(p);
            }
            "apply" | "create" => {
                if i == d.profiles.len() {
                    d.profiles.push(Profile::default());
                    d.selected = i;
                }
                let p = &mut d.profiles[i];
                if let Some(name) = text("name") {
                    p.name = name
                }
                if let Some(app) = text("app") {
                    p.app = app
                }
                if let Some(enabled) = fields.get("enabled") {
                    d.enabled = enabled == true;
                }
            }
            _ => return Err(Failure::Invalid),
        }
    } else if prefix == format!("macro-{base}") {
        let id = n.parse::<u32>().map_err(|_| Failure::Invalid)?;
        let p = &d.profiles[d.selected];
        let current = p.macros.iter().find(|m| m.id == id);
        if id != 0 && current.is_none() {
            return Err(Failure::Conflict);
        }
        macro_item(base, name, d, mouse, current).check(a)?;
        if a.action == "delete" {
            if !fields.is_empty() {
                return Err(Failure::Invalid);
            }
            let p = &mut d.profiles[d.selected];
            p.macros.retain(|m| m.id != id);
            p.bindings
                .retain(|binding| binding.action != b::Action::Macro(id));
            return d.validate(mouse).map_err(|_| Failure::Invalid);
        }
        let mut m = current.cloned().unwrap_or_else(|| Macro {
            id: p.next_macro_id(),
            name: String::new(),
            playback: Playback::Once,
            steps: vec![],
        });
        if let Some(name) = text("name") {
            m.name = name
        }
        let repeats = fields
            .get("count")
            .and_then(Value::as_u64)
            .map(|n| n as u16);
        m.playback = match text("play").as_deref() {
            Some("once") => Playback::Once,
            Some("held") => Playback::WhileHeld,
            Some("toggle") => Playback::Toggle,
            Some("repeat") => Playback::Repeat(repeats.unwrap_or(1)),
            None if repeats.is_none() => m.playback,
            None if matches!(m.playback, Playback::Repeat(_)) => {
                Playback::Repeat(repeats.ok_or(Failure::Invalid)?)
            }
            _ => return Err(Failure::Invalid),
        };
        if repeats.is_some() && !matches!(m.playback, Playback::Repeat(_)) {
            return Err(Failure::Invalid);
        }
        if let Some(s) = fields.get("steps") {
            m.steps = parse_steps(s)?
        }
        let p = &mut d.profiles[d.selected];
        if let Some(key) = text("source") {
            let source = key.parse().map_err(|_| Failure::Invalid)?;
            if let Some(i) = p
                .bindings
                .iter()
                .position(|v| !v.shifted && v.action == b::Action::Macro(m.id))
            {
                p.bindings.remove(i);
            }
            if source != 0 {
                p.bindings.push(Binding {
                    source,
                    shifted: false,
                    action: b::Action::Macro(m.id),
                });
            }
        }
        if let Some(old) = p.macros.iter_mut().find(|v| v.id == id) {
            *old = m
        } else {
            p.macros.push(m)
        }
    } else {
        return Err(Failure::Denied);
    }
    d.validate(mouse).map_err(|_| Failure::Invalid)
}
// A portable macro is a standard profile with one unbound macro. The
// desktop importer can read it too, and both routes use the same limits.
fn transfer_target(
    d: &Deck,
    base: &str,
    name: &str,
    mouse: bool,
    a: &Action,
) -> Result<Option<Profile>> {
    if !a.changes.is_empty() {
        return Err(Failure::Invalid);
    }
    let (prefix, n) = a.target.rsplit_once('-').ok_or(Failure::Invalid)?;
    if prefix == format!("macro-{base}") {
        let id = n.parse::<u32>().map_err(|_| Failure::Invalid)?;
        let current = d.profiles[d.selected].macros.iter().find(|m| m.id == id);
        if id != 0 && current.is_none() {
            return Err(Failure::Conflict);
        }
        macro_item(base, name, d, mouse, current).check(a)?;
        return Ok(current.map(|m| Profile {
            name: m.name.clone(),
            macros: vec![m.clone()],
            ..Default::default()
        }));
    }
    let i = n
        .parse::<usize>()
        .ok()
        .filter(|&i| i <= d.profiles.len())
        .ok_or(Failure::Invalid)?;
    profile(base, name, d, i).check(a)?;
    Ok(d.profiles.get(i).cloned())
}

fn add_import(d: &mut Deck, mut imported: Profile, only_macro: bool, mouse: bool) -> Result {
    if only_macro {
        if imported.macros.len() != 1 || !imported.bindings.is_empty() {
            return Err(Failure::Invalid);
        }
        let p = &mut d.profiles[d.selected];
        let mut m = imported.macros.remove(0);
        m.id = p.next_macro_id();
        p.macros.push(m);
    } else {
        imported.name = d.unique_name(&imported.name);
        // Keep the active profile in place until the imported macros are reviewed.
        imported.app.clear();
        d.profiles.push(imported);
    }
    d.validate(mouse).map_err(|_| Failure::Invalid)
}

fn authorize(access: &Access, base: &str, deck: &Deck, a: &Action) -> Result {
    if !access.profiles
        || !access.permits(base)
        || (!access.devices.is_empty()
            && a.action != "export"
            && (deck.replace || a.changes.contains_key("replace")))
    {
        return Err(Failure::Denied);
    }
    Ok(())
}

/// Conflict checks include active devices outside the phone's scope. These
/// identities stay in the worker and are never used to build the catalog.
pub(super) fn inputs(cx: &App, req: &Request) -> Vec<Device> {
    if !req.access.profiles
        || !matches!(&req.call, Call::Action(a)
        if a.target.starts_with("profile-") || a.target.starts_with("macro-"))
    {
        return Vec::new();
    }
    cx.global::<Inventory>()
        .reports
        .iter()
        .filter(|r| crate::login::allows(r.entry.id))
        .filter_map(crate::bindings::device)
        .collect()
}

fn check_class(inputs: &[Device], dev: &Device, next: &Deck) -> Result {
    let mut targets = vec![(dev.clone(), next.clone())];
    for other in inputs {
        if other != dev && other.mouse == dev.mouse {
            targets.push((
                other.clone(),
                other.load().map_err(|_| Failure::Unavailable)?,
            ));
        }
    }
    if b::Service::conflicts(&targets, dev.mouse) {
        return Err(Failure::Conflict);
    }
    Ok(())
}

pub(super) fn act(decks: &Decks, inputs: &[Device], req: &Request, a: &Action) -> Outcome {
    let (base, name, dev) = decks
        .iter()
        .find(|(k, _, _)| a.target.split('-').nth(1) == Some(k.as_str()))
        .ok_or(Failure::Denied)?;
    let before = dev.load().map_err(|_| Failure::Unavailable)?;
    authorize(&req.access, base, &before, a)?;
    let mut next = before.clone();
    if matches!(a.action.as_str(), "export" | "import") {
        let single = a.target.starts_with("macro-");
        let target = transfer_target(&before, base, name, dev.mouse, a)?;
        access(req)?;
        if let Some(profile) = target {
            let filename = if single {
                "NGine-macro.json"
            } else {
                "NGine-profile.json"
            };
            let tmp = tempfile::tempdir().map_err(|_| Failure::Unavailable)?;
            let path = tmp.path().join(filename);
            dev.export(&path, &profile).map_err(|_| Failure::Invalid)?;
            let bytes = std::fs::read(path).map_err(|_| Failure::Unavailable)?;
            return super::download(filename, &bytes);
        }
        let (path, ext) = req.upload().ok_or(Failure::Invalid)?;
        if !matches!(ext, "json" | "ngprofile") {
            return Err(Failure::Invalid);
        }
        let imported = dev.import(path).map_err(|_| Failure::Invalid)?;
        add_import(&mut next, imported, single, dev.mouse)?;
    } else {
        patch(&mut next, base, name, dev.mouse, a)?;
    }
    // Independent files may belong to the same input class. Serialize the
    // conflict check and save so two phone requests cannot enable both.
    static SAVING: std::sync::Mutex<()> = std::sync::Mutex::new(());
    let _guard = SAVING.lock().map_err(|_| Failure::Unavailable)?;
    if next.enabled && (!before.enabled || (!before.replace && next.replace)) {
        check_class(inputs, dev, &next)?;
    }
    access(req)?;
    dev.save(&before, &next).map_err(|_| Failure::Conflict)?;
    Ok(Response::RefreshProfiles)
}

pub(super) fn assignments(base: &str, name: &str, d: &Deck, mouse: bool) -> Item {
    use b::Action as Output;
    let p = &d.profiles[d.selected];
    let mut i = Item::new(
        format!("profile-{base}-bindings"),
        "profile",
        t!("binding_editor.assignments"),
        format!("{name} · {}", p.name),
    );
    i.version = version(d);
    let (replace, scope) = if mouse {
        (t!("profiles.replace"), t!("profiles.wide_mouse"))
    } else {
        (t!("profiles.replace_key"), t!("profiles.wide_key"))
    };
    i.field("replace", replace, "toggle", d.replace, true, true);
    i.field(
        "policy",
        t!("profiles.title"),
        "read",
        format!(
            "{} · {}\n{replace} · {scope}\n{}",
            t!("profiles.add"),
            t!("profiles.local"),
            t!("mobile_devices.disable_hint")
        ),
        true,
        false,
    );
    for (n, item) in p.bindings.iter().enumerate() {
        let layer = if item.shifted {
            t!("binding_editor.layer")
        } else {
            t!("binding_editor.base")
        };
        let key = crate::bindings::key_label(item.source);
        let label = match item.action {
            Output::Key(chord) => crate::bindings::chord_label(chord),
            Output::Macro(id) => p
                .macros
                .iter()
                .find(|m| m.id == id)
                .map(|m| m.name.clone())
                .unwrap_or_default(),
            Output::Layer => t!("binding_editor.layer").into(),
            Output::NextProfile => t!("binding_editor.next").into(),
            Output::PreviousProfile => t!("binding_editor.previous").into(),
            Output::Stop => t!("binding_editor.stop").into(),
            Output::Disabled => t!("binding_editor.disable").into(),
        };
        i.field(
            &format!("item-{n}"),
            &format!("{layer} · {key}"),
            "read",
            label,
            true,
            false,
        );
    }
    let inputs = (1..=b::WHEEL_DOWN)
        .filter(|k| b::device_source(mouse, *k))
        .map(|k| (k, crate::bindings::key_label(k)));
    i.select(
        "source",
        t!("binding_editor.source"),
        0,
        std::iter::once((0, t!("mobile.none").to_string())).chain(inputs),
        true,
    );
    if p.bindings.iter().any(|b| b.action == Output::Layer) {
        i.field(
            "layer",
            t!("binding_editor.layer"),
            "toggle",
            false,
            true,
            true,
        );
    }
    let mut actions: Vec<(String, String)> = [
        ("none", t!("mobile.none")),
        ("default", t!("binding_editor.default")),
        ("disable", t!("binding_editor.disable")),
        ("layer", t!("binding_editor.layer")),
        ("next", t!("binding_editor.next")),
        ("previous", t!("binding_editor.previous")),
        ("stop", t!("binding_editor.stop")),
    ]
    .into_iter()
    .map(|(k, l)| (k.into(), l.into()))
    .collect();
    actions.extend(p.macros.iter().map(|m| {
        (
            format!("macro-{}", m.id),
            format!("{} · {}", t!("binding_editor.macro"), m.name),
        )
    }));
    actions.extend(
        (1..=b::WHEEL_DOWN)
            .filter(|k| b::valid_output(*k))
            .map(|k| (format!("key-{k}"), crate::bindings::key_label(k))),
    );
    i.select(
        "output",
        t!("binding_editor.shortcut"),
        "none",
        actions,
        true,
    );
    for (key, n) in [
        ("ctrl", "Ctrl"),
        ("shift", "Shift"),
        ("alt", "Alt"),
        ("win", "Win"),
    ] {
        i.field(key, n, "toggle", false, true, true);
    }
    i.action("apply", t!("mobile.apply"), true, true);
    i
}

fn assign(p: &mut Profile, a: &Action) -> Result {
    use b::Action as Output;
    let on = |key: &str| a.changes.get(key).is_some_and(|v| v == true);
    let text = |key: &str| {
        a.changes
            .get(key)
            .and_then(|v| v.as_str())
            .ok_or(Failure::Invalid)
    };
    let source = text("source")?
        .parse::<u16>()
        .map_err(|_| Failure::Invalid)?;
    let shifted = on("layer");
    let output = text("output")?;
    if source == 0
        || (!output.starts_with("key-") && ["ctrl", "shift", "alt", "win"].iter().any(|k| on(k)))
    {
        return Err(Failure::Invalid);
    }
    let action = match output {
        "default" => None,
        "disable" => Some(Output::Disabled),
        "layer" => Some(Output::Layer),
        "stop" => Some(Output::Stop),
        "next" => Some(Output::NextProfile),
        "previous" => Some(Output::PreviousProfile),
        s if s.starts_with("macro-") => {
            Some(Output::Macro(s[6..].parse().map_err(|_| Failure::Invalid)?))
        }
        s if s.starts_with("key-") => Some(Output::Key(b::Chord {
            key: s[4..].parse().map_err(|_| Failure::Invalid)?,
            ctrl: on("ctrl"),
            shift: on("shift"),
            alt: on("alt"),
            win: on("win"),
        })),
        _ => return Err(Failure::Invalid),
    };
    p.bindings
        .retain(|b| b.source != source || b.shifted != shifted);
    if let Some(action) = action {
        p.bindings.push(Binding {
            source,
            shifted,
            action,
        });
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    fn delete(i: Item) -> Action {
        Action {
            id: String::new(),
            target: i.id,
            action: "delete".into(),
            version: i.version,
            changes: Default::default(),
        }
    }

    fn binding(d: &Deck, changes: Value) -> Action {
        let mut a = delete(assignments("a", "Mouse", d, true));
        a.action = "apply".into();
        a.changes = changes.as_object().unwrap().clone();
        a
    }

    #[test]
    fn replacement_and_disabled_bindings_follow_desktop_guards() {
        let mut d = Deck::default();
        for changes in [
            json!({"source":"5","output":"disable"}),
            json!({"source":"1","output":"disable","replace":true}),
            json!({"source":"65","output":"disable","replace":true}),
        ] {
            let a = binding(&d, changes);
            assert_eq!(
                patch(&mut d.clone(), "a", "Mouse", true, &a),
                Err(Failure::Invalid)
            );
        }
        let a = binding(&d, json!({"replace":true,"source":"5","output":"disable"}));
        patch(&mut d, "a", "Mouse", true, &a).unwrap();
        assert!(d.replace);
        assert!(matches!(
            d.profiles[0].bindings[0].action,
            b::Action::Disabled
        ));
        let a = binding(&d, json!({"replace":false}));
        assert_eq!(
            patch(&mut d.clone(), "a", "Mouse", true, &a),
            Err(Failure::Invalid)
        );
        let a = binding(&d, json!({"source":"5","output":"default"}));
        patch(&mut d, "a", "Mouse", true, &a).unwrap();
        let a = binding(&d, json!({"replace":false}));
        patch(&mut d, "a", "Mouse", true, &a).unwrap();
        assert!(!d.replace && d.profiles[0].bindings.is_empty());
    }

    #[test]
    fn scoped_phones_cannot_edit_or_enable_global_bindings() {
        let mut d = Deck::default();
        let access = Access {
            profiles: true,
            devices: vec!["a".into()],
            ..Default::default()
        };
        let mut card = assignments("a", "Mouse", &d, true);
        restrict(&mut card, false);
        let a = binding(&d, json!({"replace":true}));
        assert_eq!(card.check(&a), Err(Failure::Denied));
        assert_eq!(authorize(&access, "a", &d, &a), Err(Failure::Denied));
        assert!(authorize(&Access::full(), "a", &d, &a).is_ok());
        let ordinary = binding(&d, json!({"source":"5","output":"stop"}));
        assert!(authorize(&access, "a", &d, &ordinary).is_ok());
        d.replace = true;
        assert_eq!(authorize(&access, "a", &d, &ordinary), Err(Failure::Denied));
        let mut card = profile("a", "Mouse", &d, 0);
        restrict(&mut card, true);
        assert!(card.fields.iter().all(|f| f["writable"] == false));
        assert_eq!(card.actions.len(), 1);
        assert_eq!(card.actions[0]["id"], "export");
    }

    #[test]
    fn deleted_profile_preserves_selection_and_cannot_remove_the_last() {
        let mut d = Deck::default();
        d.profiles.push(Profile {
            name: "Second".into(),
            ..Default::default()
        });
        d.selected = 1;
        let a = delete(profile("a", "Mouse", &d, 0));
        patch(&mut d, "a", "Mouse", true, &a).unwrap();
        assert_eq!(d.selected, 0);
        assert_eq!(d.profiles[d.selected].name, "Second");
        let a = delete(profile("a", "Mouse", &d, 0));
        assert_eq!(patch(&mut d, "a", "Mouse", true, &a), Err(Failure::Denied));
    }

    #[test]
    fn removing_macro_removes_bindings_and_rejects_stale_id() {
        let mut d = Deck::default();
        let m = Macro {
            id: 12,
            name: "Demo".into(),
            playback: Playback::Once,
            steps: vec![Step::Tap(65)],
        };
        d.profiles[0].macros.push(m.clone());
        d.profiles[0].bindings.push(Binding {
            source: 5,
            shifted: false,
            action: b::Action::Macro(m.id),
        });
        let a = delete(macro_item("a", "Mouse", &d, true, Some(&m)));
        patch(&mut d, "a", "Mouse", true, &a).unwrap();
        assert!(d.profiles[0].bindings.is_empty());
        assert!(d.profiles[0].macros.is_empty());
        assert_eq!(
            patch(&mut d, "a", "Mouse", true, &a),
            Err(Failure::Conflict)
        );
    }

    #[test]
    fn imported_macro_is_unbound_and_gets_a_new_id() {
        let mut d = Deck::default();
        let m = Macro {
            id: 1,
            name: "Macro".to_owned(),
            playback: Playback::Once,
            steps: vec![Step::Tap(65)],
        };
        d.profiles[0].macros.push(m.clone());
        d.profiles[0].bindings.push(Binding {
            source: 5,
            shifted: false,
            action: b::Action::Macro(1),
        });
        let mut a = delete(macro_item("a", "Mouse", &d, true, Some(&m)));
        a.action = "export".into();
        let portable = transfer_target(&d, "a", "Mouse", true, &a)
            .unwrap()
            .unwrap();
        add_import(&mut d, portable, true, true).unwrap();
        assert_eq!(d.profiles[0].macros[1].id, 2);
        assert_eq!(d.profiles[0].bindings.len(), 1);
        assert_eq!(d.profiles[0].bindings[0].action, b::Action::Macro(1));
    }
}
