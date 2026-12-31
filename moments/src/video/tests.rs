use super::*;
use encode::{Encoder, sample};
use queue::Queue;

#[test]
fn queue_never_publishes_a_dependent_frame_or_incomplete_audio() -> Result<()> {
    let mut queue = Queue::new(vec![Track::Mix, Track::Game]);
    let fmt = Format {
        width: 320,
        height: 240,
        fps: 30,
        sound: true,
    };
    let packet = |ms, key| Packet {
        pts: ms * MILLIS,
        duration: 10 * MILLIS,
        data: vec![0, 0, 1, if key { 0x65 } else { 0x41 }, 0].into_boxed_slice(),
    };
    assert!(queue.take(fmt, Some(0))?.is_none());
    assert!(queue.push(packet(0, false), None).is_err());
    queue.push(packet(99, true), None)?;
    queue.push(packet(899, false), None)?;
    queue.push(packet(999, true), None)?;
    queue.push(packet(90, false), Some(0))?;
    queue.push(packet(100, false), Some(0))?;
    assert!(queue.take(fmt, None)?.is_none());
    queue.push(packet(1000, false), Some(0))?;
    assert!(queue.take(fmt, None)?.is_none());
    queue.push(packet(100, false), Some(1))?;
    assert!(queue.take(fmt, None)?.is_none());
    queue.push(packet(1000, false), Some(1))?;
    let segment = queue.take(fmt, None)?.unwrap();
    assert_eq!((segment.start_ms, segment.end_ms), (99, 999));
    assert_eq!((segment.video.len(), segment.audio[0].len()), (2, 1));
    let last = queue.take(fmt, Some(1023))?.unwrap();
    assert!(last.video[0].idr());
    assert_eq!((last.start_ms, last.end_ms), (999, 1023));
    assert_eq!(last.audio[0][0].pts, 1000 * MILLIS);
    Ok(())
}

#[test]
fn delayed_encoder_flush_preserves_independent_segments() -> Result<()> {
    let mut queue = Queue::new(Vec::new());
    let fmt = Format {
        width: 320,
        height: 240,
        fps: 30,
        sound: false,
    };
    for frame in 0..87 {
        queue.push(
            Packet {
                pts: frame * SECOND / 30,
                duration: SECOND / 30,
                data: vec![0, 0, 1, if frame % 30 == 0 { 0x65 } else { 0x41 }, 0]
                    .into_boxed_slice(),
            },
            None,
        )?;
    }
    let parts = queue.finish(fmt, 2900)?;
    assert_eq!(
        parts
            .iter()
            .map(|p| (p.start_ms, p.end_ms, p.video.len()))
            .collect::<Vec<_>>(),
        [(0, 1000, 30), (1000, 2000, 30), (2000, 2900, 27)]
    );
    assert!(queue.finish(fmt, 2900)?.is_empty());
    Ok(())
}

pub(crate) fn synthetic_segments(sound: bool) -> Result<Vec<Arc<Segment>>> {
    synthetic_tracks(if sound {
        vec![Track::Mix, Track::Game]
    } else {
        vec![]
    })
}

pub(crate) fn synthetic_tracks(tracks: Vec<Track>) -> Result<Vec<Arc<Segment>>> {
    let fmt = Format {
        width: 320,
        height: 240,
        fps: 30,
        sound: !tracks.is_empty(),
    };
    let runtime = Runtime::new()?;
    let enabled = |t| tracks.contains(&t).then_some(100);
    let mut mixer = crate::audio::Mixer::new(
        enabled(Track::Game),
        enabled(Track::Microphone),
        enabled(Track::Discord),
    );
    let mut recorder = Recorder {
        format: fmt,
        capture: None,
        video: Encoder::new(fmt, true, None)?,
        audio: tracks
            .iter()
            .map(|_| Encoder::new(fmt, false, None))
            .collect::<Result<_>>()?,
        queue: Queue::new(tracks),
        meter: performance::Meter::new(fmt.fps),
        next_frame: 0,
        audio_ms: 0,
        _runtime: runtime,
    };
    let mut segments = Vec::new();
    // Top half gray, bottom half dark. This tests orientation as well as color.
    let mut data = vec![128u8; 320 * 240 * 3 / 2];
    data[320 * 120..320 * 240].fill(32);
    let mut sent_ms = 0;
    for n in 0..87 {
        data[0] = n as u8;
        recorder
            .meter
            .input(n as u64, sent_ms, std::time::Instant::now())?;
        recorder
            .video
            .push(&sample(&data, n * SECOND / 30, SECOND / 30)?)?;
        recorder.next_frame += 1;
        // The real capture clock controls mixer alignment and AAC timestamps.
        // Generate three tones without touching WASAPI or a desktop window.
        let now = (n as u64 + 1) * 1000 / 30;
        let tone = |hz: f64| {
            (sent_ms * 48..now * 48)
                .flat_map(|frame| {
                    let at = std::f64::consts::TAU * hz * frame as f64 / 48000.;
                    [(4000. * at.sin()) as i16; 2]
                })
                .collect::<Vec<_>>()
        };
        let pcm = mixer.mix_tracks(now, &tone(440.), &tone(660.), &tone(880.));
        sent_ms = now;
        recorder.feed_audio(now, &pcm, false)?;
        if let Some(part) = recorder.collect()? {
            segments.push(Arc::new(part));
        }
    }
    segments.extend(recorder.finish(sent_ms)?.into_iter().map(Arc::new));
    assert_eq!(segments.len(), 3);
    assert_eq!(segments[1].start_ms, 1000);
    assert_eq!(segments[1].end_ms, 2000);
    assert_eq!(segments[2].end_ms, 2900);
    assert!(segments.iter().all(|s| s.bytes() > 0 && s.video[0].idr()));
    Ok(segments)
}

fn synthetic_clip(sound: bool) -> Result<()> {
    let _runtime = Runtime::new()?;
    let segments = synthetic_segments(sound)?;
    let output = tempfile::tempdir()?;
    let movie = output.path().join("clip.mp4");
    let poster = output.path().join("poster.jpg");
    save(&segments[1..], &movie, &poster)?;
    let image = image::open(&poster)?.to_rgb8();
    assert!(image.get_pixel(90, 50)[1] > image.get_pixel(90, 175)[1]);
    Ok(())
}

#[test]
fn silent_mp4_starts_at_a_later_keyframe_and_decodes() -> Result<()> {
    synthetic_clip(false)
}

#[test]
fn stereo_mp4_starts_at_a_later_keyframe_and_decodes() -> Result<()> {
    synthetic_clip(true)
}

#[test]
fn separate_aac_tracks() -> Result<()> {
    let _runtime = Runtime::new()?;
    let segments = synthetic_tracks(vec![
        Track::Mix,
        Track::Game,
        Track::Microphone,
        Track::Discord,
    ])?;
    let tmp = tempfile::tempdir()?;
    let mp4 = tmp.path().join("clip.mp4");
    save(&segments[1..], &mp4, &tmp.path().join("poster.jpg"))?;
    let clip = ngine_core::moments::Clip {
        id: "multi".into(),
        game: "synthetic".into(),
        session: 123,
        created_ms: 0,
        duration_ms: 1900,
        bytes: 0,
        markers: vec![],
        pinned: false,
        edited: false,
        tracks: segments[1].tracks.clone(),
        movie: mp4,
        poster: tmp.path().join("poster.jpg"),
    };
    let decoded = ngine_core::moments::player::decode::Audio::open(&clip)?;
    for index in 0..4 {
        let mut gains = [0; 4];
        gains[index] = 100;
        let pcm = decoded.mix(4800, 24000, &gains);
        // Measure the magnitude at each of the three exact test frequencies
        // over 0.5 s, away from the AAC priming and end padding.
        for (i, hz) in [440., 660., 880.].into_iter().enumerate() {
            let (mut x, mut y) = (0., 0.);
            for (n, s) in pcm.iter().step_by(2).enumerate() {
                let (a, b) = (std::f64::consts::TAU * hz * n as f64 / 48000.).sin_cos();
                x += a * f64::from(*s);
                y += b * f64::from(*s);
            }
            let level = x.hypot(y) / 24000.;
            if index == 0 || i + 1 == index {
                assert!(level > 500., "missing tone {hz} on track {index}: {level}");
            } else {
                assert!(level < 50., "leaked tone {hz} on track {index}: {level}");
            }
        }
    }
    Ok(())
}

#[test]
#[ignore = "opens only a temporary test window and captures that HWND using Windows.Graphics.Capture"]
fn isolated_test_window_survives_resize() -> Result<()> {
    use std::time::{Duration, Instant};
    use windows::Win32::{Foundation::HWND, UI::WindowsAndMessaging::*};
    use windows::core::w;
    let _runtime = Runtime::new()?;
    struct TestWindow(HWND);
    impl Drop for TestWindow {
        fn drop(&mut self) {
            // SAFETY: this test is the sole owner of the STATIC window.
            unsafe {
                let _ = DestroyWindow(self.0);
            }
        }
    }
    // SAFETY: the test thread owns this non-activating, white test rectangle.
    let window = TestWindow(unsafe {
        CreateWindowExW(
            WS_EX_NOACTIVATE | WS_EX_TOOLWINDOW,
            w!("STATIC"),
            w!("NGineHub capture test"),
            WS_POPUP | WS_VISIBLE | WINDOW_STYLE(6),
            24,
            24,
            320,
            240,
            None,
            None,
            None,
            None,
        )?
    });
    // SAFETY: paint this test HWND before the first capture, instead of
    // waiting for the main test loop to dispatch its initial WM_PAINT.
    unsafe {
        let _ = windows::Win32::Graphics::Gdi::UpdateWindow(window.0);
    }
    std::thread::sleep(Duration::from_millis(100));
    for high in [false, true] {
        eprintln!("opening isolated HWND, high={high}");
        let mut recorder = Recorder::new(
            window.0.0 as isize,
            high,
            vec![Track::Mix, Track::Game, Track::Microphone],
        )?;
        let mut mixer = crate::audio::Mixer::new(Some(100), Some(80), None);
        let mut segments = Vec::new();
        let start = Instant::now();
        let mut changed = false;
        while start.elapsed() < Duration::from_millis(3300) {
            let at = start.elapsed().as_millis() as u64;
            // SAFETY: dispatch only messages belonging to our test window.
            unsafe {
                let mut msg = MSG::default();
                while PeekMessageW(&mut msg, Some(window.0), 0, 0, PM_REMOVE).as_bool() {
                    let _ = DispatchMessageW(&msg);
                }
                if !changed && at > 1100 {
                    let size = if high { (370, 246) } else { (411, 275) };
                    SetWindowPos(
                        window.0,
                        None,
                        0,
                        0,
                        size.0,
                        size.1,
                        SWP_NOACTIVATE | SWP_NOMOVE | SWP_NOZORDER,
                    )?;
                    changed = true;
                }
            }
            if let Some(segment) = recorder
                .tick(at, &mixer.mix_tracks(at, &[], &[], &[]))
                .with_context(|| format!("tick {at}"))?
            {
                segments.push(Arc::new(segment));
            }
            std::thread::sleep(Duration::from_millis(3));
        }
        for segment in recorder.finish(start.elapsed().as_millis() as u64)? {
            segments.push(Arc::new(segment));
        }
        eprintln!(
            "synthetic HWND, high={high}, segments (start, end, frame count): {:?}",
            segments
                .iter()
                .map(|s| (s.start_ms, s.end_ms, s.video.len()))
                .collect::<Vec<_>>()
        );
        ensure!(segments.len() >= 2, "missing keyframes");
        let output = tempfile::tempdir()?;
        let movie = output.path().join("clip.mp4");
        let poster = output.path().join("poster.jpg");
        save(&segments, &movie, &poster)?;
        let thumb = image::open(&poster)?.to_rgb8();
        let center = thumb.get_pixel(thumb.width() / 2, thumb.height() / 2);
        for (i, s) in segments.iter().enumerate() {
            let file = output.path().join(format!("part-{i}.mp4"));
            save(std::slice::from_ref(s), &file, &poster)?;
            let part = image::open(&poster)?.to_rgb8();
            ensure!(
                part.get_pixel(part.width() / 2, part.height() / 2)[0] > 200,
                "white test surface was not captured in segment {i}"
            );
        }
        ensure!(
            center[0] > 200,
            "white test surface was not captured: {center:?}"
        );
    }
    Ok(())
}
