//! Podświetlenie klawiatur Thor 300 RGB (258A:0090) i Thor 303 TKL (331A:500E).
//! Obie mają te same efekty, ale Thor 303 przyjmuje je tylko razem z tabelą
//! klawiszy. Klawiatury nie pozwalają odczytać ustawień.

use std::time::Duration;

use ngine_core::{
    config::Rgb,
    device::{Error, Origin, Setting, Settings, Storage},
    protocols::{
        effects::{Effect, Effects, Look, Names, Paint, is_changed},
        reports::{Place, Port},
    },
    t,
};

use super::Family;

const REPORT_SIZE: usize = 8;
const COMMAND: u8 = 0x0a;
const KEY_TABLE: u8 = 0x0b;
const STATIC: u8 = 16;
/// Numer koloru, który oznacza barwy efektu.
const OWN_COLOURS: u8 = 7;

const PLACE: Place = Place {
    interface: Some(1),
    usages: &[(0xff00, Some(0x01))],
};

const COLOURS: Names = &[
    (0, || t!("genesis.colour.red")),
    (1, || t!("genesis.colour.green")),
    (2, || t!("genesis.colour.blue")),
    (3, || t!("genesis.colour.yellow")),
    (4, || t!("genesis.colour.violet")),
    (5, || t!("genesis.colour.cyan")),
    (6, || t!("genesis.colour.white")),
];
const LISTED: Paint = Paint::ListedOrOwn(COLOURS);

/// Program producenta pozwala wybrać kolor tylko w części efektów.
const fn effects(static_paint: Paint) -> [Effect; 19] {
    [
        Effect::still(STATIC, || t!("device.light.static")).painted(static_paint),
        Effect::moving(0, || t!("device.light.prism")),
        Effect::moving(1, || t!("device.light.breathing")).painted(LISTED),
        Effect::moving(2, || t!("device.light.waves")).painted(LISTED),
        Effect::moving(5, || t!("device.light.wave_2")),
        Effect::moving(7, || t!("device.light.wave_3")).painted(LISTED),
        Effect::moving(11, || t!("device.light.wave_4")).painted(LISTED),
        Effect::moving(18, || t!("device.light.wave_5")),
        Effect::moving(3, || t!("device.light.flowers")),
        Effect::moving(4, || t!("device.light.rainbow")),
        Effect::moving(6, || t!("device.light.clockwise")),
        Effect::moving(9, || t!("device.light.counterclockwise")),
        Effect::moving(8, || t!("device.light.press_on")),
        Effect::moving(15, || t!("device.light.press_one_colour")).painted(LISTED),
        Effect::moving(10, || t!("device.light.snake")).painted(LISTED),
        Effect::moving(12, || t!("device.light.tornado")).painted(LISTED),
        Effect::moving(13, || t!("device.light.neon")).painted(LISTED),
        Effect::moving(14, || t!("device.light.stars")).painted(LISTED),
        Effect::moving(17, || t!("device.light.rain")).painted(LISTED),
    ]
}

static THOR_300: Effects = Effects {
    list: &effects(LISTED),
    brightness: 0..=4,
    speed: 0..=4,
};
static THOR_303: Effects = Effects {
    list: &effects(Paint::Chosen(1)),
    brightness: 0..=4,
    speed: 0..=4,
};

type Report = [u8; REPORT_SIZE];

fn report(bytes: &[u8]) -> Report {
    let mut report = [0; REPORT_SIZE];
    report[..bytes.len()].copy_from_slice(bytes);
    report
}

fn effect_report(look: &Look, colour: u8) -> Report {
    let level = |level: u32| level as u8;
    report(&[
        COMMAND,
        0x0a,
        look.effect,
        level(look.brightness),
        level(look.speed),
        colour,
    ])
}

/// Numer koloru dla efektów, które wybierają go z listy.
fn listed_colour(effect: &Effect, look: &Look) -> u8 {
    match effect.paint {
        Paint::ListedOrOwn(_) if !look.own_colours => look.listed_colour,
        _ => OWN_COLOURS,
    }
}

fn describe(effects: &Effects, notice: &'static str) -> Settings {
    let mut settings = Settings::new(Storage::Device, Origin::Assumed);
    settings.notice = Some(notice);
    effects.describe(settings, &effects.usual(STATIC))
}

pub struct Thor300;

impl Family for Thor300 {
    const PLACE: Place = PLACE;

    fn read(&self, _port: &mut dyn Port) -> Result<Settings, Error> {
        Ok(describe(&THOR_300, t!("genesis.notice.unproven")))
    }

    fn write(&self, port: &mut dyn Port, before: &Settings, after: &Settings) -> Result<(), Error> {
        if !is_changed(&after.changed_from(before)) {
            return Ok(());
        }
        let look = THOR_300.look(after);
        let effect = THOR_300.find(look.effect).ok_or(Error::UnexpectedReply)?;
        port.send_feature(&report(&[COMMAND, 0x03, 0x01]))?;
        port.send_feature(&effect_report(&look, listed_colour(effect, &look)))
    }

    fn reshape(&self, changed: Setting, draft: Settings) -> Settings {
        THOR_300.reshape(changed, draft)
    }
}

/// Kody HID klawiszy, po sześć na stronę, tak jak wysyła je program producenta.
#[rustfmt::skip]
const KEYS: [[u8; 6]; 23] = [
    [0x00, 0x29, 0x00, 0x3a, 0x3b, 0x3c], [0x3d, 0x3e, 0x3f, 0x40, 0x41, 0x42],
    [0x43, 0x44, 0x00, 0x45, 0x46, 0x47], [0x48, 0x00, 0x00, 0x00, 0x00, 0x00],
    [0x35, 0x1e, 0x1f, 0x20, 0x21, 0x22], [0x23, 0x24, 0x25, 0x26, 0x27, 0x2d],
    [0x2e, 0x00, 0x2a, 0x49, 0x4a, 0x4b], [0x53, 0x54, 0x55, 0x56, 0x00, 0x2b],
    [0x14, 0x1a, 0x08, 0x15, 0x17, 0x1c], [0x18, 0x0c, 0x12, 0x13, 0x2f, 0x30],
    [0x00, 0x31, 0x4c, 0x4d, 0x4e, 0x5f], [0x60, 0x61, 0x57, 0x00, 0x39, 0x04],
    [0x16, 0x07, 0x09, 0x0a, 0x0b, 0x0d], [0x0e, 0x0f, 0x33, 0x34, 0x32, 0x00],
    [0x28, 0x00, 0x00, 0x00, 0x5c, 0x5d], [0x5e, 0x85, 0x00, 0xe1, 0x64, 0x1d],
    [0x1b, 0x06, 0x19, 0x05, 0x11, 0x10], [0x36, 0x37, 0x38, 0x87, 0x00, 0xe5],
    [0x00, 0x52, 0x00, 0x59, 0x5a, 0x5b], [0x58, 0x00, 0xe0, 0xe3, 0xe2, 0x00],
    [0x00, 0x2c, 0x00, 0x00, 0xe6, 0xac], [0x65, 0x00, 0xe4, 0x00, 0x00, 0x50],
    [0x51, 0x4f, 0x62, 0x00, 0x63, 0x00],
];

/// Raporty i przerwy po nich. Sama część z efektem potrafi zgasić klawiaturę
/// do następnego pełnego zapisu, dlatego zawsze powstaje cała lista.
fn thor_303_reports(look: &Look) -> Result<Vec<(Report, Duration)>, Error> {
    /// Numer koloru, który program producenta wysyła przed dowolną barwą.
    const BEFORE_ANY_COLOUR: u8 = 2;
    let effect = THOR_303.find(look.effect).ok_or(Error::UnexpectedReply)?;
    let wait = Duration::from_millis;
    let mut reports = vec![
        (report(&[COMMAND, 0x06]), wait(1000)),
        (report(&[COMMAND, 0x04, 0x01]), wait(200)),
    ];
    for (page, keys) in (1..).zip(KEYS) {
        let bytes = [&[KEY_TABLE, page], keys.as_slice()].concat();
        reports.push((report(&bytes), wait(60)));
    }
    if look.effect == STATIC {
        let Rgb(red, green, blue) = look.colours[0];
        reports.push((effect_report(look, BEFORE_ANY_COLOUR), wait(300)));
        reports.push((
            report(&[COMMAND, 0x0b, 0x00, 0x04, red, green, blue]),
            wait(400),
        ));
    } else {
        let colour = listed_colour(effect, look);
        reports.push((effect_report(look, colour), wait(300)));
    }
    reports.push((report(&[COMMAND, 0x03, 0x01]), wait(100)));
    Ok(reports)
}

pub struct Thor303;

impl Family for Thor303 {
    const PLACE: Place = PLACE;

    fn read(&self, _port: &mut dyn Port) -> Result<Settings, Error> {
        Ok(describe(&THOR_303, t!("genesis.notice.thor_303")))
    }

    fn write(&self, port: &mut dyn Port, before: &Settings, after: &Settings) -> Result<(), Error> {
        if !is_changed(&after.changed_from(before)) {
            return Ok(());
        }
        for (report, pause) in thor_303_reports(&THOR_303.look(after))? {
            port.send_feature(&report)?;
            port.pause(pause);
        }
        Ok(())
    }

    fn reshape(&self, changed: Setting, draft: Settings) -> Settings {
        THOR_303.reshape(changed, draft)
    }
}

#[cfg(test)]
mod tests {
    use super::{super::save, *};
    use ngine_core::device::Value;

    #[derive(Default)]
    struct FakeKeyboard {
        sent: Vec<Report>,
        waited: Duration,
    }

    impl Port for FakeKeyboard {
        fn send_feature(&mut self, report: &[u8]) -> Result<(), Error> {
            assert!([COMMAND, KEY_TABLE].contains(&report[0]));
            self.sent.push(report.try_into().unwrap());
            Ok(())
        }

        fn feature(&mut self, _: u8, _: usize) -> Result<Vec<u8>, Error> {
            unreachable!()
        }

        fn send_output(&mut self, _: &[u8]) -> Result<(), Error> {
            unreachable!()
        }

        fn input(&mut self, _: u8, _: Duration) -> Result<Option<Vec<u8>>, Error> {
            unreachable!()
        }

        fn pause(&mut self, time: Duration) {
            self.waited += time;
        }
    }

    const BREATHING_VIOLET: [(Setting, Value); 4] = [
        (Setting::Effect, Value::Number(1)),
        (Setting::Brightness, Value::Number(3)),
        (Setting::Speed, Value::Number(1)),
        (Setting::Colour(1), Value::Number(4)),
    ];

    #[test]
    fn thor_300_receives_the_effect_after_its_opening_report() {
        let mut keyboard = FakeKeyboard::default();
        save(&Thor300, &mut keyboard, &BREATHING_VIOLET).unwrap();
        assert_eq!(
            keyboard.sent,
            [
                [0x0a, 0x03, 0x01, 0, 0, 0, 0, 0],
                [0x0a, 0x0a, 1, 3, 1, 4, 0, 0]
            ]
        );
    }

    #[test]
    fn thor_303_always_receives_the_complete_sequence() {
        let mut keyboard = FakeKeyboard::default();
        save(&Thor303, &mut keyboard, &BREATHING_VIOLET).unwrap();
        let sent = &keyboard.sent;
        assert_eq!(sent.len(), 27);
        assert_eq!(sent[0][..2], [0x0a, 0x06]);
        assert_eq!(sent[1][..3], [0x0a, 0x04, 0x01]);
        assert_eq!(sent[2], [0x0b, 0x01, 0, 0x29, 0, 0x3a, 0x3b, 0x3c]);
        assert_eq!(sent[24], [0x0b, 0x17, 0x51, 0x4f, 0x62, 0, 0x63, 0]);
        assert_eq!(sent[25], [0x0a, 0x0a, 1, 3, 1, 4, 0, 0]);
        assert_eq!(sent[26][..3], [0x0a, 0x03, 0x01]);
        // Tyle czasu obiecuje ostrzeżenie w panelu, z zapasem na samo USB.
        assert!(keyboard.waited < Duration::from_secs(4));
    }

    #[test]
    fn a_static_colour_needs_one_more_report() {
        let mut keyboard = FakeKeyboard::default();
        let change = (Setting::Colour(1), Value::Colour(Rgb(9, 8, 7)));
        save(&Thor303, &mut keyboard, &[change]).unwrap();
        assert_eq!(keyboard.sent.len(), 28);
        assert_eq!(keyboard.sent[25][..3], [0x0a, 0x0a, STATIC]);
        assert_eq!(keyboard.sent[25][5], 2);
        assert_eq!(keyboard.sent[26], [0x0a, 0x0b, 0, 4, 9, 8, 7, 0]);
    }

    #[test]
    fn effects_without_a_colour_choice_keep_their_own() {
        let mut keyboard = FakeKeyboard::default();
        let change = (Setting::Effect, Value::Number(4));
        save(&Thor300, &mut keyboard, &[change]).unwrap();
        assert_eq!(keyboard.sent[1][5], OWN_COLOURS);
    }

    #[test]
    fn nothing_is_sent_without_a_change() {
        let mut keyboard = FakeKeyboard::default();
        save(&Thor300, &mut keyboard, &[]).unwrap();
        save(&Thor303, &mut keyboard, &[]).unwrap();
        assert!(keyboard.sent.is_empty());
    }

    #[test]
    fn the_user_is_warned_before_keys_are_reset() {
        let settings = Thor303.read(&mut FakeKeyboard::default()).unwrap();
        assert_eq!(settings.notice, Some(t!("genesis.notice.thor_303")));
        assert_eq!(settings.origin, Origin::Assumed);
    }
}
