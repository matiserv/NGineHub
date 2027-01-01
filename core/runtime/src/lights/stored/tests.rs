use super::*;
use crate::device::{Choice, Origin, Profiles, Storage, exclusive, frame_turn};

const STATIC: u32 = 1;
const WAVE: u32 = 2;
const PER_KEY: u32 = 3;
const CODES: [u8; 3] = [4, 5, 83];

#[derive(Clone, Debug, PartialEq)]
struct Memory {
    effect: u32,
    colour: Rgb,
    keys: [Rgb; 3],
    brightness: u32,
    polling: bool,
    profile: u8,
}

/// Klawiatura, która pamięta wszystko, co dostanie.
struct Board {
    id: String,
    memory: Mutex<Memory>,
    writes: Mutex<Vec<Memory>>,
    has_keys: bool,
    broken: Mutex<bool>,
}

impl Board {
    fn new(id: &str, has_keys: bool) -> Arc<Self> {
        wear::reset(&key(Element::Keyboard, id));
        Arc::new(Self {
            id: id.into(),
            memory: Mutex::new(Memory {
                effect: WAVE,
                colour: Rgb(9, 9, 9),
                keys: [Rgb(1, 0, 0), Rgb(0, 1, 0), Rgb(0, 0, 1)],
                brightness: 3,
                polling: false,
                profile: 1,
            }),
            writes: Mutex::default(),
            has_keys,
            broken: Mutex::new(false),
        })
    }

    fn describe(&self, memory: &Memory) -> Settings {
        let options: Arc<[Choice]> = [
            (STATIC, t!("device.light.static")),
            (WAVE, "fala"),
            (PER_KEY, t!("device.light.per_key")),
        ]
        .into_iter()
        .filter(|(value, _)| self.has_keys || *value != PER_KEY)
        .map(|(value, label)| Choice { value, label })
        .collect();
        let mut settings = Settings::new(Storage::Device, Origin::Device)
            .with(Setting::Effect, Input::choice(memory.effect, &options))
            .with(
                Setting::Brightness,
                Input::range(memory.brightness, 0..=4, 1, crate::device::Unit::Percent),
            )
            .with(Setting::MotionSync, Input::Toggle(memory.polling));
        settings.profiles = Some(Profiles {
            active: memory.profile,
            count: 2,
        });
        match memory.effect {
            STATIC => settings.with(Setting::Colour(1), Input::Colour(memory.colour)),
            PER_KEY => {
                CODES
                    .into_iter()
                    .zip(memory.keys)
                    .fold(settings, |settings, (code, colour)| {
                        settings.with(Setting::KeyColour(code), Input::Colour(colour))
                    })
            }
            _ => settings,
        }
    }

    fn now(&self) -> Memory {
        self.memory.lock().unwrap().clone()
    }

    fn writes(&self) -> usize {
        self.writes.lock().unwrap().len()
    }

    fn allow(self: &Arc<Self>) -> Box<dyn Output> {
        let now = self.read().unwrap();
        let canvas = Canvas::of(&now, self.as_ref());
        wear::allow(&self.key(), canvas, &now).unwrap();
        self.open().unwrap()
    }

    fn open(self: &Arc<Self>) -> Option<Box<dyn Output>> {
        open(Element::Keyboard, &self.id, self.clone()).map(|(_, output)| output)
    }

    fn key(&self) -> String {
        key(Element::Keyboard, &self.id)
    }

    fn is_owed(&self) -> bool {
        let row = wear::row(&self.key()).unwrap();
        row.is_some_and(|row| row.is_owed())
    }
}

impl Connection for Board {
    fn read(&self) -> Result<Settings, Error> {
        Ok(self.describe(&self.now()))
    }

    fn write(&self, before: &Settings, after: &Settings) -> Result<Settings, Error> {
        // Tak robi część integracji przy każdym zapisie.
        let _alone = exclusive(&self.id)?;
        if *self.broken.lock().unwrap() {
            return Err(Error::NotConfirmed);
        }
        if !before.changed_from(&self.read()?).is_empty() {
            return Err(Error::ChangedMeanwhile);
        }
        let mut next = self.now();
        next.effect = after.number(Setting::Effect).unwrap();
        next.brightness = after.number(Setting::Brightness).unwrap();
        next.polling = after.is_on(Setting::MotionSync).unwrap();
        if let Some(colour) = after.colour(Setting::Colour(1)) {
            next.colour = colour;
        }
        for (code, place) in CODES.into_iter().zip(&mut next.keys) {
            if let Some(colour) = after.colour(Setting::KeyColour(code)) {
                *place = colour;
            }
        }
        *self.memory.lock().unwrap() = next.clone();
        self.writes.lock().unwrap().push(next);
        self.read()
    }

    fn reshape(&self, changed: Setting, draft: Settings) -> Settings {
        if changed != Setting::Effect {
            return draft;
        }
        let mut memory = self.now();
        memory.effect = draft.number(Setting::Effect).unwrap();
        memory.brightness = draft.number(Setting::Brightness).unwrap();
        memory.polling = draft.is_on(Setting::MotionSync).unwrap();
        self.describe(&memory)
    }

    fn select_profile(&self, number: u8) -> Result<Settings, Error> {
        self.memory.lock().unwrap().profile = number;
        self.read()
    }
}

fn zones(colours: &[Rgb]) -> Frame {
    Frame {
        zones: colours.to_vec(),
        ..Default::default()
    }
}

fn keys(colours: [Rgb; 3]) -> Frame {
    Frame {
        keys: CODES.into_iter().zip(colours).collect(),
        ..Default::default()
    }
}

const PICTURE: [Rgb; 3] = [Rgb(200, 0, 0), Rgb(0, 200, 0), Rgb(0, 0, 200)];

#[test]
fn nothing_opens_without_consent() {
    let board = Board::new("wear-closed", true);
    assert!(board.open().is_none());
    let now = board.read().unwrap();
    wear::allow(&board.key(), Canvas::of(&now, board.as_ref()), &now).unwrap();
    wear::refuse(&board.key()).unwrap();
    assert!(board.open().is_none());
    assert_eq!(board.writes(), 0);
}

#[test]
fn the_most_detailed_canvas_is_chosen() {
    let chosen = |board: &Arc<Board>| Canvas::of(&board.read().unwrap(), board.as_ref());
    let detailed = Board::new("wear-keys", true);
    assert_eq!(chosen(&detailed), Some(Canvas::Keys { full: true }));
    let plain = Board::new("wear-plain", false);
    assert_eq!(chosen(&plain), Some(Canvas::Whole));
    // Same gotowe efekty bez wyboru koloru nie nadają się do obrazu.
    let fixed = Settings::new(Storage::Device, Origin::Device).with(
        Setting::Effect,
        Input::choice(
            WAVE,
            &[Choice {
                value: WAVE,
                label: "fala",
            }]
            .into(),
        ),
    );
    assert_eq!(Canvas::of(&fixed, plain.as_ref()), None);
    let strips = Settings::new(Storage::Device, Origin::Device)
        .with(
            Setting::ZoneColour(LightZone::Logo),
            Input::Colour(Rgb::default()),
        )
        .with(
            Setting::ZoneColour(LightZone::Wheel),
            Input::Colour(Rgb::default()),
        );
    let zones = Canvas::of(&strips, &Still).unwrap();
    assert_eq!(
        zones,
        Canvas::Zones(vec![LightZone::Logo, LightZone::Wheel])
    );
    let shape = zones.shape(Element::Mouse, &Still);
    assert_eq!(shape.spots()[1].name, Some(LightZone::Wheel));
}

struct Still;

impl Connection for Still {
    fn read(&self) -> Result<Settings, Error> {
        Err(Error::Asleep)
    }
    fn write(&self, _: &Settings, _: &Settings) -> Result<Settings, Error> {
        Err(Error::Asleep)
    }
}

#[test]
fn a_picture_is_painted_and_the_own_lights_come_back() {
    let board = Board::new("wear-picture", true);
    let before = board.now();
    let mut output = board.allow();
    assert_eq!(board.writes(), 0);
    {
        // Tak wysyła klatki wątek świateł.
        let _turn = frame_turn("WEAR-picture", Duration::ZERO).unwrap();
        output.send(&keys(PICTURE)).unwrap();
    }
    assert_eq!(board.now().keys, PICTURE);
    assert_eq!(board.now().effect, PER_KEY);
    assert!(board.is_owed());
    output.release().unwrap();
    assert_eq!(board.now(), before);
    assert!(!board.is_owed());
    // Drugie oddanie nie ma już czego zapisać.
    let writes = board.writes();
    output.release().unwrap();
    assert_eq!(board.writes(), writes);
}

#[test]
fn after_a_crash_the_next_start_returns_the_first_copy() {
    let board = Board::new("wear-crash", true);
    let before = board.now();
    let mut output = board.allow();
    output.send(&keys(PICTURE)).unwrap();
    drop(output);
    wear::refuse(&board.key()).unwrap();
    // Mimo cofniętej zgody światła trzeba jeszcze oddać.
    let mut output = board.open().unwrap();
    output.release().unwrap();
    drop(output);
    assert_eq!(board.now(), before);
    assert!(board.open().is_none());

    let mut output = board.allow();
    output.send(&keys(PICTURE)).unwrap();
    drop(output);
    let mut output = board.open().unwrap();
    output.send(&keys([Rgb(50, 50, 50); 3])).unwrap();
    output.release().unwrap();
    assert_eq!(board.now(), before);
}

#[test]
fn small_changes_wait_until_the_picture_calms_down() {
    let board = Board::new("wear-calm", false);
    let mut output = board.allow();
    output.send(&zones(&[Rgb(100, 0, 0)])).unwrap();
    let writes = board.writes();
    output.send(&zones(&[Rgb(100, 0, 0)])).unwrap();
    output.send(&zones(&[Rgb(103, 0, 0)])).unwrap();
    assert_eq!(board.writes(), writes);
    assert!(output.refresh_at().is_some() && !output.refresh());
    std::thread::sleep(CALM + Duration::from_millis(20));
    assert!(output.refresh());
    output.send(&zones(&[Rgb(103, 0, 0)])).unwrap();
    assert_eq!(board.now().colour, Rgb(103, 0, 0));
    assert!(!output.refresh());
    output.send(&zones(&[Rgb(0, 90, 0)])).unwrap();
    assert_eq!(board.writes(), writes + 2);
    assert!(output.pause() >= PAUSE && output.usual_pause() >= PAUSE);
}

#[test]
fn the_page_sees_and_saves_the_users_own_settings() {
    let board = Board::new("wear-page", true);
    let before = board.read().unwrap();
    let mut output = board.allow();
    output.send(&keys(PICTURE)).unwrap();
    let page = guard(Element::Keyboard, &board.id, board.clone());
    let shown = page.read().unwrap();
    assert_eq!(shown.number(Setting::Effect), Some(WAVE));
    assert!(shown.changed_from(&before).is_empty());

    let mut wanted = shown.clone();
    assert!(wanted.set(Setting::MotionSync, Value::Toggle(true)));
    assert!(wanted.set(Setting::Brightness, Value::Number(2)));
    assert!(!output.refresh());
    let saved = page.write(&shown, &wanted).unwrap();
    assert!(saved.changed_from(&wanted).is_empty());
    assert!(!board.is_owed());
    assert_eq!(board.now().keys, [Rgb(1, 0, 0), Rgb(0, 1, 0), Rgb(0, 0, 1)]);

    // Obraz wraca sam, a po nim światła już po zmianie użytkownika.
    assert!(output.refresh());
    output.send(&keys(PICTURE)).unwrap();
    assert_eq!(board.now().keys, PICTURE);
    assert!(board.now().polling);
    output.release().unwrap();
    let now = board.now();
    assert_eq!((now.effect, now.brightness, now.polling), (WAVE, 2, true));
}

#[test]
fn a_stale_page_never_overwrites_newer_settings() {
    let board = Board::new("wear-stale", true);
    let mut output = board.allow();
    output.send(&keys(PICTURE)).unwrap();
    let page = guard(Element::Keyboard, &board.id, board.clone());
    let shown = page.read().unwrap();
    board.memory.lock().unwrap().polling = true;
    let mut wanted = shown.clone();
    wanted.set(Setting::Brightness, Value::Number(1));
    assert_eq!(page.write(&shown, &wanted), Err(Error::ChangedMeanwhile));
    assert_eq!(board.now().brightness, 3);
}

#[test]
fn every_profile_gets_its_own_lights_back() {
    let board = Board::new("wear-profiles", false);
    let mut output = board.allow();
    output.send(&zones(&[Rgb(200, 0, 0)])).unwrap();
    let page = guard(Element::Keyboard, &board.id, board.clone());
    page.select_profile(2).unwrap();
    assert!(!board.is_owed());
    assert_eq!(board.now().effect, WAVE);
    output.send(&zones(&[Rgb(0, 200, 0)])).unwrap();
    // Profil przełączony na samej klawiaturze. Kopia drugiego zostaje na później.
    board.memory.lock().unwrap().profile = 1;
    output.release().unwrap();
    assert!(board.is_owed());
    board.memory.lock().unwrap().profile = 2;
    output.release().unwrap();
    assert!(!board.is_owed());
    assert_eq!(board.now().effect, WAVE);
}

#[test]
fn a_failed_return_keeps_the_copy_for_the_next_try() {
    let board = Board::new("wear-failed", true);
    let before = board.now();
    let mut output = board.allow();
    output.send(&keys(PICTURE)).unwrap();
    *board.broken.lock().unwrap() = true;
    assert!(output.release().is_err());
    assert_eq!(
        output.send(&keys([Rgb(0, 0, 0); 3])),
        Err(Error::NotConfirmed)
    );
    assert!(board.is_owed());
    *board.broken.lock().unwrap() = false;
    output.release().unwrap();
    assert_eq!(board.now(), before);
}

#[test]
fn another_model_behind_the_same_receiver_is_left_alone() {
    let board = Board::new("wear-model", true);
    let mut shown = board.read().unwrap();
    shown.identity = Identity::Own("inny".into());
    wear::allow(&board.key(), Some(Canvas::Keys { full: true }), &shown).unwrap();
    let mut output = board.open().unwrap();
    assert_eq!(output.send(&keys(PICTURE)), Err(Error::OtherModel));
    assert_eq!(board.writes(), 0);
    assert!(!board.is_owed());
}

#[test]
fn only_one_program_writes_at_a_time() {
    let board = Board::new("wear-alone", true);
    let output = board.allow();
    assert!(board.open().is_none());
    drop(output);
    assert!(board.open().is_some());
}
