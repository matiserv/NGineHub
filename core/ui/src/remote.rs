//! Zmiany wspólnego RGB spoza jego strony: z reguł i z lokalnego API.
//! Tutaj też hub odpowiada innym programom.

use std::{
    sync::{
        Arc,
        atomic::{AtomicBool, Ordering},
        mpsc::{SyncSender, sync_channel},
    },
    time::{Duration, Instant},
};

use gpui::App;
use ngine_core::{
    alerts::Light,
    api::{Access, Call, PORT, Pairing, Program, Programs, Refusal, RgbChange, Server},
    desk::{SyncMode, SyncProfile},
    scenes::Scenes,
    t,
};
use serde_json::{Value, json};

use crate::{Inventory, Navigation, status, toast};

const PATIENCE: Duration = Duration::from_secs(3);

struct Asked {
    call: Call,
    reply: SyncSender<Result<Value, Refusal>>,
    epoch: u64,
    grant: Program,
    deadline: Instant,
    taken: Arc<AtomicBool>,
}

impl Asked {
    /// Only the UI thread may commit. A timed-out caller can atomically
    /// withdraw a pending request, never one already being applied.
    fn begin(&self, epoch: u64, programs: &Programs) -> bool {
        if matches!(self.call, Call::SessionLighting { change: None, .. }) {
            return true; // Releasing an owner's own lease must survive shutdown.
        }
        epoch == self.epoch
            && programs.enabled
            && Instant::now() < self.deadline
            && programs.list.contains(&self.grant)
            && !self.taken.swap(true, Ordering::AcqRel)
    }
}

pub(crate) struct Remote {
    scenes: Scenes,
    programs: Programs,
    /// Pliku nie dało się odczytać, więc go nie nadpisujemy.
    programs_broken: bool,
    scenes_broken: bool,
    server: Option<Server>,
    /// Port zajęty albo brak zgody systemu.
    failed: bool,
    questions: async_channel::Sender<Asked>,
    arrivals: async_channel::Sender<()>,
    /// Tylko ostatnia udana zmiana może uruchomić powrót.
    turn: u64,
    epoch: u64,
    pending_rule: Option<(Light, u16, u32)>,
    lighting_lease: Option<(usize, u64)>,
    lighting_program: Option<String>,
    told: Value,
    isolated: bool,
}
impl gpui::Global for Remote {}

pub(crate) fn monitor(isolated: bool, cx: &mut App) {
    let (questions, asked) = async_channel::unbounded::<Asked>();
    let (arrivals, arrived) = async_channel::unbounded();
    let (scenes, programs) = (Scenes::load(), Programs::load());
    cx.set_global(Remote {
        programs_broken: programs.is_err(),
        scenes_broken: scenes.is_err(),
        scenes: scenes.unwrap_or_default(),
        programs: programs.unwrap_or_default(),
        server: None,
        failed: false,
        questions,
        arrivals,
        turn: 0,
        epoch: 0,
        pending_rule: None,
        lighting_lease: None,
        lighting_program: None,
        told: Value::Null,
        isolated,
    });
    // Poprzednie uruchomienie skończyło się w czasie zmiany na chwilę.
    if let Err(error) = cx.global_mut::<Remote>().scenes.restore() {
        ngine_core::trace::error("rgb", format_args!("previous look: {error}"));
    }
    restart(cx);
    cx.observe_global::<Inventory>(tell).detach();
    cx.observe_global::<status::Status>(tell).detach();
    cx.spawn(async move |cx| {
        while let Ok(request) = asked.recv().await {
            cx.update(|cx| {
                let remote = cx.global::<Remote>();
                if !request.begin(remote.epoch, &remote.programs) {
                    let _ = request.reply.send(Err(Refusal::Busy));
                } else if matches!(request.call, Call::GameProfiles) {
                    let reports = cx.global::<Inventory>().reports.clone();
                    cx.background_executor()
                        .spawn(async move {
                            let profiles =
                                crate::game_profiles::summary(&reports).map_err(|_| Refusal::Busy);
                            let _ = request.reply.send(profiles);
                        })
                        .detach();
                } else {
                    let _ = request.reply.send(answer(request.call, request.grant, cx));
                }
            });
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

/// Włącza albo wyłącza serwer według ustawień.
fn restart(cx: &mut App) {
    let remote = cx.global_mut::<Remote>();
    remote.server = None;
    remote.epoch = remote.epoch.wrapping_add(1);
    remote.failed = false;
    if !remote.programs.enabled {
        return;
    }
    let questions = remote.questions.clone();
    let epoch = remote.epoch;
    let handler = move |call: Call, grant: Program| {
        let (reply, answer) = sync_channel(1);
        let taken = Arc::new(AtomicBool::new(false));
        let read_only = matches!(call, Call::GameProfiles);
        questions
            .try_send(Asked {
                call,
                reply,
                epoch,
                grant,
                deadline: Instant::now() + PATIENCE,
                taken: taken.clone(),
            })
            .map_err(|_| Refusal::Busy)?;
        match answer.recv_timeout(PATIENCE) {
            Ok(result) => result,
            Err(_) if !taken.swap(true, Ordering::AcqRel) || read_only => Err(Refusal::Busy),
            Err(_) => answer.recv().map_err(|_| Refusal::Busy)?,
        }
    };
    let arrivals = remote.arrivals.clone();
    let asked = move || {
        let _ = arrivals.try_send(());
    };
    // Podgląd nie może zająć portu prawdziwego huba.
    let port = if remote.isolated { 0 } else { PORT };
    let server = Server::start_guarded(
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
        broken: remote.programs_broken,
    }
}

fn keep(programs: Programs, cx: &mut App) -> bool {
    let remote = cx.global_mut::<Remote>();
    let saved = !remote.programs_broken && programs.save().is_ok();
    if saved {
        remote.programs = programs;
    } else if remote.server.is_some() {
        // Serwer mógł już przyjąć decyzję. Odtwórz zapisane uprawnienia.
        restart(cx);
    }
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
    // Keep the revocation in force in this process even when storage fails.
    cx.global_mut::<Remote>().programs = programs.clone();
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
        let text = format!(
            "{} · {}",
            t!("remote.asks", pairing.name, pairing.code),
            crate::preferences::access_name(pairing.access)
        );
        if let Err(error) = toast::show("NGineHub", &text, true, move || nav.settings()) {
            ngine_core::trace::error("toast", error);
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

fn answer(call: Call, grant: Program, cx: &mut App) -> Result<Value, Refusal> {
    match call {
        Call::Devices => Ok(devices(cx)),
        Call::Batteries => {
            let list = status::shown(cx)
                .into_iter()
                .map(|s| {
                    json!({
                        "id":format!("battery-{:016x}",ngine_core::chatmix::route_key(&s.key)),
                        "name":s.name,"percent":s.battery.percent,"charging":s.battery.charging
                    })
                })
                .collect::<Vec<_>>();
            Ok(json!({"batteries":list}))
        }
        Call::GameProfiles => Err(Refusal::Busy), // Handled on the background executor.
        Call::SessionLighting { owner, change } => {
            if let Some(mut edit) = change {
                if !ngine_core::api::owns_lighting(owner) {
                    return Err(Refusal::Busy);
                }
                // Journal a temporary scene before applying. Disconnect and
                // restart use the same guarded restore path as RGB Studio.
                edit.seconds = 1;
                let result = change_lighting(edit, true, cx)?;
                let remote = cx.global_mut::<Remote>();
                remote.lighting_lease = Some((owner, remote.turn));
                remote.lighting_program = Some(grant.name);
                Ok(result)
            } else {
                let remote = cx.global_mut::<Remote>();
                if let Some((id, turn)) = remote.lighting_lease
                    && id == owner
                {
                    remote.lighting_lease = None;
                    remote.lighting_program = None;
                    let deferred = remote.pending_rule.take();
                    go_back(turn, cx);
                    if let Some((light, seconds, rule)) = deferred {
                        status::rule_lighting(light, seconds, rule, cx);
                    }
                }
                Ok(json!({}))
            }
        }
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
        Call::ChangeRgb(change) => change_lighting(change, false, cx),
        Call::Event { program, event } => {
            let rules = status::program_event(&program, &event, cx);
            Ok(json!({ "rules": rules }))
        }
    }
}

fn change_lighting(change: RgbChange, leased: bool, cx: &mut App) -> Result<Value, Refusal> {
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
    change_rgb_kind(seconds, leased, None, cx, |profile| {
        merge(profile, mode, &change)
    })
    .map(|profile| rgb(&profile))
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

pub(crate) fn scenes_available(cx: &App) -> bool {
    cx.try_global::<Remote>()
        .is_some_and(|r| !r.scenes_broken && !r.isolated)
}

pub(crate) fn saved_looks(cx: &App) -> &[ngine_core::scenes::Scene] {
    cx.try_global::<Remote>()
        .map_or(&[], |remote| remote.scenes.list.as_slice())
}

pub(crate) fn scenes(cx: &App) -> Scenes {
    cx.try_global::<Remote>()
        .map(|remote| remote.scenes.clone())
        .unwrap_or_default()
}

/// Zmienia listę zapisanych wyglądów. `false`, gdy nie dało się zapisać.
pub(crate) fn edit_scenes(
    cx: &mut App,
    change: impl FnOnce(&mut Scenes) -> std::io::Result<()>,
) -> bool {
    let remote = cx.global_mut::<Remote>();
    if remote.scenes_broken {
        return false;
    }
    let mut next = remote.scenes.clone();
    if change(&mut next).is_err() {
        return false;
    }
    remote.scenes = next;
    cx.refresh_windows();
    true
}

pub(crate) fn lighting_program(cx: &App) -> Option<String> {
    cx.try_global::<Remote>()?.lighting_program.clone()
}

#[cfg(windows)]
pub(crate) fn choose_after_game(
    cx: &mut App,
    live: SyncProfile,
    next: SyncProfile,
) -> std::io::Result<()> {
    let r = cx.global_mut::<Remote>();
    if r.lighting_lease.is_none() || r.scenes_broken {
        return Err(std::io::ErrorKind::WouldBlock.into());
    }
    r.scenes.choose_after(live, next)?;
    r.pending_rule = None;
    cx.refresh_windows();
    Ok(())
}

pub(crate) fn defer_rule(light: Light, seconds: u16, rule: u32, cx: &mut App) -> bool {
    let remote = cx.global_mut::<Remote>();
    if remote.lighting_lease.is_none() {
        return false;
    }
    remote.pending_rule = Some((light, seconds, rule));
    true
}

pub(crate) fn user_scene(id: u32, cx: &mut App) -> Result<SyncProfile, Refusal> {
    let remote = cx.global_mut::<Remote>();
    if let Some((owner, turn)) = remote.lighting_lease.take() {
        remote.lighting_program = None;
        remote.pending_rule = None;
        ngine_core::api::preempt_lighting(owner);
        go_back(turn, cx);
    }
    use_scene(id, 0, cx)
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
    change_rgb_kind(seconds, false, None, cx, change)
}
#[cfg(windows)]
pub(crate) fn apply_mobile_rgb(
    seconds: u16,
    expected: SyncProfile,
    next: SyncProfile,
    cx: &mut App,
) -> Result<SyncProfile, Refusal> {
    change_rgb_kind(seconds, false, Some(expected), cx, |p| *p = next)
}
fn change_rgb_kind(
    seconds: u16,
    leased: bool,
    expected: Option<SyncProfile>,
    cx: &mut App,
    change: impl FnOnce(&mut SyncProfile),
) -> Result<SyncProfile, Refusal> {
    // Also cover automation rules reached indirectly through program events.
    if !leased && cx.global::<Remote>().lighting_lease.is_some() {
        return Err(Refusal::Busy);
    }
    let before = SyncProfile::load().map_err(|_| Refusal::Busy)?;
    if expected.is_some_and(|p| p != before) {
        return Err(Refusal::Busy);
    }
    let mut profile = before;
    change(&mut profile);
    if profile.enabled && !crate::preferences::supported(&profile) {
        return Err(Refusal::Invalid("effect unavailable on this system"));
    }
    let remote = cx.global_mut::<Remote>();
    if seconds > 0 && remote.scenes_broken {
        return Err(Refusal::Busy);
    }
    remote
        .scenes
        .change(before, profile, seconds > 0)
        .map_err(|_| Refusal::Invalid("this look cannot be saved"))?;
    remote.turn += 1;
    let turn = remote.turn;
    apply(cx);
    if seconds > 0 && !leased {
        cx.spawn(async move |cx| {
            let wait = Duration::from_secs(u64::from(seconds));
            cx.background_executor().timer(wait).await;
            cx.update(|cx| go_back(turn, cx));
        })
        .detach();
    }
    Ok(profile)
}

pub(crate) fn go_back(turn: u64, cx: &mut App) {
    let remote = cx.global_mut::<Remote>();
    if remote.turn != turn {
        return;
    }
    match remote.scenes.restore() {
        Ok(true) => apply(cx),
        Ok(false) => (),
        Err(error) => {
            ngine_core::trace::error("rgb", format_args!("previous look: {error}"));
        }
    }
}

#[cfg(windows)]
pub(crate) fn preview_turn(cx: &App) -> Option<u64> {
    let r = cx.try_global::<Remote>()?;
    r.scenes.waiting.map(|_| r.turn)
}

#[cfg(windows)]
pub(crate) fn apply_mobile_source(
    expected: SyncProfile,
    mut next: SyncProfile,
    clip: Option<&ngine_core::desk::media::Clip>,
    script: Option<&str>,
    cx: &mut App,
) -> std::io::Result<()> {
    let remote = cx.global_mut::<Remote>();
    if remote.lighting_lease.is_some()
        || remote.scenes.waiting.is_some()
        || SyncProfile::load()? != expected
    {
        return Err(std::io::ErrorKind::WouldBlock.into());
    }
    next.pc = expected.pc;
    next.apply(clip, script)?;
    remote.turn += 1;
    apply(cx);
    Ok(())
}
#[cfg(windows)]
pub(crate) fn apply_studio(
    library: &mut ngine_core::desk::studio::Library,
    cx: &mut App,
) -> std::io::Result<()> {
    let remote = cx.global_mut::<Remote>();
    if remote.lighting_lease.is_some() || remote.scenes.waiting.is_some() {
        return Err(std::io::ErrorKind::WouldBlock.into());
    }
    library.apply(None, None)?;
    remote.turn += 1;
    apply(cx);
    Ok(())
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
    fn pending_commands_need_an_unexpired_live_grant_in_the_same_server_generation() {
        let programs:Programs=serde_json::from_value(json!({"enabled":true,"list":[{"id":7,"name":"Panel","access":"control","hash":"original"}]})).unwrap();
        let revoked = Programs {
            enabled: true,
            ..Default::default()
        };
        let make = || Asked {
            call: Call::ChangeRgb(RgbChange::default()),
            reply: sync_channel(1).0,
            grant: programs.list[0].clone(),
            epoch: 4,
            deadline: Instant::now() + PATIENCE,
            taken: Arc::default(),
        };
        assert!(!make().begin(5, &programs));
        assert!(!make().begin(4, &revoked));
        let mut expired = make();
        expired.deadline = Instant::now();
        assert!(!expired.begin(4, &programs));
        let timed_out = make();
        timed_out.taken.store(true, Ordering::Release);
        assert!(!timed_out.begin(4, &programs));
        let pending = make();
        assert!(pending.begin(4, &programs));
        assert!(!pending.begin(4, &programs));
        let release = Asked {
            call: Call::SessionLighting {
                owner: 7,
                change: None,
            },
            ..expired
        };
        assert!(release.begin(5, &revoked));
    }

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
