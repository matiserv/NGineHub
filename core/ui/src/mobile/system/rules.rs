//! Alert conditions and available targets come from the desktop editor.
//! The phone receives opaque IDs, never a hardware path or executable.
use super::*;
use crate::preferences::alerts as desktop;
use ngine_core::{
    alerts::{Light, Target},
    scenes::Scene,
};

pub(super) struct Editor<'a> {
    pub(super) g: &'a Access,
    pub(super) devices: Vec<Target>,
    pub(super) scenes: &'a [Scene],
}

// Unlike immediate activation, a rule may run long after the desktop user
// has stopped screen sampling. Its capture permission stays local to the PC.
pub(super) fn uses_screen(rule: &Rule, scenes: &[Scene]) -> bool {
    matches!(rule.light, Light::Scene(id)
        if scenes.iter().any(|s| s.id == id && s.profile.screen))
}

fn kind(trigger: Trigger) -> &'static str {
    match trigger {
        Trigger::BatteryBelow(_) => "below",
        Trigger::BatteryAbove(_) => "above",
        Trigger::ChargingStarted => "charging",
        Trigger::ChargingStopped => "unplugged",
        Trigger::Connected => "connected",
        Trigger::Disconnected => "disconnected",
        Trigger::Program => "program",
    }
}

fn condition(card: &mut Item, key: &str, values: &[impl serde::Serialize], invert: bool) {
    if let Some(field) = card.fields.last_mut() {
        field["showIf"] = json!({"key":key,"values":values,"invert":invert});
    }
}

// Free-form values can contain a pasted filename on the PC. Keep those
// local even if the user has granted reports, preserving untouched values.
fn public(value: &str) -> &str {
    if value.contains(['/', '\\']) || value.chars().any(char::is_control) {
        ""
    } else {
        value
    }
}

impl<'a> Editor<'a> {
    pub(super) fn new(cx: &'a App, g: &'a Access, rule: &Rule) -> Self {
        Self {
            g,
            devices: desktop::targets(rule, cx).1,
            scenes: crate::remote::saved_looks(cx),
        }
    }
    pub(super) fn card(&self, rule: &Rule, new: bool) -> Item {
        let mut card = if new {
            Item::new("hub-alert-new", "hub", t!("alerts.add"), t!("alerts.rules"))
        } else {
            Item::new(
                format!("hub-alert-{}", rule.id),
                "hub",
                status::title(rule.trigger).to_string(),
                rule.device
                    .as_ref()
                    .filter(|_| rule.trigger != Trigger::Program)
                    .map_or(t!("alerts.any"), |d| d.name.as_str()),
            )
        };
        let percent = rule.trigger.percent().unwrap_or(20);
        let kinds = desktop::kinds(percent);
        card.select(
            "when",
            t!("alerts.when"),
            kind(rule.trigger),
            kinds
                .into_iter()
                .filter(|(k, _)| {
                    *k != Trigger::Program || self.g.reports || rule.trigger == Trigger::Program
                })
                .map(|(k, name)| (kind(k), name)),
            false,
        );
        toggle(&mut card, "enabled", t!("mobile.enabled"), rule.on, false);
        card.range(
            "percent",
            t!("alerts.percent"),
            percent.into(),
            [1, 100, 1],
            "%",
            false,
        );
        condition(&mut card, "when", &["below", "above"], false);
        card.select(
            "device",
            t!("alerts.device"),
            rule.device
                .as_ref()
                .map_or_else(|| "any".to_owned(), |d| token(&d.key)),
            std::iter::once(("any".to_owned(), t!("alerts.any"))).chain(
                self.devices
                    .iter()
                    .map(|d| (token(&d.key), d.name.as_str())),
            ),
            false,
        );
        condition(&mut card, "when", &["program"], true);
        if self.g.reports {
            for (key, label, value) in [
                ("event", t!("alerts.event"), &rule.event),
                ("program", t!("alerts.program"), &rule.program),
            ] {
                let text = if rule.trigger == Trigger::Program {
                    public(value)
                } else {
                    ""
                };
                card.field(key, label, "text", text, false, true);
                condition(&mut card, "when", &["program"], false);
            }
        }
        toggle(&mut card, "notify", t!("alerts.notify"), rule.notify, false);
        toggle(&mut card, "sound", t!("alerts.sound"), rule.sound, false);
        condition(&mut card, "notify", &[true], false);
        if self.g.reports {
            card.field(
                "text",
                t!("alerts.text"),
                "text",
                public(&rule.text),
                true,
                true,
            );
            condition(&mut card, "notify", &[true], false);
        }
        card.range(
            "repeat",
            t!("alerts.repeat"),
            rule.repeat_minutes.into(),
            [0, 1440, 1],
            "min",
            true,
        );
        condition(&mut card, "when", &["below", "above"], false);
        if uses_screen(rule, self.scenes) {
            card.read("light", t!("alerts.light"), t!("mobile_system.configure"));
            card.read_only();
            card.version = version(&(rule, &card.fields));
            return card;
        }
        if self.g.control {
            self.light(&mut card, rule);
        }
        if new {
            card.action("create", t!("mobile.create"), false, true);
        } else if (self.g.control || rule.light == Light::Keep)
            && (self.g.reports || rule.trigger != Trigger::Program)
        {
            card.action("apply", t!("mobile.apply"), false, true);
            if rule.notify {
                card.action("test", t!("alerts.test"), true, true);
            }
            card.action("remove", t!("alerts.remove"), true, true);
        } else {
            card.read_only();
        }
        card.version = version(&(rule, &card.fields, &card.actions));
        card
    }

    fn light(&self, card: &mut Item, rule: &Rule) {
        let mut options = vec![
            ("keep".to_owned(), t!("alerts.light.keep")),
            ("off".to_owned(), t!("alerts.light.off")),
        ];
        options.extend(
            self.scenes
                .iter()
                .filter(|s| !s.profile.screen)
                .map(|s| (s.id.to_string(), s.name.as_str())),
        );
        let current = match rule.light {
            Light::Keep => "keep".to_owned(),
            Light::Off => "off".to_owned(),
            Light::Scene(id) if self.scenes.iter().any(|s| s.id == id) => id.to_string(),
            Light::Scene(_) => {
                options.push(("missing".to_owned(), t!("alerts.light.missing")));
                "missing".to_owned()
            }
        };
        card.select("light", t!("alerts.light"), current, options, true);
        let mut lasts = desktop::LASTS.to_vec();
        if !lasts.contains(&rule.light_seconds) {
            lasts.push(rule.light_seconds);
        }
        card.select(
            "seconds",
            t!("alerts.light.lasts"),
            rule.light_seconds,
            lasts.into_iter().map(|s| (s, desktop::light_time(s))),
            true,
        );
        condition(card, "light", &["keep", "missing"], true);
    }

    pub(super) fn patch(&self, mut rule: Rule, a: &Action) -> Result<Rule> {
        if uses_screen(&rule, self.scenes) {
            return Err(Failure::Denied);
        }
        if let Some(v) = a.changes.get("when") {
            let was = rule.trigger;
            rule.trigger = desktop::kinds(was.percent().unwrap_or(20))
                .into_iter()
                .find(|(k, _)| v == kind(*k))
                .ok_or(Failure::Invalid)?
                .0;
            if was != Trigger::Program && rule.trigger == Trigger::Program {
                rule.program.clear();
                rule.event.clear();
            }
        }
        for (k, v) in &a.changes {
            match k.as_str() {
                "when" => (),
                "enabled" => rule.on = boolean(v)?,
                "percent" if rule.trigger.percent().is_some() => {
                    rule.trigger = rule.trigger.with_percent(integer(v)? as u8)
                }
                "device" if rule.trigger != Trigger::Program => {
                    rule.device = if v == "any" {
                        None
                    } else {
                        Some(
                            self.devices
                                .iter()
                                .find(|d| v == &token(&d.key))
                                .cloned()
                                .ok_or(Failure::Conflict)?,
                        )
                    }
                }
                "notify" => rule.notify = boolean(v)?,
                "sound" => rule.sound = boolean(v)?,
                "repeat" if rule.trigger.percent().is_some() => rule.repeat_minutes = integer(v)?,
                "event" | "program" | "text" if self.g.reports => {
                    let value = v.as_str().ok_or(Failure::Invalid)?.trim();
                    if value != public(value) {
                        return Err(Failure::Invalid);
                    }
                    match k.as_str() {
                        "event" if rule.trigger == Trigger::Program => rule.event = value.into(),
                        "program" if rule.trigger == Trigger::Program => {
                            rule.program = value.into()
                        }
                        "text" => rule.text = value.into(),
                        _ => return Err(Failure::Invalid),
                    }
                }
                "light" if self.g.control => {
                    rule.light = match v.as_str() {
                        Some("keep") => Light::Keep,
                        Some("off") => Light::Off,
                        Some("missing") if matches!(rule.light, Light::Scene(_)) => rule.light,
                        _ => Light::Scene(
                            self.scenes
                                .iter()
                                .find(|s| v == &s.id.to_string())
                                .ok_or(Failure::Conflict)?
                                .id,
                        ),
                    }
                }
                "seconds" if self.g.control => {
                    rule.light_seconds = selected(v)?.try_into().map_err(|_| Failure::Invalid)?
                }
                _ => return Err(Failure::Invalid),
            }
        }
        if uses_screen(&rule, self.scenes) {
            return Err(Failure::Denied);
        }
        if rule.trigger == Trigger::Program && rule.on && rule.event.trim().is_empty() {
            return Err(Failure::Invalid);
        }
        Ok(rule)
    }
}
