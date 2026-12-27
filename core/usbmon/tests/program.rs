//! Prawdziwy program uruchomiony jako zwykły użytkownik. Ma odmówić, zanim
//! czegokolwiek dotknie.
#![cfg(target_os = "linux")]

use std::process::{Command, Output, Stdio};

use ngine_usbmon::helper::code;

const GOOD: [&str; 5] = ["record", "1-2", "1", "9", "046d:c08b:2703"];

fn run(arguments: &[&str], uid: Option<&str>) -> Output {
    let mut command = Command::new(env!("CARGO_BIN_EXE_nginehub-usbmon"));
    command.args(arguments).env_clear();
    if let Some(uid) = uid {
        command.env("PKEXEC_UID", uid);
    }
    command
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .unwrap()
        .wait_with_output()
        .unwrap()
}

fn is_root() -> bool {
    std::fs::metadata("/proc/self").is_ok_and(|info| {
        use std::os::unix::fs::MetadataExt;
        info.uid() == 0
    })
}

#[test]
fn without_pkexec_it_refuses_and_writes_no_recording() {
    let mut cases = vec![run(&GOOD, None)];
    // Root z podanym `PKEXEC_UID` przeszedłby dalej, do sprawdzania sprzętu.
    if !is_root() {
        cases.push(run(&GOOD, Some("1000")));
        cases.push(run(&GOOD, Some("0")));
        cases.push(run(
            &["load", "1-2", "1", "9", "046d:c08b:2703"],
            Some("1000"),
        ));
        cases.push(run(&["--help"], Some("1000")));
    }
    for output in cases {
        assert_eq!(output.status.code(), Some(code::REFUSED));
        assert!(output.stdout.is_empty());
        assert_eq!(output.stderr, b"nginehub-usbmon: run it through pkexec\n");
    }
}

/// Kontener CI działa jako root, więc tam sprawdzamy następny krok.
#[test]
fn root_with_a_wrong_order_is_refused_before_anything_is_opened() {
    if !is_root() {
        eprintln!("pominięto: ten krok widzi tylko root");
        return;
    }
    for bad in [
        &["record"][..],
        &["record", "../1-2", "1", "9", "046d:c08b:2703"],
        &["sh", "1-2", "1", "9", "046d:c08b:2703"],
    ] {
        let output = run(bad, Some("1000"));
        assert_eq!(output.status.code(), Some(code::ARGUMENTS));
        assert!(output.stdout.is_empty());
    }
    let absent = run(
        &["record", "99-9", "99", "9", "ffff:ffff:ffff"],
        Some("1000"),
    );
    assert_eq!(absent.status.code(), Some(code::GONE));
    // Zwykły plik zamiast potoku: nagrania nie da się zapisać na dysku.
    let file = tempfile::tempfile().unwrap();
    let status = Command::new(env!("CARGO_BIN_EXE_nginehub-usbmon"))
        .args(GOOD)
        .env("PKEXEC_UID", "1000")
        .stdin(Stdio::piped())
        .stdout(file)
        .stderr(Stdio::piped())
        .status()
        .unwrap();
    assert_eq!(status.code(), Some(code::REFUSED));
}
