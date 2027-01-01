//! KD68B, KD83A, KD87A i KD104A na elektronice Witmod (0416:C345).
//! Ten sam numer USB mają klawiatury Red Square, więc najpierw pytamy o model.

mod keys;
mod layout;
mod live;

use std::{sync::Arc, time::Duration};

use ngine_core::{
    config::Rgb,
    device::{Choice, Error, Identity, Input, Origin, Setting, Settings, Storage, Unit},
    t, trace,
};

use super::{Family, port::Port, retention::Board as _};
use layout::Model;

const REPORT: u8 = 0x01;
const REPORT_SIZE: usize = 64;
/// Dane zaczynają się po numerze raportu i pięciu bajtach nagłówka.
const DATA: usize = 6;
const WRITE_DELAY: Duration = Duration::from_millis(10);
const REPLY_TIME: Duration = Duration::from_millis(500);
/// Tyle obcych raportów pomijamy, czekając na odpowiedź. Przerwany odczyt mapy
/// klawiszy może zostawić ich w kolejce kilkanaście.
const REPLY_ATTEMPTS: usize = 32;

const MODEL_TEXT: u8 = 0x0d;
const EFFECT: u8 = 0x07;
const EFFECT_SIZE: usize = 14;
const PER_KEY: u8 = 0x0a;
const WRITE: u8 = 0;
const READ: u8 = 1;

/// Położenie pól w ustawieniach efektu.
mod field {
    pub const EFFECT: usize = 0;
    pub const BRIGHTNESS: usize = 1;
    pub const SPEED: usize = 2;
    pub const FIRST_COLOUR: usize = 3;
    pub const SECOND_COLOUR: usize = 6;
    pub const MULTICOLOUR: usize = 10;
}

pub struct Witmod(pub String);

type Lighting = [u8; EFFECT_SIZE];

fn send(port: &mut dyn Port, command: u8, index: u8, data: &[u8]) -> Result<(), Error> {
    send_page(port, command, index, 0, data)
}

/// Większe tabele zajmują kilka raportów z kolejnymi numerami.
fn send_page(
    port: &mut dyn Port,
    command: u8,
    index: u8,
    number: u8,
    data: &[u8],
) -> Result<(), Error> {
    let mut report = vec![0; REPORT_SIZE];
    report[..DATA].copy_from_slice(&[REPORT, command, index, 0, number, data.len() as u8]);
    report[DATA..DATA + data.len()].copy_from_slice(data);
    port.send_output(&report)?;
    port.pause(WRITE_DELAY);
    Ok(())
}

fn ask(port: &mut dyn Port, command: u8, index: u8) -> Result<Vec<u8>, Error> {
    Ok(ask_report(port, command, index)?[DATA..].to_vec())
}

fn ask_report(port: &mut dyn Port, command: u8, index: u8) -> Result<Vec<u8>, Error> {
    send(port, command, index, &[])?;
    next_report(port, command, index)
}

fn next_report(port: &mut dyn Port, command: u8, index: u8) -> Result<Vec<u8>, Error> {
    for _ in 0..REPLY_ATTEMPTS {
        let Some(reply) = port.input(REPLY_TIME)? else {
            return Err(Error::Unavailable);
        };
        if reply.len() == REPORT_SIZE && reply[..3] == [REPORT, command, index] {
            return Ok(reply);
        }
    }
    Err(Error::UnexpectedReply)
}

/// Zbiera odpowiedź podzieloną na raporty. `part` dostaje numer raportu i jego
/// długość, a oddaje liczbę bajtów do wzięcia i to, czy raport jest ostatni.
fn ask_pages(
    port: &mut dyn Port,
    command: u8,
    index: u8,
    part: impl Fn(u8, usize) -> (usize, bool),
) -> Result<Vec<u8>, Error> {
    const MOST_PAGES: u8 = 12;
    let mut data = Vec::new();
    let mut page = ask_report(port, command, index)?;
    for number in 0..MOST_PAGES {
        let (length, last) = part(number, page[5].into());
        if page[4] != number || length > REPORT_SIZE - DATA {
            return Err(Error::UnexpectedReply);
        }
        data.extend(&page[DATA..DATA + length]);
        if last {
            return Ok(data);
        }
        page = next_report(port, command, index)?;
    }
    Err(Error::UnexpectedReply)
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct Board {
    model: Model,
    version: String,
}

impl Board {
    /// Np. 2M252,01,KB,JC,GK8120SKRGB,V1.04.04. Obce pola nie mogą
    /// podstawić nazwy z listy ani trafić do dziennika.
    fn parse(reply: &[u8]) -> Result<Self, Error> {
        let payload = reply.split(|&v| v == 0).next().unwrap_or_default();
        let mut fields = std::str::from_utf8(payload)
            .map_err(|_| Error::UnexpectedReply)?
            .split(',');
        let [
            Some(_),
            Some(_),
            Some("KB"),
            Some(_),
            Some(code),
            Some(version),
            None,
        ] = std::array::from_fn(|_| fields.next())
        else {
            return Err(Error::UnexpectedReply);
        };
        let model = Model::from_code(code).ok_or(Error::OtherModel)?;
        let parts = version.strip_prefix('V').ok_or(Error::UnexpectedReply)?;
        if parts.len() > 20
            || !parts
                .split('.')
                .all(|n| !n.is_empty() && n.bytes().all(|c| c.is_ascii_digit()))
        {
            return Err(Error::UnexpectedReply);
        }
        Ok(Self {
            model,
            version: version.into(),
        })
    }

    fn identity(&self) -> Identity {
        Identity::Own(format!("{}-{}", self.model.code, self.version))
    }

    fn compact_or_iso(&self) -> bool {
        self.model.iso
            || matches!(
                self.model.layout,
                layout::Layout::Kd68 | layout::Layout::Kd83
            )
    }
}

/// Położenie części klawiszy wywnioskowano z wyglądu obudowy.
pub(crate) fn has_unchecked_map(id: &str) -> bool {
    let state = Board::sessions().state(id);
    state.is_some_and(|state| state.board.compact_or_iso())
}

fn check_model(port: &mut dyn Port) -> Result<Board, Error> {
    let reply = ask(port, MODEL_TEXT, 0)?;
    Board::parse(&reply).inspect_err(|error| {
        trace::error(
            "dark",
            format_args!("Witmod 0416:C345 model check: {error:?}"),
        );
    })
}

fn read_lighting(port: &mut dyn Port) -> Result<Lighting, Error> {
    let reply = ask(port, EFFECT, READ)?;
    let lighting: Lighting = reply[..EFFECT_SIZE].try_into().unwrap();
    if lighting[field::EFFECT] > 16 || lighting[field::BRIGHTNESS] > 4 || lighting[field::SPEED] > 4
    {
        return Err(Error::UnexpectedReply);
    }
    Ok(lighting)
}

/// Tylko w tym efekcie widać kolory wysyłane przez program.
fn shows_keys(lighting: &Lighting) -> bool {
    lighting[field::EFFECT] == PER_KEY && lighting[field::BRIGHTNESS] > 0
}

impl Family for Witmod {
    fn read(&self, port: &mut dyn Port) -> Result<Settings, Error> {
        let board = check_model(port)?;
        let lighting = read_lighting(port)?;
        let level = |offset: usize| Input::range(lighting[offset].into(), 0..=4, 1, Unit::Level);
        let colour = |offset: usize| {
            Input::Colour(Rgb(
                lighting[offset],
                lighting[offset + 1],
                lighting[offset + 2],
            ))
        };
        let mut settings = Settings::new(Storage::Device, Origin::Device)
            .with(
                Setting::Effect,
                Input::choice(lighting[field::EFFECT].into(), &effects()),
            )
            .with(Setting::Brightness, level(field::BRIGHTNESS))
            .with(Setting::Speed, level(field::SPEED))
            .with(
                Setting::RandomColour,
                Input::Toggle(lighting[field::MULTICOLOUR] != 0),
            )
            .with(Setting::Colour(1), colour(field::FIRST_COLOUR))
            .with(Setting::Colour(2), colour(field::SECOND_COLOUR));
        settings.own_name = Some(board.model.name());
        settings.identity = board.identity();
        Board::sessions().observe(&self.0, &board, shows_keys(&lighting));
        Ok(keys::describe(port, board.model, settings))
    }

    fn write(&self, port: &mut dyn Port, before: &Settings, after: &Settings) -> Result<(), Error> {
        let board = check_model(port)?;
        if before.identity != board.identity() || after.identity != before.identity {
            return Err(Error::OtherModel);
        }
        // Najpierw sprawdzenie, a dopiero potem pierwszy zapis.
        let edits = keys::macro_edits(port, before, after)?;
        self.write_lighting(port, &board, before, after)?;
        keys::save(port, board.model, before, after, &edits)
    }

    fn reshape_from(&self, stored: &Settings, changed: Setting, draft: Settings) -> Settings {
        keys::reshape(stored, changed, draft)
    }
}

impl Witmod {
    fn write_lighting(
        &self,
        port: &mut dyn Port,
        board: &Board,
        before: &Settings,
        after: &Settings,
    ) -> Result<(), Error> {
        let old = read_lighting(port)?;
        if before.number(Setting::Effect) != Some(old[field::EFFECT].into()) {
            return Err(Error::ChangedMeanwhile);
        }
        let mut lighting = old;
        for setting in after.changed_from(before) {
            let number = after.number(setting).unwrap_or_default() as u8;
            match setting {
                Setting::Effect => lighting[field::EFFECT] = number,
                Setting::Brightness => lighting[field::BRIGHTNESS] = number,
                Setting::Speed => lighting[field::SPEED] = number,
                Setting::RandomColour => {
                    lighting[field::MULTICOLOUR] = u8::from(after.is_on(setting) == Some(true));
                }
                Setting::Colour(index @ (1 | 2)) => {
                    let offset = match index {
                        1 => field::FIRST_COLOUR,
                        _ => field::SECOND_COLOUR,
                    };
                    let Rgb(red, green, blue) = after.colour(setting).unwrap_or_default();
                    lighting[offset..offset + 3].copy_from_slice(&[red, green, blue]);
                }
                _ => {}
            }
        }
        if lighting == old {
            return Ok(());
        }
        send(port, EFFECT, WRITE, &lighting)?;
        // Po zmianie efektu spod klawiszy lub w panelu zatrzymujemy poprzedni
        // strumień. Włączenie efektu 10 odbywa się tylko na żądanie użytkownika.
        Board::sessions().observe(&self.0, board, shows_keys(&lighting));
        if lighting[field::EFFECT] == PER_KEY
            && (old[field::EFFECT] != PER_KEY || lighting[3..6] != old[3..6])
        {
            let current = read_lighting(port)?;
            if current[field::EFFECT] != PER_KEY {
                return Err(Error::NotConfirmed);
            }
            let [r, g, b] = lighting[3..6].try_into().unwrap();
            live::send_frame(
                port,
                board.model,
                &vec![Rgb(r, g, b); board.model.keys().count()],
            )?;
        }
        Ok(())
    }
}

/// Kierunku nie pokazujemy, bo źródła podają sprzeczne wartości.
fn effects() -> Arc<[Choice]> {
    Choice::list(&[
        (0, t!("device.light.static")),
        (1, t!("device.light.breathing")),
        (2, t!("device.light.waves")),
        (3, t!("device.light.spectrum")),
        (4, t!("device.light.radar")),
        (5, t!("device.light.rain")),
        (6, t!("device.light.press_on")),
        (7, t!("device.light.press_line")),
        (8, t!("device.light.ripples")),
        (9, t!("device.light.stars")),
        (PER_KEY.into(), t!("device.light.per_key")),
        (11, t!("device.light.press_cross")),
        (12, t!("device.light.trigger")),
        (13, t!("device.light.river")),
        (14, t!("device.light.random_ripples")),
        (15, t!("device.light.lines")),
        (16, t!("device.light.fireworks")),
    ])
}

#[cfg(test)]
mod tests {
    use super::*;
    use ngine_core::device::Value;
    use std::collections::VecDeque;

    struct FakeKeyboard {
        model: &'static str,
        lighting: Lighting,
        replies: VecDeque<Vec<u8>>,
        writes: usize,
        packets: Vec<Vec<u8>>,
        fail_at: Option<usize>,
        layers: [Vec<u8>; 2],
        snap: (Vec<u8>, u8),
        key_writes: Vec<(u8, u8)>,
        macros: Vec<Vec<u8>>,
        lighting_only: bool,
    }

    impl FakeKeyboard {
        fn new(model: &'static str) -> Self {
            Self {
                model,
                lighting: [2, 4, 1, 9, 8, 7, 0, 0, 0, 3, 0, 5, 0, 0],
                replies: VecDeque::new(),
                writes: 0,
                packets: Vec::new(),
                fail_at: None,
                layers: [vec![0; layout::CELLS * 4], vec![0; layout::CELLS * 4]],
                snap: (vec![0; 80], 0),
                key_writes: Vec::new(),
                macros: vec![vec![0; 256]; 10],
                lighting_only: false,
            }
        }

        /// Odsyła tabelę w raportach tej wielkości, z krótszym na końcu.
        fn reply_in_pages(&mut self, report: &[u8], table: &[u8], size: usize) {
            for (number, page) in table.chunks(size).enumerate() {
                let mut reply = vec![0; REPORT_SIZE];
                reply[..4].copy_from_slice(&report[..4]);
                reply[4..DATA].copy_from_slice(&[number as u8, page.len() as u8]);
                reply[DATA..DATA + page.len()].copy_from_slice(page);
                self.replies.push_back(reply);
            }
        }
    }

    impl Port for FakeKeyboard {
        fn send_output(&mut self, report: &[u8]) -> Result<(), Error> {
            assert_eq!(report.len(), REPORT_SIZE);
            let page = &report[DATA..DATA + usize::from(report[5])];
            let at = usize::from(report[4]);
            match (report[1], report[2]) {
                (0x18 | 0x19 | 0x24, _) if self.lighting_only => return Ok(()),
                (0x18, index @ (0x80 | 0x82)) => {
                    let table = self.layers[usize::from(index == 0x82)].clone();
                    self.reply_in_pages(report, &table, 56);
                    return Ok(());
                }
                (0x18, index @ (0 | 2)) => {
                    self.key_writes.push((report[1], index));
                    let table = &mut self.layers[usize::from(index == 2)];
                    table[at * 56..at * 56 + page.len()].copy_from_slice(page);
                    return Ok(());
                }
                (0x19, index @ 0x80..0x8a) => {
                    let table = self.macros[usize::from(index - 0x80)].clone();
                    self.reply_in_pages(report, &table, 58);
                    return Ok(());
                }
                (0x19, index @ 0..10) => {
                    self.key_writes.push((report[1], index));
                    let table = &mut self.macros[usize::from(index)];
                    table[at * 58..at * 58 + page.len()].copy_from_slice(page);
                    return Ok(());
                }
                (0x24, 1) => {
                    let pairs = self.snap.0.clone();
                    self.reply_in_pages(report, &pairs, 40);
                    return Ok(());
                }
                (0x24, 2) => {
                    let on = [self.snap.1];
                    self.reply_in_pages(report, &on, 40);
                    return Ok(());
                }
                (0x24, 0) => {
                    self.snap.0[at * 40..at * 40 + 40].copy_from_slice(page);
                    return Ok(());
                }
                (0x24, 3) => {
                    self.snap.1 = page[0];
                    return Ok(());
                }
                _ => {}
            }
            let mut reply = report.to_vec();
            match (report[1], report[2]) {
                (MODEL_TEXT, 0) => {
                    let text = format!("2M252,01,KB,JC,{},V1.04.04", self.model);
                    reply[DATA..DATA + text.len()].copy_from_slice(text.as_bytes());
                }
                (EFFECT, READ) => {
                    reply[DATA..DATA + EFFECT_SIZE].copy_from_slice(&self.lighting);
                }
                (EFFECT, WRITE) => {
                    self.writes += 1;
                    self.lighting = report[DATA..DATA + EFFECT_SIZE].try_into().unwrap();
                    return Ok(());
                }
                (0x0f, 0) => {
                    if self.fail_at == Some(self.packets.len()) {
                        return Err(Error::Unavailable);
                    }
                    self.packets.push(report.into());
                    return Ok(());
                }
                _ => panic!("nieznane polecenie"),
            }
            self.replies.extend([vec![REPORT; 8], reply]);
            Ok(())
        }

        fn input(&mut self, _: Duration) -> Result<Option<Vec<u8>>, Error> {
            Ok(self.replies.pop_front())
        }

        fn send_feature(&mut self, _: &[u8]) -> Result<(), Error> {
            unreachable!()
        }

        fn feature(&mut self, _: u8, _: usize) -> Result<Vec<u8>, Error> {
            unreachable!()
        }

        fn pause(&mut self, _: Duration) {}
    }

    #[test]
    fn dark_project_boards_keep_the_bytes_we_do_not_know() {
        let mut port = FakeKeyboard::new("GK8110DPRGBEU");
        let board = Witmod("preserve".into());
        let before = board.read(&mut port).unwrap();
        let mut after = before.clone();
        assert!(after.set(Setting::Colour(2), Value::Colour(Rgb(1, 2, 3))));
        board.write(&mut port, &before, &after).unwrap();
        assert_eq!(port.lighting, [2, 4, 1, 9, 8, 7, 1, 2, 3, 3, 0, 5, 0, 0]);
        assert!(port.packets.is_empty());
        let saved = board.read(&mut port).unwrap();
        saved.confirm(&before, &after).unwrap();
    }

    fn save(port: &mut FakeKeyboard, setting: Setting, value: Value) -> Result<Settings, Error> {
        let board = Witmod("keys".into());
        let before = board.read(port)?;
        let mut after = before.clone();
        assert!(after.set(setting, value));
        let after = board.reshape_from(&before, setting, after);
        board.write(port, &before, &after)?;
        board.read(port)?.confirm(&before, &after)
    }

    #[test]
    fn one_key_changes_only_its_layer_and_leaves_macros_alone() {
        let mut port = FakeKeyboard::new("GK8110DPRGBEU");
        const MACRO: [u8; 4] = [0x10, 0, 3, 0];
        port.layers[0][68 * 4..68 * 4 + 4].copy_from_slice(&MACRO);
        port.layers[1][121 * 4..121 * 4 + 4].copy_from_slice(&[0, 0xfa, 0, 0]);
        let mut expected = port.layers.clone();
        expected[0][66 * 4..66 * 4 + 4].copy_from_slice(&[0, 0xe0, 0, 0]);
        let control = Value::Number(u32::from_be_bytes([0, 0xe0, 0, 0]));
        save(&mut port, Setting::Key(0x39), control).unwrap();
        assert_eq!(port.layers, expected);
        assert_eq!(port.key_writes, [(0x18, 0); 10]);
        assert_eq!((port.writes, port.packets.len()), (0, 0));

        port.key_writes.clear();
        let louder = Value::Number(u32::from_be_bytes([7, 0x10, 0, 0]));
        save(&mut port, Setting::FnKey(0x3a), louder).unwrap();
        assert_eq!(port.key_writes, [(0x18, 2); 10]);
        assert_eq!(port.layers[1][2 * 4..3 * 4], [7, 0x10, 0, 0]);
    }

    #[test]
    fn a_macro_changes_alone_and_a_mouse_macro_stays_hidden() {
        use ngine_core::device::{MacroPart, Step};
        let own = |number, part| Setting::Macro(number, part);
        let step = |number| MacroPart::Step(number, Step::Event);
        let mut port = FakeKeyboard::new("GK8110DPRGBEU");
        // Kliknięcie myszą, którego strona nie umie pokazać.
        port.macros[0][..12].copy_from_slice(&[0, 0, 0, 4, 0, 0, 0, 0, 1, 0x11, 0, 5]);
        let mouse = port.macros[0].clone();
        port.macros[3][..16].copy_from_slice(&[3, 1, 0, 8, 1, 0, 0, 0, 4, 0x10, 1, 2, 4, 0, 0, 1]);
        let before = Witmod("macros".into()).read(&mut port).unwrap();
        assert_eq!(before.number(own(1, step(1))), None);
        assert_eq!(before.number(own(4, step(1))), Some(0x104));
        let fourth = u32::from_be_bytes([0x10, 0, 3, 0]);
        save(&mut port, Setting::Key(0x39), Value::Number(fourth)).unwrap();
        port.key_writes.clear();

        // Pauzy, których suwak nie umie oddać, i 256 powtórzeń zostają.
        save(&mut port, own(4, step(3)), Value::Number(0x105)).unwrap();
        assert_eq!(port.key_writes, [(0x19, 3); 5]);
        let expected = [
            3, 1, 0, 16, 1, 0, 0, 0, 4, 0x10, 1, 2, 4, 0, 0, 1, 5, 0x10, 0, 50, 5, 0, 0, 50, 0,
        ];
        assert_eq!(port.macros[3][..25], expected);
        assert_eq!(port.macros[0], mouse);

        save(&mut port, own(4, MacroPart::Repeat), Value::Number(3)).unwrap();
        assert_eq!(port.macros[3][..8], [3, 3, 0, 16, 0, 0, 0, 0]);
    }

    #[test]
    fn the_fn_key_and_the_firmware_slot_are_never_offered() {
        let mut port = FakeKeyboard::new("GK8170MDPRGBEU");
        let settings = Witmod("fn".into()).read(&mut port).unwrap();
        for hidden in [Setting::Key(240), Setting::FnKey(240), Setting::FnKey(0xe5)] {
            assert_eq!(settings.number(hidden), None);
        }
        assert_eq!(settings.number(Setting::Key(0xe5)), Some(0));
    }

    #[test]
    fn a_key_changed_elsewhere_is_not_overwritten() {
        let mut port = FakeKeyboard::new("GK8110DPRGBEU");
        let board = Witmod("race".into());
        let before = board.read(&mut port).unwrap();
        let mut after = before.clone();
        assert!(after.set(Setting::Key(0x39), Value::Number(0xe0_0000)));
        port.layers[0][66 * 4 + 1] = 0x29;
        let refused = board.write(&mut port, &before, &after);
        assert_eq!(refused, Err(Error::ChangedMeanwhile));
        assert!(port.key_writes.is_empty());
    }

    #[test]
    fn snap_tap_writes_both_pages_and_the_shared_switch() {
        use ngine_core::device::SnapPair;
        let mut port = FakeKeyboard::new("GK8110DPRGBEU");
        port.snap.0[..4].copy_from_slice(&[1, 2, 0x14, 0x08]);
        let pair = Setting::SnapTap(SnapPair::LeftRight);
        save(&mut port, pair, Value::Toggle(true)).unwrap();
        assert_eq!(port.snap.0[..9], [1, 2, 0x14, 0x08, 1, 0, 0x04, 0x07, 0]);
        assert_eq!(port.snap.1, 1);
        save(&mut port, pair, Value::Toggle(false)).unwrap();
        assert_eq!(port.snap.0[..5], [1, 2, 0x14, 0x08, 0]);
        assert_eq!(port.snap.1, 1);
    }

    #[test]
    fn a_board_without_key_commands_still_has_its_lighting() {
        let mut port = FakeKeyboard::new("GK8110DPRGBEU");
        port.lighting_only = true;
        let settings = save(&mut port, Setting::Brightness, Value::Number(1)).unwrap();
        assert_eq!(settings.number(Setting::Key(0x39)), None);
        assert_eq!(port.lighting[1], 1);
    }

    #[test]
    fn another_brand_on_the_same_usb_number_receives_nothing() {
        let known = FakeKeyboard::new("GK8110DPRGBEU");
        let mut before = known;
        let board = Witmod("foreign".into());
        let settings = board.read(&mut before).unwrap();
        let mut stranger = FakeKeyboard::new("GK8110RSQ");
        assert_eq!(board.read(&mut stranger), Err(Error::OtherModel));
        assert_eq!(
            board.write(&mut stranger, &settings, &settings),
            Err(Error::OtherModel)
        );
        stranger.model = "GK8120SKRGB";
        assert_eq!(
            board.write(&mut stranger, &settings, &settings),
            Err(Error::OtherModel)
        );
        assert_eq!(stranger.writes, 0);
        assert!(stranger.packets.is_empty());
    }

    #[test]
    fn only_a_complete_model_field_in_a_keyboard_reply_is_accepted() {
        let valid = b"2M252,01,KB,JC,GK8120SKRGB,V1.04.04\0\0";
        let board = Board::parse(valid).unwrap();
        assert_eq!(board.model.name(), "Dark Project KD104A");
        assert!(Board::parse(b"GK8120SKRGB,01,KB,JC,OTHER,V1.0").is_err());
        assert!(Board::parse(b"2M252,01,MS,JC,GK8120SKRGB,V1.0").is_err());
        assert!(Board::parse(b"2M252,01,KB,JC,GK8120SKRGBx,V1.0").is_err());
        assert!(Board::parse(b"2M252,01,KB,JC,GK8120SKRGB,V1.0\nuser").is_err());
        assert!(Board::parse(b"2M252,01,KB,JC,GK8120SKRGB").is_err());
    }

    #[test]
    fn selecting_per_key_writes_the_effect_once_and_an_initial_frame() {
        let mut port = FakeKeyboard::new("GK8110DPRGBEU");
        let board = Witmod("mode".into());
        let before = board.read(&mut port).unwrap();
        let mut after = before.clone();
        assert!(after.set(Setting::Effect, Value::Number(10)));
        board.write(&mut port, &before, &after).unwrap();
        let saved = board
            .read(&mut port)
            .unwrap()
            .confirm(&before, &after)
            .unwrap();
        board.write(&mut port, &saved, &saved).unwrap();
        assert_eq!((port.writes, port.lighting[0]), (1, 10));
        assert_eq!(port.packets.len(), 8);
        assert_eq!(&port.packets[0][6..9], &[9, 8, 7]);
        assert!(!Board::sessions().state("mode").unwrap().live());
        port.lighting[0] = 4;
        assert_eq!(
            board.write(&mut port, &saved, &before),
            Err(Error::ChangedMeanwhile)
        );
        assert_eq!(port.writes, 1);
    }

    #[test]
    fn direct_packets_include_the_full_keypad_and_no_config_writes() {
        let mut port = FakeKeyboard::new("GK8120SKRGB");
        let model = check_model(&mut port).unwrap().model;
        let colours: Vec<_> = model.keys().map(|(_, hid)| Rgb(hid, 2, 3)).collect();
        live::send_frame(&mut port, model, &colours).unwrap();
        assert_eq!(port.writes, 0);
        assert_eq!(port.packets.len(), 8);
        for (page, packet) in port.packets.iter().enumerate() {
            let size = if page < 7 { 54 } else { 18 };
            assert_eq!(packet[..6], [1, 15, 0, 0, page as u8, size as u8]);
            assert!(packet[6 + size..].iter().all(|&b| b == 0));
        }
        let bytes = port.packets.concat();
        for (hid, at) in [
            (41, 6),
            (62, 27),
            (42, 134),
            (83, 146),
            (87, 231),
            (4, 240),
            (88, 393),
            (240, 429),
            (79, 457),
            (98, 460),
            (99, 466),
        ] {
            assert_eq!(bytes[at..at + 3], [hid, 2, 3]);
        }
        assert_eq!(bytes[9..12], [0, 0, 0]);
    }

    #[test]
    fn all_variants_have_distinct_positions_and_matching_ui_keys() {
        use std::collections::BTreeSet;
        for (name, count) in [
            ("GK8110DPRGBEU", 87),
            ("GK8110UKDPRGB", 88),
            ("GK8120SKRGB", 104),
            ("GK8170MDPRGBEU", 83),
            ("K8170DPUKRGB", 84),
            ("GK8150SKRGB", 68),
            ("GK8150SKRGBEU", 68),
            ("GK8151UKDPRGB", 69),
        ] {
            let model = Model::from_code(name).unwrap();
            let expected: Vec<_> = model.keys().map(|(_, hid)| hid).collect();
            assert_eq!(
                expected.iter().collect::<BTreeSet<_>>().len(),
                count,
                "{name}"
            );
            let shape = model.shape();
            let spots = shape.spots();
            assert_eq!(spots.len(), count);
            assert!(
                spots
                    .iter()
                    .all(|s| (0.0..=1.0).contains(&s.x) && (0.0..=1.0).contains(&s.y))
            );
            assert!(spots.iter().map(|s| s.key.unwrap()).eq(expected));
            let slot = |key| model.keys().find(|&(_, hid)| hid == key).map(|p| p.0);
            if count <= 84 {
                assert_eq!(slot(82), Some(102));
                assert_eq!(slot(79), Some(125));
                assert_eq!(slot(75), Some(81));
            }
            if count <= 69 {
                assert_eq!(slot(58), None);
                assert_eq!(slot(73), Some(37));
            }
            if count == 83 || count == 84 {
                assert_eq!(slot(62), Some(6));
                assert_eq!(slot(76), Some(15));
            }
        }
    }

    #[test]
    fn partial_frames_and_errors_never_continue_into_the_next_page() {
        let mut port = FakeKeyboard::new("GK8110DPRGBEU");
        let board = check_model(&mut port).unwrap().model;
        for count in [0, 86, 88, 104] {
            assert!(live::send_frame(&mut port, board, &vec![Rgb::default(); count]).is_err());
        }
        assert!(port.packets.is_empty());
        port.fail_at = Some(3);
        assert_eq!(
            live::send_frame(&mut port, board, &[Rgb::default(); 87]),
            Err(Error::Unavailable)
        );
        assert_eq!(port.packets.len(), 3);
    }
}
