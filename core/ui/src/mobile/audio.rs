//! Expose the same audio endpoints as the PC mixer. Endpoint IDs, container
//! GUIDs and raw audio stay on the PC. Never resolve a write by display name.
use super::*;
use ngine_core::{
    audio::endpoints::{self, Change, Level},
    chatmix::{self, Request as Mix, Source, State},
};

mod editor;
pub(super) use editor::render;
#[cfg(test)]
pub(super) use editor::{fixture_cards, fixture_edit};

const CHATMIX: &str = "audio-chatmix";

fn mix_state() -> Option<State> {
    let reply = chatmix::call(Mix::Get {});
    reply
        .state
        .filter(|s| reply.ok && (-100..=100).contains(&s.balance) && s.game <= 100 && s.chat <= 100)
}

fn mix_card(state: State, write: bool) -> Item {
    let source = if !state.audio_enabled {
        t!("steel.audio.off")
    } else if state.source == Source::Dial {
        t!("steel.mix.hardware")
    } else {
        t!("steel.mix.software")
    };
    let mut item = Item::new(CHATMIX, "audio", "ChatMix", source);
    item.version = version(&state);
    let editable = write && state.audio_enabled && state.source == Source::Slider;
    let slider = item.field(
        "balance",
        t!("steel.mix.balance"),
        "slider",
        state.balance,
        false,
        editable,
    );
    slider["min"] = (-100).into();
    slider["max"] = 100.into();
    slider["step"] = 1.into();
    slider["unit"] = "%".into();
    if state.audio_enabled {
        item.read("game", t!("steel.eq.game"), state.game)["unit"] = "%".into();
        item.read("chat", t!("steel.eq.chat"), state.chat)["unit"] = "%".into();
    }
    if editable {
        item.action("apply", t!("mobile.apply"), false, false);
        item.action("center", t!("steel.mix.reset_balance"), false, false);
    }
    item
}

fn balance_target(state: State, a: &Action) -> Result<i16> {
    mix_card(state, true).check(a)?;
    match a.action.as_str() {
        "center" if a.changes.is_empty() => Ok(0),
        "apply" => a
            .changes
            .get("balance")
            .and_then(Value::as_i64)
            .and_then(|n| i16::try_from(n).ok())
            .ok_or(Failure::Invalid),
        _ => Err(Failure::Invalid),
    }
}

fn set_balance(req: &Request, a: &Action) -> Outcome {
    let state = mix_state().ok_or(Failure::Unavailable)?;
    let balance = balance_target(state, a)?;
    access(req)?;
    let reply = chatmix::call(Mix::Guarded {
        expected: state.balance,
        balance,
    });
    match reply.state {
        Some(s)
            if reply.ok
                && s.audio_enabled
                && s.source == Source::Slider
                && s.balance == balance =>
        {
            applied()
        }
        Some(s) if s != state => Err(Failure::Conflict),
        _ => Err(Failure::Unknown),
    }
}

fn endpoint_id(level: &Level) -> String {
    let e = &level.endpoint;
    format!(
        "audio-{}",
        version(&(e.input, e.endpoint_id(), format!("{:?}", e.container)))
    )
}

fn percent(level: &Level) -> u32 {
    (level.volume.clamp(0., 1.) * 100.).round() as u32
}

fn card(level: &Level, write: bool) -> Item {
    let input = level.endpoint.input;
    let mut roles = vec![if input {
        t!("ports.input")
    } else {
        t!("ports.output")
    }];
    if level.default {
        roles.push(t!("ports.main_on"));
    }
    if level.chat {
        roles.push(t!("ports.chat_on"));
    }
    let mut item = Item::new(endpoint_id(level), "audio", &level.name, roles.join(" · "));
    item.version = version(&(
        &item.id,
        level.volume.to_bits(),
        level.muted,
        level.default,
        level.chat,
    ));
    item.range(
        "volume",
        t!("mobile.volume"),
        percent(level),
        [0, 100, 1],
        "%",
        false,
    );
    let mute = if input {
        t!("mobile.mute")
    } else {
        t!("ports.mute")
    };
    let unmute = if input {
        t!("steel.mic.unmute")
    } else {
        t!("ports.unmute")
    };
    item.field("muted", mute, "toggle", level.muted, false, true);
    item.action("apply", t!("mobile.apply"), false, false);
    item.action(
        "mute",
        if level.muted { unmute } else { mute },
        false,
        false,
    );
    if !level.default {
        item.action("default", t!("ports.main"), true, true);
    }
    if !level.chat {
        item.action("communications", t!("ports.chat"), true, true);
    }
    if !write {
        item.read_only();
    }
    item
}

pub(super) fn items(access: &Access, out: &mut Vec<Item>) {
    if !access.devices.is_empty() {
        return;
    }
    if let Some(state) = mix_state() {
        out.push(mix_card(state, access.control));
        if state.audio_enabled {
            editor::items(access, out);
        }
    }
    if let Ok(mut levels) = endpoints::query(None, None) {
        levels.sort_by_key(|l| (!l.default, l.endpoint.input, !l.chat));
        for level in &levels {
            let mut item = card(level, access.control);
            if levels
                .iter()
                .any(|other| other.name == level.name && other.endpoint != level.endpoint)
            {
                item.title
                    .push_str(&format!(" · {}", &item.id[item.id.len() - 4..]));
            }
            out.push(item);
        }
    }
}

fn edits(a: &Action, muted: bool) -> Result<Vec<Change>> {
    if a.changes.is_empty() {
        return match a.action.as_str() {
            "mute" => Ok(vec![Change::Mute(!muted)]),
            "default" => Ok(vec![Change::Default]),
            "communications" => Ok(vec![Change::Communications]),
            _ => Err(Failure::Invalid),
        };
    }
    if a.action != "apply" {
        return Err(Failure::Invalid);
    }
    // Validate with Item::check first. Mute before raising the volume and
    // unmute only after the requested volume has been verified.
    let mute = a.changes.get("muted").and_then(Value::as_bool);
    let mut edits = Vec::new();
    if mute == Some(true) {
        edits.push(Change::Mute(true));
    }
    if let Some(volume) = a.changes.get("volume").and_then(Value::as_u64) {
        edits.push(Change::Volume(
            u8::try_from(volume).map_err(|_| Failure::Invalid)?,
        ));
    }
    if mute == Some(false) {
        edits.push(Change::Mute(false));
    }
    if edits.len() != a.changes.len() {
        return Err(Failure::Invalid);
    }
    Ok(edits)
}

pub(super) fn act(req: &Request, a: &Action) -> Outcome {
    if !req.access.control || !req.access.devices.is_empty() {
        return Err(Failure::Denied);
    }
    access(req)?;
    if a.target == CHATMIX {
        return set_balance(req, a);
    }
    if a.target.starts_with("audio-editor-") {
        return editor::act(req, a);
    }
    let mut matches = endpoints::query(None, None)
        .map_err(|_| Failure::Unavailable)?
        .into_iter()
        .filter(|l| endpoint_id(l) == a.target);
    let mut level = matches.next().ok_or(Failure::Unavailable)?;
    if matches.next().is_some() {
        return Err(Failure::Conflict);
    }
    card(&level, true).check(a)?;
    let mut verified = vec![];
    for change in edits(a, level.muted)? {
        let field = match change {
            Change::Mute(_) => "muted",
            Change::Volume(_) => "volume",
            Change::Default => "default",
            Change::Communications => "communications",
            _ => return Err(Failure::Invalid),
        };
        let update = endpoints::apply_if(&level, change, || req.active())
            .map_err(|e| match e.kind() {
                std::io::ErrorKind::AlreadyExists => Failure::Conflict,
                std::io::ErrorKind::PermissionDenied => Failure::Denied,
                std::io::ErrorKind::NotFound => Failure::Unavailable,
                _ => Failure::Unknown,
            })
            .and_then(|levels| {
                levels
                    .into_iter()
                    .find(|l| l.endpoint == level.endpoint)
                    .ok_or(Failure::Unknown)
            });
        let updated = match update {
            Ok(level) => level,
            Err(error) if verified.is_empty() => return Err(error),
            Err(_) => return partial(&verified, field, "unconfirmed"),
        };
        let confirmed = match change {
            Change::Mute(mute) => updated.muted == mute,
            Change::Volume(v) => percent(&updated).abs_diff(u32::from(v)) <= 1,
            Change::Default => updated.default,
            Change::Communications => updated.chat,
            _ => false,
        };
        if !confirmed {
            return if verified.is_empty() {
                Err(Failure::Unknown)
            } else {
                partial(&verified, field, "mismatch")
            };
        }
        verified.push(field);
        level = updated;
    }
    applied()
}

fn partial(verified: &[&str], failed: &str, reason: &str) -> Outcome {
    let mut fields = json!({});
    for key in verified {
        fields[*key] = "verified".into()
    }
    fields[failed] = reason.into();
    Ok(Response::Json(
        json!({"status":"partial","message":t!("mobile_devices.partial"),"fields":fields}),
    ))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn action(item: &Item, changes: Value) -> Action {
        Action {
            id: String::new(),
            version: item.version.clone(),
            target: item.id.clone(),
            action: "apply".into(),
            changes: changes.as_object().unwrap().clone(),
        }
    }

    #[test]
    fn software_balance_accepts_both_directions_but_not_hardware_or_stale_edits() {
        let state = State {
            audio_enabled: true,
            source: Source::Slider,
            balance: 0,
            game: 100,
            chat: 100,
        };
        let item = mix_card(state, true);
        for value in [-100, -1, 0, 1, 100] {
            item.check(&action(&item, json!({"balance":value})))
                .unwrap();
        }
        for value in [-101, 101] {
            assert_eq!(
                item.check(&action(&item, json!({"balance":value}))),
                Err(Failure::Invalid)
            );
        }
        let a = action(&item, json!({"balance":-50}));
        assert_eq!(
            mix_card(
                State {
                    balance: 1,
                    ..state
                },
                true
            )
            .check(&a),
            Err(Failure::Conflict)
        );
        for locked in [
            mix_card(state, false),
            mix_card(
                State {
                    audio_enabled: false,
                    ..state
                },
                true,
            ),
            mix_card(
                State {
                    source: Source::Dial,
                    ..state
                },
                true,
            ),
        ] {
            assert_eq!(locked.check(&a), Err(Failure::Denied));
            assert!(locked.fields.iter().all(|f| f["writable"] == false));
        }
    }

    #[test]
    fn mute_precedes_volume_and_unmute_follows_volume() {
        let item = Item::new("audio-test", "audio", "", "");
        let mut a = action(&item, json!({"muted":true,"volume":80}));
        assert!(matches!(
            edits(&a, false).unwrap()[..],
            [Change::Mute(true), Change::Volume(80)]
        ));
        a.changes.insert("muted".into(), false.into());
        assert!(matches!(
            edits(&a, true).unwrap()[..],
            [Change::Volume(80), Change::Mute(false)]
        ));
        a.action = "mute".into();
        assert!(edits(&a, true).is_err());
        a.changes.clear();
        assert!(matches!(
            edits(&a, true).unwrap()[..],
            [Change::Mute(false)]
        ));
    }

    #[test]
    fn restricted_grant_hides_global_audio() {
        let mut out = vec![];
        items(
            &Access {
                devices: vec!["device".into()],
                control: true,
                ..Access::default()
            },
            &mut out,
        );
        assert!(out.is_empty());
    }
}
