use super::super::{Input, Payload, logi_pipe};
use super::*;
use std::time::Duration;

fn project(input: Input) -> Frame {
    let name = format!("Local\\NGineHub.led.{:x}", getrandom::u64().unwrap());
    let writer = Live::open(&name).unwrap();
    let reader = Live::open(&name).unwrap();
    let mut router = Router::default();
    let now = Instant::now();
    router.ingest(input, now, Duration::from_secs(5)).unwrap();
    writer.update(&router, 0, now, 1000);
    assert_eq!(router.events_after(0).count(), 0);
    assert!(reader.read(Source::Auto, View::Action, 1001).is_none());
    let sample = reader.read(Source::Auto, View::Lighting, 1001).unwrap();
    assert_eq!(sample.source, Source::Lightsync);
    sample.frame.unwrap()
}

#[test]
fn lightsync_live_keeps_independent_zones_and_bitmap_in_one_slot() {
    let colors = std::array::from_fn(|i| Some(std::array::from_fn(|j| Rgb(i as u8, j as u8, 201))));
    let frame = Frame::new(21, 6, vec![Rgb(1, 2, 3); 126])
        .unwrap()
        .with_zones(colors);
    let read = project(Input {
        source: Source::Lightsync,
        game: "example".into(),
        stream: 7,
        payload: Payload::Frame(frame.clone()),
    });
    assert_eq!(frame, read);
    assert_eq!(read.zone_color(0, 1.), Some(Rgb(0, 4, 201)));
    assert_eq!(read.zone_color(1, 1.), Some(Rgb(1, 1, 201)));
}

#[test]
#[ignore = "build the x86 and x64 LED clients first; requires a free local LGS endpoint"]
fn lightsync_sdk_process_roundtrip() {
    use std::{
        path::PathBuf,
        process::{Command, Stdio},
        sync::mpsc,
    };
    use windows::Win32::System::RemoteDesktop::ProcessIdToSessionId;
    let bin = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../target/lgs-test");
    let sdk = std::env::var_os("NGINE_LOGITECH_SDK_DIR").map(PathBuf::from);
    let (tx, rx) = mpsc::channel();
    // CI may run without an interactive console. Only bind in this test's
    // session, with the same exclusivity checks as the production listener.
    let mut session = 0;
    unsafe { ProcessIdToSessionId(std::process::id(), &mut session).unwrap() };
    let path = format!(r"\\.\pipe\LGS_LED_SDK-{session:08x}");
    let _listener = logi_pipe::named(&path, move |input, owner| {
        let _ = tx.send((input, owner));
    })
    .expect("LGS endpoint already in use");
    for arch in ["x86", "x64"] {
        for wrapper in std::iter::once(None).chain(sdk.as_ref().map(Some)) {
            let mut cmd = Command::new(bin.join(format!("led_client_{arch}.exe")));
            cmd.arg(bin.join(format!("ngine_led_{arch}.dll")));
            if let Some(dir) = wrapper {
                cmd.arg(dir.join(arch).join("LogitechLedEnginesWrapper.dll"));
            }
            eprintln!(
                "Testing {arch}, original Logitech wrapper = {}",
                wrapper.is_some()
            );
            let mut child = cmd
                .stdin(Stdio::piped())
                .stdout(Stdio::piped())
                .spawn()
                .unwrap();
            let pid = child.id();
            let deadline = Instant::now() + Duration::from_secs(5);
            let accepted = loop {
                let Ok((input, owner)) =
                    rx.recv_timeout(deadline.saturating_duration_since(Instant::now()))
                else {
                    break None;
                };
                if owner.is_none_or(|p| p.pid != pid) {
                    continue;
                }
                if let Payload::Frame(ref f) = input.payload
                    && f.zone_color(1, 1.) == Some(Rgb(0, 0, 255))
                {
                    break Some(input);
                }
            };
            // Closing stdin releases the child. Never leave a client behind.
            drop(child.stdin.take());
            let output = child.wait_with_output().unwrap();
            assert!(output.status.success(), "{arch}: {output:?}");
            assert_eq!(String::from_utf8_lossy(&output.stdout).trim(), "ready");
            let input = accepted.expect("no complete LED SDK frame");
            let stream = input.stream;
            let frame = project(input);
            assert_eq!(frame.pixel(20, 5), Rgb(10, 20, 30));
            assert_eq!(frame.led_key(4), Some(Rgb(0, 255, 0))); // A
            assert_eq!(frame.zone_color(1, 0.), Some(Rgb(255, 0, 0)));
            assert_eq!(frame.zone_color(1, 1.), Some(Rgb(0, 0, 255)));
            let deadline = Instant::now() + Duration::from_secs(3);
            loop {
                let (input, _) = rx
                    .recv_timeout(deadline.saturating_duration_since(Instant::now()))
                    .unwrap();
                if input.stream == stream && matches!(input.payload, Payload::Stop) {
                    break;
                }
            }
        }
    }
}
