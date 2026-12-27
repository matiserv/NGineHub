//! Udawane źródła sprawdzają wspólną część na każdym systemie, bez sterownika
//! i bez urządzenia.

use std::collections::VecDeque;
use std::io::Read;
use std::sync::mpsc;

use super::pcap::{LINK_USBMON, LINK_USBPCAP, file_header, record_header};
use super::*;

pub(super) const LINKS: [u32; 2] = [LINK_USBPCAP, LINK_USBMON];
const WAIT: Duration = Duration::from_secs(20);

/// Jeden pakiet z nagłówkiem rekordu. Rodzaj transferu: 0 dźwięk, 1 przerwanie,
/// 2 sterujący.
pub(super) fn packet(link: u32, bus: u16, address: u16, transfer: u8, data: &[u8]) -> Vec<u8> {
    let mut body;
    if link == LINK_USBPCAP {
        body = vec![0; 27];
        body[..2].copy_from_slice(&27u16.to_ne_bytes());
        body[17..19].copy_from_slice(&bus.to_ne_bytes());
        body[19..21].copy_from_slice(&address.to_ne_bytes());
        body[21] = 0x81;
        body[22] = transfer;
        body[23..].copy_from_slice(&(data.len() as u32).to_ne_bytes());
    } else {
        body = vec![0; 64];
        body[8] = b'C';
        body[9] = transfer;
        body[10] = 0x81;
        body[11] = address as u8;
        body[12..14].copy_from_slice(&bus.to_ne_bytes());
        body[36..40].copy_from_slice(&(data.len() as u32).to_ne_bytes());
    }
    body.extend_from_slice(data);
    let length = body.len() as u32;
    [
        &record_header(1_700_000_000, 250_000, length, length)[..],
        &body,
    ]
    .concat()
}

enum Act {
    Send(Vec<u8>),
    End,
    Fail,
}

/// Źródło sterowane z testu. Zapamiętuje, że zostało porzucone.
struct Fake {
    acts: mpsc::Receiver<Act>,
    left: VecDeque<u8>,
    excuse: Finish,
    lost: Option<u64>,
    gone: Arc<AtomicBool>,
    /// Treść dopisanego opisu urządzenia.
    note: &'static [u8],
}

impl Writer for Fake {
    fn read(&mut self, buffer: &mut [u8], wait: Duration) -> io::Result<Got> {
        if self.left.is_empty() {
            match self.acts.recv_timeout(wait) {
                Ok(Act::Send(data)) => self.left = data.into(),
                Ok(Act::End) => return Ok(Got::End),
                Ok(Act::Fail) => return Err(io::ErrorKind::ConnectionReset.into()),
                Err(_) => return Ok(Got::Idle),
            }
        }
        let length = self.left.read(buffer)?;
        self.lost = self.lost.map(|lost| lost + 1);
        Ok(Got::Data(length))
    }

    fn excuse(&mut self, recording: bool) -> Finish {
        match recording {
            true => Finish::Interrupted,
            false => self.excuse,
        }
    }

    fn lost(&mut self) -> Option<u64> {
        self.lost
    }

    fn introduce(&mut self, at: Moment) -> Vec<u8> {
        match self.note {
            [] => Vec::new(),
            note => written(at, note),
        }
    }
}

fn written(at: Moment, note: &[u8]) -> Vec<u8> {
    let length = note.len() as u32;
    let (seconds, micros) = ((at / 1_000_000) as u32, (at % 1_000_000) as u32);
    [&record_header(seconds, micros, length, length)[..], note].concat()
}

impl Drop for Fake {
    fn drop(&mut self) {
        self.gone.store(true, Ordering::SeqCst);
    }
}

struct Scene {
    acts: mpsc::Sender<Act>,
    here: Arc<AtomicBool>,
    gone: Arc<AtomicBool>,
    capture: Capture,
    stream: Stream,
}

fn scene(limits: Limits, lost: Option<u64>) -> Scene {
    scene_with(limits, lost, b"")
}

fn scene_with(limits: Limits, lost: Option<u64>, note: &'static [u8]) -> Scene {
    let (acts, received) = mpsc::channel();
    let gone = Arc::new(AtomicBool::new(false));
    let here = Arc::new(AtomicBool::new(true));
    let fake = Fake {
        acts: received,
        left: VecDeque::new(),
        excuse: Finish::Refused,
        lost,
        gone: gone.clone(),
        note,
    };
    let seen = here.clone();
    let here_now = move || seen.load(Ordering::SeqCst);
    let (capture, stream) = launch(fake, Sieve::new(1, 5), here_now, limits, |_| {}).unwrap();
    Scene {
        acts,
        here,
        gone,
        capture,
        stream,
    }
}

fn plain() -> Scene {
    scene(Limits::default(), None)
}

impl Scene {
    fn send(&self, data: impl Into<Vec<u8>>) {
        self.acts.send(Act::Send(data.into())).unwrap();
    }

    fn until(&self, ready: impl Fn(&Progress) -> bool) -> Progress {
        until(&self.capture, ready)
    }

    /// Strumień ma się skończyć sam, a źródło zniknąć, zanim to zrobi.
    fn finish(mut self) -> (Finish, Vec<u8>, Progress) {
        let mut data = Vec::new();
        self.stream.read_to_end(&mut data).unwrap();
        assert!(self.gone.load(Ordering::SeqCst));
        let progress = self.capture.progress();
        let Phase::Finished(finish) = progress.phase else {
            panic!("still {:?}", progress.phase);
        };
        (finish, data, progress)
    }
}

pub(super) fn until(capture: &Capture, ready: impl Fn(&Progress) -> bool) -> Progress {
    let end = Instant::now() + WAIT;
    loop {
        let progress = capture.progress();
        if ready(&progress) {
            return progress;
        }
        assert!(Instant::now() < end, "{progress:?}");
        std::thread::sleep(Duration::from_millis(2));
    }
}

fn header() -> Vec<u8> {
    file_header(LINK_USBPCAP).to_vec()
}

fn own(data: &[u8]) -> Vec<u8> {
    packet(LINK_USBPCAP, 1, 5, 1, data)
}

#[test]
fn a_stopped_recording_holds_every_packet_of_the_device() {
    for link in LINKS {
        let scene = plain();
        assert_eq!(scene.capture.progress().phase, Phase::Waiting);
        assert_eq!(scene.capture.progress().since, None);
        let before = now();
        let header = file_header(link).to_vec();
        scene.send(header.clone());
        let since = scene
            .until(|progress| progress.phase == Phase::Recording)
            .since;
        assert!((before..=now()).contains(&since.unwrap()));
        let mine: Vec<_> = (0..200u8).map(|n| packet(link, 1, 5, 1, &[n; 9])).collect();
        for packet_of_mine in &mine {
            scene.send(packet(link, 1, 6, 1, b"another device"));
            scene.send(packet_of_mine.clone());
        }
        scene.capture.stop();
        let (finish, data, progress) = scene.finish();
        assert_eq!(finish, Finish::Stopped);
        assert_eq!(data, [header, mine.concat()].concat());
        assert_eq!((progress.packets, progress.dropped), (200, 0));
        assert_eq!(progress.bytes, mine.concat().len() as u64);
        assert_eq!(progress.lost, None);
        assert!(finish.is_usable());
    }
}

#[test]
fn the_device_is_introduced_once_and_before_every_packet() {
    for link in LINKS {
        let scene = scene_with(Limits::default(), None, b"who is it");
        let one = packet(link, 1, 5, 1, b"first");
        scene.send(file_header(link));
        let since = scene
            .until(|progress| progress.phase == Phase::Recording)
            .since;
        // Pakiet powstał, zanim dotarł do nas nagłówek.
        let at = 1_700_000_000_250_000;
        assert!(since.unwrap() > at);
        scene.send(packet(link, 1, 6, 1, b"another device"));
        scene.send(one.clone());
        scene.send(one.clone());
        scene.until(|progress| progress.packets == 2);
        scene.capture.stop();
        let (_, data, progress) = scene.finish();
        let header = file_header(link).to_vec();
        let expected = [header, written(at, b"who is it"), one.repeat(2)];
        assert_eq!(data, expected.concat());
        assert_eq!(progress.bytes, 2 * one.len() as u64);
    }
}

#[test]
fn a_recording_that_never_started_introduces_nothing() {
    let scene = scene_with(Limits::default(), None, b"who is it");
    scene.acts.send(Act::End).unwrap();
    let (finish, data, _) = scene.finish();
    assert_eq!((finish, data.len()), (Finish::Refused, 0));

    let scene = scene_with(Limits::default(), None, b"who is it");
    scene.send(header());
    let since = scene
        .until(|progress| progress.phase == Phase::Recording)
        .since;
    scene.capture.stop();
    let (_, data, _) = scene.finish();
    let expected = [header(), written(since.unwrap(), b"who is it")];
    assert_eq!(data, expected.concat());
}

#[test]
fn a_quiet_device_does_not_delay_stopping() {
    let scene = plain();
    scene.send(header());
    scene.until(|progress| progress.phase == Phase::Recording);
    let start = Instant::now();
    scene.capture.stop();
    let (finish, data, _) = scene.finish();
    assert_eq!((finish, data), (Finish::Stopped, header()));
    assert!(start.elapsed() < Duration::from_secs(5));
}

#[test]
fn stopping_before_the_permission_ends_at_once() {
    let scene = plain();
    scene.capture.stop();
    let (finish, data, progress) = scene.finish();
    assert_eq!((finish, data.len()), (Finish::Stopped, 0));
    assert_eq!(progress.elapsed, Duration::ZERO);
}

#[test]
fn a_cancelled_recording_gives_no_more_data() {
    let scene = plain();
    scene.send([header(), own(b"secret")].concat());
    scene.until(|progress| progress.packets == 1);
    scene.capture.stop();
    scene.capture.cancel();
    let (finish, data, _) = scene.finish();
    assert_eq!((finish, data.len()), (Finish::Cancelled, 0));
    assert!(!finish.is_usable());
}

#[test]
fn an_abandoned_handle_or_stream_ends_the_recording() {
    let Scene {
        capture,
        gone,
        mut stream,
        acts,
        ..
    } = plain();
    acts.send(Act::Send(header())).unwrap();
    drop(capture);
    let mut data = Vec::new();
    stream.read_to_end(&mut data).unwrap();
    assert!(data.is_empty() && gone.load(Ordering::SeqCst));

    let Scene {
        capture,
        stream,
        acts,
        ..
    } = plain();
    acts.send(Act::Send(header())).unwrap();
    drop(stream);
    until(&capture, |progress| {
        progress.phase == Phase::Finished(Finish::Cancelled)
    });
}

#[test]
fn a_handle_dropped_after_stopping_keeps_the_recording() {
    let Scene {
        capture,
        mut stream,
        acts,
        ..
    } = plain();
    acts.send(Act::Send([header(), own(b"dpi")].concat()))
        .unwrap();
    until(&capture, |progress| progress.packets == 1);
    capture.stop();
    drop(capture);
    let mut data = Vec::new();
    stream.read_to_end(&mut data).unwrap();
    assert_eq!(data, [header(), own(b"dpi")].concat());
}

#[test]
fn a_handle_dropped_after_the_end_keeps_the_recording() {
    let Scene {
        capture,
        mut stream,
        acts,
        ..
    } = plain();
    acts.send(Act::Send([header(), own(b"dpi")].concat()))
        .unwrap();
    acts.send(Act::End).unwrap();
    until(&capture, |progress| {
        matches!(progress.phase, Phase::Finished(_))
    });
    drop(capture);
    let mut data = Vec::new();
    stream.read_to_end(&mut data).unwrap();
    assert_eq!(data, [header(), own(b"dpi")].concat());
}

#[test]
fn a_slow_reader_loses_whole_packets_and_every_loss_is_counted() {
    let one = own(&[7; 100]);
    let limits = Limits {
        queue: 24 + 10 * one.len(),
        ..Limits::default()
    };
    let scene = scene(limits, Some(40));
    scene.send(header());
    for _ in 0..50 {
        scene.send(one.clone());
    }
    let seen = scene.until(|progress| progress.packets + progress.dropped == 50);
    assert_eq!((seen.packets, seen.dropped), (10, 40));
    // System zgłasza własne straty osobno.
    assert!(seen.lost.unwrap() > 40);
    scene.capture.stop();
    let (finish, data, _) = scene.finish();
    assert_eq!(finish, Finish::Stopped);
    assert_eq!(data, [header(), one.repeat(10)].concat());
}

#[test]
fn size_and_time_limits_end_the_recording_with_whole_packets() {
    let one = own(&[1; 60]);
    let small = Limits {
        bytes: 3 * one.len() as u64 + 5,
        ..Limits::default()
    };
    let recording = scene(small, None);
    recording.send([header(), one.repeat(9)].concat());
    let (finish, data, progress) = recording.finish();
    assert_eq!(finish, Finish::SizeLimit);
    assert_eq!(data, [header(), one.repeat(3)].concat());
    assert_eq!(progress.bytes, 3 * one.len() as u64);

    let short = Limits {
        time: Duration::from_millis(150),
        ..Limits::default()
    };
    let recording = scene(short, None);
    recording.send([header(), one.clone()].concat());
    let (finish, data, progress) = recording.finish();
    assert_eq!(finish, Finish::TimeLimit);
    assert_eq!(data, [header(), one].concat());
    assert!(progress.elapsed >= short.time);
}

#[test]
fn data_received_after_unplugging_is_never_passed_on() {
    let scene = plain();
    scene.send([header(), own(b"mine")].concat());
    scene.until(|progress| progress.packets == 1);
    // Inne urządzenie dostało zwolniony adres i pisze od razu.
    scene.here.store(false, Ordering::SeqCst);
    scene.send(own(b"a stranger with the same address"));
    let (finish, data, _) = scene.finish();
    assert_eq!(finish, Finish::Unplugged);
    assert_eq!(data, [header(), own(b"mine")].concat());
}

#[test]
fn unplugging_a_quiet_device_is_noticed() {
    let scene = plain();
    scene.send(header());
    scene.until(|progress| progress.phase == Phase::Recording);
    scene.here.store(false, Ordering::SeqCst);
    assert_eq!(scene.finish().0, Finish::Unplugged);
}

#[test]
fn a_source_that_dies_inside_a_packet_leaves_only_whole_ones() {
    for end in [Act::End, Act::Fail] {
        let scene = plain();
        let mut data = [header(), own(b"whole"), own(b"torn")].concat();
        data.truncate(data.len() - 3);
        scene.send(data);
        scene.acts.send(end).unwrap();
        let (finish, data, progress) = scene.finish();
        assert_eq!(finish, Finish::Interrupted);
        assert_eq!(data, [header(), own(b"whole")].concat());
        assert_eq!(progress.packets, 1);
    }
}

#[test]
fn a_source_that_never_starts_explains_why() {
    let scene = plain();
    scene.acts.send(Act::End).unwrap();
    let (finish, data, _) = scene.finish();
    assert_eq!((finish, data.len()), (Finish::Refused, 0));
}

#[test]
fn garbage_ends_the_recording_but_keeps_earlier_packets() {
    let scene = plain();
    scene.send([header(), own(b"good"), vec![0xff; 500]].concat());
    let (finish, data, _) = scene.finish();
    assert_eq!(finish, Finish::Damaged);
    assert_eq!(data, [header(), own(b"good")].concat());

    let scene = plain();
    scene.send(&b"error: something else than a recording"[..]);
    let (finish, data, _) = scene.finish();
    assert_eq!((finish, data.len()), (Finish::Damaged, 0));
}

#[test]
fn a_crash_in_the_worker_still_closes_the_stream() {
    struct Broken;
    impl Writer for Broken {
        fn read(&mut self, _: &mut [u8], _: Duration) -> io::Result<Got> {
            std::panic::resume_unwind(Box::new("test"))
        }
        fn excuse(&mut self, _: bool) -> Finish {
            Finish::Driver
        }
    }
    let sieve = Sieve::new(1, 5);
    let (capture, mut stream) = launch(Broken, sieve, || true, Limits::default(), |_| {}).unwrap();
    assert_eq!(stream.read_to_end(&mut Vec::new()).unwrap(), 0);
    let phase = capture.progress().phase;
    assert_eq!(phase, Phase::Finished(Finish::Interrupted));
}

#[test]
fn only_one_recording_runs_at_a_time() {
    let turn = Turn::take().unwrap();
    assert!(Turn::take().is_none());
    assert!(Turn::take().is_none());
    std::thread::scope(|scope| {
        for _ in 0..8 {
            scope.spawn(|| assert!(Turn::take().is_none()));
        }
    });
    drop(turn);
    assert!(Turn::take().is_some());
}

#[test]
fn every_state_offers_something_the_user_can_do() {
    assert_eq!(Availability::Ready.offer(), Offer::Record);
    assert_eq!(Availability::Inactive.offer(), Offer::Restart);
    assert_eq!(Availability::Unavailable.offer(), Offer::Import);
    assert_eq!(Availability::NotPermitted.offer(), Offer::Import);
    assert_eq!(Availability::HelperMissing.offer(), Offer::Import);
    #[cfg(windows)]
    assert_eq!(
        Availability::Missing.offer(),
        Offer::Website("https://desowin.org/usbpcap/")
    );
}

/// Sprawdzenie ręczne na prawdziwym urządzeniu. System zapyta o uprawnienia,
/// dlatego bez zmiennej z numerem USB test nic nie robi. Wypisuje same liczby.
#[test]
#[ignore = "NGINE_USB_CAPTURE=046D:C08B nagrywa to urządzenie przez 15 sekund"]
fn records_a_real_device_by_hand() {
    let Ok(model) = std::env::var("NGINE_USB_CAPTURE") else {
        eprintln!("{:?}, {:?}", availability(), prompt());
        return;
    };
    let same = |usb: &crate::adapters::UsbInstance| {
        format!("{:04X}:{:04X}", usb.vid, usb.pid).eq_ignore_ascii_case(&model)
    };
    let usb = crate::adapters::usb_instances().into_iter().find(same);
    let place = find(&usb.expect("connected device").id).expect("place");
    eprintln!("bus {:?}, address {}", place.bus, place.address);
    let (capture, mut stream) = start(&place, Limits::default()).unwrap();
    let reader = std::thread::spawn(move || {
        let mut sieve = Sieve::new(place.bus.unwrap(), place.address);
        let (mut buffer, mut packets) = (vec![0; CHUNK], 0u64);
        loop {
            let length = stream.read(&mut buffer).unwrap();
            if length == 0 {
                return packets;
            }
            let count = &mut |piece: Piece| {
                packets += u64::from(matches!(piece, Piece::Packet(_)));
            };
            sieve.push(&buffer[..length], count).unwrap();
        }
    });
    let mut last = Phase::Waiting;
    while !matches!(last, Phase::Finished(_)) {
        let progress = capture.progress();
        eprintln!("{progress:?}");
        if progress.elapsed >= Duration::from_secs(15) {
            capture.stop();
        }
        last = progress.phase;
        std::thread::sleep(Duration::from_secs(1));
    }
    assert_eq!(reader.join().unwrap(), capture.progress().packets);
}

/// Te same podłożone dane co w imporcie nagrań, tym razem ze strumienia.
#[test]
fn a_live_recording_gives_the_same_clean_report_as_a_file() {
    use crate::privacy::tests::{corpus, import};
    use crate::usb_record::{self, Wanted};
    let who = &corpus::PEOPLE[0];
    for one in &corpus::scenes(who) {
        for tool in corpus::TOOLS {
            let file = corpus::pcap(one, who, tool);
            let scene = plain();
            for part in file.chunks(1000) {
                scene.send(part);
            }
            scene.acts.send(Act::End).unwrap();
            let wanted = Wanted {
                model: one.model,
                connected: &[],
                serials: &[],
            };
            let mut live = usb_record::read(scene.stream, &wanted).unwrap();
            assert_eq!(live.start() / 1_000_000, corpus::START / 1_000_000);
            let progress = until(&scene.capture, |now| {
                matches!(now.phase, Phase::Finished(_))
            });
            assert_eq!(progress.sound, 2, "{}", one.name);
            for options in [import::everything, |capture: &mut usb_record::Capture| {
                capture.finish(None)
            }] {
                let found = import::text(one, &options(&mut live));
                let same = import::text(one, &options(&mut import::open(one, &file)));
                assert_eq!(found, same, "{} {tool:?}", one.name);
                corpus::assert_absent(one.name, found.as_bytes(), &one.forbidden);
            }
        }
    }
}
