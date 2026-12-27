use super::*;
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
