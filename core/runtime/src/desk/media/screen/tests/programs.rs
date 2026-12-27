//! Kilka programów w jednym procesie testu: osobny stan i wątek, wspólne
//! obiekty systemu. Zamiast pulpitu każdy odczyt daje kolejny numer.
use super::super::shared::{self, Channel};
use super::*;
use std::sync::atomic::{AtomicBool, AtomicU32, Ordering::SeqCst};
use std::thread;

#[derive(Default)]
struct World {
    opened: AtomicU32,
    open: AtomicU32,
    most_open: AtomicU32,
    looks: AtomicU32,
    crash: AtomicBool,
}

struct Fake(&'static World);

impl Eye for Fake {
    fn look(&mut self) -> Step {
        assert!(!self.0.crash.swap(false, SeqCst), "test crash");
        Step::New(Some(picture(self.0.looks.fetch_add(1, SeqCst) + 1)))
    }

    fn is_busy(&self) -> bool {
        false
    }

    fn collect(&mut self) -> Step {
        Step::Same
    }

    fn path(&self) -> String {
        "fake".into()
    }
}

impl Drop for Fake {
    fn drop(&mut self) {
        self.0.open.fetch_sub(1, SeqCst);
    }
}

fn picture(number: u32) -> ImageFrame {
    ImageFrame::from_rgba(number.to_ne_bytes().repeat(PIXELS / 4)).unwrap()
}

/// Numer obrazu. Obraz złożony z dwóch odczytów miałby różne piksele.
fn number(picture: &ImageFrame) -> u32 {
    let (pixels, _) = picture.0.as_chunks::<4>();
    assert!(pixels.iter().all(|pixel| *pixel == pixels[0]), "torn");
    u32::from_ne_bytes(pixels[0])
}

fn name() -> &'static str {
    static NEXT: AtomicU32 = AtomicU32::new(0);
    let next = NEXT.fetch_add(1, SeqCst);
    format!("NGineHub.test.screen.{}.{next}", std::process::id()).leak()
}

fn world() -> &'static World {
    Box::leak(Box::default())
}

fn program(name: &'static str, world: &'static World) -> &'static Program {
    let open = move || -> Box<dyn Eye> {
        world.opened.fetch_add(1, SeqCst);
        let open = world.open.fetch_add(1, SeqCst) + 1;
        world.most_open.fetch_max(open, SeqCst);
        Box::new(Fake(world))
    };
    Box::leak(Box::new(Program {
        idle: Duration::from_millis(400),
        watch: Duration::from_millis(20),
        ..Program::new(name, Box::leak(Box::new(open)))
    }))
}

/// Pyta wszystkie programy po kolei i podaje ostatni numer każdego z nich.
fn ask(feeds: &[&Feed], length: Duration, pause: Duration) -> Vec<u32> {
    let start = Instant::now();
    let mut last = vec![0; feeds.len()];
    while start.elapsed() < length {
        for (feed, last) in feeds.iter().zip(&mut last) {
            let now = feed.latest().as_ref().map_or(0, number);
            assert!(now >= *last, "the picture went back from {last} to {now}");
            *last = now;
        }
        thread::sleep(pause);
    }
    last
}

fn until(what: &str, mut done: impl FnMut() -> bool) {
    let start = Instant::now();
    while !done() {
        assert!(start.elapsed() < Duration::from_secs(5), "{what}");
        thread::sleep(Duration::from_millis(5));
    }
}

const MS: Duration = Duration::from_millis(1);

#[test]
fn three_programs_share_one_capture_and_120_pictures_per_second() {
    let (name, world) = (name(), world());
    let feeds = [(); 3].map(|()| Feed::of(program(name, world)));
    let start = Instant::now();
    let last = ask(&feeds.each_ref(), 600 * MS, MS);
    let most = start.elapsed().as_secs_f64() * 120. + 3.;
    let looks = world.looks.load(SeqCst);
    assert_eq!(world.opened.load(SeqCst), 1);
    assert!(looks > 3 && f64::from(looks) <= most, "{looks}");
    // Każdy program widzi jeden z ostatnich obrazów.
    assert!(
        last.iter().all(|last| looks - last <= 5),
        "{last:?} {looks}"
    );
}

#[test]
fn a_question_from_another_program_buys_exactly_one_picture() {
    let (name, world) = (name(), world());
    let feeds = [(); 2].map(|()| Feed::of(program(name, world)));
    for i in 0..10 {
        feeds[i % 2].latest();
        until("nobody answered", || {
            world.looks.load(SeqCst) == i as u32 + 1
        });
        thread::sleep(10 * MS);
    }
    thread::sleep(100 * MS);
    assert_eq!(world.looks.load(SeqCst), 10);
}

#[test]
fn the_owner_keeps_capturing_for_others_and_all_stop_when_nobody_asks() {
    let (name, world) = (name(), world());
    let (first, second) = (program(name, world), program(name, world));
    let owner = Feed::of(first);
    until("no picture", || owner.latest().is_some());
    let other = Feed::of(second);
    ask(&[&other], 50 * MS, 5 * MS);
    drop(owner);
    let before = world.looks.load(SeqCst);
    // Dłużej niż `idle`, więc pierwszy program żyje tylko z cudzych pytań.
    ask(&[&other], 700 * MS, 5 * MS);
    assert!(world.looks.load(SeqCst) > before + 3);
    assert_eq!(world.opened.load(SeqCst), 1);
    assert!(first.state().is_running);

    let looks = world.looks.load(SeqCst);
    until("still running", || {
        !first.state().is_running && !second.state().is_running
    });
    // Jeden odczyt był już w toku, a drugi zamówiony.
    assert!(world.looks.load(SeqCst) <= looks + 2);
    assert_eq!(world.open.load(SeqCst), 0);
    assert!(second.state().channel.is_none());
    // Stary obraz nie wraca po przerwie.
    assert!(other.latest().is_none());
}

#[test]
fn another_program_takes_over_from_a_dead_one_and_the_last_picture_stays() {
    let (name, world) = (name(), world());
    let (first, second) = (program(name, world), program(name, world));
    let (owner, other) = (Feed::of(first), Feed::of(second));
    until("no picture", || owner.latest().is_some());
    until("not shared", || other.latest().is_some());
    world.crash.store(true, SeqCst);
    until("no crash", || {
        assert!(other.latest().is_some(), "the last picture is gone");
        !world.crash.load(SeqCst)
    });
    let last = world.looks.load(SeqCst);
    until("no new owner", || {
        let shown = other.latest().expect("the last picture is gone");
        number(&shown) > last + 5
    });
    assert_eq!(world.opened.load(SeqCst), 2);
    assert_eq!(world.most_open.load(SeqCst), 1);
}

#[test]
fn a_program_killed_while_writing_leaves_no_half_picture() {
    let name = name();
    let channel = Channel::shared(name).unwrap();
    channel.own(MS).unwrap().publish(Some(&picture(1)), "first");
    let (seen, first) = channel.read(0).unwrap();
    assert_eq!(number(&first.unwrap()), 1);
    assert_eq!(channel.path().as_deref(), Some("first"));
    thread::spawn(move || {
        let channel = Channel::shared(name).unwrap();
        channel.own(MS).unwrap().die_while_writing();
    })
    .join()
    .unwrap();
    assert!(channel.read(seen).is_none() && channel.read(0).is_none());
    // System oddaje porzucone prawo od razu.
    let owner = channel.own(MS).expect("abandoned");
    owner.publish(Some(&picture(2)), "second");
    let (next, second) = channel.read(seen).unwrap();
    assert_eq!(number(&second.unwrap()), 2);
    assert!(channel.read(next).is_none());
    owner.publish(None, "");
    assert!(channel.read(next).unwrap().1.is_none());
    assert!(channel.is_blank());
}

#[test]
fn a_stuck_queue_releases_the_owner_clears_the_picture_and_can_restart() {
    struct Stuck;
    impl Eye for Stuck {
        fn look(&mut self) -> Step {
            Step::New(Some(picture(17)))
        }
        fn is_busy(&self) -> bool {
            true
        }
        fn collect(&mut self) -> Step {
            thread::sleep(5 * MS);
            Step::Same
        }
        fn path(&self) -> String {
            "busy".into()
        }
    }
    let name = name();
    let worker = Box::leak(Box::new(Program {
        idle: 80 * MS,
        watch: 10 * MS,
        ..Program::new(name, &|| Box::new(Stuck))
    }));
    let channel = Channel::shared(name).unwrap();
    for _ in 0..2 {
        let feed = Feed::of(worker);
        until("stuck worker did not publish", || feed.latest().is_some());
        assert!(!channel.is_blank());
        drop(feed);
        until("the idle deadline did not release a stuck queue", || {
            !worker.state().is_running
        });
        let _owner = channel.own(MS).expect("owner not released");
        assert!(channel.is_blank());
    }
}

#[test]
fn a_reader_never_sees_a_picture_made_of_two() {
    let name = name();
    let writer = Channel::shared(name).unwrap();
    let owner = writer.own(MS).unwrap();
    let reading = AtomicU32::new(3);
    let read = || {
        let channel = Channel::shared(name).unwrap();
        let (mut seen, mut last, mut left) = (0, 0, 40);
        let start = Instant::now();
        while left > 0 && start.elapsed() < Duration::from_secs(5) {
            if let Some((next, Some(picture))) = channel.read(seen) {
                let now = number(&picture);
                assert!(now > last);
                (seen, last, left) = (next, now, left - 1);
            }
        }
        reading.fetch_sub(1, SeqCst);
        left
    };
    thread::scope(|scope| {
        let readers = [(); 3].map(|()| scope.spawn(read));
        // Serie zapisów bez przerw, żeby odczyty często w nie trafiały.
        let start = Instant::now();
        for value in 1.. {
            owner.publish(Some(&picture(value)), "torn");
            if value % 8 == 0 {
                thread::sleep(Duration::from_micros(50));
            }
            if reading.load(SeqCst) == 0 || start.elapsed() > Duration::from_secs(6) {
                break;
            }
        }
        assert_eq!(readers.map(|reader| reader.join().unwrap()), [0; 3]);
    });
}

#[test]
fn a_different_layout_is_refused_and_the_program_captures_alone() {
    // Inna wersja, inny rozmiar i pamięć mniejsza niż nasz układ.
    for (size, stamp) in [(65_536, 2 << 32 | 9_999), (65_536, 1 << 32 | 8), (8, 0)] {
        let (name, world) = (name(), world());
        let _other = shared::occupy(name, size, stamp);
        assert!(Channel::shared(name).is_err());
        let feed = Feed::of(program(name, world));
        until("no picture", || feed.latest().is_some());
    }
}

#[test]
fn a_hanging_program_does_not_freeze_the_others() {
    let (name, world) = (name(), world());
    let hanging = Channel::shared(name).unwrap();
    let _owner = hanging.own(MS).unwrap();
    let feed = Feed::of(program(name, world));
    until("still waiting for the hanging one", || {
        feed.latest().is_some()
    });
}
