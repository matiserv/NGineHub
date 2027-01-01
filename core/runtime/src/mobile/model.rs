//! Mobile capability documents. The client sends a patch, never a serialized
//! driver configuration. Rebuild and validate the item immediately before use.
use super::Action;
use crate::device::{Input, Origin, Settings, Storage, Value as DeviceValue};
use serde::Serialize;
use serde_json::{Value, json};
use sha2::{Digest, Sha256};

pub fn token(s: &str) -> String {
    use std::fmt::Write;
    let mut out = String::with_capacity(32);
    for b in &Sha256::digest(s.as_bytes())[..16] {
        write!(&mut out, "{b:02x}").unwrap();
    }
    out
}

pub fn color(rgb: crate::config::Rgb) -> String {
    format!("#{:02X}{:02X}{:02X}", rgb.0, rgb.1, rgb.2)
}
pub fn parse_color(value: &Value) -> Option<crate::config::Rgb> {
    let c = value.as_str()?.strip_prefix('#')?;
    if c.len() != 6 || !c.is_ascii() {
        return None;
    }
    Some(crate::config::Rgb(
        u8::from_str_radix(&c[..2], 16).ok()?,
        u8::from_str_radix(&c[2..4], 16).ok()?,
        u8::from_str_radix(&c[4..], 16).ok()?,
    ))
}

#[derive(Clone, Debug, Serialize)]
pub struct Item {
    pub id: String,
    pub group: &'static str,
    pub title: String,
    pub subtitle: String,
    pub version: String,
    pub fields: Vec<Value>,
    pub actions: Vec<Value>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub media: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub icon: Option<&'static str>,
}
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Failure {
    Conflict,
    Denied,
    Invalid,
    Unavailable,
    Unknown,
}
pub type Result<T = ()> = std::result::Result<T, Failure>;
impl Item {
    pub fn new(
        id: impl Into<String>,
        group: &'static str,
        title: impl Into<String>,
        subtitle: impl Into<String>,
    ) -> Self {
        Self {
            id: id.into(),
            group,
            title: title.into(),
            subtitle: subtitle.into(),
            version: String::new(),
            fields: vec![],
            actions: vec![],
            media: None,
            icon: None,
        }
    }
    pub fn stamp(&mut self, raw: &str) {
        self.version = token(raw);
    }
    pub fn field(
        &mut self,
        key: &str,
        label: &str,
        kind: &str,
        value: impl Serialize,
        advanced: bool,
        writable: bool,
    ) -> &mut Value {
        self.fields.push(json!({"key":key,"label":label,"kind":kind,"value":value,"advanced":advanced,"writable":writable}));
        self.fields.last_mut().unwrap()
    }
    pub fn read(&mut self, key: &str, label: &str, value: impl Serialize) -> &mut Value {
        self.field(key, label, "read", value, false, false)
    }
    pub fn range(
        &mut self,
        key: &str,
        label: &str,
        value: u32,
        limits: [u32; 3],
        unit: &str,
        advanced: bool,
    ) {
        let f = self.field(key, label, "slider", value, advanced, true);
        f["min"] = limits[0].into();
        f["max"] = limits[1].into();
        f["step"] = limits[2].into();
        f["unit"] = unit.into();
    }
    pub fn select(
        &mut self,
        key: &str,
        label: &str,
        value: impl ToString,
        options: impl IntoIterator<Item = (impl ToString, impl ToString)>,
        advanced: bool,
    ) {
        self.field(key, label, "select", value.to_string(), advanced, true)["options"] = options
            .into_iter()
            .map(|(id, name)| json!({"id":id.to_string(),"label":name.to_string()}))
            .collect();
    }
    pub fn action(&mut self, id: &str, label: &str, advanced: bool, confirm: bool) {
        self.actions
            .push(json!({"id":id,"label":label,"advanced":advanced,"confirm":confirm}));
    }
    pub fn read_only(&mut self) {
        for f in &mut self.fields {
            f["writable"] = false.into();
        }
        self.actions.clear();
    }
    pub fn check(&self, a: &Action) -> Result {
        if self.id != a.target || !self.actions.iter().any(|b| b["id"] == a.action) {
            return Err(Failure::Denied);
        }
        if self.version != a.version {
            return Err(Failure::Conflict);
        }
        for (k, v) in &a.changes {
            let f = self
                .fields
                .iter()
                .find(|f| f["key"] == *k && f["writable"] == true)
                .ok_or(Failure::Denied)?;
            let valid = match f["kind"].as_str().unwrap_or_default() {
                "slider" | "number" => v.as_i64().is_some_and(|x| {
                    let min = f["min"].as_i64().unwrap_or(0);
                    let max = f["max"].as_i64().unwrap_or(u32::MAX.into());
                    let step = f["step"].as_i64().unwrap_or(1).max(1);
                    (min..=max).contains(&x) && ((x - min) % step == 0 || x == max)
                }),
                "toggle" => v.is_boolean(),
                "color" => parse_color(v).is_some(),
                "text" => v
                    .as_str()
                    .is_some_and(|s| s.len() <= 256 && !s.chars().any(char::is_control)),
                "select" | "effects" => f["options"]
                    .as_array()
                    .is_some_and(|opts| opts.iter().any(|o| o["id"] == *v)),
                "list" | "grid" | "steps" => v.as_array().is_some_and(|l| l.len() <= 512),
                _ => false,
            };
            if !valid {
                return Err(Failure::Invalid);
            }
        }
        Ok(())
    }
}

pub fn settings_version(s: &Settings) -> String {
    let mut copy = s.clone();
    copy.charging = None;
    copy.battery_percent = None;
    copy.details.clear();
    token(&format!("{copy:?}"))
}
fn control_key(setting: crate::device::Setting) -> String {
    format!("setting-{}", token(&format!("{setting:?}")))
}

pub fn controls(card: &mut Item, s: &Settings, write: bool) {
    card.version = settings_version(s);
    if let Some(warning) = s.notice {
        card.read("notice", crate::t!("mobile_devices.tools"), warning);
        if write {
            card.field(
                "acknowledge",
                crate::t!("mobile_devices.ack"),
                "toggle",
                false,
                false,
                true,
            );
        }
    }
    if let Some(profiles) = s.profiles.filter(|p| p.count > 1) {
        card.select(
            "profile",
            crate::t!("device.profile"),
            profiles.active,
            (1..=profiles.count).map(|i| (i, i)),
            false,
        );
    }
    for (setting, input) in s.visible_controls() {
        let key = control_key(setting);
        let label = setting.label();
        let advanced = !matches!(
            setting.topic(),
            crate::device::Topic::Sensitivity | crate::device::Topic::Power
        );
        match input {
            Input::Toggle(v) => {
                card.field(&key, &label, "toggle", v, advanced, true);
            }
            Input::Colour(rgb) => {
                card.field(&key, &label, "color", color(*rgb), advanced, true);
            }
            Input::Choice { selected, options } => card.select(
                &key,
                &label,
                *selected,
                options.iter().map(|o| (o.value, o.caption())),
                advanced,
            ),
            Input::Range {
                value,
                min,
                max,
                step,
                unit,
            } => {
                use crate::device::Unit;
                let suffix = match unit {
                    Unit::Dpi => "DPI",
                    Unit::Percent => "%",
                    Unit::Degrees { .. } => "°",
                    Unit::Level => "",
                    Unit::Milliseconds => "ms",
                    Unit::SecondsOrOff => "s",
                    Unit::MinutesOrOff => "min",
                    Unit::Travel => "mm",
                    Unit::HalfDecibels { .. } => "dB",
                };
                card.range(&key, &label, *value, [*min, *max, *step], suffix, advanced);
                let field = card.fields.last_mut().unwrap();
                // Values stay in the native protocol steps, including half dB
                // and hundredths of a millimetre. Only presentation is scaled.
                match unit {
                    Unit::Degrees { zero } => field["zero"] = json!(zero),
                    Unit::HalfDecibels { zero } => {
                        field["zero"] = json!(zero);
                        field["divisor"] = json!(2);
                    }
                    Unit::Travel => field["divisor"] = json!(100),
                    Unit::SecondsOrOff | Unit::MinutesOrOff => field["off"] = json!(unit.format(0)),
                    _ => {}
                }
            }
        }
    }
    if !write
        || s.identity == crate::device::Identity::Unknown
        || (s.is_empty() && s.profiles.is_none_or(|p| p.count <= 1))
    {
        card.read_only();
        return;
    }
    if s.storage == Storage::Device {
        card.action("save", crate::t!("mobile.save"), false, true);
    } else {
        card.action("apply", crate::t!("mobile.apply"), false, true);
    }
}

fn requested(input: &Input, v: &Value) -> Result<DeviceValue> {
    Ok(match input {
        Input::Toggle(_) => DeviceValue::Toggle(v.as_bool().ok_or(Failure::Invalid)?),
        Input::Colour(_) => DeviceValue::Colour(parse_color(v).ok_or(Failure::Invalid)?),
        Input::Choice { .. } => DeviceValue::Number(
            v.as_str()
                .and_then(|n| n.parse().ok())
                .ok_or(Failure::Invalid)?,
        ),
        Input::Range { .. } => DeviceValue::Number(
            v.as_u64()
                .and_then(|n| n.try_into().ok())
                .ok_or(Failure::Invalid)?,
        ),
    })
}

/// Per-field evidence from a physical read. Guessed, temporarily overridden
/// and non-persistent values must not turn a failed write into a success.
pub fn write_report(before: &Settings, after: &Settings, a: &Action) -> Value {
    let changes = before.visible_controls().filter_map(|(setting, input)| {
        let value = a.changes.get(&control_key(setting))?;
        let wanted = requested(input, value).ok()?;
        (wanted != input.value()).then_some((setting, wanted))
    });
    report(before, after, a.changes.get("profile"), changes)
}

/// A history point can also change controls revealed by reshaping a draft.
pub fn restore_report(before: &Settings, after: &Settings, draft: &Settings) -> Value {
    let changes = draft
        .changed_from(before)
        .into_iter()
        .filter_map(|k| Some((k, draft.value(k)?)));
    report(before, after, None, changes)
}

fn report(
    before: &Settings,
    after: &Settings,
    profile: Option<&Value>,
    changes: impl Iterator<Item = (crate::device::Setting, DeviceValue)>,
) -> Value {
    let reliable = after.origin == Origin::Device
        && before.identity == after.identity
        && after.identity != crate::device::Identity::Unknown
        && before.storage == after.storage
        && !after.unsaved;
    let mut fields = serde_json::Map::new();
    if let Some(selected) = profile {
        let status = match after.profiles {
            Some(p)
                if reliable
                    && selected.as_str().and_then(|v| v.parse::<u8>().ok()) == Some(p.active) =>
            {
                "verified"
            }
            Some(_) if reliable => "mismatch",
            _ => "unconfirmed",
        };
        fields.insert("profile".into(), status.into());
    }
    let same_bank = reliable && before.same_profile(after);
    for (setting, wanted) in changes {
        let key = control_key(setting);
        let status = if !same_bank
            || after.not_reported.contains(&setting)
            || after.maybe_forgotten.contains(&setting)
        {
            "unconfirmed"
        } else {
            match after.stored_value(setting) {
                Some(v) if v == wanted && after.value(setting) == Some(wanted) => "verified",
                Some(_) => "mismatch",
                None => "unconfirmed",
            }
        };
        fields.insert(key, status.into());
    }
    let verified = fields.values().filter(|v| **v == "verified").count();
    let status = if verified == 0 {
        "unconfirmed"
    } else if verified == fields.len() {
        "verified"
    } else {
        "partial"
    };
    json!({"status":status,"fields":fields})
}

pub fn apply_controls(
    connection: &dyn crate::device::Connection,
    before: &Settings,
    a: &Action,
    active: impl Fn() -> bool,
) -> Result<Settings> {
    let mut item = Item::new(&a.target, "device", "", "");
    controls(&mut item, before, true);
    item.check(a)?;
    let acknowledgement = usize::from(before.notice.is_some());
    if acknowledgement == 1 && a.changes.get("acknowledge") != Some(&Value::Bool(true)) {
        return Err(Failure::Denied);
    }
    if a.changes.len() <= acknowledgement {
        return Err(Failure::Invalid);
    }
    if let Some(v) = a.changes.get("profile") {
        // A profile changes the base for every other field. Read it first.
        if a.changes.len() != 1 + acknowledgement {
            return Err(Failure::Invalid);
        }
        let number = v
            .as_str()
            .and_then(|n| n.parse::<u8>().ok())
            .ok_or(Failure::Invalid)?;
        if !active() {
            return Err(Failure::Denied);
        }
        let actual = connection
            .select_profile_from(before, number)
            .map_err(|_| Failure::Unknown)?;
        if actual.origin != Origin::Device
            || actual.profiles.is_none_or(|p| p.active != number)
            || actual.identity != before.identity
        {
            return Err(Failure::Unknown);
        }
        return Ok(actual);
    }
    let mut next = before.clone();
    for (setting, input) in before.visible_controls() {
        let key = control_key(setting);
        let Some(v) = a.changes.get(&key) else {
            continue;
        };
        let change = requested(input, v)?;
        if !next.set(setting, change) {
            return Err(Failure::Invalid);
        }
        next = connection.reshape_from(before, setting, next);
    }
    write_settings(connection, before, &next, active)
}

/// Shared commit and read-back verification for a validated draft or a
/// compatible restore point. Callers verify access, warnings and version first.
pub fn write_settings(
    connection: &dyn crate::device::Connection,
    before: &Settings,
    next: &Settings,
    active: impl Fn() -> bool,
) -> Result<Settings> {
    if before.identity != next.identity
        || !before.same_profile(next)
        || before.storage != next.storage
        || next.changed_from(before).is_empty()
        || (next.notice.is_some() && next.notice != before.notice)
    {
        return Err(Failure::Invalid);
    }
    if !active() {
        return Err(Failure::Denied);
    }
    let after = connection
        .write(before, next)
        .map_err(|_| Failure::Unknown)?;
    let reported = after.identity == before.identity
        && after.origin == Origin::Device
        && after.same_profile(before)
        && next
            .changed_from(before)
            .iter()
            .all(|k| !after.not_reported.contains(k) && !after.maybe_forgotten.contains(k));
    let after = after.confirm(before, next).map_err(|_| Failure::Unknown)?;
    if !reported || after.unsaved {
        return Err(Failure::Unknown);
    }
    Ok(after)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::device::{Connection, Error, Identity, Setting, Unit};
    use std::sync::atomic::{AtomicUsize, Ordering};
    #[derive(Default)]
    struct Mouse {
        writes: AtomicUsize,
        remembered: bool,
    }
    fn state() -> Settings {
        Settings::new(Storage::Device, Origin::Device)
            .with(
                Setting::DpiStage(1),
                Input::range(800, 100..=16000, 50, Unit::Dpi),
            )
            .with(Setting::MotionSync, Input::Toggle(true))
    }
    impl Connection for Mouse {
        fn read(&self) -> std::result::Result<Settings, Error> {
            Ok(state())
        }
        fn write(
            &self,
            _before: &Settings,
            after: &Settings,
        ) -> std::result::Result<Settings, Error> {
            self.writes.fetch_add(1, Ordering::Relaxed);
            let mut s = after.clone();
            if self.remembered {
                s.origin = Origin::Remembered;
            }
            Ok(s)
        }
    }
    fn edit(n: u32) -> Action {
        let mut i = Item::new("one", "device", "Mouse", "");
        controls(&mut i, &state(), true);
        let field = i.fields.iter().find(|f| f["kind"] == "slider").unwrap();
        Action {
            id: "".into(),
            target: i.id,
            action: "save".into(),
            version: i.version,
            changes: [(field["key"].as_str().unwrap().to_string(), json!(n))]
                .into_iter()
                .collect(),
        }
    }
    #[test]
    fn only_patch_the_intended_field_even_if_battery_changes() {
        let mouse = Mouse::default();
        let mut before = state();
        before.battery_percent = Some(0);
        let after = apply_controls(&mouse, &before, &edit(1200), || true).unwrap();
        assert_eq!(after.changed_from(&before), [Setting::DpiStage(1)]);
        assert_eq!(mouse.writes.load(Ordering::Relaxed), 1);
    }
    #[test]
    fn reject_invalid_revoked_stale_and_ambiguous_edits_before_hid() {
        let mouse = Mouse::default();
        let patch = edit(1600);
        let mut previous = state();
        assert_eq!(
            apply_controls(&mouse, &previous, &patch, || false),
            Err(Failure::Denied)
        );
        assert_eq!(
            apply_controls(&mouse, &previous, &edit(1234), || true),
            Err(Failure::Invalid)
        );
        previous.set(Setting::MotionSync, DeviceValue::Toggle(false));
        assert_eq!(
            apply_controls(&mouse, &previous, &patch, || true),
            Err(Failure::Conflict)
        );
        previous.identity = Identity::Unknown;
        assert_eq!(
            apply_controls(&mouse, &previous, &patch, || true),
            Err(Failure::Denied)
        );
        assert_eq!(mouse.writes.load(Ordering::Relaxed), 0);
    }
    #[test]
    fn no_confirmation_for_remembered_settings() {
        let mouse = Mouse {
            remembered: true,
            ..Default::default()
        };
        assert_eq!(
            apply_controls(&mouse, &state(), &edit(1200), || true),
            Err(Failure::Unknown)
        );
        assert_eq!(mouse.writes.load(Ordering::Relaxed), 1);
    }

    #[test]
    fn partial_reports_exclude_unchanged_unread_and_other_banks() {
        let before = state();
        let mut after = state();
        let motion = control_key(Setting::MotionSync);
        let mut action = edit(1200);
        action.changes.insert(motion.clone(), false.into());
        after.set(Setting::DpiStage(1), DeviceValue::Number(1200));
        let report = write_report(&before, &after, &action);
        assert_eq!(report["status"], "partial");
        assert_eq!(report["fields"][&motion], "mismatch");
        after.not_reported.push(Setting::MotionSync);
        assert_eq!(
            write_report(&before, &after, &action)["fields"][&motion],
            "unconfirmed"
        );
        action.changes.insert(motion, true.into());
        assert_eq!(write_report(&before, &after, &action)["status"], "verified");
        after.physical_profile = Some(2);
        assert_eq!(
            write_report(&before, &after, &action)["status"],
            "unconfirmed"
        );
        after.physical_profile = None;
        after.origin = Origin::Remembered;
        assert_eq!(
            write_report(&before, &after, &action)["status"],
            "unconfirmed"
        );
    }

    #[test]
    fn advisory_devices_require_acknowledgement_of_the_current_warning() {
        let mut before = state();
        before.notice = Some("Will write every level");
        let mut patch = edit(1200);
        patch.version = settings_version(&before);
        let mouse = Mouse::default();
        assert_eq!(
            apply_controls(&mouse, &before, &patch, || true),
            Err(Failure::Denied)
        );
        patch.changes.insert("acknowledge".into(), true.into());
        assert!(apply_controls(&mouse, &before, &patch, || true).is_ok());
        before.notice = Some("A different side effect");
        assert_eq!(
            apply_controls(&mouse, &before, &patch, || true),
            Err(Failure::Conflict)
        );
        assert_eq!(mouse.writes.load(Ordering::Relaxed), 1);
    }
}
