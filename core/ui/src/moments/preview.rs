//! Fixtures used only by the isolated desktop preview. No window enumeration,
//! audio queries, files or recorder process are required.
use super::*;
use ngine_core::moments::Marker;

pub(super) fn windows() -> Vec<Candidate> {
    ["League of Legends", "Orbit"]
        .into_iter()
        .enumerate()
        .map(|(i, name)| Candidate {
            hwnd: i as isize + 1,
            pid: i as u32 + 10,
            started: 1,
            path: format!(r"C:\Games\{name}\{name}.exe").into(),
            class: format!("GameWindow{i}"),
            title: name.to_string(),
        })
        .collect()
}

pub(super) fn populate(view: &mut Clips) {
    let flag = |name: &str| std::env::args().any(|arg| arg == name);
    if !flag("--clips") || flag("--empty") {
        return;
    }
    view.microphones = vec![("preview".into(), "Studio USB".into())];
    let mut games = Vec::new();
    for candidate in windows() {
        let mut game = Game::from_window(&candidate);
        game.folder = r"C:\Clips".into();
        game.sound = true;
        game.discord = true;
        game.microphone = Some("preview".into());
        games.push(game);
    }
    let mut clips = vec![];
    for (i, game) in games.iter().enumerate() {
        clips.push(Clip {
            id: format!("preview-{i}"),
            game: game.name(),
            session: 123 - i as u64,
            created_ms: 1_775_739_600_000 - i as u64 * 3_600_000,
            duration_ms: 46_000,
            bytes: 46_723_072,
            markers: if i == 0 {
                vec![
                    Marker {
                        kind: Kind::Kill,
                        event_id: 1,
                        router_session: 1,
                        custom_topic: None,
                        at_ms: 30_000,
                    },
                    Marker {
                        kind: Kind::Kill,
                        event_id: 2,
                        router_session: 1,
                        custom_topic: None,
                        at_ms: 36_000,
                    },
                ]
            } else {
                vec![Marker {
                    kind: Kind::Manual,
                    event_id: 0,
                    router_session: 0,
                    custom_topic: None,
                    at_ms: 30_000,
                }]
            },
            pinned: i == 0,
            tracks: if i == 0 {
                game.tracks()
            } else {
                vec![ngine_core::moments::Track::Mix]
            },
            edited: i != 0,
            movie: Default::default(),
            poster: Default::default(),
        });
    }
    let overload = flag("--clip-overload");
    games[0].high = overload;
    if flag("--library") {
        view.tab = Tab::Library;
    }
    if flag("--clip-options") {
        view.tab = Tab::Settings;
    }
    if flag("--clip-editor") {
        let selected = &games[usize::from(flag("--clip-sdk"))];
        view.editor = Editor::Game {
            draft: selected.clone(),
            window: selected.name(),
        };
    }
    view.state = Snapshot {
        performance: Some((
            games[0].clone(),
            ngine_core::moments::Performance {
                target_fps: if overload { 60 } else { 30 },
                elapsed_ms: 60_000,
                fps_tenths: Some(if overload { 417 } else { 300 }),
                bitrate_kbps: Some(if overload { 9851 } else { 5816 }),
                latency_ms: Some(if overload { 657 } else { 22 }),
                encoded: if overload { 3394 } else { 1799 },
                dropped: if overload { 166 } else { 0 },
                repeated: 34,
                pending: if overload { 40 } else { 1 },
                buffer_bytes: 22_618_602,
                overloaded: overload,
                overload_events: u32::from(overload),
            },
        )),
        config: Config {
            games,
            ..Default::default()
        },
        clips: clips.into(),
        status: Status::Buffering,
        game: "League of Legends".into(),
        buffered_ms: 30_000,
        automatic: true,
        ..Default::default()
    };
    view.options = view.state.config.clone();
    if flag("--clip-player") {
        view.open_player("preview-0");
    }
}
