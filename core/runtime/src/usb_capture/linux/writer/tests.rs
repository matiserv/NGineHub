//! Zamiast `pkexec` i pomocnika występuje skrypt powłoki, a zamiast jądra
//! potok. Uprawnień nic tu nie potrzebuje.

use std::collections::VecDeque;
use std::fs;
use std::io::{PipeReader, PipeWriter, Read, Write};
use std::os::fd::{AsFd, BorrowedFd};
use std::path::Path;

use ngine_usbmon::abi::{Packet, Stats};
use ngine_usbmon::device::Device;

use super::super::super::pcap::{LINK_USBMON, file_header};
use super::super::super::sieve::Sieve;
use super::super::super::tests::{packet, until};
use super::super::super::{Capture, Limits, Phase, Stream, launch};
use super::*;

struct Scene {
    folder: tempfile::TempDir,
    capture: Capture,
    stream: Stream,
}

fn start(writer: impl Writer, folder: tempfile::TempDir) -> Scene {
    let sieve = Sieve::new(1, 9);
    let (capture, stream) = launch(writer, sieve, || true, Limits::default(), |_| {}).unwrap();
    Scene {
        folder,
        capture,
        stream,
    }
}

/// Między `fork` a `exec` potomek trzyma kopie wszystkich deskryptorów, więc
/// także blokady plików z sąsiednich testów. Dziesiątki skryptów psułyby te
/// testy, dlatego mają osobny proces, uruchamiany raz.
#[test]
fn scripts_pass_in_their_own_process() {
    let output = Command::new(std::env::current_exe().unwrap())
        .args(["--ignored", "usb_capture::linux::writer::tests::"])
        .output()
        .unwrap();
    let text = String::from_utf8_lossy(&output.stdout);
    assert!(output.status.success(), "{text}");
    assert!(text.contains("ok. 6 passed"), "{text}");
}

/// `$1` to katalog z plikiem `pcap`: nagłówkiem i jednym zdarzeniem.
fn script(text: &str) -> Scene {
    let folder = tempfile::tempdir().unwrap();
    let data = [
        &file_header(LINK_USBMON)[..],
        &packet(LINK_USBMON, 1, 9, 1, b"abc"),
    ]
    .concat();
    fs::write(folder.path().join("pcap"), data).unwrap();
    let mut command = Command::new("/bin/sh");
    command.args(["-c", text, "sh"]).arg(folder.path());
    start(Helper::new(command), folder)
}

impl Scene {
    fn finish(mut self) -> (Finish, Vec<u8>, Option<u64>) {
        let mut data = Vec::new();
        self.stream.read_to_end(&mut data).unwrap();
        let progress = self.capture.progress();
        let Phase::Finished(finish) = progress.phase else {
            panic!("{progress:?}");
        };
        drop(self.folder);
        (finish, data, progress.lost)
    }

    fn sample(&self) -> Vec<u8> {
        fs::read(self.folder.path().join("pcap")).unwrap()
    }
}

#[test]
#[ignore = "Uruchamia go `scripts_pass_in_their_own_process`"]
fn a_recording_ends_with_the_closed_input_and_reports_lost_events() {
    let scene = script(r#"cat "$1/pcap"; echo "lost 0" >&2; echo "lost 7" >&2; read -r _"#);
    until(&scene.capture, |progress| {
        progress.packets == 1 && progress.lost == Some(7)
    });
    let sample = scene.sample();
    scene.capture.stop();
    assert_eq!(scene.finish(), (Finish::Stopped, sample, Some(7)));
}

#[test]
#[ignore = "Uruchamia go `scripts_pass_in_their_own_process`"]
fn cancelling_an_idle_recording_is_quick_and_leaves_no_process() {
    let attempt = || {
        let scene = script(r#"echo $$ > "$1/pid"; cat "$1/pcap"; read -r _"#);
        until(&scene.capture, |progress| progress.packets == 1);
        let id = fs::read_to_string(scene.folder.path().join("pid")).unwrap();
        std::thread::sleep(Duration::from_millis(150));
        let start = Instant::now();
        scene.capture.cancel();
        assert_eq!(scene.finish().0, Finish::Cancelled);
        assert!(!Path::new("/proc").join(id.trim()).exists());
        start.elapsed()
    };
    // Liczy się najlepsza próba, bo komputer z testami bywa zajęty.
    let best = (0..5).map(|_| attempt()).min().unwrap();
    assert!(best < Duration::from_millis(150), "{best:?}");
}

#[test]
#[ignore = "Uruchamia go `scripts_pass_in_their_own_process`"]
fn an_unanswered_question_is_withdrawn_at_once() {
    // Tak zachowuje się `pkexec` przed zgodą: nie czyta wejścia.
    let scene = script(r#"echo $$ > "$1/pid"; exec sleep 30"#);
    let path = scene.folder.path().join("pid");
    while fs::read_to_string(&path)
        .unwrap_or_default()
        .trim()
        .is_empty()
    {
        std::thread::sleep(Duration::from_millis(5));
    }
    let id = fs::read_to_string(path).unwrap();
    let start = Instant::now();
    scene.capture.cancel();
    assert_eq!(scene.finish().0, Finish::Cancelled);
    assert!(start.elapsed() < Duration::from_secs(1));
    assert!(!Path::new("/proc").join(id.trim()).exists());
}

#[test]
#[ignore = "Uruchamia go `scripts_pass_in_their_own_process`"]
fn every_way_to_fail_before_recording_has_its_reason() {
    let pkexec = "Error executing command as another user:";
    for (text, expected) in [
        (
            format!("echo '{pkexec} Request dismissed' >&2; exit 126"),
            Finish::Refused,
        ),
        (
            format!("echo '{pkexec} Not authorized' >&2; echo >&2; exit 127"),
            Finish::Refused,
        ),
        (
            format!("echo '{pkexec} No authentication agent found.' >&2; exit 127"),
            Finish::NoPrompt,
        ),
        (
            "echo 'Error checking for authorization' >&2; exit 127".into(),
            Finish::NoPrompt,
        ),
        (format!("exit {}", code::GONE), Finish::Unplugged),
        (format!("exit {}", code::MODULE), Finish::Driver),
        (format!("exit {}", code::OPEN), Finish::Driver),
        (format!("exit {}", code::ARGUMENTS), Finish::Driver),
        ("kill -9 $$".into(), Finish::Driver),
    ] {
        let (finish, data, _) = script(&text).finish();
        assert_eq!((finish, data.len()), (expected, 0), "{text}");
    }
    let absent = Helper::new(Command::new("/nonexistent/pkexec"));
    let scene = start(absent, tempfile::tempdir().unwrap());
    assert_eq!(scene.finish().0, Finish::Driver);
}

#[test]
#[ignore = "Uruchamia go `scripts_pass_in_their_own_process`"]
fn the_reason_of_a_started_recording_comes_from_the_helper() {
    for (end, expected) in [
        (format!("exit {}", code::GONE), Finish::Unplugged),
        (format!("exit {}", code::TIME), Finish::TimeLimit),
        (format!("exit {}", code::SIZE), Finish::SizeLimit),
        (format!("exit {}", code::FAILED), Finish::Interrupted),
        ("kill -9 $$".into(), Finish::Interrupted),
    ] {
        let scene = script(&format!(r#"cat "$1/pcap"; {end}"#));
        let sample = scene.sample();
        let (finish, data, _) = scene.finish();
        assert_eq!((finish, data), (expected, sample), "{end}");
    }
}

#[test]
#[ignore = "Uruchamia go `scripts_pass_in_their_own_process`"]
fn endless_messages_neither_block_nor_fill_memory() {
    let scene = script(r#"head -c 3000000 /dev/zero | tr '\0' x >&2; cat "$1/pcap"; exit 15"#);
    let sample = scene.sample();
    let (finish, data, lost) = scene.finish();
    assert_eq!((finish, data, lost), (Finish::TimeLimit, sample, None));
    let mut helper = Helper::new(Command::new("/bin/true"));
    helper.listen(&[b'x'; 10_000]);
    assert_eq!(helper.line.len(), LONGEST_LINE);
    helper.listen(b"\nlost 5\nlost x\nlost -1\n\x1b[31mred\n");
    assert_eq!((helper.lost, helper.message.len()), (Some(5), LONGEST_LINE));
}

/// Jądro na niby. Bajt w potoku budzi `poll`, a zdarzenia leżą w pamięci.
struct Kernel {
    signal: PipeReader,
    events: VecDeque<(Packet, Vec<u8>)>,
    lost: u32,
}

impl Source for Kernel {
    fn fd(&self) -> BorrowedFd<'_> {
        self.signal.as_fd()
    }

    fn next(&mut self, data: &mut [u8]) -> io::Result<Option<Packet>> {
        let Some((packet, body)) = self.events.pop_front() else {
            self.signal.read_exact(&mut [0])?;
            return Ok(None);
        };
        data[..body.len()].copy_from_slice(&body);
        Ok(Some(packet))
    }

    fn stats(&mut self) -> io::Result<Stats> {
        let dropped = std::mem::take(&mut self.lost);
        Ok(Stats { queued: 0, dropped })
    }

    fn since(&self) -> std::time::SystemTime {
        std::time::SystemTime::now()
    }
}

fn direct(events: Vec<(Packet, Vec<u8>)>, lost: u32) -> (Scene, PipeWriter) {
    let folder = tempfile::tempdir().unwrap();
    let port = folder.path().join("1-2");
    fs::create_dir(&port).unwrap();
    for (name, text) in [
        ("busnum", "1"),
        ("devnum", "9"),
        ("idVendor", "046d"),
        ("idProduct", "c08b"),
        ("bcdDevice", "0100"),
    ] {
        fs::write(port.join(name), text).unwrap();
    }
    let mut device = Device::open(folder.path(), "1-2").unwrap();
    device.interfaces.push(ngine_usbmon::device::Interface {
        class: 0xff,
        ..Default::default()
    });
    let (signal, bell) = io::pipe().unwrap();
    let kernel = Kernel {
        signal,
        events: events.into(),
        lost,
    };
    (
        start(Direct::new(Recorder::new(kernel, device)), folder),
        bell,
    )
}

#[test]
fn direct_access_gives_the_same_stream_without_any_process() {
    let device = Packet {
        id: 0xffff_8881_2345_6780,
        kind: b'S',
        transfer: 2,
        address: 9,
        bus: 1,
        seconds: 1_700_000_000,
        micros: 5,
        length: 7,
        captured: 7,
        setup: [0x40, 9, 0, 0, 0, 0, 7, 0],
        ..Packet::default()
    };
    let other = Packet {
        address: 4,
        ..device
    };
    for lost in [0, 3] {
        let events = vec![(other, b"private".to_vec()), (device, b"command".to_vec())];
        let (scene, mut bell) = direct(events, lost);
        bell.write_all(b"1").unwrap();
        let progress = until(&scene.capture, |progress| progress.packets == 1);
        assert_eq!(progress.lost, Some(u64::from(lost)));
        scene.capture.stop();
        let (finish, data, _) = scene.finish();
        assert_eq!(finish, Finish::Stopped);
        assert_eq!(data[..24], file_header(LINK_USBMON));
        let record = &data[24..];
        // Po utracie pakietów nie możemy wykluczyć zmiany konfiguracji.
        let kept = if lost == 0 { &b"command"[..] } else { &[][..] };
        assert_eq!(record.len(), 16 + 64 + kept.len());
        let header = Packet::from_bytes(record[16..80].try_into().unwrap());
        assert_eq!(
            header,
            Packet {
                id: 1,
                captured: kept.len() as u32,
                ..device
            }
        );
        assert_eq!(&record[80..], kept);
    }
}

#[test]
fn direct_access_notices_a_removed_device() {
    let (scene, mut bell) = direct(Vec::new(), 0);
    until(&scene.capture, |progress| progress.since.is_some());
    fs::remove_dir_all(scene.folder.path().join("1-2")).unwrap();
    bell.write_all(b"1").unwrap();
    assert_eq!(scene.finish().0, Finish::Unplugged);
}
