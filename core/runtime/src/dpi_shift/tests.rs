use super::*;
use crate::device::Choice;

const DPI: Setting = Setting::DpiStage(1);
const ACTIVE: Setting = Setting::ActiveDpiStage;

fn settings() -> Settings {
    Settings::new(Storage::UntilReconnected, Origin::Device)
        .with(DPI, Input::range(800, 100..=8200, 50, Unit::Dpi))
}

fn hold() -> (Sender<()>, Held) {
    let (release, rx) = mpsc::channel();
    (
        release,
        Held {
            release: rx,
            connected: Arc::new(AtomicBool::new(true)),
            stopping: Arc::new(AtomicBool::new(false)),
        },
    )
}

struct Fake {
    state: Mutex<Settings>,
    writes: Mutex<Vec<Settings>>,
    release: Mutex<Option<Sender<()>>>,
    on_shift: fn(&mut Settings),
}

impl Connection for Fake {
    fn read(&self) -> Result<Settings, Error> {
        Ok(self.state.lock().unwrap().clone())
    }

    fn write(&self, before: &Settings, after: &Settings) -> Result<Settings, Error> {
        let mut state = self.state.lock().unwrap();
        assert_eq!(&*state, before, "attempt to write over a stale snapshot");
        *state = after.clone();
        self.writes.lock().unwrap().push(state.clone());
        if self.release.lock().unwrap().take().is_some() {
            (self.on_shift)(&mut state);
        }
        Ok(after.clone())
    }
}

fn run(start: Settings, during: fn(&mut Settings)) -> Vec<Settings> {
    let (release, held) = hold();
    let mouse = Fake {
        state: Mutex::new(start),
        writes: Mutex::default(),
        release: Mutex::new(Some(release)),
        on_shift: during,
    };
    shift(&mouse, 422, &held).unwrap();
    mouse.writes.into_inner().unwrap()
}

#[test]
fn rounding_and_rollback_preserve_unrelated_manual_updates() {
    let before = settings().with(Setting::AngleSnapping, Input::Toggle(false));
    let writes = run(before, |s| {
        assert!(s.set(Setting::AngleSnapping, Value::Toggle(true)))
    });
    assert_eq!(writes.len(), 2);
    assert_eq!(writes[0].number(DPI), Some(400));
    assert_eq!(writes[1].number(DPI), Some(800));
    assert_eq!(
        writes[1].value(Setting::AngleSnapping),
        Some(Value::Toggle(true))
    );
    let choices = Choice::list(&[(400, "400"), (800, "800"), (1800, "1800")]);
    assert_eq!(nearest(&Input::choice(800, &choices), 540), Some(400));
}

#[test]
fn changed_stage_profile_model_or_manual_sensitivity_cancels_the_restore() {
    let start = || settings().with(ACTIVE, Input::range(1, 1..=2, 1, Unit::Level));
    assert_eq!(run(start(), |s| s.physical_profile = Some(3)).len(), 1);
    assert_eq!(
        run(start(), |s| s.identity = Identity::Own("new".into())).len(),
        1
    );
    assert_eq!(
        run(start(), |s| assert!(s.set(ACTIVE, Value::Number(2)))).len(),
        1
    );
    assert_eq!(
        run(start(), |s| assert!(s.set(DPI, Value::Number(1200)))).len(),
        1
    );
}

#[test]
fn multi_stage_mouse_only_switches_the_active_index() {
    let before = settings()
        .with(ACTIVE, Input::range(1, 1..=3, 1, Unit::Level))
        .with(
            Setting::DpiStageCount,
            Input::range(3, 1..=3, 1, Unit::Level),
        )
        .with(
            Setting::DpiStage(2),
            Input::range(400, 100..=8200, 50, Unit::Dpi),
        )
        .with(
            Setting::DpiStage(3),
            Input::range(1600, 100..=8200, 50, Unit::Dpi),
        );
    let writes = run(before.clone(), |_| {});
    assert_eq!(writes[0].changed_from(&before), [ACTIVE]);
    assert_eq!(writes[0].number(ACTIVE), Some(2));
    assert_eq!(writes[1], before);
    let with_change = run(before.clone(), |s| {
        assert!(s.set(Setting::DpiStage(2), Value::Number(1200)))
    });
    assert_eq!(with_change.len(), 1);
    assert_eq!(
        run(before, |s| assert!(s.set(ACTIVE, Value::Number(3)))).len(),
        1
    );
}

#[test]
fn unavailable_data_and_persistent_memory_have_no_shift_route() {
    let table = settings().with(
        Setting::DpiStage(2),
        Input::range(400, 100..=8200, 50, Unit::Dpi),
    );
    assert!(live_key(&table).is_err());
    let mut before = settings();
    before.storage = Storage::Device;
    assert!(live_key(&before).is_err());
    before.storage = Storage::UntilReconnected;
    for source in [Origin::Assumed, Origin::Remembered] {
        before.origin = source;
        assert!(live_key(&before).is_err());
    }
    before.origin = Origin::Device;
    before.not_reported.push(DPI);
    assert!(live_key(&before).is_err());
    let split = settings().with(
        Setting::DpiStageVertical(1),
        Input::range(400, 100..=8200, 50, Unit::Dpi),
    );
    assert!(live_key(&split).is_err());
    let mut unknown = settings();
    unknown.identity = Identity::Unknown;
    assert!(live_key(&unknown).is_err());
}

#[test]
fn release_during_the_first_usb_read_does_not_apply_a_late_shift() {
    struct Slow(Mutex<Option<Sender<()>>>);
    impl Connection for Slow {
        fn read(&self) -> Result<Settings, Error> {
            self.0.lock().unwrap().take();
            Ok(settings())
        }
        fn write(&self, _: &Settings, _: &Settings) -> Result<Settings, Error> {
            panic!("released before the first write")
        }
    }
    let (release, held) = hold();
    shift(&Slow(Mutex::new(Some(release))), 400, &held).unwrap();
}

#[test]
#[cfg(windows)]
fn twins_have_independent_workers_and_removed_instances_are_not_restored() {
    let id = |c: &str| Device {
        provider: "test-dpi".into(),
        instance: c.repeat(32),
        mouse: true,
    };
    let (tx, rx) = mpsc::channel();
    let source = |key: &str| {
        let sink = tx.clone();
        let instance = id(key).instance;
        let name = key.to_owned();
        (
            instance,
            Source::new(100..=8200, move |dpi, held| {
                sink.send((name.clone(), dpi)).unwrap();
                let restore = held.wait();
                sink.send((name.clone(), if restore { 800 } else { 0 }))
                    .unwrap();
                Ok(())
            }),
        )
    };
    let next = || rx.recv_timeout(Duration::from_secs(3)).unwrap();
    register("test-dpi", [source("a"), source("b"), source("b")]);
    assert!(press(&id("b"), 400).is_none());
    assert!(press(&id("a"), 1).is_none());
    let a = press(&id("a"), 400).unwrap();
    assert_eq!(next(), ("a".into(), 400));
    assert!(press(&id("a"), 1000).is_none());
    register("test-dpi", [source("a"), source("b")]);
    let b = press(&id("b"), 600).unwrap();
    assert_eq!(next(), ("b".into(), 600));
    register("test-dpi", [source("b")]);
    drop(a);
    assert_eq!(next(), ("a".into(), 0));
    drop(b);
    assert_eq!(next(), ("b".into(), 800));
    let b = press(&id("b"), 700).unwrap();
    assert_eq!(next(), ("b".into(), 700));
    let (instance, next_session) = source("b");
    register("test-dpi", [(instance, next_session.session(42))]);
    drop(b);
    assert_eq!(next(), ("b".into(), 0));
    register("test-dpi", []);
}
