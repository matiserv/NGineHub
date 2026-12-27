//! To samo między prawdziwymi osobnymi procesami: hub oddaje urządzenie,
//! a silnik startuje, kończy pracę albo zostaje zabity w dowolnej chwili.
use super::tests::usb;
use super::*;
use std::io::{BufRead, BufReader, Read, Write};
use std::process::{Child, ChildStdin, ChildStdout, Command, Stdio};

const KEY: &str = "NGINEHUB_TEST_LENT_KEY";
const ROLE: &str = "NGINEHUB_TEST_LENT_ROLE";

/// Drugi program. Bez zmiennych środowiska od testów niżej nic nie robi.
#[test]
#[ignore = "uruchamiają go pozostałe testy"]
fn another_program() {
    let (Ok(key), Ok(role)) = (std::env::var(KEY), std::env::var(ROLE)) else {
        return;
    };
    let watched = Watched::of(Some(key.clone()));
    let say = |text: &str| {
        println!("@{text}");
        let _ = io::stdout().flush();
    };
    let wait = || {
        let _ = io::stdin().lines().next();
    };
    match role.as_str() {
        "hub" => {
            let _lent = match lend(&key) {
                Ok(lent) => lent,
                Err(error) if error.kind() == io::ErrorKind::ResourceBusy => {
                    say("busy");
                    return;
                }
                Err(error) => panic!("{error}"),
            };
            say("lent");
            wait();
        }
        "writer" => {
            let _held = watched.enter().unwrap();
            say("writing");
            wait();
        }
        "saver" => {
            let _saving = saving(&key).unwrap();
            say("saving");
            wait();
            // Każdy raport zapisu musi jeszcze wyjść.
            assert!((0..20).all(|_| watched.enter().is_ok()));
            say("saved");
        }
        "newcomer" => {
            let device = watched.enter().is_ok();
            let (other, survey) = (enter(&key).is_ok(), enter_any().is_ok());
            let save = saving(&key).is_ok();
            say(&format!("{device} {other} {save} {survey}"));
        }
        other => panic!("{other}"),
    }
}

struct Program {
    child: Child,
    input: ChildStdin,
    output: BufReader<ChildStdout>,
}

impl Program {
    fn start(key: &str, role: &str) -> Self {
        Self::start_in(key, role, None)
    }

    fn start_in(key: &str, role: &str, home: Option<&std::path::Path>) -> Self {
        let mut command = Command::new(std::env::current_exe().unwrap());
        if let Some(home) = home {
            command
                .env("HOME", home)
                .env("XDG_RUNTIME_DIR", home.join("run"))
                .env("XDG_DATA_HOME", home.join("data"));
        }
        let mut child = command
            .args(["hid::lent::processes::another_program", "--exact"])
            .args(["--ignored", "--nocapture", "--test-threads=1"])
            .env(KEY, key)
            .env("NGINEHUB_TEST_LENT_SCOPE", super::test_scope().to_string())
            .env(ROLE, role)
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .spawn()
            .unwrap();
        Self {
            input: child.stdin.take().unwrap(),
            output: BufReader::new(child.stdout.take().unwrap()),
            child,
        }
    }

    fn says(&mut self) -> String {
        let mut lines = self.output.by_ref().lines().map(Result::unwrap);
        let line = lines.find_map(|line| line.split_once('@').map(|(_, said)| said.to_owned()));
        line.expect("the other program ended early")
    }

    fn go_on(&mut self) {
        self.input.write_all(b"\n").unwrap();
    }

    /// Program, który tylko odpowiada i sam się kończy.
    fn asked(key: &str) -> String {
        let mut program = Self::start(key, "newcomer");
        let answer = program.says();
        let _ = program.output.read_to_string(&mut String::new());
        program.child.wait().unwrap();
        answer
    }

    /// Tak kończy awaria albo Menedżer zadań.
    fn kill(mut self) {
        self.child.kill().unwrap();
        self.child.wait().unwrap();
    }
}

#[test]
fn only_one_process_can_borrow_a_receiver_even_for_different_slots() {
    let key = usb(0xa24);
    let mut hub = Program::start(&format!("{key}:1"), "hub");
    assert_eq!(hub.says(), "lent");
    let mut other = Program::start(&format!("{}:2", key.to_uppercase()), "hub");
    assert_eq!(other.says(), "busy");
    assert!(other.child.wait().unwrap().success());
    assert_eq!(Program::asked(key), "false false false false");
    hub.kill();
    let mut next = Program::start(key, "hub");
    assert_eq!(next.says(), "lent");
    next.kill();
}

#[cfg(target_os = "linux")]
#[test]
fn other_data_and_runtime_directories_cannot_split_ownership() {
    let key = usb(0xa25);
    let base = std::env::temp_dir().join(format!("test-lent-{key}"));
    let mut hub = Program::start_in(key, "hub", Some(&base.join("first")));
    assert_eq!(hub.says(), "lent");
    let mut other = Program::start_in(key, "newcomer", Some(&base.join("second")));
    assert_eq!(other.says(), "false false false false");
    assert!(other.child.wait().unwrap().success());
    hub.kill();
}

#[cfg(target_os = "linux")]
#[test]
fn broken_busy_and_saving_files_block_work_and_lending() {
    for (mark, answer) in [
        (busy as fn(&str) -> String, "false false true"),
        (saving_mark, "true true false"),
    ] {
        // Poprzedni proces próbny mógł założyć drugi z plików.
        let now = std::time::UNIX_EPOCH.elapsed().unwrap().as_nanos();
        let key = &format!("{now:032x}");
        // Katalog w miejscu pliku psuje odczyt i zapis również dla roota.
        let path = Mark::path(&mark(key)).unwrap();
        std::fs::create_dir(&path).unwrap();
        let response = Program::asked(key);
        let refused = lend_within(key, Duration::from_millis(100)).is_err();
        std::fs::remove_dir(&path).unwrap();
        assert!(response.starts_with(answer), "{response}");
        assert!(refused);
    }
}

fn until(mut done: impl FnMut() -> bool) {
    let end = Instant::now() + Duration::from_secs(5);
    while !done() {
        assert!(Instant::now() < end, "nothing changed in time");
        std::thread::sleep(Duration::from_millis(10));
    }
}

#[test]
fn an_engine_started_during_a_recording_stays_away_and_a_crash_gives_the_device_back() {
    let key = usb(0xa21);
    // Silnik, który działał już wcześniej.
    let running = Watched::of(Some(key.into()));
    assert!(running.enter().is_ok());
    let mut hub = Program::start(key, "hub");
    assert_eq!(hub.says(), "lent");
    assert!(running.enter().is_err());
    assert_eq!(Program::asked(key), "false false false false");
    hub.kill();
    until(|| running.enter().is_ok());
    // Spis wszystkich urządzeń może tu jeszcze wstrzymywać inny test.
    assert!(Program::asked(key).starts_with("true true true"));
}

#[test]
fn no_confirmation_means_no_recording_and_leaves_nothing_behind() {
    let key = usb(0xa22);
    let mut writer = Program::start(key, "writer");
    assert_eq!(writer.says(), "writing");
    let refused = lend_within(key, Duration::from_millis(300)).err().unwrap();
    assert_eq!(refused.kind(), io::ErrorKind::ResourceBusy);
    // Odwołane nagranie nie blokuje nikogo.
    assert!(Program::asked(key).starts_with("true true true"));
    // Zabity program niczego już nie wyśle.
    writer.kill();
    drop(lend_within(key, Duration::from_secs(5)).unwrap());
}

#[test]
fn a_recording_waits_until_another_program_finishes_its_save() {
    let key = usb(0xa23);
    let mut saver = Program::start(key, "saver");
    assert_eq!(saver.says(), "saving");
    std::thread::scope(|scope| {
        let lending = scope.spawn(|| lend(key).map(|lent| (lent, Instant::now())));
        std::thread::sleep(FAREWELL + FRESH * 6);
        assert!(!lending.is_finished() && is_leaving(key) && !is_lent(key));
        saver.go_on();
        assert_eq!(saver.says(), "saved");
        drop(lending.join().unwrap().unwrap());
    });
    // Program zabity w trakcie zapisu nie blokuje nagrań na zawsze.
    let mut saver = Program::start(key, "saver");
    assert_eq!(saver.says(), "saving");
    saver.kill();
    drop(lend(key).unwrap());
}
