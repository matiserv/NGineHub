use super::*;
use std::io::Write;

#[test]
fn application_and_display_times_are_independent_even_inside_partial_pipe_writes() {
    let mut stream = Stream::default();
    let data = concat!(
        "\u{feff}Application,ProcessID,SwapChainAddress,FrameType,FrameTime,DisplayedTime\r\n",
        "\"arena, DX12\",11,0xab,Application,15,7\r\n",
        "\"arena, DX12\",11,0xab,Intel XeSS-FG,0,8\r\n",
        "different.exe,12,0xab,Application,1,1\r\n",
        "arena.exe,11,0xff,Application,1,1\r\n",
        "arena.exe,11,0xab,Application,20,NA\r\n",
        "arena.exe,11,0xab,Application,10,5\r\n",
        "arena.exe,11,0xab,AMD AFMF,0,5\r\n",
        "arena.exe,11,0xab,AMD AFMF,0,5\r\n",
        "arena.exe,11,0xab,Application,10,5"
    );
    for chunk in data.as_bytes().chunks(7) {
        stream.push(11, chunk);
    }
    let stats = stream.stats();
    assert_eq!(stats.application.times_ms, [15., 20., 10.]);
    assert_eq!(stats.displayed.times_ms, [7., 8., 5., 5., 5.]);
    assert_eq!(stats.application.fps, Some(3000. / 45.));
    assert_eq!(stats.displayed.fps, Some(5000. / 30.));
    assert_eq!(stats.generated, Some(true));
    assert_eq!(stats.application.low_1, None);
    assert_eq!(stats.presented, Series::default());
    stream.push(11, b"\n");
    assert_eq!(stream.stats().application.times_ms.len(), 4);
    stream.push(22, b"arena.exe,11,0xab,Application,10,5\n");
    assert_eq!(stream.stats(), Stats::default());
}

#[test]
fn presentmon_v3_uses_the_app_clock_and_display_change_without_guessing_a_ratio() {
    let mut stream = Stream::default();
    stream.push(17, concat!(
        "Application,ProcessID,FrameType,MsBetweenPresents,MsBetweenDisplayChange,MsBetweenAppStart\n",
        "a.exe,17,Application,7,5,17\n",
        "a.exe,17,AMD FSR-FG,8,6,0\n",
        "a.exe,17,Application,8,15,16\n",
        "a.exe,17,Application,10,NA,20\n",
    ).as_bytes());
    let stats = stream.stats();
    assert_eq!(stats.application.times_ms, [17., 16., 20.]);
    assert_eq!(stats.displayed.times_ms, [5., 6., 15.]);
    assert_eq!(stats.generated, Some(true));
    stream.push(17, b"a.exe,17,NotSet,5,4,0\n");
    assert_eq!(stream.stats().application, Series::default());
}

#[test]
fn legacy_logs_distinguish_drops_and_preserve_unclassified_present_times() {
    let mut stream = Stream::default();
    stream.push(
        11,
        b"ProcessID,Dropped,msBetweenDisplayChange,msBetweenPresents\n11,1,4,12\n11,0,8,6\n",
    );
    let stats = stream.stats();
    assert_eq!(stats.presented.times_ms, [12., 6.]);
    assert_eq!(stats.displayed.times_ms, [8.]);
    assert_eq!(stats.application.fps, None);
    assert_eq!(stats.generated, None);
    let mut stream = Stream::default();
    stream.push(
        11,
        b"FrameType,msBetweenPresents\nApplication,3\nGenerated,6\nApplication,7\n",
    );
    assert_eq!(stream.stats().application.times_ms, [13.]);
    assert_eq!(stream.stats().displayed.fps, None);
}

#[test]
fn frametime_low_is_a_slowest_tail_mean_and_not_the_p99_boundary() {
    let mut stream = Stream::default();
    stream.push(5, b"FrameTime\n");
    stream.push(5, "10\n".repeat(99).as_bytes());
    let first = stream.stats();
    assert_eq!(first.presented.low_1, None);
    assert_eq!(first.presented.p99_ms, None);
    stream.push(5, b"20\n");
    assert_eq!(stream.stats().presented.low_1, Some(50.));
    stream.push(5, "10\n".repeat(890).as_bytes());
    stream.push(5, "20\n".repeat(9).as_bytes());
    assert_eq!(stream.stats().presented.low_01, None);
    stream.push(5, b"100\n");
    let row = stream.stats().presented;
    assert_eq!(row.times_ms.len(), 1000);
    assert_eq!(row.low_1, Some(10_000. / 280.));
    assert_eq!(row.low_01, Some(10.));
    assert_eq!(row.p99_ms, Some(20.));
    assert_eq!(row.avg_ms, Some(10.19));
    assert_eq!(row.fps, Some(82.));
}

#[test]
fn window_expires_and_is_bounded_by_elapsed_frame_time() {
    let mut stream = Stream::default();
    stream.push(1, b"FrameTime,DisplayedTime,FrameType\n");
    stream.push(1, b"20,20,Generated\n");
    stream.push(1, "10,10,Application\n".repeat(6010).as_bytes());
    let stats = stream.stats();
    assert_eq!(stats.generated, Some(false));
    assert_eq!(stats.displayed.times_ms.len(), 6000);
    assert_eq!(stats.application.times_ms.len(), 6000);
    assert_eq!(stats.application.fps, Some(100.));
    stream.displayed.last = Some(Instant::now() - FRESH);
    stream.application.last = Some(Instant::now() - FRESH);
    assert_eq!(stream.stats(), Stats::default());
}

#[test]
fn measured_game_and_display_lows_use_their_own_frame_series() {
    let mut stream = Stream::default();
    stream.push(9, b"FrameType,FrameTime,DisplayedTime\n");
    let pairs = "Application,16,6\nGenerated,0,9\n".repeat(999);
    stream.push(9, pairs.as_bytes());
    stream.push(9, b"Application,48,20\nGenerated,0,15\n");
    let both = stream.stats();
    assert_eq!(both.application.times_ms.len(), 1000);
    assert_eq!(both.displayed.times_ms.len(), 2000);
    assert_eq!(both.generated, Some(true));
    assert_eq!(both.application.low_01, Some(1000. / 48.));
    assert_eq!(both.displayed.low_01, Some(2000. / 35.));
    assert_eq!(both.application.low_1, Some(10000. / 192.));
    assert_eq!(both.displayed.low_1, Some(20000. / 197.));
    assert_eq!(both.application.p99_ms, Some(16.));
    assert_eq!(both.displayed.p99_ms, Some(9.));
}

#[test]
fn unavailable_inputs_and_pure_fps_never_invent_extra_measurements() {
    let mut stream = Stream::default();
    stream.push(1, b"FPS\n144\n288\n");
    assert_eq!(stream.stats(), Stats::default());
    stream.push(
        1,
        b"FrameTime,DisplayedTime,FrameType\nNA,0,Generated\nNaN,inf,Application\n-1,0,Generated\n",
    );
    assert_eq!(stream.stats(), Stats::default());
    stream.push(1, b"12,14,Unknown\n");
    let stats = stream.stats();
    assert_eq!(stats.application.fps, None);
    assert_eq!(stats.generated, None);
    assert_eq!(stats.displayed.times_ms, [14.]);
}

#[test]
fn appended_logs_do_not_replay_and_rotation_does_not_combine_games() {
    let tmp = tempfile::tempdir().unwrap();
    let path = tmp.path().join("arena.csv");
    std::fs::write(&path, "ProcessID,FrameTime\n5,20\n5,").unwrap();
    let mut log = Log::default();
    let first = log.poll(5, &path).unwrap().1;
    assert_eq!(first.presented.times_ms, [20.]);
    assert_eq!(log.poll(5, &path).unwrap().1, first);
    std::fs::OpenOptions::new()
        .append(true)
        .open(&path)
        .unwrap()
        .write_all(b"10\n")
        .unwrap();
    assert_eq!(log.poll(5, &path).unwrap().1.presented.times_ms, [20., 10.]);
    std::fs::write(&path, "PID,FrameTime\n5,15\n").unwrap();
    assert_eq!(log.poll(5, &path).unwrap().1.presented.times_ms, [15.]);
    std::fs::write(&path, "PID,FrameTime\n4,2\n").unwrap();
    assert!(log.poll(5, &path).is_none());
}
