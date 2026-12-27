//! USBPcapCMD udaje tu `cmd.exe`, który przepisuje plik do potoku. Prawdziwe są
//! potok, zadanie i proces. Nikt nie prosi o uprawnienia.

use std::fs::{File, OpenOptions};
use std::io::{Read, Write};
use std::os::windows::fs::OpenOptionsExt;
use std::path::PathBuf;
use std::sync::mpsc;

use windows::Win32::Foundation::{ERROR_ACCESS_DENIED, ERROR_PIPE_BUSY};
use windows::Win32::Storage::FileSystem::{CREATE_NEW, CreateFileW, FILE_SHARE_NONE};

use super::super::super::pcap::{LINK_USBPCAP, file_header};
use super::super::super::sieve::Sieve;
use super::super::super::tests::{packet, until};
use super::super::super::{Capture, Limits, Phase, Stream, launch};
use super::*;

const GENERIC_WRITE: u32 = 0x4000_0000;

fn system(program: &str) -> PathBuf {
    let root = std::env::var_os("SystemRoot").unwrap();
    Path::new(&root).join("System32").join(program)
}

fn recording() -> Vec<u8> {
    let packets = (0..500u16).map(|n| packet(LINK_USBPCAP, 2, 9, 1, &n.to_le_bytes()));
    let mut data = file_header(LINK_USBPCAP).to_vec();
    data.extend(packets.flatten());
    data
}

fn record(worker: Worker) -> (Capture, Stream) {
    record_within(worker, Limits::default())
}

fn record_within(worker: Worker, limits: Limits) -> (Capture, Stream) {
    launch(worker, Sieve::new(2, 9), || true, limits, |_| {}).unwrap()
}

fn finish(capture: &Capture, mut stream: Stream) -> (Phase, Vec<u8>) {
    let mut data = Vec::new();
    stream.read_to_end(&mut data).unwrap();
    (capture.progress().phase, data)
}

/// Proces, który czeka, aż go zakończymy, i sam z potoku nie korzysta.
fn waiting() -> (Worker, String) {
    let (tell, name) = mpsc::channel();
    let worker = Worker::start(&system("cmd.exe"), |pipe| {
        tell.send(pipe.to_owned()).unwrap();
        "/d /c ping -n 60 127.0.0.1 >nul".to_owned()
    })
    .unwrap();
    (worker, name.recv().unwrap())
}

/// Dokładnie tak otwiera potok druga kopia USBPcapCMD.
fn open_like_usbpcap(pipe: &str) -> windows::core::Result<File> {
    // SAFETY: nowy uchwyt przejmuje File.
    unsafe {
        let handle = CreateFileW(
            &HSTRING::from(pipe),
            GENERIC_WRITE,
            FILE_SHARE_NONE,
            None,
            CREATE_NEW,
            Default::default(),
            None,
        )?;
        Ok(File::from_raw_handle(handle.0))
    }
}

#[test]
fn a_process_in_our_job_delivers_the_whole_recording() {
    let folder = tempfile::tempdir().unwrap();
    let file = folder.path().join("recording.pcap");
    std::fs::write(&file, recording()).unwrap();
    let worker = Worker::start(&system("cmd.exe"), |pipe| {
        format!("/d /c type \"{}\" > {pipe}", file.display())
    })
    .unwrap();
    let (capture, stream) = record(worker);
    let (phase, data) = finish(&capture, stream);
    assert_eq!(phase, Phase::Finished(Finish::Interrupted));
    assert_eq!(data, recording());
}

#[test]
fn our_helper_is_recognised_even_after_it_has_ended() {
    let worker = Worker::start(&system("cmd.exe"), |pipe| format!("/d /c echo x> {pipe}")).unwrap();
    let end = Instant::now() + Duration::from_secs(20);
    while !matches!(
        worker.connect(Duration::from_millis(100)).unwrap(),
        Step::Done(_)
    ) {
        assert!(Instant::now() < end);
    }
    while !worker.members().unwrap().is_empty() {
        assert!(Instant::now() < end);
        std::thread::sleep(Duration::from_millis(5));
    }
    assert!(worker.is_ours());
}

#[test]
fn a_reader_that_does_not_read_never_holds_the_helper_back() {
    let folder = tempfile::tempdir().unwrap();
    let file = folder.path().join("recording.pcap");
    let one = packet(LINK_USBPCAP, 2, 9, 1, &[5; 1000]);
    let count = 8000;
    let data = [file_header(LINK_USBPCAP).to_vec(), one.repeat(count)].concat();
    std::fs::write(&file, data).unwrap();
    let worker = Worker::start(&system("cmd.exe"), |pipe| {
        format!("/d /c type \"{}\" > {pipe}", file.display())
    })
    .unwrap();
    let limits = Limits {
        queue: 64 << 10,
        ..Limits::default()
    };
    let (capture, stream) = record_within(worker, limits);
    let seen = until(&capture, |progress| {
        matches!(progress.phase, Phase::Finished(_))
    });
    assert_eq!(seen.packets + seen.dropped, count as u64);
    let (_, data) = finish(&capture, stream);
    assert!(data.len() <= limits.queue);
    assert_eq!(data.len(), 24 + seen.packets as usize * one.len());
}

#[test]
fn stopping_kills_the_helper_and_its_children_even_when_the_bus_is_quiet() {
    let folder = tempfile::tempdir().unwrap();
    let file = folder.path().join("recording.pcap");
    std::fs::write(&file, recording()).unwrap();
    let worker = Worker::start(&system("cmd.exe"), |pipe| {
        let file = file.display();
        format!("/d /c (type \"{file}\" & ping -n 60 127.0.0.1 >nul) > {pipe}")
    })
    .unwrap();
    let process = worker.process.try_clone().unwrap();
    let (capture, stream) = record(worker);
    until(&capture, |progress| progress.packets == 500);
    assert_eq!(capture.progress().phase, Phase::Recording);
    let start = Instant::now();
    capture.stop();
    let (phase, data) = finish(&capture, stream);
    assert_eq!(phase, Phase::Finished(Finish::Stopped));
    assert_eq!(data, recording());
    assert!(start.elapsed() < Duration::from_secs(10));
    // SAFETY: uchwyt żyje do końca wywołania.
    let ended = unsafe { WaitForSingleObject(raw(&process), 0) };
    assert_eq!(ended.0, 0);
}

#[test]
fn a_helper_that_never_connects_means_refusal() {
    let worker = Worker::start(&system("cmd.exe"), |_| "/d /c exit 0".into()).unwrap();
    let (capture, stream) = record(worker);
    let (phase, data) = finish(&capture, stream);
    assert!(data.is_empty());
    if super::super::is_elevated() {
        assert_eq!(phase, Phase::Finished(Finish::Driver));
    } else {
        assert_eq!(phase, Phase::Finished(Finish::Refused));
    }
}

#[test]
fn a_helper_that_connects_but_sends_nothing_means_a_driver_problem() {
    let worker = Worker::start(&system("cmd.exe"), |pipe| {
        format!("/d /c type nul > {pipe}")
    })
    .unwrap();
    let (capture, stream) = record(worker);
    let (phase, _) = finish(&capture, stream);
    assert_eq!(phase, Phase::Finished(Finish::Driver));
}

#[test]
fn a_program_from_outside_the_job_is_turned_away() {
    let (worker, name) = waiting();
    let mut stranger = open_like_usbpcap(&name).unwrap();
    stranger.write_all(&recording()).unwrap();
    let (capture, stream) = record(worker);
    let (phase, data) = finish(&capture, stream);
    assert_eq!(phase, Phase::Finished(Finish::Stranger));
    assert!(data.is_empty());
}

#[test]
fn a_quiet_client_is_rejected_even_when_its_image_is_identical() {
    let exe = std::env::current_exe().unwrap();
    let (tell, name) = mpsc::channel();
    let worker = Worker::start(&exe, |pipe| {
        tell.send(pipe.to_owned()).unwrap();
        "--exact usb_capture::win::writer::tests::quiet_child --ignored".into()
    })
    .unwrap();
    let _client = open_like_usbpcap(&name.recv().unwrap()).unwrap();
    let (capture, stream) = record(worker);
    assert_eq!(
        finish(&capture, stream),
        (Phase::Finished(Finish::Stranger), Vec::new())
    );
}

#[test]
#[ignore = "Proces zastępujący program przechwytujący w teście potoku"]
fn quiet_child() {
    std::thread::sleep(Duration::from_secs(5));
}

#[test]
fn the_pipe_has_one_writer_and_nobody_else_can_read_it() {
    let (worker, name) = waiting();
    let denied = |error: Option<i32>| error == Some(ERROR_ACCESS_DENIED.0 as i32);
    let read = OpenOptions::new().read(true).open(&name).unwrap_err();
    assert!(denied(read.raw_os_error()), "{read}");
    // Nikt nie założy drugiego końca o tej samej nazwie.
    assert!(create_pipe(&name).is_err());
    let _first = open_like_usbpcap(&name).unwrap();
    let second = OpenOptions::new()
        .access_mode(GENERIC_WRITE)
        .open(&name)
        .unwrap_err();
    assert_eq!(second.raw_os_error(), Some(ERROR_PIPE_BUSY.0 as i32));
    drop(worker);
    assert!(open_like_usbpcap(&name).is_err());
}

#[test]
fn cancelling_while_the_permission_window_is_open_ends_the_helper() {
    let (worker, _) = waiting();
    let (capture, stream) = record(worker);
    std::thread::sleep(Duration::from_millis(250));
    assert_eq!(capture.progress().phase, Phase::Waiting);
    capture.cancel();
    let (phase, _) = finish(&capture, stream);
    assert_eq!(phase, Phase::Finished(Finish::Cancelled));
}

#[test]
fn names_of_pipes_cannot_be_guessed() {
    let (first, second) = (pipe_name().unwrap(), pipe_name().unwrap());
    assert_ne!(first, second);
    assert_eq!(first.len(), r"\\.\pipe\ngine-usb-".len() + 32);
    // Nazwa trafia do wiersza poleceń bez cudzysłowów.
    assert!(!first.contains([' ', '"']));
}
