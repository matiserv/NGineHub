//! Podłożone dane prywatne w nagraniach obu programów.

use super::corpus::{
    self, Act, PEOPLE, Person, Scene, Step, TOOLS, Tool, assert_absent, contains, spellings,
};
use super::*;
use crate::usb_record::{self, Capture, Recording, Wanted};

fn capture(scene: &Scene, who: &Person, tool: Tool) -> Capture {
    let file = corpus::pcap(scene, who, tool);
    open(scene, &file)
}

pub(crate) fn open(scene: &Scene, file: &[u8]) -> Capture {
    let wanted = Wanted {
        model: scene.model,
        connected: &[],
        serials: &[],
    };
    usb_record::read(file, &wanted).unwrap_or_else(|why| panic!("{}: {why:?}", scene.name))
}

pub(crate) fn everything(capture: &mut Capture) -> Recording {
    capture.store_mut().include_all(true);
    let consent = capture.store_mut().agree();
    capture.finish(consent)
}

/// Sekcje nagrania w takim zapisie, jaki ma raport, po ostatniej kontroli.
pub(crate) fn text(scene: &Scene, recording: &Recording) -> String {
    let mut text = String::new();
    let (vid, pid) = scene.model;
    for part in recording.units.iter().flat_map(|unit| &unit.parts) {
        let place = part.place.name();
        text += &format!(
            "[recording {vid:04X}:{pid:04X} {place} {}]\n",
            recording.tool
        );
        for line in part.quiet.iter().map(Quiet::line) {
            text += &format!("{line}\n");
        }
        for row in part.groups.iter().flat_map(|(_, rows)| rows) {
            text += &format!("{}\n", row.line());
        }
    }
    let guard = Guard {
        serials: &[],
        receipt: Some(&recording.receipt),
    };
    // Ostatnia kontrola nie ma tu nic do poprawienia.
    let checked = check(&text, &guard).into_text();
    for (before, after) in text.lines().zip(checked.lines()) {
        assert_eq!(before, after, "{}", scene.name);
    }
    checked
}

pub(crate) fn has(text: &str, wanted: &[u8]) -> bool {
    contains(text.as_bytes(), &spellings(wanted)[1])
}

#[test]
fn losing_a_hidpp_answer_never_exposes_a_name_or_memory() {
    for missed in [1, 3, 5, 7] {
        for tool in TOOLS {
            for consent in [false, true] {
                let [a, b] = PEOPLE.map(|who| {
                    let mut scene = corpus::scenes(&who).remove(0);
                    assert_eq!(scene.name, "logitech");
                    scene.steps.remove(missed);
                    let mut capture = capture(&scene, &who, tool);
                    let recording = if consent {
                        everything(&mut capture)
                    } else {
                        capture.finish(None)
                    };
                    let result = text(&scene, &recording);
                    assert_absent(scene.name, result.as_bytes(), &scene.forbidden);
                    result
                });
                assert_eq!(a, b, "{missed}, {tool:?}, {consent}");
            }
        }
    }
}

#[test]
fn protected_data_never_reaches_a_recording_even_with_every_option_on() {
    let [first, second] = PEOPLE.map(|who| (corpus::scenes(&who), who));
    for (a, b) in first.0.iter().zip(&second.0) {
        for tool in TOOLS {
            let mut both = [(a, &first.1), (b, &second.1)].map(|(scene, who)| {
                let mut capture = capture(scene, who, tool);
                let recording = everything(&mut capture);
                let text = text(scene, &recording);
                for (what, data) in [
                    ("report", text.clone()),
                    ("recording", format!("{recording:?}")),
                    ("capture", format!("{capture:?} {:?}", capture.store())),
                ] {
                    assert_absent(
                        &format!("{} {what}", scene.name),
                        data.as_bytes(),
                        &scene.forbidden,
                    );
                }
                text
            });
            // Ten sam raport, choć inny był tekst, ruch, makro i numer.
            let [a_text, b_text] = &mut both;
            assert_eq!(a_text, b_text, "{} {tool:?}", a.name);
        }
    }
}

#[test]
fn unrecognised_data_needs_consent_and_useful_data_does_not() {
    for who in &PEOPLE {
        for scene in corpus::scenes(who) {
            for tool in TOOLS {
                let mut capture = capture(&scene, who, tool);
                let plain = text(&scene, &capture.finish(None));
                let full = text(&scene, &everything(&mut capture));
                let name = scene.name;
                for wanted in &scene.useful {
                    assert!(has(&plain, wanted), "{name}: {wanted:02X?} in\n{plain}");
                }
                assert_absent(name, plain.as_bytes(), &scene.conditional);
                for wanted in &scene.conditional {
                    assert!(has(&full, wanted), "{name}: {wanted:02X?} in\n{full}");
                }
                // Zgoda nie przechodzi na następny raport.
                assert_eq!(text(&scene, &capture.finish(None)), plain, "{name}");
            }
        }
    }
}

/// Efekt świetlny może reagować na klawisze innego urządzenia, których nagranie
/// nie ma.
#[test]
fn a_recording_does_not_say_exactly_when_a_light_was_sent() {
    let light = |command| {
        let mut report = vec![0; 91];
        (report[2], report[6], report[7], report[8]) = (0x1f, 6, 0x0f, command);
        report[89] = report[3..89].iter().fold(0, |sum, byte| sum ^ byte);
        report
    };
    let recorded = |model, late: u64| {
        let mut scene = corpus::scenes(&PEOPLE[0]).remove(1);
        scene.model = model;
        scene.interfaces[1].collections = vec![corpus::vendor(0xff13, 1, 0, 90)];
        scene.steps.clear();
        // Klatka, efekt i jasność. Przesunięcie nie wychodzi poza sekundę.
        for (at, command) in [(5000, 3), (5200, 2), (7100, 4), (7400, 3)] {
            for (after, act) in [(0, Act::SetFeature), (2, Act::GetFeature)] {
                scene.steps.push(Step {
                    at: (at + after + late) * corpus::MS,
                    interface: 1,
                    act,
                    data: light(command),
                });
            }
        }
        let file = corpus::pcap(&scene, &PEOPLE[0], Tool::UsbPcap);
        let mut capture = open(&scene, &file);
        let plain = text(&scene, &capture.finish(None));
        (plain, text(&scene, &everything(&mut capture)))
    };
    // Razer i nieznane urządzenie, na którego dane nikt się nie zgodził.
    for model in [(0x1532, 0x0084), (0x1234, 0x5678)] {
        let [(plain, full), (late, full_late)] = [0, 170].map(|late| recorded(model, late));
        assert_eq!(plain, late);
        assert!(plain.contains("5.000 >f"), "{plain}");
        assert!(!plain.contains("answers"), "{plain}");
        // Dołączone dane mają dokładny czas, bo na nie użytkownik się zgodził.
        assert_eq!(full != full_late, model.0 == 0x1234);
    }
}

#[test]
fn an_unfinished_choice_shows_only_what_was_chosen() {
    let who = &PEOPLE[0];
    let scene = &corpus::scenes(who)[1];
    let mut capture = capture(scene, who, Tool::UsbPcap);
    let store = capture.store_mut();
    let wanted = &spellings(&scene.conditional[0])[1];
    let groups = store.groups();
    assert!(groups.iter().all(|group| group.place == "if1"));
    // Podgląd też nie ma danych prywatnych.
    for view in groups.iter().flat_map(|group| store.items(group.id)) {
        assert_absent("preview", view.preview.text().as_bytes(), &scene.forbidden);
        assert!(!format!("{view:?}").contains("07 21"));
    }
    let mut items = groups.iter().flat_map(|group| store.items(group.id));
    let has_dpi = |item: &ItemView| contains(item.preview.text().as_bytes(), wanted);
    let dpi = items.find(has_dpi).unwrap().id;
    drop(items);
    store.include(dpi, true);
    assert!(store.included_size() >= wanted.len());
    let consent = store.agree();
    let recording = capture.finish(consent);
    let text = text(scene, &recording);
    assert!(has(&text, &scene.conditional[0]));
    assert!(!has(&text, &scene.conditional[1]));
    assert_eq!((recording.receipt.count(), consented(&text)), (1, 1));
}

/// To samo nagranie bez opisów raportów, np. gdy zaczęło się po podłączeniu.
fn without_reports(file: &[u8]) -> Vec<u8> {
    let number = |at: usize| u32::from_ne_bytes(file[at..at + 4].try_into().unwrap());
    let (mut found, mut at) = (file[..24].to_vec(), 24);
    let mut left_out = Vec::new();
    while at < file.len() {
        let end = at + 16 + number(at + 8) as usize;
        let packet = &file[at + 16..end];
        let id = &packet[2..10];
        if packet[22] == 2 && packet.get(28..30) == Some(&[0x81, 6]) {
            left_out.push(id);
        }
        if packet[22] != 2 || !left_out.contains(&id) {
            found.extend(&file[at..end]);
        }
        at = end;
    }
    found
}

#[test]
fn a_recording_without_report_descriptors_hides_as_much() {
    let [first, second] = PEOPLE.map(|who| (corpus::scenes(&who), who));
    for (a, b) in first.0.iter().zip(&second.0) {
        let both = [(a, &first.1), (b, &second.1)].map(|(scene, who)| {
            let file = without_reports(&corpus::pcap(scene, who, Tool::UsbPcap));
            let wanted = Wanted {
                model: scene.model,
                connected: &[],
                serials: &[],
            };
            let Ok(mut capture) = usb_record::read(&file[..], &wanted) else {
                return String::new();
            };
            let text = text(scene, &everything(&mut capture));
            assert_absent(scene.name, text.as_bytes(), &scene.forbidden);
            text
        });
        assert_eq!(both[0], both[1], "{}", a.name);
    }
}

/// Prywatne polecenia znanych klawiatur i myszy: model, kolekcja, dane bez
/// numeru raportu i to, czego nie wolno pokazać.
type Private = (
    &'static str,
    (u16, u16),
    (u16, u8),
    &'static [u8],
    &'static [u8],
);

const TYPED: &[u8] = b"hunter2secret1";

#[rustfmt::skip]
const PRIVATE: [Private; 8] = [
    ("VIA macro", (0x3434, 0x0110), (0xff60, 0x61), b"\x0f\0\0\x0ehunter2secret1", TYPED),
    ("VIA keymap", (0x3434, 0x0110), (0xff60, 0x61), &[0x13, 0, 0, 14, 0, 0x15, 0, 0x16, 0, 0x17, 0, 0x18], &[0x15, 0, 0x16, 0, 0x17]),
    ("Bragi file", (0x1b1c, 0x1bab), (0xff42, 1), b"\x08\x09\0\0hunter2secret1", TYPED),
    ("NXP name", (0x1b1c, 0x1b13), (0xffc2, 4), b"\x07\x16\x01A\0n\0n\0a\0", b"A\0n\0n\0a"),
    ("SONiX keys", (0x0c45, 0x8006), (0xff68, 0x61), b"\xaa\x22\x0e\0\0\0\0\0hunter2secret1", TYPED),
    ("SONiX macro", (0x0c45, 0x8006), (0xff68, 0x61), b"\xaa\x25\x0e\x90\x01\0\x01\0hunter2secret1", TYPED),
    ("ASUS binding", (0x0b05, 0x1910), (0xff01, 1), &[0x51, 0x21, 0, 0, 1, 1, 4, 5, 6, 7], &[4, 5, 6, 7]),
    ("Compx macro", (0x3554, 0xf58a), (0xff02, 2), &[8, 7, 0, 1, 0x20, 10, 0x68, 0x75, 0x6e, 0x74, 0x65, 0x72, 0x32, 0x73, 0x65, 0x63, 0x18], b"hunter2sec"),
];

#[test]
fn private_commands_stay_hidden_whichever_way_they_are_sent() {
    for (name, model, (page, usage), data, secret) in PRIVATE {
        let id = if name.starts_with("Compx") { 8 } else { 0 };
        let length = match name {
            "Compx macro" => 17,
            _ if name.starts_with("VIA") => 33,
            _ => 65,
        };
        let mut sent = [&[0][usize::from(id != 0)..], data].concat();
        sent.resize(length, 0);
        // Raportu Feature klawiatury z VIA nie mają.
        let acts = [Act::Write, Act::SetOutput, Act::SetFeature];
        for act in &acts[..if name.starts_with("VIA") { 2 } else { 3 }] {
            let size = length as u8 - 1;
            let mut scene = corpus::scenes(&PEOPLE[0]).remove(1);
            scene.model = model;
            scene.interfaces[1].collections = vec![corpus::vendor(page, usage, id, size)];
            scene.steps = vec![Step {
                at: 1_000_000,
                interface: 1,
                act: *act,
                data: sent.clone(),
            }];
            let file = corpus::pcap(&scene, &PEOPLE[0], Tool::UsbPcap);
            for file in [without_reports(&file), file] {
                let text = text(&scene, &everything(&mut open(&scene, &file)));
                assert_absent(name, text.as_bytes(), &[secret.to_vec()]);
                // Zostaje sam wiersz z długością.
                assert!(text.contains(&format!("?{length} :")), "{name}: {text}");
            }
        }
    }
}

/// Każe tej samej binarce testów czytać za duże nagranie w pustym folderze.
const CHILD: &str = "NGINE_FULL_STORE";

/// Uruchamiane tylko z testu poniżej, w osobnym procesie.
#[test]
fn an_import_of_too_much_data() {
    if std::env::var_os(CHILD).is_none() {
        return;
    }
    let who = &PEOPLE[0];
    let mut scene = corpus::scenes(who).remove(1);
    let first = scene.steps[0].clone();
    // Coraz inne polecenia, żeby nie były serią klatek świateł.
    for n in 0..30_000u32 {
        let [a, b, ..] = n.to_le_bytes();
        let mut step = first.clone();
        step.at = 10_000_000 + u64::from(n) * 50_000;
        step.data[1..5].copy_from_slice(&[a, b, 0x5a, 0xa5]);
        step.data[5..].fill(0x66);
        scene.steps.push(step);
    }
    let mut capture = capture(&scene, who, Tool::UsbPcap);
    let store = capture.store();
    assert!(store.lost() > 1000 && store.available() <= Limits::WIZARD.items);
    let recording = everything(&mut capture);
    assert!(recording.receipt.count() > 1000);
    drop(capture);
}

#[test]
fn too_much_data_is_lost_and_never_written_to_the_disk() {
    let folder = tempfile::tempdir().unwrap();
    let place = folder.path();
    let this = std::thread::current().name().unwrap().to_owned();
    let name = "too_much_data_is_lost_and_never_written_to_the_disk";
    let mut child = std::process::Command::new(std::env::current_exe().unwrap());
    child.args(["--exact", &this.replace(name, "an_import_of_too_much_data")]);
    for folder in ["TEMP", "TMP", "TMPDIR", "LOCALAPPDATA", "XDG_DATA_HOME"] {
        child.env(folder, place);
    }
    let done = child.env(CHILD, "1").current_dir(place).output().unwrap();
    let text = String::from_utf8_lossy(&done.stdout);
    assert!(done.status.success() && text.contains("1 passed"), "{text}");
    assert_eq!(std::fs::read_dir(place).unwrap().count(), 0);
}

/// Ile wierszy ma treść dołączoną za zgodą.
fn consented(text: &str) -> usize {
    let ops = text.lines().filter_map(Op::parse);
    ops.filter(|op| op.reason == Some(Reason::Unrecognised) && op.hidden == 0)
        .count()
}

#[test]
fn a_consent_works_only_for_its_own_choice_and_recording() {
    let who = &PEOPLE[0];
    let scene = &corpus::scenes(who)[1];
    let mut first = capture(scene, who, Tool::Usbmon);
    let mut second = capture(scene, who, Tool::Usbmon);
    let plain = text(scene, &first.finish(None));
    assert!(first.store_mut().agree().is_none());
    // Zgoda na inne nagranie.
    first.store_mut().include_all(true);
    let foreign = first.store_mut().agree();
    second.store_mut().include_all(true);
    assert_eq!(text(scene, &second.finish(foreign)), plain);
    // Wybór zmieniony po zgodzie.
    first.store_mut().include_all(true);
    let old = first.store_mut().agree();
    let group = first.store().groups()[0].id;
    first.store_mut().include_group(group, true);
    assert_eq!(text(scene, &first.finish(old)), plain);
    // Po zapisaniu raportu żadna kopia nagrania nie ma już ważnej zgody.
    let recording = everything(&mut first);
    let copy = recording.clone();
    let full = text(scene, &recording);
    assert_ne!(full, plain);
    recording.receipt.spend();
    let guard = Guard {
        serials: &[],
        receipt: Some(&copy.receipt),
    };
    let late = check(&full, &guard);
    assert!(late.fixes > 0);
    assert_absent("late", late.text().as_bytes(), &scene.conditional);
}
