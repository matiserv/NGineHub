//! Windows logon starts at most one shared host. Separate engines keep their
//! own Run entries and their existing paths. Opening a device explicitly may
//! start that integration for this session, without changing the saved choice.
use crate::{
    Integration,
    status::{self, STARTUP},
};
use gpui::App;
use ngine_core::{alerts::Preferences, startup::Startup};
use std::{collections::BTreeSet, sync::RwLock};

pub(crate) struct Registry(pub &'static [Integration]);
impl gpui::Global for Registry {}

const HOST: Startup = Startup::new("NGineHub", "nginehub.exe", " --integrations");

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum Mode {
    Off,
    Hub,
    Modules,
}

impl Mode {
    fn current() -> Self {
        if STARTUP.enabled() {
            Self::Hub
        } else if HOST.enabled() {
            Self::Modules
        } else {
            Self::Off
        }
    }

    fn desired(hub: bool, selected: &Option<BTreeSet<String>>) -> Self {
        if hub {
            Self::Hub
        } else if selected.as_ref().is_some_and(|s| !s.is_empty()) {
            Self::Modules
        } else {
            Self::Off
        }
    }

    fn register(self, previous: Self) -> std::io::Result<()> {
        if self == previous {
            return Ok(());
        }
        // Both commands have the same Run value name. Replace it in one
        // operation so the tray and the module host never race on logon.
        match self {
            Self::Hub => STARTUP.set(true),
            Self::Modules => HOST.set(true),
            Self::Off if previous == Self::Modules => HOST.set(false),
            Self::Off => STARTUP.set(false),
        }
    }
}

fn selected(mode: Mode, saved: &Preferences, id: &str) -> bool {
    mode != Mode::Off
        && saved
            .login_integrations
            .as_ref()
            .is_some_and(|ids| ids.contains(id))
}

pub(crate) fn enabled(entry: &Integration, cx: &App) -> bool {
    if let Some(start) = entry.startup {
        return start.enabled();
    }
    selected(
        Mode::current(),
        &cx.global::<status::Status>().preferences,
        entry.id,
    )
}

pub(crate) fn set_hub(on: bool, cx: &App) -> bool {
    if !cfg!(windows) {
        return STARTUP.set(on).is_ok();
    }
    let saved = &cx.global::<status::Status>().preferences;
    Mode::desired(on, &saved.login_integrations)
        .register(Mode::current())
        .is_ok()
}

pub(crate) fn set(entry: &Integration, entries: &[Integration], on: bool, cx: &mut App) -> bool {
    if let Some(start) = entry.startup {
        return start.set(on).is_ok();
    }
    let previous = Mode::current();
    let state = cx.global::<status::Status>();
    if !state.outside || state.broken {
        return false;
    }
    let mut ids = entries
        .iter()
        .filter(|e| e.startup.is_none() && selected(previous, &state.preferences, e.id))
        .map(|e| e.id.to_owned())
        .collect::<BTreeSet<_>>();
    if on {
        ids.insert(entry.id.to_owned());
    } else {
        ids.remove(entry.id);
    }
    set_shared(previous == Mode::Hub, ids, cx)
}

/// Update the host and every explicitly selected shared integration together.
/// A restore must never briefly enable old selections hidden by a missing
/// Windows Run entry, or leave the host pointing at a half-updated list.
pub(crate) fn set_shared(hub: bool, ids: BTreeSet<String>, cx: &mut App) -> bool {
    let previous = Mode::current();
    let state = cx.global::<status::Status>();
    if !state.outside || state.broken {
        return false;
    }
    let old = state.preferences.login_integrations.clone();
    let next = Mode::desired(hub, &Some(ids.clone()));
    if old.as_ref() == Some(&ids) {
        return next.register(previous).is_ok();
    }
    if !status::edit(cx, |saved| saved.login_integrations = Some(ids)) {
        return false;
    }
    if next.register(previous).is_err() {
        status::edit(cx, |saved| saved.login_integrations = old);
        return false;
    }
    true
}

static SLEEPING: RwLock<Vec<&'static str>> = RwLock::new(Vec::new());

pub fn allows(id: &str) -> bool {
    !SLEEPING.read().unwrap().contains(&id)
}

/// Suspend this Hub's providers, without changing any logon selection or
/// shutting down a standalone process that also owns the device.
pub(crate) fn suspend(entry: &'static Integration, cx: &mut App) {
    let mut blocked = SLEEPING.write().unwrap();
    if blocked.contains(&entry.id) {
        return;
    }
    blocked.push(entry.id);
    drop(blocked);
    crate::screens::stop_driver(entry.id);
    crate::sync::suspend(entry, cx);
    crate::Inventory::refresh(cx);
    crate::device_panel::reload(cx);
}

pub(crate) fn wake(id: &str, cx: &mut App) {
    let mut blocked = SLEEPING.write().unwrap();
    if let Some(index) = blocked.iter().position(|&item| item == id) {
        blocked.swap_remove(index);
        drop(blocked);
        crate::screens::start_driver(id);
        crate::Inventory::refresh(cx);
    }
}

// None means the requested module-only launch has no work or no valid
// configuration. A regular, manual launch never installs this filter.
pub(crate) fn prepare(entries: &[Integration], modules_only: bool) -> Option<bool> {
    let saved = Preferences::load().ok()?;
    let mode = if modules_only {
        Mode::Modules
    } else {
        Mode::Hub
    };
    let mut blocked = Vec::new();
    let mut any = false;
    for entry in entries {
        let run = match entry.startup {
            Some(start) => start.enabled(),
            None => selected(mode, &saved, entry.id),
        };
        if !run {
            blocked.push(entry.id);
        } else if entry.startup.is_none() {
            any = true;
        }
    }
    if modules_only && !any {
        return None;
    }
    *SLEEPING.write().unwrap() = blocked;
    Some(modules_only || saved.background)
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn old_and_new_installations_start_no_implicit_modules() {
        let prefs = Preferences::default();
        assert!(!selected(Mode::Hub, &prefs, "razer"));
        let legacy: Preferences = serde_json::from_str(r#"{"background":true}"#).unwrap();
        assert!(!selected(Mode::Hub, &legacy, "razer"));
        assert!(!selected(Mode::Modules, &legacy, "razer"));
        assert!(!selected(Mode::Modules, &prefs, "razer"));
        assert!(!selected(Mode::Off, &prefs, "razer"));
        assert_eq!(Mode::desired(false, &None), Mode::Off);
    }
    #[test]
    fn one_shared_host_and_explicit_empty_selection() {
        let mut prefs = Preferences {
            login_integrations: Some(BTreeSet::from(["razer".to_owned()])),
            ..Default::default()
        };
        assert_eq!(Mode::desired(true, &prefs.login_integrations), Mode::Hub);
        assert_eq!(
            Mode::desired(false, &prefs.login_integrations),
            Mode::Modules
        );
        for mode in [Mode::Hub, Mode::Modules, Mode::Hub] {
            assert!(selected(mode, &prefs, "razer"));
            assert!(!selected(mode, &prefs, "windows-lighting"));
        }
        assert!(!selected(Mode::Hub, &prefs, "corsair"));
        assert!(!selected(Mode::Off, &prefs, "razer"));
        prefs.login_integrations = Some(BTreeSet::new());
        assert_eq!(Mode::desired(false, &prefs.login_integrations), Mode::Off);
        assert!(!selected(Mode::Hub, &prefs, "razer"));
    }
}
