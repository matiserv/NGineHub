//! Podświetlenie i tryb gry klawiatury Thor 404 TKL (331A:501C i 331A:501B).
//! Klawiatura potwierdza polecenia, ale nie oddaje zapisanych ustawień.

use std::time::Duration;

use ngine_core::{
    config::Rgb,
    device::{Error, Input, Origin, Setting, Settings, Storage, Topic},
    protocols::{
        effects::{Effect, Effects, Look, Names, Paint, is_changed},
        reports::{Place, Port},
    },
    t,
};

use super::Family;

/// Raport nie ma numeru, więc pierwszy bajt to zero.
const REPORT: u8 = 0;
const DATA_SIZE: usize = 64;
const REPLY_DELAY: Duration = Duration::from_millis(10);

type Packet = [u8; DATA_SIZE];

const COMMAND: u8 = 0x04;

/// Pełna lista wysyłanych poleceń. Tabel klawiszy i makr nie ruszamy.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Command {
    /// Otwiera i zamyka każdy zapis.
    Boundary = 0x02,
    LightingStart = 0x19,
    /// Zapowiada podaną liczbę pakietów podświetlenia.
    LightingData = 0x13,
    LightingEnd = 0xf0,
    GameModeStart = 0xab,
    GameModeData = 0x17,
}

impl Command {
    fn packet(self, packets: u8) -> Packet {
        let mut packet = [0; DATA_SIZE];
        packet[..2].copy_from_slice(&[COMMAND, self as u8]);
        packet[8] = packets;
        packet
    }
}

const STATIC: u8 = 1;
/// Efekt z kolorami pojedynczych klawiszy. Tylko go zerujemy.
const PER_KEY: u8 = 0x80;
const ENDING: [u8; 2] = [0xaa, 0x55];

const HORIZONTAL: Names = &[
    (0, || t!("device.direction.right")),
    (1, || t!("device.direction.left")),
];
const VERTICAL: Names = &[
    (2, || t!("device.direction.up")),
    (3, || t!("device.direction.down")),
];
const ANY: Paint = Paint::ChosenOrOwn;

static EFFECTS: Effects = Effects {
    list: &[
        Effect::off(0x00, || t!("device.light.off")),
        Effect::still(STATIC, || t!("device.light.static")).painted(ANY),
        Effect::moving(0x02, || t!("device.light.press_on")).painted(ANY),
        Effect::moving(0x03, || t!("device.light.press_off")).painted(ANY),
        Effect::moving(0x04, || t!("device.light.stars")).painted(ANY),
        Effect::moving(0x05, || t!("device.light.rain")).painted(ANY),
        Effect::moving(0x06, || t!("device.light.random")),
        Effect::moving(0x07, || t!("device.light.breathing")).painted(ANY),
        Effect::moving(0x08, || t!("device.light.neon")),
        Effect::moving(0x09, || t!("device.light.spectrum")).painted(ANY),
        Effect::moving(0x0a, || t!("device.light.rainbow"))
            .directed(VERTICAL)
            .painted(ANY),
        Effect::moving(0x0b, || t!("device.light.prism"))
            .directed(HORIZONTAL)
            .painted(ANY),
        Effect::moving(0x0c, || t!("device.light.ring")).painted(ANY),
        Effect::moving(0x0d, || t!("device.light.press_line")).painted(ANY),
        Effect::moving(0x0e, || t!("device.light.ripples")).painted(ANY),
        Effect::moving(0x0f, || t!("device.light.fireworks")).painted(ANY),
        Effect::moving(0x10, || t!("device.light.lines"))
            .directed(HORIZONTAL)
            .painted(ANY),
        Effect::moving(0x11, || t!("device.light.sine")).painted(ANY),
        Effect::moving(0x12, || t!("device.light.waves"))
            .directed(HORIZONTAL)
            .painted(ANY),
        Effect::moving(0x13, || t!("device.light.sweep")).painted(ANY),
    ],
    brightness: 1..=16,
    speed: 1..=16,
};

/// Ustawienia jednego efektu. Pakiet mieści cztery takie wpisy.
const RECORD: usize = 16;
type Record = [u8; RECORD];

fn record(effect: u8, colour: Rgb, own_colours: bool, levels: [u8; 2], direction: u8) -> Record {
    let Rgb(red, green, blue) = colour;
    let [brightness, speed] = levels;
    let mut record = [0; RECORD];
    record[..4].copy_from_slice(&[effect, red, green, blue]);
    record[8..12].copy_from_slice(&[own_colours.into(), brightness, speed, direction]);
    record[14..].copy_from_slice(&ENDING);
    record
}

/// Fabryczne wpisy wszystkich efektów. Program producenta wysyła je przed
/// każdym zapisem, a po nich kolory pojedynczych klawiszy.
fn factory_records() -> Vec<Record> {
    const BRIGHTEST: u8 = 16;
    const USUAL_SPEED: u8 = 12;
    const LAST_EFFECT: u8 = 0x13;
    let mut records: Vec<_> = (STATIC..=LAST_EFFECT)
        .map(|effect| {
            let (colour, own_colours) = match effect {
                STATIC => (Rgb(255, 0, 0), false),
                0x07 => (Rgb(0x5a, 255, 255), false),
                0x06 | 0x08 => (Rgb(0, 0, 255), false),
                _ => (Rgb(0, 0, 255), true),
            };
            let direction = if matches!(effect, 0x09 | 0x0a) { 3 } else { 0 };
            let levels = [BRIGHTEST, USUAL_SPEED];
            record(effect, colour, own_colours, levels, direction)
        })
        .collect();
    records.push(record(PER_KEY, Rgb::default(), false, [BRIGHTEST, 0], 0));
    records
}

fn lighting_packets(look: &Look) -> Result<Vec<Packet>, Error> {
    /// Tyle pakietów klawiatura oczekuje po zapowiedzi.
    const DATA_PACKETS: usize = 18;
    const FACTORY_PACKETS: usize = 8;
    const KEY_PACKETS: usize = 9;
    let effect = EFFECTS.find(look.effect).ok_or(Error::UnexpectedReply)?;

    let mut data = vec![[0; DATA_SIZE]; FACTORY_PACKETS];
    for (packet, records) in data.iter_mut().zip(factory_records().chunks(4)) {
        let bytes = records.concat();
        packet[..bytes.len()].copy_from_slice(&bytes);
    }
    let mut dark_keys = [0; DATA_SIZE];
    for key in dark_keys.chunks_mut(4) {
        key[0] = PER_KEY;
    }
    data.extend([dark_keys; KEY_PACKETS]);

    let own_colours = matches!(effect.paint, Paint::ChosenOrOwn) && look.own_colours;
    let levels = [look.brightness as u8, look.speed as u8];
    let chosen = record(
        look.effect,
        look.colours[0],
        own_colours,
        levels,
        look.direction,
    );
    let mut packet = [0; DATA_SIZE];
    packet[..RECORD].copy_from_slice(&chosen);
    data.push(packet);
    debug_assert_eq!(data.len(), DATA_PACKETS);

    let mut packets = vec![
        Command::Boundary.packet(0),
        Command::LightingStart.packet(0),
        Command::LightingData.packet(DATA_PACKETS as u8),
    ];
    packets.extend(data);
    packets.push(Command::Boundary.packet(0));
    packets.push(Command::LightingEnd.packet(0));
    Ok(packets)
}

const GAME_MODE: [Setting; 4] = [
    Setting::GameMode,
    Setting::LockAltTab,
    Setting::LockAltF4,
    Setting::LockWindowsKey,
];

fn game_mode_packets(settings: &Settings) -> Vec<Packet> {
    let mut data = [0; DATA_SIZE];
    data[0] = 0x0a;
    for (byte, setting) in data[1..].iter_mut().zip(GAME_MODE) {
        *byte = u8::from(settings.is_on(setting) == Some(true));
    }
    data[DATA_SIZE - 2..].copy_from_slice(&ENDING);
    vec![
        Command::GameModeStart.packet(0),
        Command::Boundary.packet(0),
        Command::Boundary.packet(0),
        Command::GameModeData.packet(1),
        data,
        Command::Boundary.packet(0),
    ]
}

/// Polecenia, których potwierdzenie sprawdza też program, z którego pochodzi
/// opis. Jak wygląda odpowiedź na pozostałe i na dane, nie wiadomo.
const CONFIRMED: [Command; 2] = [Command::Boundary, Command::GameModeStart];

/// Dane nigdy nie są równe całemu poleceniu, nawet gdy zaczynają się tak samo.
fn needs_confirmation(packet: &Packet) -> bool {
    CONFIRMED.iter().any(|command| command.packet(0) == *packet)
}

/// Bez potwierdzenia pierwszego polecenia niczego nie zmieniamy. Rozpoczęty
/// zapis kończymy zawsze, bo klawiatura czeka na zapowiedzianą liczbę pakietów.
/// Dopiero wtedy zgłaszamy odmowę, która przyszła w środku albo na końcu.
fn send(port: &mut dyn Port, packets: &[Packet]) -> Result<(), Error> {
    let mut refused = false;
    for (index, packet) in packets.iter().enumerate() {
        port.send_feature(&[&[REPORT], packet.as_slice()].concat())?;
        port.pause(REPLY_DELAY);
        let reply = port.feature(REPORT, DATA_SIZE + 1);
        if index == 0 {
            if !is_accepted(&reply?, packet) {
                return Err(Error::UnexpectedReply);
            }
        } else if needs_confirmation(packet) {
            refused |= !reply.is_ok_and(|reply| is_accepted(&reply, packet));
        }
    }
    if refused {
        return Err(Error::NotConfirmed);
    }
    Ok(())
}

fn is_accepted(reply: &[u8], packet: &Packet) -> bool {
    reply.get(1..3) == Some(&packet[..2]) && reply.get(4) == Some(&1)
}

pub struct Thor404;

impl Family for Thor404 {
    const PLACE: Place = Place {
        interface: Some(0),
        usages: &[(0x0001, Some(0x0006))],
    };

    fn read(&self, _port: &mut dyn Port) -> Result<Settings, Error> {
        let mut settings = Settings::new(Storage::Device, Origin::Assumed);
        settings.notice = Some(t!("genesis.notice.thor_404"));
        for setting in GAME_MODE {
            settings = settings.with(setting, Input::Toggle(false));
        }
        Ok(EFFECTS.describe(settings, &EFFECTS.usual(STATIC)))
    }

    fn write(&self, port: &mut dyn Port, before: &Settings, after: &Settings) -> Result<(), Error> {
        let changes = after.changed_from(before);
        if is_changed(&changes) {
            send(port, &lighting_packets(&EFFECTS.look(after))?)?;
        }
        if changes
            .iter()
            .any(|setting| setting.topic() == Topic::GameMode)
        {
            send(port, &game_mode_packets(after))?;
        }
        Ok(())
    }

    fn reshape(&self, changed: Setting, draft: Settings) -> Settings {
        EFFECTS.reshape(changed, draft)
    }
}

#[cfg(test)]
mod tests {
    use super::{super::save, *};
    use ngine_core::device::Value;

    #[derive(Default)]
    struct FakeKeyboard {
        sent: Vec<Packet>,
        silent: bool,
        /// Numer pakietu, którego klawiatura nie przyjmuje.
        refuses: Option<usize>,
    }

    impl Port for FakeKeyboard {
        fn send_feature(&mut self, report: &[u8]) -> Result<(), Error> {
            assert_eq!(report[0], REPORT);
            self.sent.push(report[1..].try_into().unwrap());
            Ok(())
        }

        fn feature(&mut self, _: u8, length: usize) -> Result<Vec<u8>, Error> {
            let mut reply = vec![0; length];
            if !self.silent {
                reply[1..3].copy_from_slice(&self.sent.last().unwrap()[..2]);
                reply[4] = u8::from(self.refuses != Some(self.sent.len() - 1));
            }
            Ok(reply)
        }

        fn send_output(&mut self, _: &[u8]) -> Result<(), Error> {
            unreachable!()
        }

        fn input(&mut self, _: u8, _: Duration) -> Result<Option<Vec<u8>>, Error> {
            unreachable!()
        }

        fn pause(&mut self, _: Duration) {}
    }

    #[test]
    fn lighting_follows_the_captured_sequence() {
        let mut keyboard = FakeKeyboard::default();
        let changes = [
            (Setting::Effect, Value::Number(0x0a)),
            (Setting::Speed, Value::Number(3)),
            (Setting::Direction, Value::Number(2)),
            (Setting::Colour(1), Value::Colour(Rgb(0x5a, 0xff, 0xff))),
        ];
        save(&Thor404, &mut keyboard, &changes).unwrap();
        let sent = &keyboard.sent;
        assert_eq!(sent.len(), 23);
        let starts: Vec<_> = [0, 1, 2, 21, 22].map(|at| sent[at][1]).into();
        assert_eq!(starts, [0x02, 0x19, 0x13, 0x02, 0xf0]);
        assert_eq!(sent[2][8], 18);
        // Wpis z przechwyconej rozmowy.
        let expected = [
            0x0a, 0x5a, 0xff, 0xff, 0, 0, 0, 0, 0, 0x10, 3, 2, 0, 0, 0xaa, 0x55,
        ];
        assert_eq!(sent[20][..16], expected);
        assert_eq!(sent[20][16..], [0; 48]);
    }

    #[test]
    fn factory_records_match_the_captured_packets() {
        let packets = lighting_packets(&EFFECTS.usual(STATIC)).unwrap();
        let spectrum = [
            9, 0, 0, 0xff, 0, 0, 0, 0, 1, 0x10, 0x0c, 3, 0, 0, 0xaa, 0x55,
        ];
        let per_key = [0x80, 0, 0, 0, 0, 0, 0, 0, 0, 0x10, 0, 0, 0, 0, 0xaa, 0x55];
        assert_eq!(packets[3][..4], [1, 0xff, 0, 0]);
        assert_eq!(packets[4][32..36], [7, 0x5a, 0xff, 0xff]);
        assert_eq!(packets[5][..16], spectrum);
        assert_eq!(packets[7][48..], per_key);
        assert!(packets[8..11].iter().all(|packet| *packet == [0; 64]));
        assert!(
            packets[11..20]
                .iter()
                .all(|packet| { packet.chunks(4).all(|key| key == [0x80, 0, 0, 0]) })
        );
    }

    #[test]
    fn game_mode_is_saved_without_touching_the_lighting() {
        let mut keyboard = FakeKeyboard::default();
        let changes = [
            (Setting::GameMode, Value::Toggle(true)),
            (Setting::LockWindowsKey, Value::Toggle(true)),
        ];
        save(&Thor404, &mut keyboard, &changes).unwrap();
        let commands: Vec<_> = keyboard.sent.iter().map(|packet| packet[1]).collect();
        assert_eq!(commands, [0xab, 0x02, 0x02, 0x17, 1, 0x02]);
        assert_eq!(keyboard.sent[4][..5], [0x0a, 1, 0, 0, 1]);
        assert_eq!(keyboard.sent[4][62..], ENDING);
    }

    #[test]
    fn a_keyboard_that_does_not_confirm_receives_no_data() {
        let mut keyboard = FakeKeyboard {
            silent: true,
            ..Default::default()
        };
        let change = (Setting::Brightness, Value::Number(2));
        let result = save(&Thor404, &mut keyboard, &[change]);
        assert_eq!(result.unwrap_err(), Error::UnexpectedReply);
        assert_eq!(keyboard.sent.len(), 1);
    }

    #[test]
    fn a_refusal_after_the_first_packet_is_reported_once_everything_is_sent() {
        let lighting = [(Setting::Brightness, Value::Number(2))];
        let game_mode = [(Setting::GameMode, Value::Toggle(true))];
        for (changes, refused, count) in [(lighting, 21, 23), (game_mode, 1, 6), (game_mode, 5, 6)]
        {
            let mut keyboard = FakeKeyboard {
                refuses: Some(refused),
                ..Default::default()
            };
            let result = save(&Thor404, &mut keyboard, &changes);
            assert_eq!(result.unwrap_err(), Error::NotConfirmed);
            assert_eq!(keyboard.sent.len(), count);
        }
    }

    /// Efekt 4 z czerwienią równą 2 zaczyna się jak polecenie zamykające zapis.
    #[test]
    fn data_that_looks_like_a_command_is_not_expected_to_be_confirmed() {
        let mut keyboard = FakeKeyboard {
            refuses: Some(20),
            ..Default::default()
        };
        let changes = [
            (Setting::Effect, Value::Number(0x04)),
            (Setting::Colour(1), Value::Colour(Rgb(2, 0, 0))),
        ];
        save(&Thor404, &mut keyboard, &changes).unwrap();
        assert_eq!(keyboard.sent[20][..2], [COMMAND, Command::Boundary as u8]);
    }

    #[test]
    fn nothing_is_sent_without_a_change() {
        let mut keyboard = FakeKeyboard::default();
        save(&Thor404, &mut keyboard, &[]).unwrap();
        assert!(keyboard.sent.is_empty());
    }

    #[test]
    fn key_tables_and_macros_do_not_exist() {
        use Command::*;
        let sent = [
            Boundary,
            LightingStart,
            LightingData,
            LightingEnd,
            GameModeStart,
            GameModeData,
        ];
        for command in sent {
            // Nowy wariant wymusi świadome uzupełnienie tej listy.
            match command {
                Boundary | LightingStart | LightingData | LightingEnd | GameModeStart
                | GameModeData => {}
            }
            assert!(![0x11, 0x15].contains(&(command as u8)));
        }
    }
}
