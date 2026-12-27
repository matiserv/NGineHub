use super::*;
use crate::config::Rgb;
use crate::device::{Choice, Error, Input, Profiles, Storage, Unit};
use serde_json::json;

const DPI: Setting = Setting::DpiStage(1);

fn mouse(dpi: u32) -> Settings {
    Settings::new(Storage::Device, Origin::Device)
        .with(DPI, Input::range(dpi, 100..=8000, 100, Unit::Dpi))
        .with(Setting::Brightness, Input::Toggle(true))
}

fn dpi(points: &[Point]) -> Vec<Option<Value>> {
    let find = |point: &Point| {
        let mut known = point.values.iter().filter_map(Entry::known);
        known.find(|(setting, _)| *setting == DPI)
    };
    points
        .iter()
        .map(|point| find(point).map(|(_, value)| value))
        .collect()
}

fn history(dir: &tempfile::TempDir, key: &str) -> History {
    History::at(dir.path().join("device-history.json"), key.into())
}

/// Kolor ma tylko efekt 1, a aktywny poziom zależy od liczby poziomów.
struct Fake;

fn choice(selected: u32, values: impl IntoIterator<Item = u32>) -> Input {
    let all: Vec<_> = values.into_iter().map(|value| (value, "")).collect();
    Input::choice(selected, &Choice::list(&all))
}

impl Connection for Fake {
    fn read(&self) -> Result<Settings, Error> {
        Err(Error::Unavailable)
    }

    fn write(&self, _: &Settings, _: &Settings) -> Result<Settings, Error> {
        Err(Error::Unavailable)
    }

    fn reshape(&self, changed: Setting, draft: Settings) -> Settings {
        match changed {
            Setting::Effect if draft.number(changed) == Some(1) => {
                let draft = draft.without(Setting::Colour(1));
                draft.with(Setting::Colour(1), Input::Colour(Rgb(9, 9, 9)))
            }
            Setting::Effect => draft.without(Setting::Colour(1)),
            Setting::DpiStageCount => {
                let count = draft.number(changed).unwrap();
                let active = draft.number(Setting::ActiveDpiStage).unwrap().min(count);
                let draft = draft.without(Setting::ActiveDpiStage);
                draft.with(Setting::ActiveDpiStage, choice(active, 1..=count))
            }
            _ => draft,
        }
    }
}

#[test]
fn newest_points_come_first_and_each_device_keeps_a_few() {
    let dir = tempfile::tempdir().unwrap();
    let (one, two) = (history(&dir, "mouse/a"), history(&dir, "mouse/b"));
    assert!(one.points().is_empty());
    two.remember(&mouse(100)).unwrap();
    for dpi in 1..=PER_DEVICE as u32 + 2 {
        one.remember(&mouse(dpi * 100)).unwrap();
    }
    let newest: Vec<_> = (3..=7)
        .rev()
        .map(|n| Some(Value::Number(n * 100)))
        .collect();
    assert_eq!(dpi(&one.points()), newest);
    assert_eq!(dpi(&two.points()), [Some(Value::Number(100))]);
}

#[test]
fn the_same_state_takes_one_place() {
    let dir = tempfile::tempdir().unwrap();
    let history = history(&dir, "mouse/a");
    history.remember(&mouse(400)).unwrap();
    let first = std::fs::read(&history.path).unwrap();
    history.remember(&mouse(400)).unwrap();
    assert_eq!(std::fs::read(&history.path).unwrap(), first);
    history.remember(&mouse(800)).unwrap();
    history.remember(&mouse(400)).unwrap();
    let numbers = [400, 800].map(|dpi| Some(Value::Number(dpi)));
    assert_eq!(dpi(&history.points()), numbers);
    // Te same wartości w innym profilu to inne ustawienia.
    let mut second = mouse(400);
    second.profiles = Some(Profiles {
        active: 2,
        count: 3,
    });
    history.remember(&second).unwrap();
    assert_eq!(history.points().len(), 3);
    assert!(history.points()[0].fits(&second));
    assert!(!history.points()[0].fits(&mouse(400)));
}

#[test]
fn reopened_points_and_attempts_require_the_same_physical_dpi_layout() {
    let dir = tempfile::tempdir().unwrap();
    let before = mouse(400).with(Setting::ActiveDpiStage, choice(1, [1, 2]));
    let mut remapped = before.clone();
    remapped.dpi_slots = vec![0, 2];
    let mut reordered = mouse(800).with(Setting::ActiveDpiStage, choice(1, [1, 2]));
    reordered.dpi_slots = vec![0, 3];
    for (index, (old, current)) in [
        (before.clone(), mouse(800)),
        (mouse(800), before),
        (remapped, reordered),
    ]
    .into_iter()
    .enumerate()
    {
        let key = format!("mouse/{index}");
        let mut after = old.clone();
        assert!(after.set(DPI, Value::Number(1200)));
        let pending = unfinished(&old, &after);
        history(&dir, &key).begin(&pending).unwrap();
        let reopened = history(&dir, &key);
        let point = reopened.points().remove(0);
        assert!(point.fits(&old));
        assert!(!point.fits(&current));
        assert_eq!(point.apply(&current, &Fake), current);
        assert_eq!(pending.restore(&current, &Fake), current);
        assert!(reopened.unfinished_for("Test", &current).is_none());
        let next = unfinished(&current, &after);
        reopened.begin(&next).unwrap();
        assert_eq!(marks(&reopened), (index + 1) * 2);
    }
}

#[test]
fn the_oldest_points_of_all_devices_make_room() {
    let point = |at: usize| json!({ "at": at, "values": [] });
    let mut devices: Devices = (0..TOTAL)
        .map(|n| (n.to_string(), vec![point(n + 10)]))
        .collect();
    devices.insert("old".into(), vec![point(1), point(500)]);
    devices.insert("older".into(), vec![point(0)]);
    trim(&mut devices, "");
    assert_eq!(devices.values().map(Vec::len).sum::<usize>(), TOTAL);
    assert!(!devices.contains_key("older") && !devices.contains_key("0"));
    assert_eq!(devices["old"], [point(500)]);
}

#[test]
fn only_values_known_from_the_device_are_kept() {
    let mut settings = mouse(800);
    settings.not_reported = vec![Setting::Brightness];
    let point = Point::of(&settings).unwrap();
    assert_eq!(point.values, [Entry::Known(DPI, Value::Number(800))]);
    settings.origin = Origin::Remembered;
    assert!(Point::of(&settings).is_some());
    settings.origin = Origin::Assumed;
    assert!(Point::of(&settings).is_none());
    assert!(Point::of(&Settings::new(Storage::Device, Origin::Device)).is_none());
}

#[test]
fn a_damaged_file_is_set_aside_and_does_not_block_new_points() {
    for damaged in ["", "{", "[1, 2]", r#"{"mouse/a": 7}"#] {
        let dir = tempfile::tempdir().unwrap();
        let history = history(&dir, "mouse/a");
        std::fs::write(&history.path, damaged).unwrap();
        assert!(history.points().is_empty());
        history.remember(&mouse(400)).unwrap();
        assert_eq!(history.points().len(), 1);
        let copy = std::fs::read_to_string(dir.path().join("device-history.broken.json"));
        assert_eq!(copy.unwrap(), damaged);
    }
}

#[test]
fn settings_from_another_version_are_counted_and_stay_in_the_file() {
    let dir = tempfile::tempdir().unwrap();
    let history = history(&dir, "mouse/a");
    let newer = json!({ "at": 5, "model": "usb", "note": "x", "values": [
        [{ "DpiStage": 1 }, { "Number": 1600 }],
        ["FromTheFuture", { "Number": 1 }],
        ["Brightness", { "Text": "x" }],
    ] });
    let file = json!({ "mouse/a": ["another shape", newer], "mouse/b": [{ "at": "soon" }] });
    std::fs::write(&history.path, file.to_string()).unwrap();
    let points = history.points();
    assert_eq!(dpi(&points), [Some(Value::Number(1600))]);
    let wanted = points[0].apply(&mouse(400), &Fake);
    assert_eq!(wanted.changed_from(&mouse(400)), [DPI]);
    assert_eq!(points[0].missing_in(&wanted), 2);
    history.remember(&mouse(400)).unwrap();
    let after = read(&history.path).unwrap();
    assert_eq!(after["mouse/a"][..2], [json!("another shape"), newer]);
    assert_eq!(after["mouse/b"], [json!({ "at": "soon" })]);
}

#[test]
fn values_the_device_no_longer_accepts_are_left_alone() {
    let before = mouse(8000).with(Setting::MotionSync, Input::Toggle(true));
    let point = Point::of(&before.with(Setting::PollingRate, choice(8000, [1000, 8000])));
    let now = Settings::new(Storage::Device, Origin::Device)
        .with(DPI, Input::range(400, 100..=3200, 100, Unit::Dpi))
        .with(Setting::Brightness, Input::Toggle(false))
        .with(Setting::PollingRate, choice(1000, [500, 1000]));
    let wanted = point.as_ref().unwrap().apply(&now, &Fake);
    assert_eq!(wanted.changed_from(&now), [Setting::Brightness]);
    // Za wysokie DPI, brak 8000 Hz i brak Motion Sync.
    assert_eq!(point.unwrap().missing_in(&wanted), 3);
}

#[test]
fn values_unlocked_by_another_setting_come_back_too() {
    let state = |effect, active, count| {
        Settings::new(Storage::Device, Origin::Device)
            .with(Setting::Effect, choice(effect, [1, 2]))
            .with(Setting::ActiveDpiStage, choice(active, 1..=count))
            .with(Setting::DpiStageCount, choice(count, 1..=5))
    };
    let before = state(1, 5, 5).with(Setting::Colour(1), Input::Colour(Rgb(1, 2, 3)));
    let point = Point::of(&before).unwrap();
    let wanted = point.apply(&state(2, 1, 2), &Fake);
    assert_eq!(wanted, before);
    assert_eq!(point.missing_in(&wanted), 0);
}

/// Nieudany zapis, po którym `before` było ostatnim znanym stanem.
fn unfinished(before: &Settings, after: &Settings) -> Unfinished {
    Unfinished::new("Test", before, after, None).unwrap()
}

fn marks(history: &History) -> usize {
    let devices = read(&history.path).unwrap();
    devices
        .values()
        .flatten()
        .filter(|raw| is_marked(raw))
        .count()
}

#[test]
fn an_unfinished_save_is_found_after_a_restart_until_it_is_settled() {
    let dir = tempfile::tempdir().unwrap();
    let save = unfinished(&mouse(400), &mouse(800));
    history(&dir, "mouse/a").begin(&save).unwrap();
    // Program został zamknięty, zanim skończył. Drugi egzemplarz ma inny klucz.
    let after = history(&dir, "mouse/a");
    assert_eq!(after.unfinished(), Some(save.clone()));
    assert_eq!(history(&dir, "mouse/b").unfinished(), None);
    after.settle(&save, Some(&save));
    assert_eq!(after.unfinished(), Some(save.clone()));
    after.settle(&save, None);
    assert_eq!(after.unfinished(), None);
    // Sam punkt zostaje na liście wcześniejszych ustawień.
    assert_eq!(dpi(&after.points()), [Some(Value::Number(400))]);
}

#[test]
fn stale_completion_cannot_clear_a_newer_identical_attempt() {
    let dir = tempfile::tempdir().unwrap();
    let history = history(&dir, "mouse/a");
    let first = unfinished(&mouse(400), &mouse(800));
    let second = unfinished(&mouse(400), &mouse(800));
    history.begin(&first).unwrap();
    history.begin(&second).unwrap();
    history.settle(&first, None);
    assert_eq!(history.unfinished(), Some(second));
}

#[test]
fn the_point_and_marker_use_memory_before_an_override() {
    let mut before = mouse(400);
    before.unsaved = true;
    before.persisted.push((DPI, Value::Number(800)));
    let save = unfinished(&before, &before);
    assert_eq!(save.mark.tried, [Entry::Known(DPI, Value::Number(400))]);
    assert_eq!(save.restore(&mouse(400), &Fake), mouse(800));
}

#[test]
fn a_profile_has_one_mark_and_an_older_one_can_come_back() {
    let dir = tempfile::tempdir().unwrap();
    let history = history(&dir, "mouse/a");
    let first = unfinished(&mouse(400), &mouse(800));
    let second = unfinished(&mouse(800), &mouse(1600));
    history.begin(&first).unwrap();
    history.begin(&second).unwrap();
    history.settle(&first, None);
    assert_eq!(history.unfinished(), Some(second.clone()));
    assert_eq!(marks(&history), 1);
    // Drugi zapis niczego nie wysłał, więc nadal liczy się pierwszy.
    history.settle(&second, Some(&first));
    assert_eq!(history.unfinished(), Some(first.clone()));
    assert_eq!(marks(&history), 1);
    // Powrót zapisuje też punkt z tym samym stanem i nie gubi znacznika.
    history.remember(&mouse(400)).unwrap();
    assert_eq!(history.unfinished().unwrap().mark, first.mark);
    assert_eq!(history.points().len(), 2);
}

#[test]
fn limits_never_push_out_an_unfinished_save() {
    let dir = tempfile::tempdir().unwrap();
    let (one, two) = (history(&dir, "mouse/a"), history(&dir, "mouse/b"));
    let save = unfinished(&mouse(100), &mouse(200));
    one.begin(&save).unwrap();
    for dpi in 2..=PER_DEVICE as u32 + 3 {
        one.remember(&mouse(dpi * 100)).unwrap();
    }
    assert_eq!(one.unfinished(), Some(save));
    assert_eq!(one.points().len(), PER_DEVICE);
    two.remember(&mouse(100)).unwrap();

    let point = |at: usize| json!({ "at": at, "values": [] });
    let marked = json!({ "at": 0, "values": [], "unfinished": { "name": "", "tried": [] } });
    let mut devices: Devices = (0..TOTAL)
        .map(|n| (n.to_string(), vec![point(n + 10)]))
        .collect();
    devices.insert("lost".into(), vec![marked.clone(), point(1)]);
    trim(&mut devices, "lost");
    assert_eq!(devices["lost"], [marked.clone(), point(1)]);
    trim(&mut devices, "");
    assert_eq!(devices["lost"][0], marked);
    // Same znaczniki ponad limitem też zostają.
    let mut all: Devices = (0..=TOTAL)
        .map(|n| (n.to_string(), vec![marked.clone()]))
        .collect();
    trim(&mut all, "");
    assert_eq!(all.len(), TOTAL + 1);
}

#[test]
fn a_mark_does_not_touch_fields_of_newer_versions() {
    let dir = tempfile::tempdir().unwrap();
    let history = history(&dir, "mouse/a");
    let mut newer = serde_json::to_value(Point::of(&mouse(400)).unwrap()).unwrap();
    newer["note"] = json!("x");
    let odd = json!({ "at": 1, "values": [], "unfinished": "another shape" });
    let file = json!({ "mouse/a": [odd, newer] });
    std::fs::write(&history.path, file.to_string()).unwrap();
    assert_eq!(history.unfinished(), None);
    let point = history.points().remove(0);
    let save = unfinished(&mouse(400), &mouse(800));
    history.begin(&save).unwrap();
    let found = history.unfinished().unwrap();
    assert_eq!((found.point, found.mark), (point, save.mark.clone()));
    assert_eq!(read(&history.path).unwrap()["mouse/a"][1]["note"], "x");
    history.settle(&save, None);
    assert_eq!(read(&history.path).unwrap()["mouse/a"][1], newer);
}

#[test]
fn only_a_proof_ends_an_unfinished_save() {
    let (before, after) = (mouse(400), mouse(800));
    let save = unfinished(&before, &after);
    assert!(!save.is_needed("Test", &before));
    assert!(!save.is_needed("Test", &after));
    assert!(save.is_needed("Test", &mouse(1600)));
    // Inna mysz za odbiornikiem ani inny profil niczego nie dowodzą.
    let mut profile = mouse(400);
    profile.profiles = Some(Profiles {
        active: 2,
        count: 3,
    });
    let mut model = mouse(400);
    model.identity = Identity::Own("0e:06".into());
    for (name, now) in [("Other", &before), ("Test", &profile), ("Test", &model)] {
        assert!(!save.fits(name, now) && save.is_needed(name, now));
    }
    // Po przywracaniu fabrycznych nie wiadomo, jakie wartości miały być.
    let reset = unfinished(&before, &before);
    assert!(!reset.is_needed("Test", &before));
    assert!(reset.is_needed("Test", &after));
    let blind = |dpi| {
        let mut settings = mouse(dpi);
        settings.origin = Origin::Remembered;
        settings
    };
    let save = unfinished(&blind(400), &blind(800));
    assert!(save.is_needed("Test", &blind(400)));
    assert!(!save.is_needed("Test", &blind(800)));
    assert_eq!(save.possible(&blind(400), &Fake), blind(800));
}

/// Tak przedstawiają się dwie myszy "VXE R1 Pro" o różnych układach pamięci.
#[test]
fn a_point_belongs_to_the_model_and_not_to_its_name() {
    let dir = tempfile::tempdir().unwrap();
    let history = history(&dir, "mouse/receiver");
    let named = |number: &str, dpi| {
        let mut settings = mouse(dpi);
        settings.own_name = Some("R1 Pro");
        settings.identity = Identity::Own(number.into());
        settings
    };
    let (first, second) = (named("02:07", 400), named("02:7d", 800));
    history
        .begin(&unfinished(&first, &named("02:07", 1600)))
        .unwrap();
    history.remember(&second).unwrap();
    // Po odczycie z pliku punkty nadal pamiętają, czyje są.
    let points = history.points();
    let fits = |now| points.iter().map(|point| point.fits(now)).collect();
    let (of_first, of_second): (Vec<_>, Vec<_>) = (fits(&first), fits(&second));
    assert_eq!(
        (of_first, of_second),
        (vec![false, true], vec![true, false])
    );
    let save = history.unfinished().unwrap();
    assert!(save.fits("Test", &first) && !save.fits("Test", &second));

    // Odbiornik, który niczego nie mówi, pozwala najwyżej na przypuszczenie.
    let mut unknown = mouse(400);
    unknown.identity = Identity::Unknown;
    let point = Point::of(&unknown).unwrap();
    assert!(point.fits(&unknown) && !point.has_known_model());
    assert!(!point.fits(&first) && !point.fits(&mouse(400)));
}

#[test]
fn two_unfinished_saves_are_taken_back_together() {
    let state = |dpi, on| {
        let mut settings = mouse(dpi);
        settings.set(Setting::Brightness, Value::Toggle(on));
        settings.origin = Origin::Remembered;
        settings
    };
    let before = state(400, true);
    let first = unfinished(&before, &state(800, true));
    let both = Unfinished::new("Test", &before, &state(400, false), Some(&first)).unwrap();
    assert_eq!(both.possible(&before, &Fake), state(800, false));
    // Powrót też się przerwał. Nie wiadomo, czy jest 800, czy już 400.
    let guess = both.possible(&before, &Fake);
    let back = Unfinished::new("Test", &guess, &before, Some(&both)).unwrap();
    assert_eq!(back.mark.tried, both.mark.tried);
    assert_eq!(back.point, both.point);
    assert_ne!(back.mark.operation, both.mark.operation);
}
