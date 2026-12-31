use super::{
    content::{Display, Values},
    paint::{Line, Panel, Plot},
    *,
};
use ngine_core::{
    chatmix::{Source, State},
    moments::{self, Failure, Status},
    osd_metrics,
    osd_sources::Snapshot,
    telemetry::Metric,
};
use std::time::Duration;

#[test]
fn game_and_pc_keep_separate_denominators_and_missing_readings() {
    use ngine_core::{
        osd::Scope,
        osd_usage::{Resources, Usage},
    };
    let metrics = osd_metrics::example(&[
        Metric::CpuLoad,
        Metric::Ram,
        Metric::GpuTemp,
        Metric::GpuMemory,
    ]);
    let mut layout = Layout {
        scope: Scope::Both,
        memory_gb: true,
        ..Layout::default()
    };
    let usage = Usage {
        total_ram: Some(16_000_000_000),
        total_vram: Some(8_000_000_000),
        pc: Resources {
            cpu: Some(71.),
            ram: Some(12_000_000_000),
            vram: Some(4_000_000_000),
            ..Default::default()
        },
        game: Resources {
            cpu: Some(0.),
            ram: Some(2_000_000_000),
            ..Default::default()
        },
        ..Default::default()
    };
    let read = |l: &Layout, u: &Usage| {
        performance::lines(l, &metrics, u, &Default::default(), &Default::default(), "")
    };
    let data = read(&layout, &usage);
    assert_eq!(data[1].plot, Plot::Pair("0%".into()));
    assert_eq!(data[1].value, "71%");
    let gb = |n| format!("{} GB", ngine_core::i18n::decimal(n, 2));
    assert_eq!(data[2].plot, Plot::Pair(gb(2.)));
    assert_eq!(data[2].value, gb(12.));
    assert_eq!(data[3].plot, Plot::Pair("—".into()));
    assert_eq!(data[3].value, gb(4.));
    assert_eq!(data[4].label, Metric::GpuTemp.label());
    layout.memory_gb = false;
    let data = read(&layout, &usage);
    assert_eq!(data[2].plot, Plot::Pair("12%".into()));
    assert_eq!(data[2].value, "75%");
    assert_eq!(data[3].value, "50%");
    layout.scope = Scope::Game;
    assert_eq!(read(&layout, &usage)[3].value, "—");
    assert_eq!(
        read(
            &layout,
            &Usage {
                total_ram: Some(0),
                ..usage
            }
        )[1]
        .value,
        "—"
    );
    layout.scope = Scope::Pc;
    layout.memory_gb = true;
    assert_eq!(read(&layout, &usage)[1].value, gb(12.));
}

#[test]
fn frame_columns_do_not_infer_generation_or_invent_frame_times() {
    use ngine_core::{
        osd::FrameMetric,
        osd_metrics::frames::{Series, Stats},
    };
    let layout = Layout {
        frames: FrameMetric::ALL.to_vec(),
        metrics: vec![Metric::Fps],
        ..Default::default()
    };
    let metrics = osd_metrics::example(&layout.metrics);
    let read = |s: &Stats| {
        performance::lines(
            &layout,
            &metrics,
            &Default::default(),
            &Default::default(),
            s,
            "CSV",
        )
    };
    let single = read(&Stats::default());
    assert_eq!(single[0].value, metrics[0].value);
    assert!(single[1..].iter().all(|l| l.value == "—"));
    let mut stats = Stats {
        presented: Series {
            fps: Some(70.),
            low_1: Some(54.),
            ..Default::default()
        },
        displayed: Series {
            fps: Some(140.),
            low_1: Some(96.),
            ..Default::default()
        },
        ..Default::default()
    };
    let unclassified = read(&stats);
    assert!(!unclassified[0].label.contains("FG"));
    assert_eq!(unclassified[0].plot, Plot::Pair("Present".into()));
    assert_eq!(unclassified[3].plot, Plot::Pair("54".into()));
    assert_eq!(unclassified[3].value, "96");
    stats.application = Series {
        fps: Some(61.),
        ..Default::default()
    };
    stats.generated = Some(true);
    let classified = read(&stats);
    assert!(classified[0].label.contains("FG"));
    assert_eq!(classified[1].plot, Plot::Pair("61".into()));
    assert_eq!(classified[1].value, "140");
    assert_eq!(classified[3].plot, Plot::Pair("—".into()));
    assert_eq!(
        performance::example(&layout)[1].plot,
        Plot::Pair("72".into())
    );
}

#[test]
fn full_panel_renders_without_clipping_at_both_scales() {
    use ngine_core::osd::{FrameMetric, Scope};
    let layout = Layout {
        bar: true,
        performance: true,
        frames: FrameMetric::ALL.to_vec(),
        scope: Scope::Both,
        memory_gb: true,
        ..Default::default()
    };
    let panel = content::example(&layout);
    let [width, height] = panel.size();
    let mut painter = paint::Painter::default();
    for scale in [0.6, 2.] {
        let output = painter.draw(
            &panel,
            (width as f64 * scale) as u32,
            (height as f64 * scale) as u32,
        );
        let bottom = output.height() - (21. * scale) as u32;
        assert!(
            (bottom - 3..=bottom + 3)
                .any(|y| (6..output.width() / 2).any(|x| output.get_pixel(x, y)[0] > 100))
        );
        if scale == 2.
            && let Some(path) = std::env::var_os("NGINE_OSD_TEST_PREVIEW")
        {
            output.save(path).unwrap();
        }
    }
}

fn window(pid: u32) -> platform::Window {
    platform::Window {
        hwnd: 2,
        pid,
        started: 3,
        path: r"C:\Games\Demo.exe".into(),
        class: "Game".into(),
        title: String::new(),
    }
}
fn device(id: &str, at: Instant) -> Power {
    Power {
        key: id.into(),
        name: "Nova".into(),
        headset: true,
        value: Battery {
            percent: 0,
            charging: None,
        },
        expires: at + Duration::from_secs(60),
    }
}

#[test]
fn disconnected_twins_zero_percent_and_stale_values_stay_distinct() {
    let now = Instant::now();
    let w = window(17);
    let mut l = Layout::default();
    let all = [device("one", now), device("two", now)];
    let read =
        |list: &[Power], l: &Layout, t| Values::live(Snapshot::default(), list, None, &w, l, t);
    assert!(read(&all, &l, now).power.is_none());
    l.battery = Some("one".into());
    let low = read(&all, &l, now);
    assert!(read(&all[1..], &l, now).power.is_none());
    let mut d = Display::default();
    let active = d.panel(&l, low.clone(), &[], now);
    assert_eq!(active.lines.len(), 1);
    assert!(active.lines[0].value.starts_with("0%"));
    assert!(
        d.panel(&l, low, &[], now + Duration::from_secs(3))
            .lines
            .is_empty()
    );
    let later = now + Duration::from_secs(61);
    let stale = read(&all, &l, later);
    assert!(d.panel(&l, stale.clone(), &[], later).lines.is_empty());
    l.bar = true;
    let bar = d.panel(&l, stale, &[], later);
    assert!(bar.lines[0].value.contains(t!("osd.stale")));
    assert_eq!(bar.lines.iter().filter(|line| line.value == "—").count(), 5);
}

fn mix(balance: i16) -> Values {
    Values {
        devices: Snapshot {
            chatmix: Some(State {
                audio_enabled: true,
                source: Source::Dial,
                balance,
                game: 100,
                chat: 100,
            }),
            ..Snapshot::default()
        },
        ..Values::default()
    }
}

#[test]
fn one_meter_tracks_rapid_adjustments_and_restarts_its_deadline() {
    let l = Layout::default();
    let mut d = Display::default();
    let at = Instant::now();
    assert!(d.panel(&l, mix(1), &[], at).lines.is_empty());
    for i in -100..=100 {
        let now = at + Duration::from_millis((i + 100) as u64 * 10);
        let frame = d.panel(&l, mix(i), &[], now);
        assert_eq!(frame.lines.len(), 1);
        assert_eq!(frame.lines[0].plot, Plot::Balance(i));
        if i == 0 {
            assert_eq!(frame.lines[0].value, "0");
        }
    }
    assert_eq!(
        d.panel(&l, mix(100), &[], at + Duration::from_secs(4))
            .lines
            .len(),
        1
    );
    assert!(
        d.panel(&l, mix(100), &[], at + Duration::from_secs(5))
            .lines
            .is_empty()
    );
}

#[test]
fn headset_and_software_mute_are_independent_and_profile_needs_an_engine() {
    let mut d = Display::default();
    let l = Layout::default();
    let now = Instant::now();
    let mut values = Values::default();
    assert!(d.panel(&l, values.clone(), &[], now).lines.is_empty());
    values.devices.hardware_mic = Some(true);
    values.devices.audio_mic = Some(false);
    values.devices.profiles = vec![
        ("SteelNGine".into(), "FPS".into()),
        ("AudioNGine".into(), "Studio".into()),
    ];
    let frame = d.panel(&l, values, &[], now);
    assert_eq!(
        frame
            .lines
            .iter()
            .map(|line| line.value.as_str())
            .collect::<Vec<_>>(),
        ["FPS", "Studio", t!("osd.muted"), t!("osd.open")]
    );
}

#[test]
fn clips_require_the_same_window_and_saved_notices_do_not_cross_games() {
    let w = window(1);
    let l = Layout::default();
    let mut d = Display::default();
    let now = Instant::now();
    let mut clips = moments::Snapshot {
        target: Some(w.clone()),
        status: Status::Buffering,
        buffered_ms: 30201,
        ..Default::default()
    };
    clips.config.games.push(moments::Game::from_window(&w));
    let live = |c: &moments::Snapshot, w: &platform::Window| {
        Values::live(Snapshot::default(), &[], Some(c), w, &l, now)
    };
    let data = live(&clips, &w);
    assert_eq!(data.clip, Some((Status::Buffering, 30, None)));
    assert_eq!(live(&clips, &window(2)).clip, None);
    clips.error = Some(Failure::Save);
    let failed = d.panel(&l, live(&clips, &w), &[], now);
    assert_eq!(failed.lines[0].value, t!("osd.error"));
    let later = now + Duration::from_secs(5);
    d.saved(later, "Action".into(), t!("moments.saved").into());
    assert_eq!(d.panel(&l, data.clone(), &[], later).lines.len(), 1);
    assert!(
        Display::default()
            .panel(&l, data.clone(), &[], later)
            .lines
            .is_empty()
    );
    assert!(
        d.panel(&l, data, &[], later + Duration::from_secs(3))
            .lines
            .is_empty()
    );
    clips.config.games.clear();
    assert!(live(&clips, &w).clip.is_none());
}

#[test]
fn metric_rows_preserve_shared_readings_and_missing_samples_break_charts() {
    let layout = Layout {
        performance: true,
        frames: Vec::new(),
        ..Default::default()
    };
    let mut d = Display::default();
    let mut metrics = osd_metrics::example(&Metric::ALL);
    let readings = performance::lines(
        &layout,
        &metrics,
        &Default::default(),
        &Default::default(),
        &Default::default(),
        "RTSS",
    );
    metrics.sort_by_key(|r| r.metric != Metric::Fps);
    let panel = d.panel(&layout, Values::default(), &readings, Instant::now());
    assert_eq!(panel.lines.len(), Metric::ALL.len());
    for (row, line) in metrics.iter().zip(&panel.lines) {
        assert_eq!(line.value, row.value);
        assert_eq!(line.plot, Plot::Chart(row.history.clone()));
    }
    let mut frame = Panel::new(&layout);
    let mut row = Line::new("FPS · RTSS", "0", CHAT);
    row.plot = Plot::Chart(vec![Some(0.5), None, Some(0.5)]);
    frame.lines.push(row);
    let mut p = paint::Painter::default();
    let img = p.draw(&frame, 328, 70);
    assert_ne!(img.get_pixel(132, 49), img.get_pixel(180, 49));
    assert_eq!(img.get_pixel(180, 49), img.get_pixel(180, 48));
}

#[test]
fn long_labels_scales_and_both_sides_of_the_dial_fit_the_surface() {
    let mut p = paint::Painter::default();
    for language in [
        include_str!("../../../runtime/i18n/pl/osd.json"),
        include_str!("../../../runtime/i18n/en/osd.json"),
        include_str!("../../../runtime/i18n/de/osd.json"),
        include_str!("../../../runtime/i18n/fr/osd.json"),
    ] {
        let messages: serde_json::Value = serde_json::from_str(language).unwrap();
        for corner in 0..4 {
            let layout = Layout {
                bar: true,
                performance: true,
                corner,
                scale: if corner % 2 == 0 { 60 } else { 200 },
                ..Default::default()
            };
            let mut panel = content::example(&layout);
            panel.lines.push(Line::new(
                "SteelNGine · Très longue étiquette du profil #2",
                messages["osd.headset_mic"].as_str().unwrap(),
                GOOD,
            ));
            for area in [[480, 270], [1280, 720]] {
                let [x, y, w, h] =
                    platform::overlay::preview(area, panel.size(), &placement(&layout)).unwrap();
                assert!(x + w <= area[0] && y + h <= area[1]);
                let image = p.draw(&panel, w, h);
                assert_eq!(image.get_pixel(0, 0)[3], 0);
                assert!(
                    image
                        .pixels()
                        .any(|pixel| pixel[0] > 225 && pixel[3] == 255)
                );
                assert!(
                    image
                        .rows()
                        .all(|mut row| row.next_back().unwrap()[0] < 120)
                );
            }
        }
    }
}
