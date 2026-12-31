//! Nazwy i stan jednego efektu gry. Stan na żywo pochodzi z klatki
//! aktualnie edytowanej warstwy, a nie z globalnego poziomu GameSense.
use crate::widgets::{GOOD, column, hint, percent, warning};
use gpui::{ParentElement, Styled, rgb};
use ngine_core::{
    desk::{SyncMode, SyncProfile},
    game::{Diagnostics, Sample, Source, Title, Trigger, View},
    t,
};

pub(crate) mod stats;

pub(crate) const SOURCES: [Source; 5] = [
    Source::Auto,
    Source::GameSense,
    Source::Chroma,
    Source::Lightsync,
    Source::Ngine,
];
pub(crate) const VIEWS: [View; 4] = [View::Level, View::Lighting, View::Action, View::Low];

pub(super) fn title_name(key: &str) -> &str {
    match key {
        "" => t!("hub.sync.game_all"),
        name => name,
    }
}

/// The empty title accepts every client. Other entries are optional filters,
/// including a saved filter whose client may already have disconnected.
pub(super) fn titles(saved: Title, live: Diagnostics) -> Vec<Title> {
    let mut titles = vec![Title::default(), saved, Title::from(live.selected.as_str())];
    titles.extend(live.games.iter().map(|name| Title::from(name.as_str())));
    titles.sort_unstable_by(|a, b| a.as_str().cmp(b.as_str()));
    titles.dedup();
    titles
}

pub(crate) fn trigger_name(trigger: Trigger) -> &'static str {
    match trigger {
        Trigger::Any => t!("hub.sync.game_any"),
        Trigger::Kill => t!("hub.sync.game_kill"),
        Trigger::Death => t!("hub.sync.game_death"),
        Trigger::Assist => t!("hub.sync.game_assist"),
    }
}

pub(crate) fn source_name(source: Source) -> &'static str {
    match source {
        Source::Auto => t!("hub.sync.game_auto"),
        Source::GameSense => "GameSense",
        Source::Chroma => "Razer Chroma",
        Source::Lightsync => t!("hub.sync.game_bridge"),
        Source::Ngine => "NGine",
    }
}

pub(crate) fn view_name(view: View) -> &'static str {
    match view {
        View::Level => t!("hub.sync.game_level"),
        View::Lighting => t!("hub.sync.game_lighting"),
        View::Action => t!("hub.sync.game_action"),
        View::Low => t!("hub.sync.game_low"),
    }
}

pub(crate) fn assignment(profile: &SyncProfile) -> String {
    let reaction = match profile.game_view {
        View::Action => trigger_name(profile.game_trigger).to_owned(),
        View::Low => format!("{} · {}%", view_name(View::Low), profile.game_threshold),
        View::Lighting if profile.game_average => t!("hub.sync.game_average").to_owned(),
        view => view_name(view).to_owned(),
    };
    format!(
        "{} · {} · {}",
        title_name(profile.game_title.as_str()),
        source_name(profile.game_source),
        reaction
    )
}

/// Nowy efekt pokazuje kolory z dowolnego źródła. Ponowne kliknięcie
/// kafelka i otwarcie starszego wyglądu zachowują ustawienia.
pub(crate) fn choose(profile: &mut SyncProfile) {
    if profile.mode != SyncMode::Game
        && profile.game_source == Source::GameSense
        && profile.game_view == View::Level
    {
        profile.game_source = Source::Auto;
        profile.game_view = View::Lighting;
    }
    profile.mode = SyncMode::Game;
}

pub(crate) fn set_source(profile: &mut SyncProfile, source: Source) {
    profile.game_source = source;
    if !source.supports(profile.game_view) {
        profile.game_view = View::Lighting;
    }
}

fn reading(view: View, signal: &Sample) -> Option<String> {
    let value = match view {
        View::Level | View::Low => percent(signal.level?),
        View::Lighting if signal.frame.is_some() => view_name(view).to_owned(),
        View::Lighting => format!("{} · {}", view_name(View::Level), percent(signal.level?)),
        View::Action if signal.action => view_name(view).to_owned(),
        _ => return None,
    };
    Some(format!("{} · {value}", source_name(signal.source)))
}

fn names(mask: u8, view: View) -> Option<String> {
    let names = SOURCES
        .into_iter()
        .filter(|&source| {
            source != Source::Auto && source.supports(view) && mask & source.mask() != 0
        })
        .map(source_name)
        .collect::<Vec<_>>();
    (!names.is_empty()).then(|| names.join(", "))
}

fn unavailable(profile: &SyncProfile, blocked: u8) -> Option<String> {
    names(blocked & profile.game_source.mask(), profile.game_view)
}

fn routes(profile: &SyncProfile, live: &Diagnostics, sample: Option<&Sample>) -> (Source, u8) {
    if !profile.game_title.as_str().is_empty() && profile.game_title.as_str() != live.selected {
        return (Source::Auto, 0);
    }
    let level_source = if live.levels & Source::Ngine.mask() != 0 {
        Source::Ngine
    } else {
        Source::GameSense
    };
    let mask = profile.game_source.mask();
    let (preferred, available) = match profile.game_view {
        View::Action => (live.authority(profile.game_trigger), live.active),
        View::Level | View::Low => (level_source, live.levels),
        View::Lighting
            if profile.game_source.allows_level_fallback() && live.pictures & mask == 0 =>
        {
            (level_source, live.pictures | (live.levels & mask))
        }
        View::Lighting => (live.primary, live.pictures),
    };
    let selected = match (profile.game_view, profile.game_source) {
        (View::Action, _) | (_, Source::Auto) => preferred,
        (_, source) => source,
    };
    let source = if let Some(sample) = sample {
        sample.source
    } else if selected != Source::Auto && available & selected.mask() != 0 {
        selected
    } else {
        Source::Auto
    };
    let used = if source == Source::Auto {
        0
    } else {
        source.mask()
    };
    (source, available & !used & !live.blocked)
}

pub(crate) fn status(
    profile: &SyncProfile,
    signal: Option<&Sample>,
    live: &Diagnostics,
) -> gpui::Div {
    let (source, others) = routes(profile, live, signal);
    let mut panel = column().gap_1();
    if !live.selected.is_empty() && profile.game_title.as_str() != live.selected {
        panel = panel.child(
            hint(format!(
                "{} · {}",
                t!("hub.sync.game_active"),
                title_name(&live.selected)
            ))
            .truncate(),
        );
    }
    if let Some(value) = signal.and_then(|sample| reading(profile.game_view, sample)) {
        panel = panel.child(hint(value).text_color(rgb(GOOD)));
    } else {
        if source != Source::Auto {
            panel = panel.child(
                hint(t!("hub.sync.game_primary", source_name(source))).text_color(rgb(GOOD)),
            );
        }
        panel = panel.child(if profile.game_view == View::Action {
            hint(t!("hub.sync.game_wait_action"))
        } else if profile.game_source == Source::Auto
            && matches!(profile.game_view, View::Level | View::Low)
        {
            hint(t!("hub.sync.game_wait_auto", view_name(View::Lighting)))
        } else {
            hint(t!("hub.sync.waiting"))
        });
    }
    if let Some(other) = names(others, profile.game_view) {
        // A connected SDK may carry only colors. Do not promise that it
        // can take over a confirmed action or a manually pinned source.
        let label = if profile.game_view == View::Action
            || profile.game_source != Source::Auto
            || source == Source::Auto
        {
            t!("hub.sync.game_other", other)
        } else {
            t!("hub.sync.game_backup", other)
        };
        panel = panel.child(hint(label));
    }
    if let Some(blocked) = unavailable(profile, live.blocked) {
        panel = panel.child(warning(t!("hub.sync.blocked", blocked)));
    }
    panel
}

#[cfg(test)]
mod tests {
    use super::*;
    use ngine_core::game;

    #[test]
    fn new_choices_use_auto_without_migrating_saved_gamesense_or_other_groups() {
        let mut master = SyncProfile {
            mode: SyncMode::Game,
            ..Default::default()
        };
        choose(&mut master);
        assert_eq!(master.game_source, Source::GameSense);
        let mut group = SyncProfile {
            mode: SyncMode::Solid,
            ..master
        };
        choose(&mut group);
        assert_eq!(group.game_title, Title::default());
        assert_eq!(group.game_source, Source::Auto);
        assert_eq!(group.game_view, View::Lighting);
        for source in SOURCES {
            group.game_view = View::Level;
            set_source(&mut group, source);
            assert!(source.supports(group.game_view));
            let expected = if matches!(source, Source::Chroma | Source::Lightsync) {
                View::Lighting
            } else {
                View::Level
            };
            assert_eq!(group.game_view, expected);
            assert_eq!(group.game_source, source);
            group.game_view = View::Action;
            set_source(&mut group, source);
            assert_eq!(group.game_view, View::Action);
        }
        assert_eq!(master.game_source, Source::GameSense);
        assert_eq!(master.game_view, View::Level);
    }

    #[test]
    fn auto_lists_only_unavailable_inputs_that_support_the_selected_view() {
        let mut profile = SyncProfile::default();
        choose(&mut profile);
        let busy = Source::Lightsync.mask() | Source::Chroma.mask();
        assert_eq!(
            unavailable(&profile, busy).as_deref(),
            Some("Razer Chroma, LIGHTSYNC (LGS)")
        );
        profile.game_view = View::Level;
        assert!(unavailable(&profile, busy).is_none());
        set_source(&mut profile, Source::Chroma);
        assert_eq!(unavailable(&profile, busy).as_deref(), Some("Razer Chroma"));
    }

    #[test]
    fn game_picker_defaults_to_all_games_without_any_client_or_catalogue() {
        let all = Title::default();
        assert_eq!(titles(all, Diagnostics::default()), [all]);
        assert_eq!(title_name(all.as_str()), t!("hub.sync.game_all"));
        let saved = Title::from("offline.exe");
        assert_eq!(titles(saved, Diagnostics::default()), [all, saved]);
    }

    #[test]
    fn game_picker_normalizes_and_deduplicates_detected_selected_and_saved_titles() {
        let live = Diagnostics {
            selected: "Orbit.EXE".into(),
            games: vec![
                "sky racer".into(),
                "ARENA.EXE".into(),
                "arena".into(),
                "C:\\Games\\private.exe".into(),
            ],
            ..Default::default()
        };
        let result = titles("Sky Racer.exe".into(), live);
        assert_eq!(
            result.iter().map(Title::as_str).collect::<Vec<_>>(),
            ["", "arena", "orbit", "sky racer"]
        );
        assert_eq!(title_name(result[2].as_str()), "orbit");
    }

    #[test]
    fn diagnostics_distinguish_backups_from_blocked_sources_and_other_games() {
        let mut profile = SyncProfile {
            mode: SyncMode::Game,
            game_title: "orbit".into(),
            game_source: Source::Auto,
            game_view: View::Lighting,
            ..Default::default()
        };
        let live = Diagnostics {
            selected: "orbit".into(),
            primary: Source::Chroma,
            active: Source::Chroma.mask() | Source::GameSense.mask() | Source::Ngine.mask(),
            pictures: Source::Chroma.mask() | Source::GameSense.mask(),
            levels: Source::GameSense.mask(),
            blocked: Source::Lightsync.mask(),
            owners: [Source::Auto, Source::Ngine, Source::GameSense, Source::Auto],
            ..Default::default()
        };
        assert_eq!(
            routes(&profile, &live, None),
            (Source::Chroma, Source::GameSense.mask())
        );
        assert_eq!(
            unavailable(&profile, live.blocked).as_deref(),
            Some("LIGHTSYNC (LGS)")
        );
        set_source(&mut profile, Source::GameSense);
        assert_eq!(
            routes(&profile, &live, None),
            (Source::GameSense, Source::Chroma.mask())
        );
        set_source(&mut profile, Source::Auto);
        profile.game_view = View::Low;
        assert_eq!(routes(&profile, &live, None), (Source::GameSense, 0));
        assert_eq!(unavailable(&profile, live.blocked), None);
        profile.game_view = View::Action;
        profile.game_trigger = Trigger::Kill;
        assert_eq!(routes(&profile, &live, None).0, Source::Ngine);
        profile.game_trigger = Trigger::Death;
        assert_eq!(routes(&profile, &live, None).0, Source::GameSense);
        profile.game_title = "other".into();
        assert_eq!(routes(&profile, &live, None), (Source::Auto, 0));
    }

    #[test]
    fn game_colors_use_levels_only_without_an_eligible_frame() {
        let mut profile = SyncProfile::default();
        choose(&mut profile);
        let mut live = Diagnostics {
            selected: "unknown".into(),
            levels: Source::GameSense.mask(),
            ..Default::default()
        };
        assert_eq!(routes(&profile, &live, None), (Source::GameSense, 0));
        live.levels |= Source::Ngine.mask();
        assert_eq!(
            routes(&profile, &live, None),
            (Source::Ngine, Source::GameSense.mask())
        );
        live.primary = Source::Chroma;
        live.pictures = Source::Chroma.mask();
        assert_eq!(routes(&profile, &live, None), (Source::Chroma, 0));
        set_source(&mut profile, Source::GameSense);
        assert_eq!(
            routes(&profile, &live, None),
            (Source::GameSense, Source::Chroma.mask())
        );
        set_source(&mut profile, Source::Ngine);
        assert_eq!(
            routes(&profile, &live, None),
            (Source::Auto, Source::Chroma.mask())
        );
    }

    #[test]
    fn group_and_device_descriptions_match_the_saved_reaction() {
        let mut profile = SyncProfile {
            game_title: "orbit".into(),
            game_threshold: 25,
            game_view: View::Low,
            ..Default::default()
        };
        assert!(assignment(&profile).contains("25%"));
        for source in SOURCES {
            profile.game_view = View::Low;
            set_source(&mut profile, source);
            assert_eq!(profile.game_view == View::Low, source.supports(View::Level));
        }
        profile.game_view = View::Action;
        let mut labels = std::collections::HashSet::new();
        for trigger in Trigger::ALL {
            profile.game_trigger = trigger;
            let label = assignment(&profile);
            assert!(label.contains("orbit"));
            assert!(labels.insert(label));
        }
    }

    #[test]
    fn live_value_names_the_selected_producer_and_distinguishes_zero_from_silence() {
        let mut signal = Sample {
            source: Source::GameSense,
            level: Some(0.),
            action: false,
            event_id: 1,
            frame: None,
        };
        assert_eq!(
            reading(View::Level, &signal),
            Some(format!("GameSense · {}", percent(0.)))
        );
        assert_eq!(reading(View::Low, &signal), reading(View::Level, &signal));
        assert!(reading(View::Action, &signal).is_none());
        assert_eq!(
            reading(View::Lighting, &signal),
            Some(format!(
                "GameSense · {} · {}",
                view_name(View::Level),
                percent(0.)
            ))
        );
        signal.level = None;
        assert!(reading(View::Lighting, &signal).is_none());
        signal.action = true;
        assert!(reading(View::Level, &signal).is_none());
        assert!(reading(View::Action, &signal).is_some());
        signal.source = Source::Chroma;
        signal.frame = Some(game::Frame::new(1, 1, vec![Default::default()]).unwrap());
        assert!(
            reading(View::Lighting, &signal)
                .unwrap()
                .contains("Razer Chroma")
        );
    }
}
