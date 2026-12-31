//! PC-owned overlay source catalog. Use opaque IDs on the phone and repeat
//! the lookup on the PC. A game or CSV path always comes from a local picker.
use super::*;
use std::time::{Duration, Instant};

type Entries = Vec<(String, String)>;

#[derive(Default)]
pub(super) struct Catalog {
    monitors: Entries,
    power: Entries,
    microphones: Entries,
    updated: Option<Instant>,
    pending: bool,
}
impl Global for Catalog {}

pub(super) fn refresh(cx: &mut App) {
    if !cx.has_global::<Catalog>() {
        cx.set_global(Catalog::default());
    }
    let catalog = cx.global_mut::<Catalog>();
    if catalog.pending
        || catalog
            .updated
            .is_some_and(|at| at.elapsed() < Duration::from_secs(8))
    {
        return;
    }
    catalog.pending = true;
    cx.spawn(async move |cx| {
        let (monitors, microphones) = cx
            .background_executor()
            .spawn(async {
                let microphones = ngine_core::osd_sources::Reader::default().microphones();
                let monitors = ngine_platform::moments::overlay::monitors()
                    .into_iter()
                    .map(|name| {
                        let label =
                            t!("osd.screen", name.trim_start_matches(r"\\.\DISPLAY")).to_string();
                        (name, label)
                    })
                    .collect();
                (monitors, microphones)
            })
            .await;
        cx.update(|cx| {
            let power = crate::status::power(cx)
                .into_iter()
                .map(|p| (p.key, p.name))
                .collect();
            cx.set_global(Catalog {
                monitors,
                power,
                microphones,
                updated: Some(Instant::now()),
                pending: false,
            });
        });
    })
    .detach();
}

impl Catalog {
    pub(super) fn fields(&self, item: &mut Item, layout: &osd::Layout) {
        for (key, label, entries, value) in [
            (
                "monitor",
                t!("osd.monitor"),
                &self.monitors,
                Some(layout.monitor.as_str()),
            ),
            (
                "battery",
                t!("osd.power"),
                &self.power,
                layout.battery.as_deref(),
            ),
            (
                "microphone",
                t!("osd.headset_mic"),
                &self.microphones,
                layout.microphone.as_deref(),
            ),
        ] {
            let mut options = vec![(String::new(), t!("osd.auto").to_owned())];
            options.extend(entries.iter().map(|(id, name)| (token(id), name.clone())));
            let current = value
                .filter(|v| !v.is_empty())
                .map(token)
                .unwrap_or_default();
            if options.iter().all(|(id, _)| id != &current) {
                options.push((current.clone(), t!("osd.absent").to_owned()));
            }
            item.select(key, label, current, options, true);
        }
    }

    pub(super) fn select(&self, l: &mut osd::Layout, key: &str, value: &Value) -> Result {
        let entries = match key {
            "monitor" => &self.monitors,
            "battery" => &self.power,
            "microphone" => &self.microphones,
            _ => return Err(Failure::Invalid),
        };
        let id = if value == "" {
            None
        } else {
            Some(
                entries
                    .iter()
                    .find(|(id, _)| token(id) == *value)
                    .ok_or(Failure::Conflict)?
                    .0
                    .clone(),
            )
        };
        match key {
            "monitor" => l.monitor = id.unwrap_or_default(),
            "battery" => l.battery = id,
            _ => l.microphone = id,
        }
        Ok(())
    }
}

struct Pending;
impl Global for Pending {}

pub(super) fn pick(cx: &mut App, req: &Request, a: &Action, expected: osd::Settings) -> Outcome {
    if cx.has_global::<Pending>() {
        return Err(Failure::Unavailable);
    }
    let csv_target = if a.action == "csv" {
        Some(
            expected
                .games
                .iter()
                .position(|g| format!("overlay-{}", version(&g.path)) == a.target)
                .ok_or(Failure::Conflict)?,
        )
    } else {
        None
    };
    access(req)?;
    let granted = req.session_active();
    cx.set_global(Pending);
    let dialog = cx.prompt_for_paths(gpui::PathPromptOptions {
        files: true,
        directories: false,
        multiple: false,
        prompt: Some(
            if csv_target.is_some() {
                t!("mobile_system.csv_pc")
            } else {
                t!("mobile_system.exe_pc")
            }
            .into(),
        ),
    });
    cx.spawn(async move |cx| {
        let selected = dialog
            .await
            .ok()
            .and_then(|r| r.ok())
            .flatten()
            .and_then(|p| p.into_iter().next());
        cx.update(move |cx| {
            cx.remove_global::<Pending>();
            let Some(path) = selected else {
                return;
            };
            let Some(state) = cx.try_global::<Runtime>() else {
                return;
            };
            if !granted() || state.broken || state.settings != expected {
                return;
            }
            let mut next = expected.clone();
            if let Some(i) = csv_target {
                next.games[i].csv = Some(path);
            } else {
                next.games.push(osd::Game {
                    path,
                    layout: None,
                    csv: None,
                });
            }
            if next.valid() && granted() && next.save(&expected).is_ok() {
                cx.global_mut::<Runtime>().settings = next;
                background::configure(cx);
                cx.refresh_windows();
            }
        });
    })
    .detach();
    requested()
}

#[cfg(test)]
mod tests {
    use super::*;
    fn change(item: &Item, action: &str, changes: Value) -> Action {
        Action {
            id: "x".into(),
            target: item.id.clone(),
            version: item.version.clone(),
            action: action.into(),
            changes: changes.as_object().unwrap().clone(),
        }
    }

    #[test]
    fn overlay_does_not_accept_paths_or_disclose_device_keys() {
        let grant = Access {
            hub: true,
            ..Default::default()
        };
        let mut settings = osd::Settings::default();
        let sources = Catalog {
            power: vec![("private-hwid".into(), "Example".into())],
            ..Default::default()
        };
        let mut item = overlay(&settings, None, &grant);
        sources.fields(&mut item, &settings.default_layout);
        assert!(
            !serde_json::to_string(&item)
                .unwrap()
                .contains("private-hwid")
        );
        let wrong = change(&item, "apply", json!({"battery":"private-hwid"}));
        assert_eq!(
            patch(&mut settings, &grant, &wrong, Some(&sources)),
            Err(Failure::Invalid)
        );
        let path = change(&item, "add", json!({"path":r"C:\app.exe"}));
        assert_eq!(
            patch(&mut settings, &grant, &path, Some(&sources)),
            Err(Failure::Denied)
        );
        let valid = change(
            &item,
            "apply",
            json!({"battery":token("private-hwid"),"visible-key":"5","performance-key":"6"}),
        );
        patch(&mut settings, &grant, &valid, Some(&sources)).unwrap();
        assert_eq!(
            settings.default_layout.battery.as_deref(),
            Some("private-hwid")
        );
        assert_eq!((settings.visibility_key, settings.performance_key), (5, 6));
        let card = overlay(&settings, None, &grant);
        let same = change(&card, "apply", json!({"visible-key":"6"}));
        assert_eq!(
            patch(&mut settings, &grant, &same, Some(&sources)),
            Err(Failure::Invalid)
        );
    }
}
