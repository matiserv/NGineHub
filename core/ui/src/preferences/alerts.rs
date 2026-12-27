//! Baterie i powiadomienia: gdzie widać poziom, co działa po zamknięciu okna
//! i reguły, które użytkownik układa sam.
use super::*;
use crate::field::text_field;
use crate::status::{self, STARTUP};
use gpui::SharedString;
use ngine_core::{
    alerts::{Light, Notice, Preferences, Rule, Target, TrayStyle, Trigger, presets},
    device::Battery,
};

const REPEATS: [u16; 6] = [0, 5, 10, 30, 60, 180];
/// Jak długo trwa zmiana RGB. Zero: na stałe.
const LASTS: [u16; 6] = [0, 3, 10, 30, 60, 300];

/// Rodzaje na liście. Próg przechodzi między obiema regułami baterii.
fn kinds(percent: u8) -> [(Trigger, &'static str); 7] {
    [
        (Trigger::BatteryBelow(percent), t!("alerts.kind.below")),
        (Trigger::BatteryAbove(percent), t!("alerts.kind.above")),
        (Trigger::ChargingStarted, t!("alerts.title.charging")),
        (Trigger::ChargingStopped, t!("alerts.title.unplugged")),
        (Trigger::Connected, t!("alerts.title.connected")),
        (Trigger::Disconnected, t!("alerts.title.disconnected")),
        (Trigger::Program, t!("alerts.title.program")),
    ]
}

fn repeat_name(minutes: u16) -> SharedString {
    match minutes {
        0 => t!("alerts.once").into(),
        _ => t!("alerts.minutes", minutes).into(),
    }
}

/// Tylko stan, który trwa, ma o czym przypominać.
fn repeats(trigger: Trigger) -> bool {
    trigger.percent().is_some()
}

impl Settings {
    fn change_alerts(&mut self, cx: &mut Context<Self>, change: impl FnOnce(&mut Preferences)) {
        let saved = status::edit(cx, change);
        self.notice = (!saved).then(|| t!("hub.save_error"));
    }

    fn change_rule(&mut self, id: u32, cx: &mut Context<Self>, change: impl FnOnce(&mut Rule)) {
        self.change_alerts(cx, |saved| {
            if let Some(rule) = saved.rules.iter_mut().find(|rule| rule.id == id) {
                change(rule);
            }
        });
    }

    fn add_rule(&mut self, rule: Rule, open: bool, cx: &mut Context<Self>) {
        self.change_alerts(cx, |saved| saved.add(rule));
        let rules = &cx.global::<status::Status>().preferences.rules;
        if open {
            self.rule = rules.last().map(|rule| rule.id);
        }
    }

    pub(super) fn alerts(&self, cx: &mut Context<Self>) -> gpui::Div {
        let saved = cx.global::<status::Status>();
        #[cfg(windows)]
        let outside = saved.outside;
        let (preferences, broken) = (saved.preferences.clone(), saved.broken);
        panel_page()
            .child(heading(t!("alerts.tab"), t!("alerts.intro")))
            .when(broken, |page| page.child(banner(t!("alerts.broken"))))
            .child(self.battery_places(&preferences, cx))
            .child({
                let sources = card(t!("charge.title"))
                    .children(status::battery_sources(cx).into_iter().map(hint));
                #[cfg(windows)]
                let sources = sources.when(outside, |p| {
                    p.child(switch(
                        "battery-ble",
                        t!("charge.bluetooth"),
                        t!("charge.help"),
                        preferences.bluetooth_battery,
                        cx,
                        |view, cx| {
                            view.change_alerts(cx, |p| p.bluetooth_battery = !p.bluetooth_battery)
                        },
                    ))
                });
                sources
            })
            .child(self.rules(&preferences, cx))
    }

    fn battery_places(&self, saved: &Preferences, cx: &mut Context<Self>) -> gpui::Div {
        let styles = [
            (TrayStyle::Off, t!("alerts.tray.off")),
            (TrayStyle::Level, t!("alerts.tray.battery")),
            (TrayStyle::Percent, t!("alerts.tray.number")),
        ];
        let title_bar = saved.title_bar;
        let tray = ngine_platform::CAPABILITIES.tray;
        let background = tray && saved.background;
        let outside = cx.global::<status::Status>().outside;
        let startup = outside && (!tray || background) && STARTUP.enabled();
        card(t!("alerts.where"))
            .when(status::shown(cx).is_empty(), |card| {
                card.child(hint(t!("alerts.none")))
            })
            .child(switch(
                "alerts-title-bar",
                t!("alerts.title_bar"),
                t!("alerts.title_bar_hint"),
                title_bar,
                cx,
                move |view, cx| view.change_alerts(cx, |saved| saved.title_bar = !title_bar),
            ))
            .when(tray, |card| {
                card.child(divider())
                    .child(
                        column()
                            .gap_2()
                            .child(t!("alerts.tray"))
                            .child(choices(
                                "alerts-tray",
                                saved.tray,
                                &styles,
                                cx,
                                |view, style, cx| {
                                    view.change_alerts(cx, |saved| saved.tray = style)
                                },
                            ))
                            .child(hint(t!("alerts.tray_hint"))),
                    )
                    .child(divider())
                    .child(switch(
                        "alerts-background",
                        t!("alerts.background"),
                        t!("alerts.background_hint"),
                        background,
                        cx,
                        move |view, cx| {
                            view.change_alerts(cx, |saved| saved.background = !background)
                        },
                    ))
            })
            .when(outside, |card| {
                card.child(switch_enabled(
                    "alerts-startup",
                    if tray {
                        t!("alerts.startup")
                    } else {
                        t!("hub.linux.startup")
                    },
                    if tray { t!("alerts.startup_hint") } else { "" },
                    startup,
                    (!tray || background) && STARTUP.available(),
                    cx,
                    move |view, _| {
                        let done = STARTUP.set(!startup);
                        view.notice = done.is_err().then(|| t!("hub.save_error"));
                    },
                ))
            })
    }

    fn rules(&self, saved: &Preferences, cx: &mut Context<Self>) -> gpui::Div {
        let add = button_with(
            "alerts-add",
            Icon::Plus,
            t!("alerts.add"),
            true,
            cx,
            |view, cx| view.add_rule(Rule::new(Trigger::BatteryBelow(20)), true, cx),
        );
        let mut list = card_with(t!("alerts.rules"), add).child(hint(t!("alerts.rules_hint")));
        if !ngine_platform::CAPABILITIES.tray || !saved.background {
            list = list.child(warning(t!("alerts.only_open")));
        }
        if saved.rules.is_empty() {
            list = list.child(hint(t!("alerts.empty")));
        }
        for rule in &saved.rules {
            list = list.child(divider()).child(self.rule(rule, cx));
        }
        // Gotowa reguła znika z listy, gdy użytkownik ma już taką samą.
        let missing = presets().into_iter().filter(|preset| {
            let same = |rule: &Rule| rule.trigger == preset.trigger && rule.device.is_none();
            !saved.rules.iter().any(same)
        });
        let ready: Vec<_> = missing
            .enumerate()
            .map(|(n, preset)| {
                button_with(
                    format!("alerts-preset-{n}"),
                    Icon::Plus,
                    status::title(preset.trigger),
                    true,
                    cx,
                    move |view, cx| view.add_rule(preset.clone(), false, cx),
                )
            })
            .collect();
        list.when(!ready.is_empty(), |list| {
            list.child(divider())
                .child(hint(t!("alerts.presets")))
                .child(row().flex_wrap().gap_2().children(ready))
        })
    }

    fn rule(&self, rule: &Rule, cx: &mut Context<Self>) -> gpui::Div {
        let (id, on) = (rule.id, rule.on);
        let open = self.rule == Some(id);
        let device = match &rule.device {
            Some(device) => device.name.clone().into(),
            None => SharedString::from(t!("alerts.any")),
        };
        let details = if rule.trigger == Trigger::Program {
            match rule.event.trim() {
                "" => t!("alerts.event_missing").to_owned(),
                event => event.to_owned(),
            }
        } else if repeats(rule.trigger) {
            format!("{device} · {}", repeat_name(rule.repeat_minutes))
        } else {
            device.to_string()
        };
        let sample = rule.clone();
        let (label, symbol) = if open {
            (t!("alerts.done"), Icon::Check)
        } else {
            (t!("alerts.edit"), Icon::Gear)
        };
        let head = row()
            .gap_3()
            .child(toggle(
                format!("rule-on-{id}"),
                on,
                cx,
                move |view: &mut Self, cx| view.change_rule(id, cx, |rule| rule.on = !on),
            ))
            .child(
                column()
                    .flex_1()
                    .min_w_0()
                    .when(!on, |view| view.opacity(0.5))
                    .child(status::title(rule.trigger))
                    .child(hint(details)),
            )
            .child(icon_button(
                format!("rule-test-{id}"),
                Icon::Play,
                t!("alerts.test"),
                true,
                cx,
                move |view, cx| view.test_rule(&sample, cx),
            ))
            .child(icon_button(
                format!("rule-edit-{id}"),
                symbol,
                label,
                true,
                cx,
                move |view, _| view.rule = (!open).then_some(id),
            ))
            .child(icon_button(
                format!("rule-remove-{id}"),
                Icon::Trash,
                t!("alerts.remove"),
                true,
                cx,
                move |view, cx| {
                    view.change_alerts(cx, |saved| saved.rules.retain(|rule| rule.id != id));
                },
            ));
        column()
            .gap_3()
            .child(head)
            .when(open, |view| view.child(self.rule_editor(rule, cx)))
    }

    /// Pokazuje regułę tak, jak będzie wyglądać, bez czekania na zdarzenie.
    fn test_rule(&mut self, rule: &Rule, cx: &mut Context<Self>) {
        let seen = status::seen(cx);
        let wanted = |key: &str| rule.device.as_ref().is_none_or(|device| device.key == key);
        let found = seen.into_iter().find(|seen| wanted(&seen.key));
        let (key, name) = match (&rule.device, found) {
            (Some(device), _) => (device.key.clone(), device.name.clone()),
            (None, Some(seen)) => (seen.key, seen.name),
            (None, None) => (String::new(), "NGineHub".into()),
        };
        let notice = Notice {
            rule: rule.clone(),
            key,
            name,
            battery: rule.trigger.percent().map(|percent| Battery {
                percent,
                charging: None,
            }),
            text: String::new(),
        };
        let shown = status::show(&notice, &self.nav, cx);
        self.notice = (!shown).then(|| t!("alerts.failed"));
    }

    fn rule_editor(&self, rule: &Rule, cx: &mut Context<Self>) -> gpui::Div {
        let id = rule.id;
        let trigger = rule.trigger;
        let kinds = kinds(trigger.percent().unwrap_or(20));
        let kind = kinds
            .iter()
            .find(|(kind, _)| *kind == trigger)
            .map_or("", |(_, name)| *name);
        let mut form = column().gap_3().p_3().rounded_lg().bg(rgb(BACKGROUND));
        form = form.child(select(
            format!("rule-kind-{id}"),
            t!("alerts.when"),
            kind,
            kinds.iter().map(|(_, name)| (*name).into()).collect(),
            self,
            cx,
            move |view, n, cx| view.change_rule(id, cx, |rule| rule.trigger = kinds[n].0),
        ));
        if let Some(percent) = trigger.percent() {
            form = form.child(stepper(
                &format!("rule-percent-{id}"),
                t!("alerts.percent"),
                i32::from(percent),
                (1, 100),
                cx,
                move |view, percent, cx| {
                    view.change_rule(id, cx, |rule| {
                        rule.trigger = rule.trigger.with_percent(percent as u8);
                    });
                },
            ));
        }
        if trigger == Trigger::Program {
            form = form
                .child(text_field(
                    format!("rule-event-{id}"),
                    &rule.event,
                    t!("alerts.event"),
                    self,
                    cx,
                    move |view, text, cx| view.change_rule(id, cx, |rule| rule.event = text),
                ))
                .child(text_field(
                    format!("rule-program-{id}"),
                    &rule.program,
                    t!("alerts.program"),
                    self,
                    cx,
                    move |view, text, cx| view.change_rule(id, cx, |rule| rule.program = text),
                ))
                .child(hint(t!("alerts.event_hint")));
        }
        let (current, targets, names) = targets(rule, cx);
        let device = (trigger != Trigger::Program).then(|| {
            select(
                format!("rule-device-{id}"),
                t!("alerts.device"),
                current,
                names,
                self,
                cx,
                move |view, n, cx| {
                    let target = n.checked_sub(1).and_then(|n| targets.get(n).cloned());
                    view.change_rule(id, cx, |rule| rule.device = target);
                },
            )
        });
        form = form.children(device);
        if repeats(trigger) {
            form = form.child(select(
                format!("rule-repeat-{id}"),
                t!("alerts.repeat"),
                repeat_name(rule.repeat_minutes),
                REPEATS.map(repeat_name).to_vec(),
                self,
                cx,
                move |view, n, cx| {
                    view.change_rule(id, cx, |rule| rule.repeat_minutes = REPEATS[n]);
                },
            ));
        }
        form = form.child(self.rule_light(rule, cx));
        let (notify, sound) = (rule.notify, rule.sound);
        form = form.child(switch(
            format!("rule-notify-{id}"),
            t!("alerts.notify"),
            "",
            notify,
            cx,
            move |view, cx| view.change_rule(id, cx, |rule| rule.notify = !notify),
        ));
        if !notify {
            return form;
        }
        form.child(switch(
            format!("rule-sound-{id}"),
            t!("alerts.sound"),
            "",
            sound,
            cx,
            move |view, cx| view.change_rule(id, cx, |rule| rule.sound = !sound),
        ))
        .child(text_field(
            format!("rule-text-{id}"),
            &rule.text,
            t!("alerts.text"),
            self,
            cx,
            move |view, text, cx| view.change_rule(id, cx, |rule| rule.text = text),
        ))
    }
}

impl Settings {
    /// Zmiana wspólnego RGB: zapisany wygląd albo wyłączenie, na stałe lub na chwilę.
    fn rule_light(&self, rule: &Rule, cx: &mut Context<Self>) -> gpui::Div {
        let id = rule.id;
        let scenes = crate::remote::scenes(cx);
        let mut lights = vec![Light::Keep, Light::Off];
        let mut names: Vec<SharedString> = vec![
            t!("alerts.light.keep").into(),
            t!("alerts.light.off").into(),
        ];
        for scene in &scenes.list {
            lights.push(Light::Scene(scene.id));
            names.push(scene.name.clone().into());
        }
        let current = match lights.iter().position(|light| *light == rule.light) {
            Some(n) => names[n].clone(),
            None => t!("alerts.light.missing").into(),
        };
        let light = select(
            format!("rule-light-{id}"),
            t!("alerts.light"),
            current,
            names,
            self,
            cx,
            move |view, n, cx| view.change_rule(id, cx, |rule| rule.light = lights[n]),
        );
        let lasts = (rule.light != Light::Keep).then(|| {
            select(
                format!("rule-light-time-{id}"),
                t!("alerts.light.lasts"),
                light_time(rule.light_seconds),
                LASTS.map(light_time).to_vec(),
                self,
                cx,
                move |view, n, cx| {
                    view.change_rule(id, cx, |rule| rule.light_seconds = LASTS[n]);
                },
            )
        });
        column()
            .gap_3()
            .child(light)
            .children(lasts)
            .when(scenes.list.is_empty(), |view| {
                view.child(hint(t!("alerts.light.hint")))
            })
    }
}

fn light_time(seconds: u16) -> SharedString {
    match seconds {
        0 => t!("alerts.light.stays").into(),
        _ => t!("alerts.light.seconds", seconds).into(),
    }
}

/// Podłączone urządzenia i to z reguły, nawet jeśli teraz go nie ma.
/// Dwie takie same myszy dostają numery, bo lista rozróżnia wpisy po nazwie.
fn targets(rule: &Rule, cx: &App) -> (SharedString, Vec<Target>, Vec<SharedString>) {
    let mut targets: Vec<Target> = status::seen(cx)
        .into_iter()
        .map(|seen| Target {
            key: seen.key,
            name: seen.name,
        })
        .collect();
    if let Some(device) = &rule.device
        && !targets.iter().any(|target| target.key == device.key)
    {
        targets.push(device.clone());
    }
    for n in 0..targets.len() {
        let name = targets[n].name.clone();
        let twins = targets.iter().filter(|other| other.name == name).count();
        if twins > 1 {
            let mut number = 0;
            for target in targets.iter_mut().filter(|other| other.name == name) {
                number += 1;
                target.name = format!("{name} #{number}");
            }
        }
    }
    let any = SharedString::from(t!("alerts.any"));
    let current = match &rule.device {
        Some(device) => targets
            .iter()
            .find(|target| target.key == device.key)
            .map_or_else(|| any.clone(), |target| target.name.clone().into()),
        None => any.clone(),
    };
    let names = std::iter::once(any)
        .chain(targets.iter().map(|target| target.name.clone().into()))
        .collect();
    (current, targets, names)
}
