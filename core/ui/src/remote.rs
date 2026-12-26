//! Zmiany wspólnego RGB spoza jego strony: z reguł i z lokalnego API.
//! Tutaj też hub odpowiada innym programom.

use std::{
    sync::mpsc::{SyncSender, sync_channel},
    time::Duration,
};

use gpui::App;
use ngine_core::{
    api::{Access, Call, PORT, Pairing, Programs, Refusal, RgbChange, Server},
    desk::{SyncMode, SyncProfile},
    scenes::Scenes,
    t,
};
use serde_json::{Value, json};

use crate::{Inventory, Navigation, status, toast};

const PATIENCE: Duration = Duration::from_secs(3);

type Asked = (Call, SyncSender<Result<Value, Refusal>>);

pub(crate) struct Remote {
    scenes: Scenes,
    programs: Programs,
    /// Pliku nie dało się odczytać, więc go nie nadpisujemy.
    broken: bool,
    server: Option<Server>,
    /// Port zajęty albo brak zgody systemu.
    failed: bool,
    questions: async_channel::Sender<Asked>,
    arrivals: async_channel::Sender<()>,
    /// Wygląd ustawiony na chwilę i numer tej zmiany.
    brief: Option<(u64, SyncProfile)>,
    turn: u64,
    told: Value,
    isolated: bool,
}
impl gpui::Global for Remote {}

pub(crate) fn monitor(isolated: bool, cx: &mut App) {
    let (questions, asked) = async_channel::unbounded::<Asked>();
    let (arrivals, arrived) = async_channel::unbounded();
    let (scenes, programs) = (Scenes::load(), Programs::load());
    cx.set_global(Remote {
        broken: scenes.is_err() || programs.is_err(),
        scenes: scenes.unwrap_or_default(),
        programs: programs.unwrap_or_default(),
        server: None,
        failed: false,
        questions,
        arrivals,
        brief: None,
        turn: 0,
        told: Value::Null,
        isolated,
    });
    // Poprzednie uruchomienie skończyło się w czasie zmiany na chwilę.
    if let Some(before) = cx.global_mut::<Remote>().scenes.waiting.take() {
        let _ = before.save();
        cx.global::<Remote>().store();
    }
    restart(cx);
    cx.observe_global::<Inventory>(tell).detach();
    cx.observe_global::<status::Status>(tell).detach();
    cx.spawn(async move |cx| {
        while let Ok((call, reply)) = asked.recv().await {
            let answer = cx.update(|cx| answer(call, cx));
            let _ = reply.send(answer);
        }
    })
    .detach();
    cx.spawn(async move |cx| {
        while arrived.recv().await.is_ok() {
            cx.update(announce);
        }
    })
    .detach();
}

impl Remote {
    fn store(&self) -> bool {
        !self.broken && self.scenes.save().is_ok()
    }
}

/// Włącza albo wyłącza serwer według ustawień.
fn restart(cx: &mut App) {
    let remote = cx.global_mut::<Remote>();
    remote.server = None;
    remote.failed = false;
    if !remote.programs.enabled {
        return;
    }
    let questions = remote.questions.clone();
    let handler = move |call| {
        let (reply, answer) = sync_channel(1);
        questions
            .try_send((call, reply))
            .map_err(|_| Refusal::Busy)?;
        answer.recv_timeout(PATIENCE).map_err(|_| Refusal::Busy)?
    };
    let arrivals = remote.arrivals.clone();
    let asked = move || {
        let _ = arrivals.try_send(());
    };
    // Podgląd nie może zająć portu prawdziwego huba.
    let port = if remote.isolated { 0 } else { PORT };
    let server = Server::start(
        remote.programs.clone(),
        port,
        Box::new(handler),
        Box::new(asked),
    );
    remote.failed = server.is_err();
    remote.server = server.ok();
}

/// Stan do pokazania w ustawieniach.
pub(crate) struct Shown {
    pub programs: Programs,
    pub waiting: Vec<Pairing>,
    pub port: Option<u16>,
    pub failed: bool,
    pub broken: bool,
}

pub(crate) fn shown(cx: &App) -> Shown {
    let remote = cx.global::<Remote>();
    let server = remote.server.as_ref();
    Shown {
        programs: remote.programs.clone(),
        waiting: server.map(Server::waiting).unwrap_or_default(),
        port: server.map(Server::port),
        failed: remote.failed,
        broken: remote.broken,
    }
}

fn keep(programs: Programs, cx: &mut App) -> bool {
    let remote = cx.global_mut::<Remote>();
    remote.programs = programs;
    let saved = !remote.broken && remote.programs.save().is_ok();
    cx.refresh_windows();
    saved
}

pub(crate) fn switch(enabled: bool, lan: bool, cx: &mut App) -> bool {
    let programs = Programs {
        enabled,
        lan,
        ..cx.global::<Remote>().programs.clone()
    };
    let saved = keep(programs, cx);
    if saved {
        restart(cx);
    }
    saved
}

pub(crate) fn decide(id: &str, allow: bool, cx: &mut App) -> bool {
    let server = cx.global::<Remote>().server.as_ref();
    match server.and_then(|server| server.decide(id, allow)) {
        Some(programs) => keep(programs, cx),
        None => false,
    }
}

/// Klucz widać tylko raz, zaraz po utworzeniu.
pub(crate) fn add(name: &str, access: Access, cx: &mut App) -> Option<String> {
    let server = cx.global::<Remote>().server.as_ref()?;
    let (key, programs) = server.add(name, access)?;
    keep(programs, cx).then_some(key)
}

pub(crate) fn remove(id: u32, cx: &mut App) -> bool {
    let remote = cx.global::<Remote>();
    let programs = match &remote.server {
        Some(server) => server.remove(id),
        None => {
            let mut programs = remote.programs.clone();
            programs.list.retain(|program| program.id != id);
            programs
        }
    };
    keep(programs, cx)
}

/// Program prosi o dostęp, a okno huba może być zamknięte.
fn announce(cx: &mut App) {
    cx.refresh_windows();
    let remote = cx.global::<Remote>();
    if remote.isolated {
        return;
    }
    let waiting = remote.server.as_ref().map(Server::waiting);
    if let Some(pairing) = waiting.unwrap_or_default().last() {
        let nav = cx.global::<Navigation>().clone();
        let text = t!("remote.asks", pairing.name, pairing.code);
        if let Err(error) = toast::show("NGineHub", &text, true, move || nav.settings()) {
            eprintln!("powiadomienie: {error}");
        }
    }
}

/// Wysyła listę urządzeń słuchaczom, ale tylko po zmianie.
fn tell(cx: &mut App) {
    if cx.global::<Remote>().server.is_none() {
        return;
    }
    let devices = devices(cx);
    if cx.global::<Remote>().told == devices {
        return;
    }
    let remote = cx.global_mut::<Remote>();
    if let Some(server) = &remote.server {
        server.publish("devices", &devices);
    }
    remote.told = devices;
}

fn devices(cx: &App) -> Value {
    let batteries = status::shown(cx);
    let known = cx.global::<Inventory>().reports.iter();
    let mut list: Vec<_> = known
        .map(|report| {
            let key = status::key(report.entry, report.device.instance.as_deref());
            json!({
                "id": key,
                "name": report.device.name,
                "kind": report.device.kind.id(),
                "brand": report.entry.vendor,
                "shared_rgb": report.device.shared_rgb,
                "battery": null,
            })
        })
        .collect();
    for shown in batteries {
        let battery = json!({
            "percent": shown.battery.percent,
            "charging": shown.battery.charging,
        });
        match list.iter_mut().find(|device| device["id"] == shown.key) {
            Some(device) => device["battery"] = battery,
            // Mysz za odbiornikiem zna tylko silnik marki.
            None => list.push(json!({
                "id": shown.key,
                "name": shown.name,
                "kind": shown.kind.id(),
                "brand": null,
                "shared_rgb": false,
                "battery": battery,
            })),
        }
    }
    json!({ "devices": list })
}

/// Nazwa efektu dla programów: `wave`, `ambient:fire`.
fn effect_name(mode: SyncMode) -> String {
    fn text(value: &Value) -> String {
        match value {
            Value::String(text) => text.to_lowercase(),
            Value::Object(fields) => fields
                .iter()
                .map(|(kind, inside)| format!("{kind}:{}", text(inside)))
                .collect(),
            other => other.to_string(),
        }
    }
    text(&serde_json::to_value(mode).unwrap_or_default())
}

fn rgb(profile: &SyncProfile) -> Value {
    json!({
        "enabled": profile.enabled,
        "effect": effect_name(profile.mode),
        "colour": profile.color,
        "accent": profile.accent,
        "background": profile.background,
        "brightness": profile.brightness,
        "speed": profile.speed,
        "intensity": profile.intensity,
    })
}

/// Wołane po każdym zastosowaniu profilu, także z okna.
pub(crate) fn rgb_applied(profile: &SyncProfile, cx: &App) {
    if let Some(remote) = cx.try_global::<Remote>()
        && let Some(server) = &remote.server
    {
        server.publish("rgb", &rgb(profile));
    }
}

fn answer(call: Call, cx: &mut App) -> Result<Value, Refusal> {
    match call {
        Call::Devices => Ok(devices(cx)),
        Call::Rgb => SyncProfile::load()
            .map(|profile| rgb(&profile))
            .map_err(|_| Refusal::Busy),
        Call::Effects => {
            let effects = crate::preferences::effects().into_iter();
            let list: Vec<_> = effects
                .map(|(mode, name)| json!({"id": effect_name(mode), "name": name}))
                .collect();
            Ok(json!({ "effects": list }))
        }
        Call::Scenes => {
            let scenes = cx.global::<Remote>().scenes.list.iter();
            let list: Vec<_> = scenes
                .map(|scene| json!({"id": scene.id, "name": scene.name}))
                .collect();
            Ok(json!({ "scenes": list }))
        }
        Call::UseScene { id, seconds } => use_scene(id, seconds, cx).map(|profile| rgb(&profile)),
        Call::ChangeRgb(change) => {
            let mode = match &change.effect {
                Some(name) => {
                    let mut known = crate::preferences::effects().into_iter();
                    let found = known.find(|(mode, _)| effect_name(*mode) == *name);
                    Some(found.ok_or(Refusal::Invalid("unknown effect"))?.0)
                }
                None => None,
            };
            let parts = [change.brightness, change.speed, change.intensity];
            if parts
                .iter()
                .flatten()
                .any(|part| !(0.0..=1.0).contains(part))
            {
                return Err(Refusal::Invalid("use values from 0.0 to 1.0"));
            }
            let seconds = change.seconds;
            change_rgb(seconds, cx, |profile| merge(profile, mode, &change))
                .map(|profile| rgb(&profile))
        }
        Call::Event { program, event } => {
            let rules = status::program_event(&program, &event, cx);
            Ok(json!({ "rules": rules }))
        }
    }
}

fn merge(profile: &mut SyncProfile, mode: Option<SyncMode>, change: &RgbChange) {
    profile.mode = mode.unwrap_or(profile.mode);
    profile.enabled = change.enabled.unwrap_or(profile.enabled);
    profile.color = change.colour.unwrap_or(profile.color);
    profile.accent = change.accent.unwrap_or(profile.accent);
    profile.background = change.background.unwrap_or(profile.background);
    profile.brightness = change.brightness.unwrap_or(profile.brightness);
    profile.speed = change.speed.unwrap_or(profile.speed);
    profile.intensity = change.intensity.unwrap_or(profile.intensity);
}

pub(crate) fn scenes(cx: &App) -> Scenes {
    cx.try_global::<Remote>()
        .map(|remote| remote.scenes.clone())
        .unwrap_or_default()
}

/// Zmienia listę zapisanych wyglądów. `false`, gdy nie dało się zapisać.
pub(crate) fn edit_scenes(cx: &mut App, change: impl FnOnce(&mut Scenes)) -> bool {
    let remote = cx.global_mut::<Remote>();
    change(&mut remote.scenes);
    let saved = remote.store();
    cx.refresh_windows();
    saved
}

pub(crate) fn use_scene(id: u32, seconds: u16, cx: &mut App) -> Result<SyncProfile, Refusal> {
    let scenes = scenes(cx);
    let wanted = scenes.find(id).ok_or(Refusal::NotFound)?.profile;
    change_rgb(seconds, cx, |profile| {
        // Zgoda na sterowanie wnętrzem komputera nie należy do wyglądu.
        let pc = profile.pc;
        *profile = SyncProfile {
            enabled: true,
            pc,
            ..wanted
        };
    })
}

/// Zapisuje i stosuje wspólne RGB. Po `seconds` wraca poprzedni wygląd, chyba
/// że w tym czasie zmienił go ktoś inny.
pub(crate) fn change_rgb(
    seconds: u16,
    cx: &mut App,
    change: impl FnOnce(&mut SyncProfile),
) -> Result<SyncProfile, Refusal> {
    let before = SyncProfile::load().map_err(|_| Refusal::Busy)?;
    let mut profile = before;
    change(&mut profile);
    let remote = cx.global_mut::<Remote>();
    let was_brief = remote.brief.as_ref().is_some_and(|(_, set)| *set == before);
    if seconds == 0 {
        remote.scenes.waiting = None;
    } else if !was_brief {
        // Druga zmiana na chwilę wraca do wyglądu sprzed pierwszej.
        remote.scenes.waiting = Some(before);
    }
    remote.turn += 1;
    let turn = remote.turn;
    remote.brief = (seconds > 0).then_some((turn, profile));
    if seconds > 0 || was_brief {
        remote.store();
    }
    profile
        .save()
        .map_err(|_| Refusal::Invalid("this look cannot be saved"))?;
    apply(cx);
    if seconds > 0 {
        cx.spawn(async move |cx| {
            let wait = Duration::from_secs(u64::from(seconds));
            cx.background_executor().timer(wait).await;
            cx.update(|cx| go_back(turn, cx));
        })
        .detach();
    }
    Ok(profile)
}

fn go_back(turn: u64, cx: &mut App) {
    let remote = cx.global_mut::<Remote>();
    if !remote.brief.as_ref().is_some_and(|(set, _)| *set == turn) {
        return;
    }
    let brief = remote.brief.take().map(|(_, profile)| profile);
    let waiting = remote.scenes.waiting.take();
    let untouched = SyncProfile::load().ok() == brief;
    let restored = waiting
        .filter(|_| untouched)
        .is_some_and(|before| before.save().is_ok());
    // Dopiero teraz, bo ten zapis kasuje obrazy, których nikt już nie używa.
    cx.global::<Remote>().store();
    if restored {
        apply(cx);
    }
}

fn apply(cx: &mut App) {
    cx.global::<Navigation>().apply_rgb();
    // Otwarta strona wspólnego RGB pokaże nowy wygląd.
    cx.set_global(crate::host::Refresh);
    cx.refresh_windows();
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn effect_names_for_programs_are_unique_and_plain() {
        let mut names: Vec<_> = crate::preferences::effects()
            .into_iter()
            .map(|(mode, _)| effect_name(mode))
            .collect();
        assert!(names.iter().any(|name| name == "wave"));
        for name in &names {
            let plain = |c: char| c.is_ascii_lowercase() || c.is_ascii_digit() || "_:".contains(c);
            assert!(name.chars().all(plain), "{name}");
        }
        let all = names.len();
        names.sort();
        names.dedup();
        assert_eq!(names.len(), all);
    }

    #[test]
    fn a_program_changes_only_what_it_named() {
        let mut profile = SyncProfile::default();
        let change = RgbChange {
            brightness: Some(0.25),
            ..Default::default()
        };
        merge(&mut profile, None, &change);
        let expected = SyncProfile {
            brightness: 0.25,
            ..Default::default()
        };
        assert_eq!(profile, expected);
    }
}
