use super::*;

#[test]
fn playback_keeps_known_widgets_but_editor_cannot_replace_future_layouts() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("layout.json");
    let source = r#"{"enabled":true,"widgets":[{"kind":"clock"},{"kind":"future"}]}"#;
    std::fs::write(&path, source).unwrap();
    let shown = load_file(&path, true).unwrap();
    assert!(shown.enabled);
    assert_eq!(shown.widgets, [Widget::default()]);
    assert!(read_optional(&path).is_err());
    assert!(publish(path.clone(), &shown, Expected::Same(Some(&shown))).is_err());
    assert_eq!(std::fs::read_to_string(path).unwrap(), source);
}
use std::time::{Duration, Instant};

fn display(width: u32, height: u32) -> Display {
    Display {
        width,
        height,
        round: false,
        mono: false,
    }
}

#[test]
fn legacy_screens_open_as_one_page_and_still_expose_the_selected_canvas() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("screen.json");
    std::fs::write(&path, r#"{"enabled":true,"brightness":60,"background":[7,8,9],"widgets":[{"kind":"text","text":"old"}]}"#).unwrap();
    let mut layout = read(&path).unwrap();
    assert_eq!((layout.active_page, layout.page_count()), (0, 1));
    let legacy = serde_json::to_value(&layout).unwrap();
    for key in ["active_page", "page_name", "other_pages"] {
        assert!(legacy.get(key).is_none());
    }

    layout.page_name = "Łódź".into();
    assert!(layout.add_page("Paris".into()));
    assert!(layout.widgets.is_empty());
    layout.background = [1, 2, 3];
    write(path.clone(), &layout).unwrap();
    let json: serde_json::Value = serde_json::from_slice(&std::fs::read(&path).unwrap()).unwrap();
    assert_eq!(json["background"], serde_json::json!([1, 2, 3]));
    assert_eq!(json["widgets"], serde_json::json!([]));
    assert_eq!(read(&path).unwrap(), layout);
    assert!(layout.select_page(0));
    assert_eq!(layout.page_name, "Łódź");
    assert_eq!(layout.background, [7, 8, 9]);
    assert_eq!(layout.widgets[0].text, "old");
    assert!(layout.enabled);
    assert_eq!(layout.brightness, 60);
}

#[test]
fn pages_keep_their_order_across_selection_copy_move_and_removal() {
    let mut layout = Layout {
        page_name: "A".into(),
        ..Default::default()
    };
    assert!(!layout.remove_page());
    assert!(layout.add_page("B".into()));
    assert!(layout.add_page("C".into()));
    for index in [0, 1, 2, 1, 0] {
        assert!(layout.select_page(index));
        assert_eq!(layout.active_page, index);
        for (i, name) in ["A", "B", "C"].into_iter().enumerate() {
            assert_eq!(layout.page(i).unwrap().name, name);
        }
    }
    assert!(layout.duplicate_page("D".into()));
    assert_eq!(layout.active_page, 1);
    layout.widgets[0].text = "copy".into();
    assert!(layout.page(0).unwrap().widgets[0].text.is_empty());
    assert!(layout.move_page(3));
    assert_eq!(layout.page(3).unwrap().widgets[0].text, "copy");
    assert!(layout.remove_page());
    assert_eq!(layout.page_name, "C");
    assert!(layout.select_page(1));
    assert!(layout.remove_page());
    assert_eq!(layout.page_name, "C");
    assert_eq!(layout.page(0).unwrap().name, "A");
}

#[test]
fn invalid_pages_are_rejected_before_writing_even_when_inactive() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("screen.json");
    let mut layout = Layout::default();
    assert!(!layout.add_page("ą".repeat(65)));
    assert!(!layout.duplicate_page("a\nb".into()));
    for _ in 1..MAX_PAGES {
        assert!(layout.add_page("ą".repeat(64)));
    }
    let original = layout.clone();
    assert!(!layout.add_page(String::new()));
    assert!(!layout.duplicate_page("copy".into()));
    assert!(!layout.move_page(MAX_PAGES));
    assert!(!layout.select_page(usize::MAX));
    assert_eq!(layout, original);
    write(path.clone(), &layout).unwrap();
    layout.other_pages[0].widgets[0].height = 0;
    assert!(write(path.clone(), &layout).is_err());
    assert_eq!(read(&path).unwrap(), original);
    layout = original;
    layout.active_page = MAX_PAGES;
    assert!(!layout.valid());
    assert!(!layout.select_page(0));
    layout.active_page = 0;
    layout.other_pages.push(Page::default());
    assert!(!layout.valid());
}

#[test]
fn thumbnails_and_preview_use_one_canvas_without_changing_the_selection() {
    let panel = display(1, 1);
    let mut layout = Layout {
        widgets: vec![],
        background: [8, 0, 0],
        rotation: 90,
        brightness: 50,
        ..Default::default()
    };
    assert!(layout.add_page("B".into()));
    layout.background = [0, 8, 0];
    let mut renderer = Renderer::default();
    assert_eq!(renderer.render_page(&layout, panel, 0).rgb, [4, 0, 0]);
    assert_eq!(renderer.render_page(&layout, panel, 2), Frame::default());
    assert_eq!(renderer.render(&layout, panel).rgb, [0, 4, 0]);
    let preview = layout.preview();
    assert_eq!(layout.active_page, 1);
    assert_eq!((preview.active_page, preview.page_count()), (0, 1));
    assert_eq!(preview.page(0), layout.page(1));
    assert_eq!(
        renderer.render(&preview, panel),
        renderer.render(&layout, panel)
    );
}

#[test]
fn temporary_content_and_old_projects_cannot_grant_app_access() {
    let old: Layout = serde_json::from_str(r#"{"enabled":true}"#).unwrap();
    assert!(!old.app_content);
    let allow = Layout {
        enabled: true,
        app_content: true,
        ..Default::default()
    };
    assert!(!protected(old.clone(), Some(allow.clone())).app_content);
    assert!(protected(allow.clone(), Some(old.clone())).app_content);
    assert!(
        !protected(
            Layout {
                enabled: false,
                ..allow
            },
            Some(old)
        )
        .app_content
    );
}

#[test]
fn sdk_and_user_layouts_share_only_the_users_protection_and_notification_policy() {
    let user = Layout {
        burn_in_shift: true,
        blank_after: 7,
        notifications: true,
        ..Default::default()
    };
    let sdk = Layout {
        enabled: true,
        rotation: 90,
        ..Default::default()
    };
    let layer = protected(user.clone(), Some(sdk));
    assert!(layer.enabled && layer.burn_in_shift && layer.notifications);
    assert_eq!((layer.blank_after, layer.rotation), (7, 90));
    assert_eq!(protected(user.clone(), None), user);
    assert!(!protected(Layout::default(), Some(layer)).notifications);
    let route = (0..9)
        .map(paint::shift)
        .collect::<std::collections::BTreeSet<_>>();
    assert_eq!(route.len(), 9);
    assert!(route.iter().all(|(dx, dy)| dx.abs() <= 1 && dy.abs() <= 1));
}

#[test]
fn repeated_frames_reuse_the_composition_and_removed_text_leaves_no_trace() {
    let panel = display(128, 40);
    let mut scene = Layout {
        widgets: vec![Widget {
            kind: Kind::Text,
            text: "A1".into(),
            width: 490,
            ..Default::default()
        }],
        ..Default::default()
    };
    let mut renderer = Renderer::default();
    let initial = renderer.render(&scene, panel);
    assert!(initial.rgb.iter().any(|&value| value > 0));
    assert!(
        paint::fallback("Łódź 12:15", 128, 40)
            .as_raw()
            .iter()
            .any(|&v| v > 0)
    );
    assert_eq!(renderer.render(&scene, panel), initial);
    assert_eq!(renderer.updates, 1);
    scene.widgets[0].x = 500;
    let moved = renderer.render(&scene, panel);
    assert_eq!(moved, Renderer::default().render(&scene, panel));
    assert_eq!(renderer.updates, 2);
    scene.widgets.clear();
    let cleared = renderer.render(&scene, panel);
    assert!(cleared.rgb.iter().all(|n| *n == 0));
    assert_eq!(renderer.updates, 3);
}

#[test]
fn leases_expire_even_if_the_client_dies_and_never_touch_the_saved_layout() {
    let dir = tempfile::tempdir().unwrap();
    let saved = dir.path().join("unit.json");
    let other = saved.with_extension("live.json");
    let layout = Layout {
        enabled: true,
        rotation: 90,
        ..Default::default()
    };
    let takeover = Layout {
        enabled: true,
        brightness: 22,
        ..Default::default()
    };
    write(saved.clone(), &layout).unwrap();
    write(other.clone(), &takeover).unwrap();
    let modified = other.metadata().unwrap().modified().unwrap();
    assert_eq!(
        lease(&other, modified + Duration::from_millis(7999)),
        Some(takeover)
    );
    assert_eq!(lease(&other, modified + Duration::from_secs(8)), None);
    assert_eq!(lease(&other, modified - Duration::from_secs(1)), None);
    assert_eq!(read(&saved).unwrap(), layout);
}
#[test]
fn conditional_saves_distinguish_absence_and_protect_damaged_projects() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("layout.json");
    let old = Layout::default();
    let edited = Layout {
        brightness: 43,
        ..Layout::default()
    };
    let save = |expected, proposed| publish(path.clone(), proposed, Expected::Same(expected));
    assert!(!save(Some(&old), &edited).unwrap());
    assert!(!path.exists());
    assert!(save(None, &old).unwrap());
    assert!(!save(None, &edited).unwrap());
    assert_eq!(read(&path).unwrap(), old);
    assert!(save(Some(&old), &edited).unwrap());
    assert!(!save(Some(&old), &old).unwrap());
    assert_eq!(read(&path).unwrap(), edited);
    std::fs::write(&path, "broken").unwrap();
    assert!(save(None, &old).is_err());
    assert!(save(Some(&edited), &old).is_err());
    assert_eq!(std::fs::read_to_string(&path).unwrap(), "broken");
}

#[test]
fn concurrent_editors_cannot_both_replace_the_same_revision() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("layout.json");
    let before = Layout::default();
    write(path.clone(), &before).unwrap();
    let ready = std::sync::Barrier::new(2);
    let results = std::thread::scope(|scope| {
        let save = |brightness| {
            let layout = Layout {
                brightness,
                ..Layout::default()
            };
            ready.wait();
            publish(path.clone(), &layout, Expected::Same(Some(&before))).unwrap()
        };
        let one = scope.spawn(move || save(31));
        let two = scope.spawn(move || save(67));
        (one.join().unwrap(), two.join().unwrap())
    });
    assert_ne!(results.0, results.1);
    assert_eq!(
        read(&path).unwrap().brightness,
        if results.0 { 31 } else { 67 }
    );
}

#[test]
fn malformed_widgets_fail_before_the_original_is_replaced() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("screen.json");
    let mut layout = Layout::default();
    write(path.clone(), &layout).unwrap();
    layout.widgets[0].x = 1000;
    assert!(write(path.clone(), &layout).is_err());
    assert_eq!(read(&path).unwrap(), Layout::default());
    layout.widgets = vec![Widget::new(Kind::Media); 5];
    assert!(!layout.valid());
    layout.widgets.clear();
    layout.brightness = 101;
    assert!(!layout.valid());
    assert!(!display(u32::MAX, 8).valid());
    assert!(
        Renderer::default()
            .render(&layout, display(16, 16))
            .rgb
            .is_empty()
    );
}
#[test]
fn round_mask_and_brightness_use_physical_pixels() {
    let display = Display {
        round: true,
        ..display(8, 8)
    };
    let layout = Layout {
        background: [255, 40, 120],
        brightness: 50,
        widgets: vec![],
        ..Default::default()
    };
    let image = Renderer::default().render(&layout, display);
    assert_eq!(&image.rgb[..3], &[0, 0, 0]);
    assert_eq!(&image.rgb[108..111], &[128, 20, 60]);
    assert_eq!(image.rgb.len(), 8 * 8 * 3);
}
#[test]
fn mono_dithers_half_brightness_instead_of_losing_the_image() {
    let display = Display {
        mono: true,
        ..display(4, 4)
    };
    let layout = Layout {
        background: [128; 3],
        widgets: vec![],
        ..Default::default()
    };
    let pixels = Renderer::default().render(&layout, display).mono();
    assert_eq!(pixels.len(), 16);
    assert_eq!(pixels.iter().filter(|&&b| b == 255).count(), 8);
    assert_eq!(pixels.iter().filter(|&&b| b == 0).count(), 8);
}

#[test]
fn local_photo_alpha_blends_and_rotation_keeps_wire_dimensions() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("alpha.png");
    let mut input = image::RgbaImage::from_pixel(2, 1, image::Rgba([255, 0, 0, 128]));
    input.put_pixel(1, 0, image::Rgba([0, 255, 0, 255]));
    input.save(&path).unwrap();
    let photo = Widget {
        text: path.to_string_lossy().into(),
        ..Widget::new(Kind::Media)
    };
    let layout = Layout {
        rotation: 90,
        background: [0, 0, 255],
        widgets: vec![photo],
        ..Default::default()
    };
    let mut renderer = Renderer::default();
    let deadline = Instant::now() + Duration::from_secs(5);
    loop {
        let frame = renderer.render(&layout, display(1, 2));
        if frame.rgb[0] != 0 {
            assert_eq!(frame.rgb, [128, 0, 127, 0, 255, 0]);
            assert_eq!((frame.width, frame.height), (1, 2));
            break;
        }
        assert!(!renderer.media_failed(&layout.widgets[0].text));
        assert!(Instant::now() < deadline);
        std::thread::sleep(Duration::from_millis(5));
    }
}

#[test]
fn gifs_keep_both_frames_instead_of_showing_only_the_first() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("example.gif");
    {
        let mut gif = image::codecs::gif::GifEncoder::new(std::fs::File::create(&path).unwrap());
        for pixel in [[255, 0, 0, 255], [0, 255, 0, 255]] {
            let frame = image::RgbaImage::from_pixel(1, 1, image::Rgba(pixel));
            gif.encode_frame(image::Frame::from_parts(
                frame,
                0,
                0,
                image::Delay::from_numer_denom_ms(80, 1),
            ))
            .unwrap();
        }
    }
    let layout = Layout {
        widgets: vec![Widget {
            text: path.to_string_lossy().into(),
            ..Widget::new(Kind::Media)
        }],
        ..Default::default()
    };
    let mut renderer = Renderer::default();
    let mut saw = [false, false];
    let deadline = Instant::now() + Duration::from_secs(5);
    while !saw.iter().all(|b| *b) {
        let frame = renderer.render(&layout, display(1, 1));
        saw[0] |= frame.rgb == [255, 0, 0];
        saw[1] |= frame.rgb == [0, 255, 0];
        assert!(!renderer.media_failed(&layout.widgets[0].text));
        assert!(Instant::now() < deadline);
        std::thread::sleep(Duration::from_millis(10));
    }
}

#[test]
fn missing_inputs_are_not_measured_zeroes() {
    let data = telemetry::Snapshot::default();
    assert_eq!(data.value(&Widget::new(Kind::GpuLoad)), "GPU —");
    assert_eq!(data.value(&Widget::new(Kind::Fps)), "FPS —");
    let data = telemetry::Snapshot {
        cpu: Some(0.),
        cpu_temp: Some(68.7),
        track: Some("Żółć".into()),
        ..Default::default()
    };
    assert_eq!(data.value(&Widget::new(Kind::CpuLoad)), "CPU 0%");
    assert_eq!(data.value(&Widget::new(Kind::CpuTemp)), "CPU 69°C");
    assert_eq!(data.value(&Widget::new(Kind::Track)), "Żółć");
}

#[test]
fn the_same_scene_is_tinted_on_lcd_and_crisp_on_mono() {
    let widget = Widget {
        kind: Kind::Motion(crate::oled::Scene::Cube),
        color: [8, 71, 244],
        ..Default::default()
    };
    let layout = Layout {
        widgets: vec![widget],
        ..Default::default()
    };
    let profile = display(128, 64);
    let color = Renderer::default().render(&layout, profile);
    let mono = Renderer::default().render(
        &layout,
        Display {
            mono: true,
            ..profile
        },
    );
    assert!(color.rgb.as_chunks::<3>().0.contains(&[8, 71, 244]));
    for (a, b) in color
        .rgb
        .as_chunks::<3>()
        .0
        .iter()
        .zip(mono.rgb.as_chunks::<3>().0.iter())
    {
        if *a == [0; 3] {
            assert_eq!(*b, [0; 3])
        } else {
            assert_eq!(*a, [8, 71, 244]);
            assert_eq!(*b, [255; 3])
        }
    }
    let encoded = serde_json::to_string(&layout).unwrap();
    assert_eq!(serde_json::from_str::<Layout>(&encoded).unwrap(), layout);
}

#[test]
fn mono_dithers_a_real_image_without_quantising_the_lcd_preview() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("dither.png");
    image::RgbImage::from_pixel(8, 8, image::Rgb([128; 3]))
        .save(&path)
        .unwrap();
    let layout = Layout {
        widgets: vec![Widget {
            text: path.to_string_lossy().into(),
            ..Widget::new(Kind::Media)
        }],
        ..Default::default()
    };
    let mut renderer = Renderer::default();
    let deadline = Instant::now() + Duration::from_secs(5);
    let lcd = display(8, 8);
    loop {
        let color = renderer.render(&layout, lcd);
        if color.rgb[0] != 0 {
            assert!(color.rgb.iter().all(|c| *c == 128));
            let mono = renderer.render(&layout, Display { mono: true, ..lcd });
            assert!(mono.rgb.iter().all(|&c| c == 0 || c == 255));
            assert_eq!(mono.mono().iter().filter(|&&c| c > 0).count(), 32);
            break;
        }
        assert!(!renderer.media_failed(&layout.widgets[0].text));
        assert!(Instant::now() < deadline);
        std::thread::sleep(Duration::from_millis(5));
    }
}

#[test]
fn every_scene_uses_the_same_renderer_and_respects_the_widget_rectangle() {
    let mut renderer = Renderer::default();
    for scene in crate::oled::Scene::ALL.map(|(scene, _)| scene) {
        let widget = Widget {
            x: 250,
            y: 250,
            width: 500,
            height: 500,
            ..Widget::new(Kind::Motion(scene))
        };
        let layout = Layout {
            widgets: vec![widget],
            ..Default::default()
        };
        let frame = renderer.render(&layout, display(192, 96));
        assert_eq!(frame.rgb.len(), 192 * 96 * 3);
        for (i, pixel) in frame.rgb.as_chunks::<3>().0.iter().enumerate() {
            if !(48..144).contains(&(i % 192)) || !(24..72).contains(&(i / 192)) {
                assert_eq!(*pixel, [0; 3], "{scene:?}");
            }
        }
    }
}

#[test]
fn monochrome_inversion_and_cached_colour_gradient_follow_the_canvas() {
    let mut renderer = Renderer::default();
    let mut layout = Layout {
        widgets: vec![Widget::new(Kind::Gradient)],
        ..Default::default()
    };
    let lcd = display(128, 64);
    let first = renderer.render(&layout, lcd);
    assert_ne!(&first.rgb[..3], &first.rgb[first.rgb.len() - 3..]);
    assert_eq!(renderer.render(&layout, lcd), first);
    assert_eq!(renderer.updates, 1);
    layout.widgets[0].kind = Kind::Analog;
    layout.background = [255; 3];
    layout.widgets[0].color = [0; 3];
    let mono = renderer.render(&layout, Display { mono: true, ..lcd });
    assert!(mono.rgb.contains(&0));
    assert!(mono.rgb.contains(&255));
}

#[test]
fn existing_engine_inputs_share_a_clock_and_stale_sources_are_not_synthetic() {
    use crate::oled::{Live, Track};
    let now = Instant::now();
    let mut live = Live {
        track: Some(Track {
            title: "Album".into(),
            artist: "Zespół".into(),
            position: 62.,
            length: 222.,
        }),
        ..Live::default()
    };
    live.stats.cpu = 0.25;
    let feeds = Feeds {
        stats: Some(now),
        music: Some(now),
        ..Feeds::default()
    };
    let widgets = [
        Kind::CpuGraph,
        Kind::Track,
        Kind::Artist,
        Kind::TrackBar,
        Kind::TrackTime,
    ]
    .map(Widget::new);
    let sample = telemetry::Snapshot::current(&widgets, Some((&live, feeds)));
    assert_eq!(sample.sampled, Some(now));
    assert_eq!(sample.cpu, Some(25.));
    assert_eq!(sample.track.as_deref(), Some("Album"));
    assert_eq!(sample.artist.as_deref(), Some("Zespół"));
    assert_eq!(sample.value(&widgets[4]), "1:02 / 3:42");
    let old = now.checked_sub(Duration::from_secs(8));
    let feeds = Feeds {
        stats: old,
        music: old,
        ..feeds
    };
    let sample = telemetry::Snapshot::current(&widgets, Some((&live, feeds)));
    assert!(sample.cpu.is_none() && sample.track.is_none() && sample.length.is_none());
    assert_eq!(sample.value(&widgets[4]), "—");
}

#[test]
fn custom_display_requests_only_the_visible_pages_sources() {
    use crate::oled::{Source, SpectrumStyle};
    let mut layout = Layout {
        widgets: vec![Widget::new(Kind::Instrument(Instrument::Bar(Source::Mic)))],
        other_pages: vec![Page {
            widgets: vec![
                Widget::new(Kind::TrackTime),
                Widget::new(Kind::Instrument(Instrument::Spectrum(SpectrumStyle::Bars))),
                Widget::new(Kind::Instrument(Instrument::Graph(Source::Memory))),
            ],
            ..Default::default()
        }],
        ..Default::default()
    };
    assert_eq!(layout.demand(), Demand::default());
    assert!(layout.select_page(1));
    assert_eq!(
        layout.demand(),
        Demand {
            music: true,
            stats: true,
            gpu: false,
            sound: true,
            animated: true,
            keys: false
        }
    );
    // Bibliotekę sterownika budzi dopiero widżet karty graficznej.
    for kind in [
        Kind::GpuTemp,
        Kind::Instrument(Instrument::Graph(Source::GpuMemory)),
    ] {
        let demand = Layout {
            widgets: vec![Widget::new(kind)],
            ..Default::default()
        }
        .demand();
        assert!(demand.stats && demand.gpu);
    }
    assert!(layout.select_page(0));
    assert_eq!(layout.demand(), Demand::default());
}

#[test]
fn all_legacy_templates_keep_their_visible_instruments() {
    use crate::oled::{self, Live};
    for area in [oled::STATION, oled::KEYBOARD] {
        let pages = oled::templates(area);
        for page in pages {
            let expected = page.items.len();
            // The built-in image template has no file until the user picks one.
            let has_content = page.items.iter().any(|item| {
                !matches!(&item.kind, oled::Kind::Image { path, .. } if path.as_os_str().is_empty())
            });
            let old = oled::Display {
                pages: vec![page],
                // This fixture checks visible content, independent of how
                // long the machine running the tests has been idle.
                sleep: 0,
                ..Default::default()
            };
            let (layout, skipped) = import::import_oled(&old, area).unwrap();
            assert_eq!(skipped, 0, "{}", layout.page_name);
            assert_eq!(layout.widgets.len(), expected);
            let mut renderer = Renderer::default();
            let display = Display {
                mono: true,
                ..display(area.0 as u32, area.1 as u32)
            };
            let feeds = Feeds {
                stats: Some(Instant::now()),
                music: Some(Instant::now()),
                mic: true,
                mix: true,
                keys: true,
                ..Default::default()
            };
            let shown = renderer.render_live(&layout, display, &Live::example(), feeds);
            assert_eq!(shown.rgb.len(), area.0 * area.1 * 3);
            assert_eq!(
                shown.rgb.contains(&255),
                has_content,
                "{}",
                layout.page_name
            );
        }
    }
}
#[test]
fn oled_protection_applies_to_the_first_lease_without_changing_lcd_defaults() {
    let first = initial("steelseries-oled:sample");
    let actual = protected(first, Some(Layout::default()));
    assert!(actual.burn_in_shift);
    assert_eq!(actual.blank_after, 10);
    assert_eq!(initial("lcd:sample"), Layout::default());
}
