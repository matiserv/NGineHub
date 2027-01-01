use std::{cell::RefCell, collections::VecDeque, rc::Rc};

use ngine_core::device::Value;

use super::*;

/// Mysz albo stacja w pamięci. Dzielą ją test i uchwyt, który wysyła kolory.
#[derive(Clone)]
struct Fake(Rc<RefCell<State>>);

struct State {
    model: Model,
    /// Efekt, który świeci. Stacja podaje go na pytanie.
    shown: Data,
    replies: VecDeque<Vec<u8>>,
    sent: Vec<String>,
    last: Option<Vec<u8>>,
    is_asleep: bool,
}

fn text(bytes: &[u8]) -> String {
    let bytes: Vec<_> = bytes.iter().map(|byte| format!("{byte:02x}")).collect();
    bytes.join(" ")
}

impl Fake {
    fn new(model: Model) -> Self {
        Self(Rc::new(RefCell::new(State {
            model,
            shown: model.usual(),
            replies: VecDeque::new(),
            sent: Vec::new(),
            last: None,
            is_asleep: false,
        })))
    }

    fn sent(&self) -> Vec<String> {
        std::mem::take(&mut self.0.borrow_mut().sent)
    }

    fn live(&self, id: &str) -> Live {
        Live {
            model: self.0.borrow().model,
            id: id.into(),
            port: Box::new(self.clone()),
            wanted: Vec::new(),
            seen: vec![None; self.0.borrow().model.shape().spots().len()],
            sent: None,
            silent: 0,
        }
    }
}

impl Port for Fake {
    fn send_output(&mut self, report: &[u8]) -> Result<(), Error> {
        let mut state = self.0.borrow_mut();
        assert_eq!(report.len(), 65);
        assert_eq!(report[..3], [0, 0x0d, 0xb0]);
        if state.is_asleep {
            return Ok(());
        }
        let mut reply = report[1..].to_vec();
        let whole = |data: &[u8]| -> Data { *data.first_chunk().unwrap() };
        match (report[3], report[6], report[7]) {
            (1, 1, 2) => {
                assert_eq!(state.model, Model::Dock, "mysz się po tym zawiesza");
                reply[7] = 0x1f;
                reply[8..21].copy_from_slice(&reported(state.shown));
                state.replies.push_back(reply);
                return Ok(());
            }
            (2, 1, 2) => state.shown = whole(&report[9..]),
            // Mysz potwierdza samym numerem efektu.
            (2, 1, 4) => {
                reply[7] = 1;
                reply[9..].fill(0);
            }
            (2, 1, 3) => assert_eq!(state.model, Model::Mouse),
            (2, 0, 2) => reply[8..].fill(0),
            other => panic!("nieznane polecenie {other:?}"),
        }
        let end = report.iter().rposition(|byte| *byte != 0).unwrap();
        state.sent.push(text(&report[6..=end]));
        state.last = Some(reply.clone());
        state.replies.push_back(reply);
        Ok(())
    }

    fn input(&mut self, _: u8, _: Duration) -> Result<Option<Vec<u8>>, Error> {
        Ok(self.0.borrow_mut().replies.pop_front())
    }

    fn send_feature(&mut self, _: &[u8]) -> Result<(), Error> {
        unreachable!()
    }

    fn feature(&mut self, _: u8, _: usize) -> Result<Vec<u8>, Error> {
        unreachable!()
    }

    fn pause(&mut self, _: Duration) {}
}

const RED: Rgb = Rgb(255, 0, 0);
const GREEN: Rgb = Rgb(0, 255, 0);
const BLUE: Rgb = Rgb(0, 0, 255);

fn frame(zones: &[Rgb]) -> Frame {
    Frame {
        keys: Vec::new(),
        zones: zones.to_vec(),
    }
}

const WAVE_ON_MOUSE: &str = "01 02 20 05 02 03 01 02 02 00 00 ff ff ff 00 ff";

/// Powtarza klatkę, aż urządzenie potwierdzi cały obraz, jak robi to Studio.
fn finish(live: &mut Live, zones: &[Rgb]) {
    for _ in 0..8 {
        live.send(&frame(zones)).unwrap();
        if (0..zones.len()).all(|index| live.is_settled(index)) {
            return;
        }
    }
    panic!("obraz nie doszedł do końca")
}

fn one_colour(Rgb(r, g, b): Rgb) -> String {
    let data = format!("01 02 20 01 02 05 01 02 01 00 {r:02x} {g:02x} {b:02x}");
    data.trim_end_matches(" 00").into()
}

const ON_LEFT: &str = "01 03 20 02";
const ON_WHEEL: &str = "01 03 20 01";
const ON_RIGHT: &str = "01 03 20 04";

#[test]
fn a_still_picture_is_confirmed_and_sends_only_what_changed() {
    let mouse = Fake::new(Model::Mouse);
    let mut live = mouse.live("light-zones");
    finish(&mut live, &[RED; 3]);
    // Pierwszy raz bez czekania, drugi z potwierdzeniem.
    assert_eq!(mouse.sent(), [one_colour(RED), one_colour(RED)]);

    finish(&mut live, &[RED, GREEN, BLUE]);
    let red = "01 04 20 01 00 00 05 01 03 01 00 00 00 00 00 00 ff 00 00 64 ff";
    let green = "01 04 20 01 00 00 05 01 03 01 00 00 00 00 00 00 00 ff 00 64 00 ff";
    let blue = "01 04 20 01 00 00 05 01 03 01 00 00 00 00 00 00 00 00 ff 64 00 00 ff";
    let sent = mouse.sent();
    let pairs: Vec<_> = sent.chunks(2).map(|pair| (&*pair[0], &*pair[1])).collect();
    // Lewa strefa już była czerwona, więc potrzebuje tylko potwierdzenia.
    assert!(pairs.contains(&(ON_WHEEL, green)) && pairs.contains(&(ON_RIGHT, blue)));
    assert!(!pairs.contains(&(ON_LEFT, red)));
    assert!(live.refresh_at().unwrap() > Instant::now() + CALM);

    finish(&mut live, &[RED, GREEN, RED]);
    for pair in mouse.sent().chunks(2) {
        assert_eq!(pair, [ON_RIGHT, red]);
    }

    // Po czasie powtarzamy całość, bo obudzona mysz wraca do swojego efektu.
    live.sent = Instant::now().checked_sub(REPEAT);
    assert!(live.refresh());
    finish(&mut live, &[RED, GREEN, RED]);
    assert_eq!(mouse.sent().len(), 6);
    assert!(!live.refresh());

    live.release().unwrap();
    assert_eq!(mouse.sent(), [WAVE_ON_MOUSE]);
    live.release().unwrap();
    assert!(mouse.sent().is_empty());
    assert!(live.send(&frame(&[RED])).is_err());
}

#[test]
fn a_moving_picture_changes_the_most_outdated_zone_first() {
    let mouse = Fake::new(Model::Mouse);
    let mut live = mouse.live("light-moving");
    finish(&mut live, &[RED; 3]);
    mouse.sent();
    let mut selected = Vec::new();
    for step in 1..=6 {
        let zones = [
            Rgb(255 - step, 0, 0),
            Rgb(0, 200 + step, 0),
            Rgb(90, 0, step),
        ];
        live.send(&frame(&zones)).unwrap();
        let sent = mouse.sent();
        // Zawsze jedna strefa, więc klatka zajmuje dwie szczeliny radia.
        assert_eq!(sent.len(), 2);
        selected.push(sent[0].clone());
        // Wyraźnie inna strefa dochodzi zaraz po zatrzymaniu, a różnica o włos
        // czeka na spokój.
        assert_eq!(live.refresh(), step == 1);
        if step == 2 {
            assert_eq!(selected, [ON_WHEEL, ON_RIGHT]);
        }
    }
    assert!(selected.contains(&ON_LEFT.to_owned()));
}

#[test]
fn similar_zones_move_together_and_get_their_own_colours_at_rest() {
    let mouse = Fake::new(Model::Mouse);
    let mut live = mouse.live("light-similar");
    for step in 0..5 {
        let zones = [
            Rgb(10 + step, 0, 0),
            Rgb(20 + step, 0, 0),
            Rgb(30 + step, 0, 0),
        ];
        live.send(&frame(&zones)).unwrap();
        assert_eq!(mouse.sent(), [one_colour(Rgb(20 + step, 0, 0))]);
        // Różnicy prawie nie widać, więc czekamy na koniec ruchu.
        assert!(!live.refresh());
        assert!(live.refresh_at().unwrap() <= Instant::now() + CALM);
    }
    let still = [Rgb(14, 0, 0), Rgb(24, 0, 0), Rgb(34, 0, 0)];
    finish(&mut live, &still);
    let sent = mouse.sent();
    let mut selected: Vec<_> = sent.iter().step_by(2).map(|s| &**s).collect();
    selected.sort_unstable();
    assert_eq!(selected, [ON_WHEEL, ON_LEFT, ON_RIGHT]);
}

#[test]
fn a_late_reply_never_confirms_the_next_colour() {
    let mouse = Fake::new(Model::Mouse);
    let mut live = mouse.live("light-late");
    finish(&mut live, &[RED, GREEN, BLUE]);
    let late = mouse.0.borrow().last.clone().unwrap();
    mouse.0.borrow_mut().is_asleep = true;
    live.seen.fill(None);
    mouse.0.borrow_mut().replies.push_back(late);
    assert_eq!(live.send(&frame(&[RED, GREEN, BLUE])), Err(Error::Asleep));
}

#[test]
fn a_new_handle_still_knows_what_to_give_back() {
    let dock = Fake::new(Model::Dock);
    dock.0.borrow_mut().shown[0] = 0x02;
    let mut lost = dock.live("light-lost");
    lost.send(&frame(&[GREEN])).unwrap();
    assert_eq!(dock.sent(), ["01 02 00 01 02 05 01 02 01 00 00 ff"]);
    drop(lost);
    let mut next = dock.live("light-lost");
    next.send(&frame(&[BLUE])).unwrap();
    // Panel pokazuje efekt użytkownika, a nie kolor ze Studia.
    let shown = read(&mut dock.clone(), "light-lost").unwrap();
    assert_eq!(shown.number(Setting::Effect), Some(2));
    dock.sent();
    next.release().unwrap();
    assert!(dock.sent()[0].starts_with("01 02 00 02 "));
}

#[test]
fn a_sleeping_mouse_keeps_its_debt() {
    let mouse = Fake::new(Model::Mouse);
    let mut live = mouse.live("light-asleep");
    live.send(&frame(&[RED; 3])).unwrap();
    mouse.0.borrow_mut().is_asleep = true;
    // W ruchu pojedyncza cisza nic nie znaczy, a nieruchomy obraz czeka na
    // potwierdzenie.
    live.send(&frame(&[BLUE; 3])).unwrap();
    assert_eq!(live.send(&frame(&[BLUE; 3])), Err(Error::Asleep));
    let moving = |step: u32| frame(&[Rgb(step as u8, 0, 0); 3]);
    let asleep = (1..).find(|step| live.send(&moving(*step)) == Err(Error::Asleep));
    assert_eq!(asleep, Some(SILENT - 1));
    assert_eq!(live.release(), Err(Error::Asleep));
    mouse.0.borrow_mut().is_asleep = false;
    mouse.sent();
    live.release().unwrap();
    assert_eq!(mouse.sent(), [WAVE_ON_MOUSE]);
}

#[test]
fn an_effect_saved_during_a_live_picture_does_not_replace_it() {
    let id = "light-both";
    let dock = Fake::new(Model::Dock);
    let mut live = dock.live(id);
    live.send(&frame(&[RED])).unwrap();
    dock.sent();
    let port = &mut dock.clone();
    let before = read(port, id).unwrap();
    let mut after = before.clone();
    assert!(after.set(Setting::Brightness, Value::Number(5)));
    let now = write(port, id, &before, &after).unwrap();
    assert_eq!(now.number(Setting::Brightness), Some(5));
    let wave = "01 02 00 05 02 05 01 02 02 00 00 ff ff ff 00 ff";
    let red = "01 02 00 01 02 05 01 02 01 00 ff";
    assert_eq!(dock.sent(), [wave, "00 02 00 03", wave, red]);
    live.release().unwrap();
    assert_eq!(dock.sent(), [wave]);
}

#[test]
fn the_dock_reports_colours_without_green() {
    let id = "light-green";
    let port = &mut Fake::new(Model::Dock);
    let before = read(port, id).unwrap();
    // Barw z urządzenia to nie dotyczy, bo panel ich wtedy nie pokazuje.
    assert!(before.not_reported.is_empty());
    let mut draft = before.clone();
    assert!(draft.set(Setting::RandomColour, Value::Toggle(false)));
    let mut draft = Model::Dock.reshape(Setting::RandomColour, draft);
    assert!(draft.set(Setting::Colour(1), Value::Colour(Rgb(10, 20, 30))));
    let now = write(port, id, &before, &draft).unwrap();
    assert_eq!(now.colour(Setting::Colour(1)), Some(Rgb(10, 20, 30)));
    assert!(now.not_reported.is_empty());
    // Inny program zmienił kolor, więc zapamiętany już nie obowiązuje.
    port.0.borrow_mut().shown[7] = 77;
    let now = read(port, id).unwrap();
    assert_eq!(now.colour(Setting::Colour(1)), Some(Rgb(77, 30, 30)));
    assert_eq!(now.not_reported, [Setting::Colour(1), Setting::Colour(2)]);
    assert_eq!(
        write(port, id, &draft, &before).unwrap_err(),
        Error::ChangedMeanwhile
    );
}

#[test]
fn every_effect_survives_the_panel_and_shows_only_its_controls() {
    for model in [Model::Mouse, Model::Dock] {
        let effects = model.effects();
        assert_eq!(
            effects.find(0x0c).is_some(),
            model == Model::Mouse,
            "stacja nie ma przycisków"
        );
        for effect in effects.list {
            let empty = Settings::new(Storage::Device, Origin::Device);
            let mut draft = model.controls(empty, &model.decode(&model.usual()));
            assert!(draft.set(Setting::Effect, Value::Number(effect.code.into())));
            let mut draft = model.reshape(Setting::Effect, draft);
            if draft.set(Setting::RandomColour, Value::Toggle(false)) {
                draft = model.reshape(Setting::RandomColour, draft);
            }
            let colours = [1, 2].map(|n| draft.colour(Setting::Colour(n)).is_some());
            let wanted = match effect.code {
                OFF => [false, false],
                code => [true, TWO_COLOURS.contains(&code)],
            };
            assert_eq!(colours, wanted, "{:02x}", effect.code);
            let data = encode(&model.look(&draft));
            assert_eq!(data[0], effect.code);
            assert_eq!(encode(&model.decode(&data)), data);
            assert!(!(effect.name)().is_empty());
        }
    }
}

fn connected(pid: u16) -> UsbInstance {
    let scan = HardwareSnapshot::default();
    let mut usb = scan.usb().iter();
    let usb = usb.find(|usb| (usb.vid, usb.pid) == (0x0db0, pid));
    usb.expect("brak urządzenia").clone()
}

/// Świeci przez kilka sekund, a potem oddaje efekt.
#[test]
#[ignore = "needs a connected VERSA PRO WIRELESS and MOUSE DOCK PRO and lights them"]
fn connected_devices_shine() {
    for (pid, zones) in [
        (crate::mouse::PID, vec![RED, GREEN, BLUE]),
        (link::DOCK, vec![GREEN]),
    ] {
        let mut lights = open(&connected(pid).id).unwrap();
        let started = Instant::now();
        for step in 0..50u8 {
            let colours: Vec<_> = (0..zones.len() as u8)
                .map(|zone| Rgb(step * 5, zone * 100, 255 - step * 5))
                .collect();
            lights.output.send(&frame(&colours)).unwrap();
        }
        println!("{pid:04x}: {:?} na klatkę", started.elapsed() / 50);
        lights.output.send(&frame(&zones)).unwrap();
        std::thread::sleep(Duration::from_secs(6));
        lights.output.release().unwrap();
    }
}
