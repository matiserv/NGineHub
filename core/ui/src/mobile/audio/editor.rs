//! Advanced controls use the live audio provider only. Every write is checked
//! against the card and again in the audio engine's own event loop.
use super::*;
use ngine_core::audio_tools::{
    ChatMixSource, Denoiser, Use,
    remote::{self, Edit, Reply, Route, Snapshot},
};
use ngine_core::equalizer::{self as eq, BandKind};

const APPS: &str = "audio-editor-apps";
const MIX: &str = "audio-editor-mix";
const ROUTING: &str = "audio-editor-routing";
const MIC: &str = "audio-editor-mic";
const EQ: [&str; 3] = [
    "audio-editor-eq-game",
    "audio-editor-eq-chat",
    "audio-editor-eq-mic",
];

fn db(item: &mut Item, key: &str, label: &str, value: f32, min: i32, max: i32) {
    let field = item.field(
        key,
        label,
        "slider",
        (value.round() as i32).clamp(min, max),
        true,
        true,
    );
    field["min"] = min.into();
    field["max"] = max.into();
    field["step"] = 1.into();
    field["unit"] = " dB".into();
}

fn mixer(s: &Snapshot) -> Item {
    let mut item = Item::new(MIX, "audio", t!("steel.panel.mixer"), "AudioNGine");
    if !s.outputs.is_empty() {
        let mut choices = vec![("follow".to_owned(), t!("mixinput.follow").to_owned())];
        for (i, (id, name)) in s.outputs.iter().enumerate() {
            let label = if s.outputs.iter().any(|(other, n)| n == name && other != id) {
                format!("{} · {}", name, id.get(..4).unwrap_or_default())
            } else {
                name.clone()
            };
            choices.push((i.to_string(), label));
        }
        let selected = if s.follow_default {
            "follow".to_owned()
        } else if let Some(i) = s
            .outputs
            .iter()
            .position(|(id, _)| Some(id) == s.output.as_ref())
        {
            i.to_string()
        } else {
            choices.push(("none".to_owned(), t!("steel.macro.unselected").to_owned()));
            "none".to_owned()
        };
        item.select("output", t!("steel.mix.output"), selected, choices, true);
    }
    item.select(
        "source",
        "ChatMix",
        match s.source {
            ChatMixSource::Dial => "dial",
            ChatMixSource::Slider => "slider",
        },
        [
            ("slider", t!("steel.mix.software")),
            ("dial", t!("steel.mix.hardware")),
        ],
        false,
    );
    for (i, name) in [t!("steel.eq.game"), t!("steel.eq.chat")]
        .iter()
        .enumerate()
    {
        item.range(
            &format!("volume-{i}"),
            name,
            s.volume[i].into(),
            [0, 100, 1],
            "%",
            false,
        );
        item.field(
            &format!("muted-{i}"),
            &format!("{} · {name}", t!("ports.mute")),
            "toggle",
            s.muted[i],
            false,
            true,
        );
    }
    if let Some(enabled) = s.clean {
        item.field(
            "clean",
            t!("steel.mix.clean"),
            "toggle",
            enabled,
            true,
            true,
        );
    }
    item.range(
        "floor",
        t!("steel.mix.minimum"),
        s.floor.into(),
        [0, 90, 1],
        "%",
        true,
    );
    item.field("duck", t!("steel.mix.duck"), "toggle", s.duck, true, true);
    item.range(
        "duck-level",
        t!("steel.mix.duck_level"),
        s.duck_level.into(),
        [0, 100, 1],
        "%",
        true,
    );
    item
}

fn routing(s: &Snapshot) -> Item {
    let mut item = Item::new(
        ROUTING,
        "audio",
        t!("mobile_devices.audio_routes"),
        "AudioNGine",
    );
    let mut select =
        |key: &str, label: &str, devices: &[(String, String)], current: &Option<String>| {
            if devices.is_empty() && current.is_none() {
                return;
            }
            let mut choices = vec![("none".to_owned(), t!("steel.macro.unselected").to_owned())];
            let mut selected = "none".to_owned();
            for (i, (id, name)) in devices.iter().enumerate() {
                if Some(id) == current.as_ref() {
                    selected = i.to_string()
                }
                let name = if devices.iter().any(|(other, n)| n == name && other != id) {
                    format!("{} · {}", name, id.get(..4).unwrap_or_default())
                } else {
                    name.clone()
                };
                choices.push((i.to_string(), name));
            }
            if current.is_some() && selected == "none" {
                selected = "missing".into();
                choices.push((selected.clone(), "—".into()));
            }
            item.select(key, label, selected, choices, true);
        };
    select("input", t!("steel.panel.mic"), &s.inputs, &s.input);
    for (i, label) in [
        t!("steel.eq.game"),
        t!("steel.eq.chat"),
        t!("steel.mic.discord_route"),
    ]
    .into_iter()
    .enumerate()
    {
        select(&format!("cable-{i}"), label, &s.cables, &s.routes[i]);
    }
    if s.routes[0].is_some() || s.routes[1].is_some() {
        item.field(
            "take-defaults",
            t!("steel.mix.defaults"),
            "toggle",
            s.take_defaults,
            true,
            true,
        );
    }
    if s.routes[2]
        .as_ref()
        .is_some_and(|id| s.cables.iter().any(|(k, _)| k == id))
    {
        item.field(
            "mic-default",
            t!("steel.mic.default"),
            "toggle",
            s.mic_default,
            true,
            true,
        );
    }
    item
}

fn mic(s: &Snapshot) -> Item {
    let mut item = Item::new(MIC, "audio", t!("steel.panel.mic"), "AudioNGine");
    item.field(
        "mic-muted",
        t!("steel.mic.mute"),
        "toggle",
        s.mic_muted,
        false,
        true,
    );
    let mut choices = vec![("off", t!("steel.panel.off")), ("deep", "DeepFilterNet3")];
    if s.nvidia || s.denoiser == Denoiser::Nvidia {
        choices.push(("nvidia", "NVIDIA"));
    }
    item.select(
        "denoiser",
        t!("steel.mic.live"),
        match s.denoiser {
            Denoiser::Off => "off",
            Denoiser::DeepFilter => "deep",
            Denoiser::Nvidia => "nvidia",
        },
        choices,
        false,
    );
    item.range(
        "strength",
        t!("steel.mic.strength"),
        s.strength.into(),
        [0, 100, 1],
        "%",
        false,
    );
    item.field(
        "high-pass",
        t!("steel.mic.rumble"),
        "toggle",
        s.high_pass,
        true,
        true,
    );
    item.field("gate", t!("steel.mic.gate"), "toggle", s.gate, true, true);
    db(
        &mut item,
        "threshold",
        t!("steel.mic.threshold"),
        s.threshold.into(),
        -80,
        0,
    );
    item.field(
        "stabilize",
        t!("steel.mic.level"),
        "toggle",
        s.stabilize,
        true,
        true,
    );
    item.range(
        "amount",
        t!("steel.mic.amount"),
        s.amount.into(),
        [0, 100, 1],
        "%",
        true,
    );
    item.range(
        "monitor",
        t!("steel.mic.monitor"),
        s.monitor.into(),
        [0, 100, 1],
        "%",
        true,
    );
    item
}

fn filters() -> [(BandKind, &'static str); 6] {
    [
        (BandKind::Peak, t!("steel.eq.peak")),
        (BandKind::LowShelf, t!("steel.eq.low_shelf")),
        (BandKind::HighShelf, t!("steel.eq.high_shelf")),
        (BandKind::HighPass, t!("steel.eq.low_cut")),
        (BandKind::LowPass, t!("steel.eq.high_cut")),
        (BandKind::Notch, t!("steel.eq.notch")),
    ]
}

const MIN_HZ: u32 = 20;
const MAX_HZ: u32 = 20_000;
const LIMIT_DB: i32 = 18;

fn graph(eq: &eq::Equalizer) -> Value {
    // The desktop graph is logarithmic and shows the bands before preamp.
    const INTERVALS: u32 = 256;
    let frequencies = (0..=INTERVALS)
        .map(|i| MIN_HZ as f32 * (MAX_HZ as f32 / MIN_HZ as f32).powf(i as f32 / INTERVALS as f32));
    let handles: Vec<_> = eq.bands.iter().map(|b| json!({
        "on": b.on, "frequency": b.freq, "gain": remote::adjustable(b.kind).then_some(b.gain)
    })).collect();
    json!({"curve": eq::response(eq, frequencies), "handles": handles})
}

fn graph_field(eq: &eq::Equalizer) -> Value {
    let mut value = graph(eq);
    let bands: Vec<_> = eq
        .bands
        .iter()
        .enumerate()
        .map(|(i, b)| {
            json!({
                "on": format!("on-{i}"), "frequency": format!("frequency-{i}"),
                "gain": remote::adjustable(b.kind).then(|| format!("band-{i}")),
                "filter": format!("filter-{i}"), "width": format!("width-{i}")
            })
        })
        .collect();
    value["bands"] = bands.into();
    value["minHz"] = MIN_HZ.into();
    value["maxHz"] = MAX_HZ.into();
    value["minDb"] = (-LIMIT_DB).into();
    value["maxDb"] = LIMIT_DB.into();
    value
}

fn equalizer(s: &Snapshot, i: usize) -> Item {
    let eq = &s.eq[i];
    let name = [
        t!("steel.eq.game"),
        t!("steel.eq.chat"),
        t!("steel.panel.mic"),
    ][i];
    let mut item = Item::new(
        EQ[i],
        "audio",
        format!("{} · {name}", t!("steel.panel.equalizer")),
        &eq.name,
    );
    item.field(
        "enabled",
        t!("steel.game.enabled"),
        "toggle",
        eq.on,
        false,
        true,
    );
    if !s.presets.is_empty() {
        let current = std::iter::once(("current".to_owned(), eq.name.clone()));
        item.select(
            "preset",
            t!("steel.eq.presets"),
            "current",
            current.chain(s.presets.iter().enumerate().map(|(i, name)| {
                (
                    i.to_string(),
                    if i < s.builtins {
                        name.clone()
                    } else {
                        t!("steel.eq.custom", name)
                    },
                )
            })),
            false,
        );
    }
    item.field(
        "eq",
        t!("steel.panel.equalizer"),
        "eq",
        graph_field(eq),
        true,
        false,
    );
    item.field("name", t!("steel.eq.name"), "text", &eq.name, true, true);
    let known = s.presets.iter().skip(s.builtins).any(|p| p == &eq.name);
    item.action(
        "save-preset",
        if known {
            t!("steel.eq.save")
        } else {
            t!("steel.eq.add")
        },
        true,
        true,
    );
    if known {
        item.action("delete-preset", t!("steel.eq.remove"), true, true);
    }
    item.action("reset", t!("steel.eq.reset"), true, true);
    db(&mut item, "gain", t!("steel.eq.volume"), eq.gain, -24, 24);
    for (n, band) in eq.bands.iter().enumerate() {
        let band_name = t!("steel.eq.band", n + 1);
        item.field(
            &format!("on-{n}"),
            &band_name,
            "toggle",
            band.on,
            true,
            true,
        );
        let kinds = filters();
        let kind = kinds.iter().position(|(k, _)| *k == band.kind).unwrap();
        item.select(
            &format!("filter-{n}"),
            &band_name,
            kind,
            kinds
                .into_iter()
                .enumerate()
                .map(|(index, (_, label))| (index, label)),
            true,
        );
        item.range(
            &format!("frequency-{n}"),
            &format!("{} · {}", band_name, t!("steel.eq.frequency")),
            band.freq.round() as u32,
            [MIN_HZ, MAX_HZ, 1],
            "Hz",
            true,
        );
        item.range(
            &format!("width-{n}"),
            &format!("{} · {}", band_name, t!("steel.eq.width")),
            (band.q * 100.).round() as u32,
            [20, 1000, 1],
            "Q",
            true,
        );
        item.fields.last_mut().unwrap()["divisor"] = 100.into();
        if remote::adjustable(band.kind) {
            db(
                &mut item,
                &format!("band-{n}"),
                &format!("{:.0} Hz", band.freq),
                band.gain,
                -LIMIT_DB,
                LIMIT_DB,
            );
        }
    }
    item
}

fn apps(s: &Snapshot) -> Item {
    let mut item = Item::new(APPS, "audio", t!("steel.mix.apps"), "AudioNGine");
    for (i, (name, lane)) in s.apps.iter().enumerate() {
        let current = match lane {
            Route::Game => "game",
            Route::Chat => "chat",
            Route::Direct => "direct",
        };
        item.select(
            &format!("app-{i}"),
            name,
            current,
            [
                ("game", t!("steel.eq.game")),
                ("chat", t!("steel.eq.chat")),
                ("direct", t!("steel.mix.direct")),
            ],
            true,
        );
        if !matches!(lane, Route::Direct) {
            item.range(
                &format!("program-{i}"),
                &format!("{} · {name}", t!("mobile.volume")),
                s.app_volumes[i].into(),
                [0, 100, 1],
                "%",
                true,
            );
        }
    }
    item
}

fn cards(s: &Snapshot, write: bool) -> Vec<Item> {
    let mut cards = vec![mixer(s), mic(s)];
    let endpoints = routing(s);
    if !endpoints.fields.is_empty() {
        cards.push(endpoints);
    }
    cards.extend((0..EQ.len()).map(|i| equalizer(s, i)));
    if !s.apps.is_empty() {
        cards.push(apps(s));
    }
    for item in &mut cards {
        let routes = item.id == APPS;
        item.version = if routes {
            s.apps_version.clone()
        } else {
            s.version.clone()
        };
        if write {
            item.action(
                "apply",
                t!("mobile.apply"),
                routes || item.id == ROUTING,
                item.id == ROUTING || item.id == MIC,
            );
        } else {
            item.read_only();
        }
    }
    cards
}

pub(super) fn items(access: &Access, out: &mut Vec<Item>) {
    if let Some(s) = remote::read(access.reports) {
        out.extend(cards(&s, access.control));
    }
}

fn edits(s: &Snapshot, a: &Action) -> Result<Vec<Edit>> {
    let item = if let Some(i) = EQ.iter().position(|k| *k == a.target) {
        let mut item = equalizer(s, i);
        item.version = s.version.clone();
        item.action("apply", t!("mobile.apply"), false, false);
        item
    } else {
        cards(s, true)
            .into_iter()
            .find(|i| i.id == a.target)
            .ok_or(Failure::Unavailable)?
    };
    item.check(a)?;
    let eq = || {
        EQ.iter()
            .position(|k| *k == a.target)
            .ok_or(Failure::Invalid)
    };
    if matches!(a.action.as_str(), "delete-preset" | "reset") {
        if !a.changes.is_empty() {
            return Err(Failure::Invalid);
        }
        return Ok(vec![if a.action == "reset" {
            Edit::Reset(eq()?)
        } else {
            Edit::DeletePreset(eq()?)
        }]);
    }
    let mut changes = Vec::new();
    for (key, value) in &a.changes {
        let id = || {
            EQ.iter()
                .position(|k| *k == a.target)
                .ok_or(Failure::Invalid)
        };
        let index = || {
            key.split_once('-')
                .and_then(|(_, n)| n.parse().ok())
                .ok_or(Failure::Invalid)
        };
        let boolean = || value.as_bool().ok_or(Failure::Invalid);
        let percent = || {
            value
                .as_u64()
                .and_then(|n| u8::try_from(n).ok())
                .ok_or(Failure::Invalid)
        };
        let db = || {
            value
                .as_i64()
                .and_then(|n| i8::try_from(n).ok())
                .ok_or(Failure::Invalid)
        };
        let text = || value.as_str().ok_or(Failure::Invalid);
        let selected = || -> Result<Option<usize>> {
            match text()? {
                "none" => Ok(None),
                id => id.parse::<usize>().map(Some).map_err(|_| Failure::Invalid),
            }
        };
        let change = match key.as_str() {
            "input" => Edit::Input(selected()?),
            "mic-default" => Edit::MicDefault(boolean()?),
            "mic-muted" => Edit::MicMuted(boolean()?),
            "take-defaults" => Edit::Defaults(boolean()?),
            key if key.starts_with("cable-") => {
                let role = [Use::Game, Use::Chat, Use::Mic]
                    .get(index()?)
                    .copied()
                    .ok_or(Failure::Invalid)?;
                Edit::Cable(role, selected()?)
            }
            "output" if text()? == "follow" => Edit::FollowDefault,
            "output" => Edit::Output(text()?.parse().map_err(|_| Failure::Invalid)?),
            "source" => Edit::Source(match text()? {
                "dial" => ChatMixSource::Dial,
                "slider" => ChatMixSource::Slider,
                _ => return Err(Failure::Invalid),
            }),
            "muted-0" | "muted-1" => Edit::Mute(index()?, boolean()?),
            "volume-0" | "volume-1" => Edit::Volume(index()?, percent()?),
            "clean" => Edit::Clean(boolean()?),
            "floor" => Edit::Floor(percent()?),
            "duck" => Edit::Duck(boolean()?),
            "duck-level" => Edit::DuckLevel(percent()?),
            "denoiser" => Edit::Denoiser(match text()? {
                "off" => Denoiser::Off,
                "deep" => Denoiser::DeepFilter,
                "nvidia" if s.nvidia => Denoiser::Nvidia,
                _ => return Err(Failure::Invalid),
            }),
            "strength" => Edit::Strength(percent()?),
            "high-pass" => Edit::HighPass(boolean()?),
            "gate" => Edit::Gate(boolean()?),
            "threshold" => Edit::Threshold(db()?),
            "stabilize" => Edit::Stabilize(boolean()?),
            "amount" => Edit::Amount(percent()?),
            "preset" if text()? == "current" => continue,
            "preset" => {
                // Apply the preset first, then any explicitly changed sliders.
                changes.insert(
                    0,
                    Edit::Preset(id()?, text()?.parse().map_err(|_| Failure::Invalid)?),
                );
                continue;
            }
            "enabled" => Edit::Enable(id()?, boolean()?),
            "name" => Edit::Name(id()?, text()?.trim().to_owned()),
            "monitor" => Edit::Monitor(percent()?),
            key if key.starts_with("on-") => Edit::BandEnabled(id()?, index()?, boolean()?),
            key if key.starts_with("filter-") => {
                let k = text()?
                    .parse::<usize>()
                    .ok()
                    .and_then(|i| filters().get(i).map(|p| p.0))
                    .ok_or(Failure::Invalid)?;
                Edit::Shape(id()?, index()?, k)
            }
            key if key.starts_with("frequency-") => Edit::Frequency(
                id()?,
                index()?,
                value.as_u64().ok_or(Failure::Invalid)? as u16,
            ),
            key if key.starts_with("width-") => Edit::Width(
                id()?,
                index()?,
                value.as_u64().ok_or(Failure::Invalid)? as u16,
            ),
            key if key.starts_with("program-") => Edit::AppVolume(index()?, percent()?),
            "gain" => Edit::Gain(id()?, db()?),
            key if key.starts_with("band-") => Edit::Band(id()?, index()?, db()?),
            key if key.starts_with("app-") => Edit::Assign(
                index()?,
                match text()? {
                    "game" => Route::Game,
                    "chat" => Route::Chat,
                    "direct" => Route::Direct,
                    _ => return Err(Failure::Invalid),
                },
            ),
            _ => return Err(Failure::Invalid),
        };
        changes.push(change);
    }
    if a.action == "save-preset" {
        changes.push(Edit::SavePreset(eq()?));
    }
    if changes.is_empty() {
        return Err(Failure::Invalid);
    }
    Ok(changes)
}

pub(in crate::mobile) fn render(req: &Request, a: &Action) -> Outcome {
    if !req.access.control || !req.access.devices.is_empty() || a.action != "eq" {
        return Err(Failure::Denied);
    }
    let i = EQ
        .iter()
        .position(|k| *k == a.target)
        .ok_or(Failure::Denied)?;
    let state = remote::read(false).ok_or(Failure::Unavailable)?;
    if state.version != a.version {
        return Err(Failure::Conflict);
    }
    if a.changes.is_empty() {
        return Ok(Response::Json(graph(&state.eq[i])));
    }
    let mut draft = a.clone();
    draft.action = "apply".into();
    let changes = edits(&state, &draft)?;
    access(req)?;
    match remote::preview_eq(i, a.version.clone(), changes) {
        Ok(Reply::PreviewEq(eq)) => Ok(Response::Json(graph(&eq))),
        Ok(Reply::Conflict) => Err(Failure::Conflict),
        Ok(Reply::Invalid) => Err(Failure::Invalid),
        _ => Err(Failure::Unavailable),
    }
}

pub(super) fn act(req: &Request, a: &Action) -> Outcome {
    let routes = a.target == APPS;
    if routes && !req.access.reports {
        return Err(Failure::Denied);
    }
    let state = remote::read(routes).ok_or(Failure::Unavailable)?;
    let changes = edits(&state, a)?;
    access(req)?;
    match remote::apply(routes, a.version.clone(), changes) {
        Ok(Reply::Applied) => applied(),
        Ok(Reply::Conflict) => Err(Failure::Conflict),
        Ok(Reply::Invalid) => Err(Failure::Invalid),
        _ => Err(Failure::Unknown),
    }
}

#[cfg(test)]
fn fixture_mix(channels: &ngine_core::audio_tools::Channels) -> State {
    let (source, balance) = match channels.mix_source {
        ChatMixSource::Slider => (Source::Slider, channels.balance.clamp(-100, 100)),
        ChatMixSource::Dial => (Source::Dial, 0),
    };
    State {
        audio_enabled: true,
        source,
        balance,
        game: (100 - balance.max(0)) as u8,
        chat: (100 + balance.min(0)) as u8,
    }
}

#[cfg(test)]
fn fixture_mixer<T>(
    channels: &mut ngine_core::audio_tools::Channels,
    run: impl FnOnce(&mut remote::Editor<'_>) -> T,
) -> T {
    run(&mut remote::Editor {
        channels,
        mic: &mut ngine_core::audio_tools::Mic::default(),
        presets: &[eq::Equalizer::default()],
        custom: &mut vec![],
        programs: &[],
        outputs: &[],
        inputs: &[],
        cables: &[],
    })
}

#[cfg(test)]
pub(in crate::mobile) fn fixture_cards(
    channels: &mut ngine_core::audio_tools::Channels,
) -> Vec<Item> {
    let mut out = vec![mix_card(fixture_mix(channels), true)];
    let state = fixture_mixer(channels, |e| e.snapshot(false));
    for mut item in cards(&state, true) {
        if item.id == MIX || EQ[..2].contains(&item.id.as_str()) {
            item.actions.retain(|a| a["id"] == "apply");
            out.push(item);
        }
    }
    out
}

#[cfg(test)]
pub(in crate::mobile) fn fixture_edit(
    channels: &mut ngine_core::audio_tools::Channels,
    a: &Action,
) -> Outcome {
    if a.target == CHATMIX {
        channels.balance = balance_target(fixture_mix(channels), a)?;
        return applied();
    }
    let channel = EQ[..2].iter().position(|k| *k == a.target);
    if channel.is_none() && a.target != MIX {
        return Err(Failure::Denied);
    }
    fixture_mixer(channels, |e| {
        let state = e.snapshot(false);
        if state.version != a.version {
            return Err(Failure::Conflict);
        }
        let preview = match a.action.as_str() {
            "eq" => {
                let i = channel.ok_or(Failure::Denied)?;
                if a.changes.is_empty() {
                    return Ok(Response::Json(graph(&state.eq[i])));
                }
                Some(i)
            }
            "apply" => None,
            _ => return Err(Failure::Denied),
        };
        let mut draft = a.clone();
        draft.action = "apply".into();
        let updates = edits(&state, &draft)?;
        match e.edit_mixer(a.version.clone(), updates, preview) {
            Reply::Applied => applied(),
            Reply::PreviewEq(eq) => Ok(Response::Json(graph(&eq))),
            Reply::Conflict => Err(Failure::Conflict),
            Reply::Invalid => Err(Failure::Invalid),
            _ => Err(Failure::Unavailable),
        }
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use ngine_core::{
        audio_tools::{Channels, Mic},
        equalizer::Equalizer,
    };

    fn snapshot(apps: bool) -> Snapshot {
        let mut channels = Channels::default();
        let mut mic = Mic::default();
        remote::Editor {
            channels: &mut channels,
            mic: &mut mic,
            presets: &[Equalizer::default()],
            custom: &mut vec![],
            programs: &["player.exe".to_owned()],
            outputs: &[],
            inputs: &[],
            cables: &[],
        }
        .snapshot(apps)
    }

    fn action(s: &Snapshot, target: &str, changes: Value) -> Action {
        Action {
            id: String::new(),
            version: if target == APPS {
                s.apps_version.clone()
            } else {
                s.version.clone()
            },
            target: target.to_owned(),
            action: "apply".to_owned(),
            changes: changes.as_object().unwrap().clone(),
        }
    }

    #[test]
    fn fixture_reuses_engine_for_preview_and_commit_without_opening_a_pipe() {
        let mut c = Channels {
            mix_source: ChatMixSource::Slider,
            ..Default::default()
        };
        let cards = fixture_cards(&mut c);
        assert!(cards.iter().any(|i| i.id == MIX));
        let item = cards.iter().find(|i| i.id == EQ[0]).unwrap();
        let mut a = Action {
            id: String::new(),
            version: item.version.clone(),
            target: item.id.clone(),
            action: "eq".into(),
            changes: json!({"band-0":-7}).as_object().unwrap().clone(),
        };
        let before = c.clone();
        let Response::Json(draft) = fixture_edit(&mut c, &a).unwrap() else {
            panic!()
        };
        assert_eq!(draft["handles"][0]["gain"], -7.);
        assert_eq!(c, before);
        a.action = "apply".into();
        fixture_edit(&mut c, &a).unwrap();
        assert_eq!(c.game.eq.bands[0].gain, -7.);
        assert!(matches!(fixture_edit(&mut c, &a), Err(Failure::Conflict)));
        let item = cards.iter().find(|i| i.id == CHATMIX).unwrap();
        a.target = item.id.clone();
        a.version = item.version.clone();
        a.changes = json!({"balance":-30}).as_object().unwrap().clone();
        fixture_edit(&mut c, &a).unwrap();
        assert_eq!(fixture_mix(&c).chat, 70);
    }

    #[test]
    fn only_listed_programs_and_fields_are_editable() {
        let s = snapshot(true);
        let valid = action(&s, APPS, json!({"app-0":"chat"}));
        assert!(matches!(
            edits(&s, &valid).unwrap()[..],
            [Edit::Assign(0, Route::Chat)]
        ));
        assert!(matches!(
            edits(&snapshot(false), &valid),
            Err(Failure::Unavailable)
        ));
        assert!(matches!(
            edits(&s, &action(&s, APPS, json!({"app-0":"calc.exe"}))),
            Err(Failure::Invalid)
        ));
        assert!(matches!(
            edits(&s, &action(&s, MIC, json!({"nvidia_path":"input"}))),
            Err(Failure::Denied)
        ));
        assert!(
            cards(&s, false)
                .iter()
                .all(|i| i.actions.is_empty() && i.fields.iter().all(|f| f["writable"] == false))
        );
    }

    #[test]
    fn eq_graph_uses_desktop_response_and_edits_only_declared_parameters() {
        let mut s = snapshot(false);
        s.eq[0].bands[0].freq = 20.;
        s.eq[0].bands[0].gain = -9.;
        s.eq[0].bands[1].kind = BandKind::HighPass;
        s.eq[0].bands[1].on = false;
        let item = equalizer(&s, 0);
        let field = item.fields.iter().find(|f| f["kind"] == "eq").unwrap();
        assert_eq!(field["writable"], false);
        let g = &field["value"];
        assert_eq!(g["bands"][0]["frequency"], "frequency-0");
        assert_eq!(g["bands"][0]["gain"], "band-0");
        assert!(g["bands"][1]["gain"].is_null());
        assert!(g["handles"][1]["gain"].is_null());
        assert_eq!(g["handles"][1]["on"], false);
        let curve = g["curve"].as_array().unwrap();
        assert_eq!(curve.len(), 257);
        assert!((curve[0].as_f64().unwrap() + 9.).abs() < 0.001);
        assert_eq!(
            curve.last().unwrap(),
            &json!(eq::response(&s.eq[0], [20_000.].into_iter())[0])
        );
        for invalid in [json!({"eq": []}), json!({"band-1":4})] {
            assert!(matches!(
                edits(&s, &action(&s, EQ[0], invalid)),
                Err(Failure::Denied)
            ));
        }
        let edit = action(&s, EQ[0], json!({"band-0":-7,"frequency-0":666}));
        let changes = edits(&s, &edit).unwrap();
        assert!(changes.iter().any(|e| matches!(e, Edit::Band(0, 0, -7))));
        assert!(
            changes
                .iter()
                .any(|e| matches!(e, Edit::Frequency(0, 0, 666)))
        );
    }

    #[test]
    fn eq_selection_is_indexed_and_signed_values_are_kept() {
        let s = snapshot(false);
        let valid = action(&s, EQ[2], json!({"preset":"0","band-0":-17,"gain":-2}));
        let changes = edits(&s, &valid).unwrap();
        assert!(matches!(changes[0], Edit::Preset(2, 0)));
        assert!(changes.iter().any(|e| matches!(e, Edit::Band(2, 0, -17))));
        assert!(changes.iter().any(|e| matches!(e, Edit::Gain(2, -2))));
        assert!(matches!(
            edits(&s, &action(&s, EQ[0], json!({"preset":"50"}))),
            Err(Failure::Invalid)
        ));
        assert!(matches!(
            edits(&s, &action(&s, MIC, json!({"threshold":-53}))).unwrap()[..],
            [Edit::Threshold(-53)]
        ));
    }
}
