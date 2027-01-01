//! Kolory na żywo w klawiaturach QMK. Zmieniamy wyłącznie pamięć roboczą, więc
//! polecenia trwałego zapisu tu nie ma. Vial przyjmuje kolor każdej diody,
//! a VIA tylko jeden kolor całej klawiatury.

use super::keymap::{self, Lamp};
use super::port::{Port, SET_LIGHTING, request};
use super::wire::{Field, Wire};
use super::{Firmware, Light, Taken, hue_and_saturation, turn, vial_effects, vial_rgb};
use crate::config::Rgb;
use crate::device::Error;
use crate::keys::KEYS;
use crate::lights::Output;
use crate::live::Frame;
use std::time::{Duration, Instant};

const SET_LEDS: u8 = 0x42;
/// Tyle diod mieści jeden raport.
const LEDS_IN_REPORT: usize = 9;
/// Jedno polecenie przez odbiornik trwa do 30 ms. Częstsze klatki zajmowałyby
/// łącze, którym idą też naciśnięcia klawiszy.
const RADIO_PAUSE: Duration = Duration::from_millis(33);
/// Przez radio pojedyncza odpowiedź może się zgubić. Dopiero tyle z rzędu
/// oznacza, że klawiatura śpi.
const MISSED_FRAMES: u32 = 3;

type Hsv = [u8; 3];

/// Skąd wziąć kolor każdej diody.
pub(super) enum Leds {
    /// Kod HID klawisza przy każdej diodzie.
    ByKey(Vec<u8>),
    /// Strefa klatki o tym samym numerze. Tyle jest diod.
    InOrder(usize),
}

impl Leds {
    pub(super) fn by_key(firmware: Firmware, port: &mut dyn Port) -> Result<Self, Error> {
        match firmware {
            Firmware::Vial => keys_by_led(port).map(Self::ByKey),
            _ => Self::in_order(firmware, port),
        }
    }

    /// Przez VIA cała klawiatura świeci jednym kolorem.
    pub(super) fn in_order(firmware: Firmware, port: &mut dyn Port) -> Result<Self, Error> {
        match firmware {
            Firmware::Vial => Ok(Self::InOrder(keymap::lamp_count(port)?.into())),
            _ => Ok(Self::InOrder(1)),
        }
    }
}

pub(super) struct Live<P: Port> {
    firmware: Firmware,
    port: P,
    instance: String,
    leds: Leds,
    brightest: u8,
    /// Kolory, które klawiatura już ma. Wysyłamy tylko zmiany.
    shown: Vec<Hsv>,
    /// Tym uchwytem włączyliśmy już tryb na żywo.
    engaged: bool,
    is_radio: bool,
    /// Klatki z rzędu bez odpowiedzi, tylko przez radio.
    missed: u32,
}

impl<P: Port> Live<P> {
    pub(super) fn new(
        firmware: Firmware,
        mut port: P,
        instance: String,
        leds: fn(Firmware, &mut dyn Port) -> Result<Leds, Error>,
    ) -> Result<Self, Error> {
        let brightest = firmware.brightest(&mut port)?;
        let takes_colours = match firmware.wire() {
            Some(wire) => wire.has_colour(),
            None => vial_effects(&mut port)?.contains(&vial_rgb::DIRECT),
        };
        if !takes_colours {
            return Err(Error::Unavailable);
        }
        let leds = leds(firmware, &mut port)?;
        Ok(Self {
            firmware,
            port,
            instance,
            leds,
            brightest,
            shown: Vec::new(),
            engaged: false,
            is_radio: false,
            missed: 0,
        })
    }

    pub(super) fn over_radio(mut self, is_radio: bool) -> Self {
        self.is_radio = is_radio;
        self
    }

    /// Zapamiętuje efekt klawiatury i włącza tryb, w którym widać nasze kolory.
    fn take_over(&mut self, taken: &mut Taken) -> Result<(), Error> {
        self.shown.clear();
        let shown = self.firmware.light(&mut self.port)?;
        let live = self.firmware.live_effect();
        if shown.effect != live {
            taken.insert(self.instance.clone(), shown);
        } else if !taken.contains_key(&self.instance) {
            // Tryb na żywo nie jest wyborem użytkownika. Został po programie,
            // który zamknięto w trakcie animacji.
            let own = Light {
                effect: vial_rgb::SOLID,
                ..shown
            };
            taken.insert(self.instance.clone(), own);
        }
        // Zapis jest wcześniej, bo błąd może przyjść już po zmianie trybu.
        match self.firmware.wire() {
            Some(wire) => {
                let effect = [wire.sent_effect(live), 0];
                wire.set(&mut self.port, Field::Effect, effect)
            }
            None => {
                let light = Light {
                    effect: live,
                    ..shown
                };
                self.firmware.set(&mut self.port, light)
            }
        }
    }

    fn colours(&self, frame: &Frame) -> Vec<Hsv> {
        let colour = |rgb: Option<Rgb>| hsv(rgb.unwrap_or_default(), self.brightest);
        match &self.leds {
            Leds::ByKey(keys) => keys.iter().map(|key| colour(frame.key(*key))).collect(),
            Leds::InOrder(count) => (0..*count)
                .map(|n| colour(frame.zones.get(n).copied()))
                .collect(),
        }
    }

    fn show(&mut self, colours: &[Hsv]) -> Result<(), Error> {
        match self.firmware.wire() {
            Some(_) if self.shown == colours => Ok(()),
            Some(wire) => self.show_whole(wire, colours[0]),
            None => self.show_leds(colours),
        }
    }

    /// Barwa i jasność to osobne polecenia, a zwykle zmienia się jedno z nich.
    fn show_whole(&mut self, wire: Wire, [hue, saturation, value]: Hsv) -> Result<(), Error> {
        let shown = self.shown.first().copied();
        if shown.is_none_or(|[h, s, _]| [h, s] != [hue, saturation]) {
            wire.set(&mut self.port, Field::Colour, [hue, saturation])?;
        }
        if shown.is_none_or(|[.., v]| v != value) {
            wire.set(&mut self.port, Field::Brightness, [value, 0])?;
        }
        Ok(())
    }

    /// Czerń nie ma barwy. Wysłana jako biel błysnęłaby przed zgaszeniem, więc
    /// zostaje poprzednia.
    fn keep_hue_of_black(&self, colours: &mut [Hsv]) {
        if self.firmware.wire().is_some()
            && let (Some([hue, saturation, 0]), Some([old, pale, _])) =
                (colours.first_mut(), self.shown.first())
        {
            (*hue, *saturation) = (*old, *pale);
        }
    }

    fn send_frame(&mut self, frame: &Frame) -> Result<(), Error> {
        let mut taken = turn(&self.instance);
        if !self.engaged {
            self.take_over(&mut taken)?;
            self.engaged = true;
        }
        let mut colours = self.colours(frame);
        self.keep_hue_of_black(&mut colours);
        let sent = self.show(&colours);
        // Po błędzie nie wiadomo, co doszło, więc następna klatka idzie cała.
        self.shown = if sent.is_ok() { colours } else { Vec::new() };
        sent
    }

    fn show_leds(&mut self, colours: &[Hsv]) -> Result<(), Error> {
        for (number, leds) in colours.chunks(LEDS_IN_REPORT).enumerate() {
            let first = number * LEDS_IN_REPORT;
            if self.shown.get(first..first + leds.len()) == Some(leds) {
                continue;
            }
            let [low, high] = (first as u16).to_le_bytes();
            let head = [SET_LIGHTING, SET_LEDS, low, high, leds.len() as u8];
            let packet = [&head[..], leds.as_flattened()].concat();
            self.port.exchange(request(&packet))?;
        }
        Ok(())
    }
}

impl<P: Port> Output for Live<P> {
    fn usual_pause(&self) -> Duration {
        match self.firmware.wire() {
            _ if self.is_radio => RADIO_PAUSE,
            // Jeden kolor to najwyżej dwa raporty, czyli poniżej milisekundy.
            Some(_) => self.pause(),
            None => self.pause().max(Duration::from_millis(25)),
        }
    }

    fn send(&mut self, frame: &Frame) -> Result<(), Error> {
        let sent = self.send_frame(frame);
        if !self.is_radio || sent != Err(Error::Unavailable) {
            self.missed = 0;
            return sent;
        }
        self.missed += 1;
        if self.missed < MISSED_FRAMES {
            return Ok(());
        }
        self.missed = 0;
        Err(Error::Asleep)
    }

    /// Po zgubionej odpowiedzi nieruchomy obraz trzeba wysłać jeszcze raz.
    fn refresh(&self) -> bool {
        self.missed > 0
    }

    fn refresh_at(&self) -> Option<Instant> {
        (self.missed > 0).then(Instant::now)
    }

    fn release(&mut self) -> Result<(), Error> {
        let mut taken = turn(&self.instance);
        self.engaged = false;
        let Some(own) = taken.get(&self.instance).copied() else {
            return Ok(());
        };
        self.firmware.set(&mut self.port, own)?;
        // Dopiero teraz, bo nieudane oddanie trzeba powtórzyć.
        taken.remove(&self.instance);
        Ok(())
    }
}

impl<P: Port> Drop for Live<P> {
    fn drop(&mut self) {
        // Odłączonej klawiaturze nie ma czego oddawać.
        let _ = self.release();
    }
}

/// Jasność liczona w skali firmware'u, który obcina większe wartości.
fn hsv(colour: Rgb, brightest: u8) -> Hsv {
    let (hue, saturation) = hue_and_saturation(colour);
    let value = u16::from(colour.0.max(colour.1).max(colour.2));
    let value = (value * u16::from(brightest) + 127) / 255;
    [hue, saturation, value as u8]
}

/// Diodę opisuje klawisz z pierwszej warstwy. Diody bez znanego klawisza, czyli
/// Fn, multimedia i podświetlenie obudowy, biorą kolor od najbliższego.
fn keys_by_led(port: &mut dyn Port) -> Result<Vec<u8>, Error> {
    const LAYER: u8 = 0;
    let mut leds = Vec::new();
    for Lamp { x, y, key: place } in keymap::lamps(port)? {
        let key = match place {
            Some((row, column)) => key(keymap::read_key(port, LAYER, row, column)?),
            None => None,
        };
        leds.push(((x, y), key));
    }
    let known: Vec<_> = leds
        .iter()
        .filter_map(|(spot, key)| Some((*spot, (*key)?)))
        .collect();
    let nearest = |spot| known.iter().min_by_key(|(other, _)| distance(spot, *other));
    leds.iter()
        .map(|(spot, key)| key.or_else(|| Some(nearest(*spot)?.1)))
        .collect::<Option<_>>()
        .ok_or(Error::UnexpectedReply)
}

/// Podstawowe kody QMK to numery HID. Menu ma na wspólnym rysunku miejsce
/// klawisza SteelSeries.
fn key(code: u16) -> Option<u8> {
    const MENU: u16 = 0x65;
    const MENU_PLACE: u8 = 240;
    if code == MENU {
        return Some(MENU_PLACE);
    }
    let mut keys = KEYS.iter().filter(|key| key.vk != 0 && !key.is_numpad());
    keys.find(|key| u16::from(key.hid) == code)
        .map(|key| key.hid)
}

fn distance((x, y): (u8, u8), (other_x, other_y): (u8, u8)) -> u32 {
    u32::from(x.abs_diff(other_x)).pow(2) + u32::from(y.abs_diff(other_y)).pow(2)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::device::{Setting, Value};
    use crate::protocols::qmk::port::{GET_KEYCODE, GET_LIGHTING, REPORT, Report, SAVE_LIGHTING};
    use crate::protocols::qmk::{forget_stale, read, write};
    use std::cell::RefCell;
    use std::rc::Rc;

    /// Jedenaście diod: dziesięć liter od A i jedna pod obudową, obok litery B.
    struct Board {
        firmware: Firmware,
        light: Light,
        direct: bool,
        broken: bool,
        sent: Vec<Report>,
    }

    #[derive(Clone)]
    struct Shared(Rc<RefCell<Board>>);

    const OWN: Light = Light {
        effect: 6,
        speed: 128,
        hue: 10,
        saturation: 20,
        value: 100,
    };

    fn board(firmware: Firmware) -> Shared {
        Shared(Rc::new(RefCell::new(Board {
            firmware,
            light: OWN,
            direct: true,
            broken: false,
            sent: Vec::new(),
        })))
    }

    impl Port for Shared {
        fn exchange(&mut self, request: Report) -> Result<Report, Error> {
            let mut board = self.0.borrow_mut();
            let mut reply = request;
            if board.broken {
                return Err(Error::Unavailable);
            }
            if matches!(request[0], SET_LIGHTING | SAVE_LIGHTING) {
                board.sent.push(request);
            }
            match (board.firmware, request[0], request[1]) {
                (Firmware::Vial, GET_LIGHTING, vial_rgb::INFO) => {
                    reply[2..5].copy_from_slice(&[1, 0, 200]);
                }
                (Firmware::Vial, GET_LIGHTING, vial_rgb::SUPPORTED) => {
                    reply[2..].fill(0xff);
                    let first = if board.direct { 1 } else { 2 };
                    if request[2] == 0 {
                        reply[2..4].copy_from_slice(&[first, 0]);
                    }
                }
                (Firmware::Vial, GET_LIGHTING, 0x43) => reply[2] = 11,
                (Firmware::Vial, GET_LIGHTING, 0x44) => {
                    let led = request[2];
                    let info = match led {
                        10 => [22, 60, 2, 0xff, 0xff],
                        _ => [led * 20, 0, 4, 0, led],
                    };
                    reply[2..7].copy_from_slice(&info);
                }
                (Firmware::Vial, GET_KEYCODE, 0) => reply[5] = 4 + request[3],
                (Firmware::Vial, GET_LIGHTING, vial_rgb::MODE) => {
                    let light = board.light;
                    reply[2] = light.effect as u8;
                    reply[3..8].copy_from_slice(&[
                        0,
                        light.speed,
                        light.hue,
                        light.saturation,
                        light.value,
                    ]);
                }
                (Firmware::Vial, SET_LIGHTING, vial_rgb::MODE) => {
                    board.light = Light {
                        effect: request[2].into(),
                        speed: request[4],
                        hue: request[5],
                        saturation: request[6],
                        value: request[7],
                    };
                }
                (Firmware::Via, GET_LIGHTING, 3) => {
                    let light = board.light;
                    let value = match request[2] {
                        1 => [light.value, 0],
                        2 => [Wire::MATRIX.sent_effect(light.effect), 0],
                        3 => [light.speed, 0],
                        _ => [light.hue, light.saturation],
                    };
                    reply[3..5].copy_from_slice(&value);
                }
                (_, SET_LIGHTING, _) | (_, SAVE_LIGHTING, _) => {}
                _ => panic!("nieznane polecenie {request:02x?}"),
            }
            Ok(reply)
        }
    }

    fn live(board: &Shared, instance: &str) -> Live<Shared> {
        let firmware = board.0.borrow().firmware;
        Live::new(firmware, board.clone(), instance.into(), Leds::by_key).unwrap()
    }

    fn sent(board: &Shared) -> Vec<Report> {
        std::mem::take(&mut board.0.borrow_mut().sent)
    }

    fn starts(packets: &[Report]) -> Vec<[u8; 2]> {
        packets
            .iter()
            .map(|packet| [packet[0], packet[1]])
            .collect()
    }

    /// Litera A czerwona, B w połowie zielona, reszta zgaszona.
    fn frame() -> Frame {
        Frame {
            keys: vec![(4, Rgb(255, 0, 0)), (5, Rgb(0, 128, 0))],
            zones: Vec::new(),
        }
    }

    #[test]
    fn vial_frames_use_nine_leds_in_a_report_and_scale_brightness() {
        let board = board(Firmware::Vial);
        let mut lights = live(&board, "vial frame");
        assert!(sent(&board).is_empty(), "otwarcie niczego nie zmienia");
        lights.send(&frame()).unwrap();
        let packets = sent(&board);
        assert_eq!(packets.len(), 3);
        assert_eq!(packets[0][..8], [0x07, 0x41, 1, 0, 128, 10, 20, 100]);
        assert_eq!(packets[0][8..], [0; REPORT - 8]);
        let first = [0x07, 0x42, 0, 0, 9, 0, 255, 200, 85, 255, 100, 0, 0, 0];
        assert_eq!(packets[1][..14], first);
        // Dioda pod obudową świeci jak najbliższa litera B.
        let second = [0x07, 0x42, 9, 0, 2, 0, 0, 0, 85, 255, 100, 0];
        assert_eq!(packets[2][..12], second);
    }

    #[test]
    fn only_changed_leds_are_sent_again() {
        let board = board(Firmware::Vial);
        let mut lights = live(&board, "vial changes");
        lights.send(&frame()).unwrap();
        sent(&board);
        lights.send(&frame()).unwrap();
        assert!(sent(&board).is_empty());
        let mut next = frame();
        next.keys[0].1 = Rgb(0, 0, 255);
        lights.send(&next).unwrap();
        let packets = sent(&board);
        assert_eq!(packets.len(), 1);
        assert_eq!(packets[0][..8], [0x07, 0x42, 0, 0, 9, 171, 255, 200]);
        // Po zerwanej klatce klawiatura dostaje wszystkie diody.
        board.0.borrow_mut().broken = true;
        assert!(lights.send(&frame()).is_err());
        board.0.borrow_mut().broken = false;
        lights.send(&frame()).unwrap();
        assert_eq!(sent(&board).len(), 2);
    }

    #[test]
    fn leaving_restores_the_previous_effect_and_nothing_is_ever_saved() {
        let board = board(Firmware::Vial);
        let mut lights = live(&board, "vial leave");
        lights.release().unwrap();
        assert!(sent(&board).is_empty(), "nie ma czego oddawać");
        lights.send(&frame()).unwrap();
        lights.release().unwrap();
        lights.release().unwrap();
        assert_eq!(board.0.borrow().light, OWN);
        lights.send(&frame()).unwrap();
        drop(lights);
        assert_eq!(board.0.borrow().light, OWN);
        let taking = [[0x07, 0x41], [0x07, 0x42], [0x07, 0x42], [0x07, 0x41]];
        assert_eq!(starts(&sent(&board)), [taking, taking].concat());
    }

    #[test]
    fn a_keyboard_left_in_live_mode_goes_back_to_a_solid_colour() {
        let board = board(Firmware::Vial);
        board.0.borrow_mut().light.effect = vial_rgb::DIRECT;
        let mut lights = live(&board, "vial abandoned");
        lights.send(&frame()).unwrap();
        lights.release().unwrap();
        assert_eq!(board.0.borrow().light.effect, vial_rgb::SOLID);
    }

    #[test]
    fn a_failed_release_keeps_the_effect_for_the_next_handle() {
        let board = board(Firmware::Vial);
        let mut lights = live(&board, "vial owed");
        lights.send(&frame()).unwrap();
        board.0.borrow_mut().broken = true;
        assert!(lights.release().is_err());
        drop(lights);
        board.0.borrow_mut().broken = false;
        assert_eq!(board.0.borrow().light.effect, vial_rgb::DIRECT);
        // Nowa animacja nie bierze trybu na żywo za wybór użytkownika.
        let mut lights = live(&board, "vial owed");
        lights.send(&frame()).unwrap();
        assert_eq!(turn("vial owed")["vial owed"], OWN);
        drop(lights);
        assert_eq!(board.0.borrow().light, OWN);
        // Samo otwarcie i oddanie też wystarcza.
        turn("vial owed").insert("vial owed".into(), OWN);
        board.0.borrow_mut().light.effect = vial_rgb::DIRECT;
        live(&board, "vial owed").release().unwrap();
        assert_eq!(board.0.borrow().light, OWN);
        assert!(!turn("vial owed").contains_key("vial owed"));
    }

    #[test]
    fn a_reconnected_keyboard_shows_its_newer_effect_and_enters_live_mode_again() {
        let mut board = board(Firmware::Vial);
        let newer = Light { effect: 9, ..OWN };
        turn("vial replug").insert("vial replug".into(), OWN);
        board.0.borrow_mut().light = newer;
        let mut lights = live(&board, "vial replug");
        lights.send(&frame()).unwrap();
        assert_eq!(board.0.borrow().light.effect, vial_rgb::DIRECT);
        assert_eq!(turn("vial replug")["vial replug"], newer);
        let stale = |board: &mut Shared| {
            forget_stale(
                &mut turn("vial replug"),
                "vial replug",
                Firmware::Vial,
                board,
            )
            .unwrap();
            !turn("vial replug").contains_key("vial replug")
        };
        assert!(!stale(&mut board));
        board.0.borrow_mut().light = newer;
        assert!(stale(&mut board));
    }

    #[test]
    fn firmware_without_the_live_mode_is_left_alone() {
        let board = board(Firmware::Vial);
        board.0.borrow_mut().direct = false;
        let lights = Live::new(
            Firmware::Vial,
            board.clone(),
            "vial old".into(),
            Leds::by_key,
        );
        assert_eq!(lights.err(), Some(Error::Unavailable));
        assert!(sent(&board).is_empty());
    }

    #[test]
    fn saving_from_the_panel_never_stores_the_animation() {
        let board = board(Firmware::Vial);
        let mut lights = live(&board, "vial panel");
        lights.send(&frame()).unwrap();
        sent(&board);
        let mut own = turn("vial panel")["vial panel"];
        let mut port = board.clone();
        let before = read(Firmware::Vial, &mut port, Some(own)).unwrap();
        assert_eq!(before.number(Setting::Effect), Some(6));
        let mut after = before.clone();
        assert!(after.set(Setting::Colour(1), Value::Colour(Rgb(0, 0, 255))));
        write(Firmware::Vial, &mut port, Some(&mut own), &before, &after).unwrap();
        let packets = sent(&board);
        assert_eq!(starts(&packets), [[0x07, 0x41], [0x09, 0], [0x07, 0x41]]);
        assert_eq!((packets[0][2], packets[2][2]), (6, 1));
        assert_eq!((own.effect, own.hue), (6, 171));
    }

    #[test]
    fn unknown_boards_take_one_colour_for_every_led_in_order() {
        let board = board(Firmware::Vial);
        let mut lights =
            Live::new(Firmware::Vial, board.clone(), "led".into(), Leds::in_order).unwrap();
        let frame = Frame {
            keys: vec![(4, Rgb(9, 9, 9))],
            zones: vec![Rgb(255, 0, 0), Rgb(0, 128, 0)],
        };
        lights.send(&frame).unwrap();
        let packets = sent(&board);
        let first = [0x07, 0x42, 0, 0, 9, 0, 255, 200, 85, 255, 100, 0, 0, 0];
        assert_eq!(packets[1][..14], first);
        // Brakująca strefa jest zgaszona, a ostatnia dioda też ma swoją.
        assert_eq!(packets[2][..11], [0x07, 0x42, 9, 0, 2, 0, 0, 0, 0, 0, 0]);
    }

    #[test]
    fn via_changes_the_whole_board_and_restores_it() {
        let board = board(Firmware::Via);
        let mut lights = live(&board, "via");
        let frame = Frame {
            keys: Vec::new(),
            zones: vec![Rgb(0, 128, 0)],
        };
        lights.send(&frame).unwrap();
        lights.send(&frame).unwrap();
        lights.release().unwrap();
        let packets: Vec<_> = sent(&board)
            .iter()
            .map(|packet| <[u8; 5]>::try_from(&packet[..5]).unwrap())
            .collect();
        let expected = [
            [0x07, 3, 2, 1, 0],
            [0x07, 3, 4, 85, 255],
            [0x07, 3, 1, 128, 0],
            // Oddanie: efekt, tempo, barwa i jasność sprzed animacji.
            [0x07, 3, 2, 5, 0],
            [0x07, 3, 3, 128, 0],
            [0x07, 3, 4, 10, 20],
            [0x07, 3, 1, 100, 0],
        ];
        assert_eq!(packets, expected);
    }

    #[test]
    fn via_sends_only_the_part_that_changed_and_never_flashes_before_black() {
        let board = board(Firmware::Via);
        let mut lights = live(&board, "via parts");
        let mut show = |colour| {
            let frame = Frame {
                keys: Vec::new(),
                zones: vec![colour],
            };
            lights.send(&frame).unwrap();
            let packets = sent(&board);
            let parts = packets.iter().map(|p| [p[2], p[3], p[4]]);
            parts.collect::<Vec<_>>()
        };
        let (brightness, colour) = (Field::Brightness as u8, Field::Colour as u8);
        show(Rgb(255, 0, 0));
        assert_eq!(show(Rgb(0, 255, 0)), [[colour, 85, 255]]);
        assert_eq!(show(Rgb(0, 128, 0)), [[brightness, 128, 0]]);
        assert_eq!(show(Rgb(0, 0, 0)), [[brightness, 0, 0]]);
        assert_eq!(show(Rgb(0, 128, 0)), [[brightness, 128, 0]]);
        assert_eq!(
            show(Rgb(0, 0, 255)),
            [[colour, 171, 255], [brightness, 255, 0]]
        );
    }

    #[test]
    fn a_lost_radio_reply_is_repeated_and_only_a_series_means_sleep() {
        let board = board(Firmware::Via);
        let frame = Frame {
            keys: Vec::new(),
            zones: vec![Rgb(0, 128, 0)],
        };
        let mut lights = live(&board, "via radio").over_radio(true);
        lights.send(&frame).unwrap();
        assert!(!lights.refresh() && lights.refresh_at().is_none());
        sent(&board);
        for _ in 0..2 {
            // Ten sam kolor niczego nie wysyła, więc zmieniamy go co próbę.
            lights.shown.clear();
            board.0.borrow_mut().broken = true;
            assert_eq!(lights.send(&frame), Ok(()));
            assert!(lights.refresh() && lights.refresh_at().is_some());
            board.0.borrow_mut().broken = false;
            lights.send(&frame).unwrap();
            // Nie wiadomo, co doszło, więc idą obie części.
            assert_eq!(sent(&board).len(), 2);
            assert!(!lights.refresh());
        }
        lights.shown.clear();
        board.0.borrow_mut().broken = true;
        let results = [0; 3].map(|_| lights.send(&frame));
        assert_eq!(results, [Ok(()), Ok(()), Err(Error::Asleep)]);
        // Na kablu brak odpowiedzi to nadal awaria.
        board.0.borrow_mut().broken = false;
        let mut cable = live(&board, "via cable");
        board.0.borrow_mut().broken = true;
        assert_eq!(cable.send(&frame), Err(Error::Unavailable));
    }

    #[test]
    fn a_silent_receiver_does_not_hold_up_another_keyboard() {
        let _receiver = turn("silent receiver");
        let other = std::thread::spawn(|| turn("cable").len());
        assert_eq!(other.join().unwrap(), 0);
    }
}
