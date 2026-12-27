//! Podłożone dane prywatne w dzienniku, w danych dla huba i w prawdziwym pliku
//! awarii. Rozmowy są wspólne z importem nagrań.

use std::process::Command;

use super::*;
use crate::privacy::tests::corpus::{self, Act, PEOPLE, Scene, assert_absent, spellings};
use crate::privacy::{self, Collection, Guard, check, collections};

/// Jak system dzieli interfejs na ścieżki.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum System {
    /// Jedna ścieżka na kolekcję.
    Windows,
    /// Jedna ścieżka na interfejs.
    Linux,
}

const SYSTEMS: [System; 2] = [System::Windows, System::Linux];

/// Ścieżka i kolekcje, które na niej są.
struct Path {
    name: String,
    interface: u8,
    collections: Vec<Collection>,
    /// Numer raportów. `None`, gdy ścieżka ma cały interfejs.
    id: Option<u8>,
}

fn paths(scene: &Scene, system: System) -> Vec<Path> {
    let mut found = Vec::new();
    for (n, one) in scene.interfaces.iter().enumerate() {
        let interface = n as u8;
        if system == System::Linux {
            found.push(Path {
                name: format!("/dev/hidraw{n}"),
                interface,
                collections: collections(&one.descriptor()).unwrap(),
                id: None,
            });
            continue;
        }
        for (m, descriptor) in one.collections.iter().enumerate() {
            found.push(Path {
                name: format!("mi_{n:02}&col{m:02}"),
                interface,
                collections: collections(descriptor).unwrap(),
                id: Some(corpus::number(descriptor)),
            });
        }
    }
    found
}

fn identity(scene: &Scene, path: &Path) -> Identity {
    Identity {
        model: scene.model,
        instance: Some("one".into()),
        serial: None,
        spot: privacy::spot(Some(path.interface), Some(&path.collections)),
    }
}

fn place(scene: &Scene, path: &Path) -> Place {
    Place {
        vid: scene.model.0,
        pid: scene.model.1,
        interface: path.interface.into(),
        ..Place::default()
    }
}

/// Raporty w takiej kolejności i na takiej ścieżce, jak widzi je program.
fn play(
    scene: &Scene,
    system: System,
    mut open: impl FnMut(&Path) -> usize,
    mut act: impl FnMut(usize, Kind, &[u8], Moment),
) {
    let paths = paths(scene, system);
    let links: Vec<_> = paths.iter().map(&mut open).collect();
    for step in &scene.steps {
        let kind = match step.act {
            Act::Write => Kind::Write,
            Act::SetFeature => Kind::SetFeature,
            Act::GetFeature => Kind::GetFeature,
            Act::Read => Kind::Read,
            // Tego nie wysyła nasz program.
            Act::SetOutput => continue,
        };
        let is_here = |path: &Path| {
            let has_report = path.id.is_none_or(|id| id == 0 || id == step.data[0]);
            path.interface == step.interface && has_report
        };
        let at = paths.iter().position(is_here).unwrap();
        act(links[at], kind, &step.data, step.at);
    }
}

/// Dziennik po całej rozmowie.
fn journal(scene: &Scene, system: System) -> Recorder {
    let recorder = std::cell::RefCell::new(Recorder::default());
    play(
        scene,
        system,
        |path| {
            let identity = identity(scene, path);
            let place = place(scene, path);
            let mut recorder = recorder.borrow_mut();
            recorder
                .add(&path.name, identity, place, Some(scene.serial))
                .unwrap()
        },
        |link, kind, data, at| {
            let turn = Turn {
                end: corpus::START + at,
                took: 0,
                ..Turn::default()
            };
            let mut recorder = recorder.borrow_mut();
            recorder.record(Some(link), kind, data, Outcome::Done, turn);
        },
    );
    recorder.into_inner()
}

/// Sekcje rozmów w takim zapisie, jaki ma raport, po ostatniej kontroli.
fn report(links: &[Link]) -> String {
    let mut text = String::new();
    for link in links {
        let Place { vid, pid, .. } = link.place;
        text += &format!("[traffic {vid:04X}:{pid:04X}#1 test]\n");
        for op in link.talk.iter().chain(&link.stream) {
            text += &format!("{}\n", op.line(corpus::START));
        }
        for line in link.quiet.iter().map(Quiet::line) {
            text += &format!("{line}\n");
        }
    }
    check(&text, &Guard::default()).into_text()
}

/// Wszystko, co wychodzi z dziennika: dane dla huba, raport i opis awarii.
fn outputs(recorder: &Recorder) -> [(&'static str, String); 4] {
    let snapshot = recorder.snapshot("test");
    let mut crash = String::new();
    crate::trace::crash::append_journal(&mut crash, recorder);
    // W opisie awarii stoi czas od tej chwili, więc tylko on się różni.
    let without_time = |line: &str| match line.split_once(' ') {
        Some((time, rest)) if time.parse::<f64>().is_ok() => rest.to_owned(),
        _ => line.to_owned(),
    };
    let crash: Vec<_> = crash.lines().map(without_time).collect();
    [
        ("pipe", serde_json::to_string(&snapshot.links).unwrap()),
        ("report", report(&snapshot.links)),
        ("crash", crash.join("\n")),
        ("debug", format!("{:?}", snapshot.links)),
    ]
}

/// Klawiatura w każdym miejscu wśród kolekcji jednego interfejsu.
fn orders(scene: &Scene) -> Vec<Scene> {
    fn mixed(all: &[Vec<u8>]) -> Vec<Vec<Vec<u8>>> {
        if all.len() < 2 {
            return vec![all.to_vec()];
        }
        let each = (0..all.len()).flat_map(|n| {
            let mut rest = all.to_vec();
            let first = rest.remove(n);
            let rest = mixed(&rest).into_iter();
            rest.map(move |rest| [vec![first.clone()], rest].concat())
        });
        each.collect()
    }
    let longest = scene
        .interfaces
        .iter()
        .map(|one| one.collections.len())
        .max();
    let last = scene
        .interfaces
        .iter()
        .position(|one| Some(one.collections.len()) == longest);
    let Some(at) = last else { return Vec::new() };
    let orders = mixed(&scene.interfaces[at].collections).into_iter();
    orders
        .map(|collections| {
            let mut scene = scene.clone();
            scene.interfaces[at].collections = collections;
            scene
        })
        .collect()
}

#[test]
fn protected_data_never_leaves_the_journal_in_any_order_of_collections() {
    let [first, second] = PEOPLE.map(|who| corpus::scenes(&who));
    for (a, b) in first.iter().zip(&second) {
        for (a, b) in orders(a).iter().zip(&orders(b)) {
            for system in SYSTEMS {
                let both = [a, b].map(|scene| {
                    let found = outputs(&journal(scene, system));
                    for (what, text) in &found {
                        let what = format!("{} {system:?} {what}", scene.name);
                        assert_absent(&what, text.as_bytes(), &scene.forbidden);
                        // Dziennik nie pyta o zgodę, więc nie ma też tych danych.
                        assert_absent(&what, text.as_bytes(), &scene.conditional);
                    }
                    let report = &found[1].1;
                    for wanted in &scene.useful {
                        let is_there = corpus::contains(report.as_bytes(), &spellings(wanted)[1]);
                        assert!(
                            is_there,
                            "{} {system:?}: {wanted:02X?} in\n{report}",
                            a.name
                        );
                    }
                    found
                });
                assert_eq!(both[0], both[1], "{} {system:?}", a.name);
            }
        }
    }
}

#[test]
fn a_new_device_under_the_same_path_gets_its_own_rules() {
    let who = &PEOPLE[0];
    let scenes = corpus::scenes(who);
    let mut mouse = scenes
        .iter()
        .find(|scene| scene.name == "unknown with numbers")
        .unwrap()
        .clone();
    // Pierwsze urządzenie: sama kolekcja producenta na tych samych numerach.
    let ids = [7, 1, 2, 4];
    let mut plain = mouse.clone();
    plain.interfaces[0].collections = ids.map(|id| corpus::vendor(0xff13, 1, id, 15)).to_vec();
    plain
        .steps
        .retain(|step| step.act != Act::Read || step.data[0] == 7);
    mouse.model = plain.model;
    let [old, new] = [&plain, &mouse].map(|scene| paths(scene, System::Linux).remove(0));
    assert_eq!(old.name, new.name);
    let mut recorder = Recorder::default();
    let first = recorder.add(&old.name, identity(&plain, &old), place(&plain, &old), None);
    assert_eq!(recorder.find(&old.name, &identity(&plain, &old)), first);
    // Ten sam model i ta sama ścieżka, ale inny opis raportów albo numer.
    assert_eq!(recorder.find(&new.name, &identity(&mouse, &new)), None);
    let other = Identity {
        serial: Some(who.serial.into()),
        ..identity(&plain, &old)
    };
    assert_eq!(recorder.find(&old.name, &other), None);
    let second = recorder.add(&new.name, identity(&mouse, &new), place(&mouse, &new), None);
    assert_ne!(first, second);
    for step in mouse.steps.iter().filter(|step| step.act == Act::Read) {
        let turn = Turn {
            end: corpus::START + step.at,
            ..Turn::default()
        };
        recorder.record(second, Kind::Read, &step.data, Outcome::Done, turn);
    }
    let links = &recorder.links;
    assert!(links[1].link.talk.is_empty() && links[1].link.stream.is_empty());
    assert!(!links[1].link.quiet.is_empty());
}

/// Zmienne, które każą tej samej binarce testów się wywrócić.
const CHILD: &str = "NGINE_LEAK_CHILD";
/// Klucze pomiarów świateł: numer egzemplarza i adres lampy WLED.
const PACED: [&str; 2] = [
    "mouse/f7f7f7f7f7f7f7f7f7f7f7f7f7f7f7f7",
    "strip/wled:a4cf12fe0001",
];

// Keep the real recorder's 48-link cap. A Windows fixture may expose
// several HID paths. Run every batch in a fresh crash process.
const CRASH_BATCH: usize = 8;

/// Uruchamiane tylko z testu poniżej, w osobnym procesie.
#[test]
fn a_crashing_program() {
    let Ok(which) = std::env::var(CHILD) else {
        return;
    };
    let (who_system, batch) = which.rsplit_once(' ').unwrap();
    let (person, system) = who_system.split_once(' ').unwrap();
    let who = &PEOPLE[person.parse::<usize>().unwrap()];
    let system = SYSTEMS[system.parse::<usize>().unwrap()];
    log_panics("leaktest");
    let scenes = corpus::scenes(who);
    for scene in scenes
        .chunks(CRASH_BATCH)
        .nth(batch.parse().unwrap())
        .unwrap()
    {
        play(
            scene,
            system,
            |path| {
                let identity = identity(scene, path);
                add(&path.name, identity, place(scene, path), Some(scene.serial)).unwrap()
            },
            // Wszystko dzieje się teraz, więc klawisze są zaraz po poleceniach.
            |link, kind, data, _| record(Some(link), kind, data, Outcome::Done, Instant::now()),
        );
    }
    for key in PACED {
        let start = Instant::now();
        crate::pacing::Pace::new(key).sent(start, start);
    }
    let paced = snapshot("leaktest").pace;
    assert_eq!(paced.iter().filter(|one| one.frames == 1).count(), 2);
    note("test", "the test is over");
    // Biblioteka standardowa wkleja błąd w komunikat.
    let fails = |text: &str| -> Result<(), String> { Err(text.into()) };
    fails(std::str::from_utf8(who.text).unwrap()).unwrap();
}

#[test]
fn a_quoted_panic() {
    if std::env::var_os("NGINE_TEST_QUOTED_PANIC").is_some() {
        log_panics("quoted");
        panic!(r"didn't find 'example device name' in C:\Users\user_test\doc.txt, Jan on PCX");
    }
}

#[test]
fn crash_file_stderr_and_report_use_the_same_clean_message() {
    let place = tempfile::tempdir().unwrap();
    let child = Command::new(std::env::current_exe().unwrap())
        .args([
            "--exact",
            "trace::tests::leaks::a_quoted_panic",
            "--nocapture",
        ])
        .env("NGINE_TEST_QUOTED_PANIC", "1")
        .env("USERNAME", "Jan")
        .env("COMPUTERNAME", "PCX")
        .env("LOCALAPPDATA", place.path())
        .env("XDG_DATA_HOME", place.path())
        .output()
        .unwrap();
    assert!(!child.status.success());
    let files = files(place.path());
    let file = std::str::from_utf8(&files[0].1).unwrap();
    let stderr = std::str::from_utf8(&child.stderr).unwrap();
    let checked = check(file, &Guard::default());
    for text in [file, stderr, checked.text()] {
        assert!(
            text.contains(r#"didn't find "…" in C:\Users\~\doc.txt, ~ on PC"#),
            "{text}"
        );
        for secret in ["example device name", "user_test", "Jan on PCX"] {
            assert!(!text.contains(secret));
        }
    }
}

#[test]
fn a_real_crash_file_has_no_protected_data() {
    let folder = tempfile::tempdir().unwrap();
    let this = std::thread::current().name().unwrap().to_owned();
    let child = this.replace(
        "a_real_crash_file_has_no_protected_data",
        "a_crashing_program",
    );
    for system in 0..SYSTEMS.len() {
        for batch in 0..corpus::scenes(&PEOPLE[0]).len().div_ceil(CRASH_BATCH) {
            let both = [0, 1].map(|person| {
                let place = folder.path().join(format!("{person}-{system}-{batch}"));
                let child = Command::new(std::env::current_exe().unwrap())
                    .args(["--exact", &child, "--nocapture"])
                    .env(CHILD, format!("{person} {system} {batch}"))
                    .env("LOCALAPPDATA", &place)
                    .env("XDG_DATA_HOME", &place)
                    .output()
                    .unwrap();
                assert!(!child.status.success(), "{child:?}");
                let files = files(&place);
                let names: Vec<_> = files
                    .iter()
                    .map(|(path, _)| path.file_name().unwrap())
                    .collect();
                assert_eq!(names, ["crash-leaktest.txt"]);
                let data = &files[0].1;
                let text = std::str::from_utf8(data).unwrap();
                assert!(text.contains("the test is over") && text.contains("\ntraffic "));
                assert!(text.contains("on an `Err` value: \"…\""), "{text}");
                for data in [data, &child.stdout, &child.stderr] {
                    assert!(!corpus::contains(data, PEOPLE[person].text));
                }
                for key in PACED {
                    assert!(!text.contains(key.split(['/', ':']).next_back().unwrap()));
                }
                for scene in corpus::scenes(&PEOPLE[person])
                    .chunks(CRASH_BATCH)
                    .nth(batch)
                    .unwrap()
                {
                    for data in [data, &child.stdout, &child.stderr] {
                        assert_absent(scene.name, data, &scene.forbidden);
                        assert_absent(scene.name, data, &scene.conditional);
                    }
                    for wanted in &scene.useful {
                        assert!(
                            corpus::contains(data, &spellings(wanted)[1]),
                            "{}",
                            scene.name
                        );
                    }
                }
                traffic(text)
            });
            assert_eq!(both[0], both[1]);
        }
    }
}

/// Same rozmowy, bez czasu, bo dwa procesy nie działają równo.
fn traffic(text: &str) -> Vec<String> {
    let start = text.find("\ntraffic ").unwrap();
    // Zbieg okoliczności na wolnym komputerze może usunąć wiersz bez treści.
    let lines = text[start..].lines();
    let lines = lines.filter(|line| !line.ends_with(":unrecognised"));
    let words = lines.map(|line| {
        let words = line
            .split(' ')
            .filter(|word| word.parse::<f64>().is_err() || !word.contains('.'));
        words.collect::<Vec<_>>().join(" ")
    });
    words.collect()
}

fn files(folder: &std::path::Path) -> Vec<(std::path::PathBuf, Vec<u8>)> {
    let mut found = Vec::new();
    for entry in std::fs::read_dir(folder).unwrap() {
        let path = entry.unwrap().path();
        if path.is_dir() {
            found.extend(files(&path));
        } else {
            let data = std::fs::read(&path).unwrap();
            found.push((path, data));
        }
    }
    found
}

#[test]
fn media_keys_and_a_mouse_on_a_vendor_page_are_user_input() {
    for descriptor in [
        corpus::consumer(0),
        corpus::mouse(0),
        corpus::keyboard(0),
        corpus::disguised(0xff13, 0),
    ] {
        let spot = privacy::spot(Some(0), collections(&descriptor).as_deref());
        assert_eq!(spot.inputs, Inputs::User);
        // Raport do klawiatury bez numerów to najpewniej Caps Lock.
        let is_keyboard = spot.keys != Some(Default::default());
        let mut device = Bench::at(spot);
        device.record(Kind::Write, &[0, 0x0c, 2, 0xee], Outcome::Done, 0, 0, 0);
        device.record(Kind::Read, &[0x0c, 2, 0xee], Outcome::Done, 1000, 0, 0);
        assert_eq!(device.link().talk.is_empty(), is_keyboard);
        assert_eq!(device.link().quiet.len(), 1 + usize::from(is_keyboard));
    }
}
