//! KD98A Sunset (05AC:024F i 0250): podświetlenie z trwałym zapisem. Kolory
//! na żywo, które niczego nie zapisują, są w `live`.

mod keys;
pub mod live;

use std::{borrow::Cow, sync::Arc, time::Duration};

use ngine_core::{
    config::Rgb,
    device::{Choice, Error, Input, Origin, Setting, Settings, Storage, Unit},
    t,
};

use super::{Family, port::Port};

/// Raport bez numeru, więc zaczyna się dodatkowym zerem.
const REPORT_SIZE: usize = 65;
const COMMAND: u8 = 0x04;
const DELAY: Duration = Duration::from_millis(35);
const ATTEMPTS: usize = 10;

const BEGIN: u8 = 0x18;
const READ_LIGHTING: u8 = 0x12;
const WRITE_LIGHTING: u8 = 0x13;
const END: u8 = 0x02;
const APPLY: u8 = 0xf0;
/// Efekt, który świeci zapisanymi kolorami klawiszy.
const PER_KEY: u8 = 0x80;

/// Położenie pól na stronie podświetlenia.
mod field {
    pub const EFFECT: usize = 0;
    pub const COLOUR: usize = 1;
    pub const RANDOM_COLOUR: usize = 8;
    pub const BRIGHTNESS: usize = 9;
    pub const SPEED: usize = 10;
    pub const DIRECTION: usize = 11;
    pub const MARKERS: [(usize, u8); 2] = [(14, 0xaa), (15, 0x55)];
}

/// Ta sama elektronika ma w obu klawiaturach inną numerację miejsc.
pub struct Kd98 {
    /// Miejsca w pamięci i kody HID.
    places: Cow<'static, [(usize, u8)]>,
    /// Czy numeracja dotyczy też mapy klawiszy, a nie tylko diod.
    has_keys: bool,
}

impl Kd98 {
    /// Klawiatura o nazwie USB `SUNS_ANSI_EN`.
    pub const SUNSET: Self = Self {
        places: Cow::Borrowed(&keys::SUNSET),
        has_keys: true,
    };

    /// Klawiatura o nazwie USB `KD98`. Znamy tylko jej diody.
    pub fn by_led() -> Self {
        let leds = live::LEDS.into_iter();
        Self {
            places: leds.map(|(code, led)| (led.into(), code)).collect(),
            has_keys: false,
        }
    }
}

type Page = [u8; REPORT_SIZE - 1];

fn send(port: &mut dyn Port, page: &Page, delay: Duration) -> Result<(), Error> {
    port.send_feature(&[&[0], &page[..]].concat())?;
    port.pause(delay);
    Ok(())
}

fn receive(port: &mut dyn Port) -> Result<Page, Error> {
    let report = port.feature(0, REPORT_SIZE)?;
    let page = report.get(1..REPORT_SIZE).ok_or(Error::UnexpectedReply)?;
    Ok(page.try_into().unwrap())
}

/// Zapowiada liczbę stron danych i czeka, aż klawiatura przyjmie polecenie.
fn command(port: &mut dyn Port, code: u8, pages: u8, delay: Duration) -> Result<(), Error> {
    const WAIT: u8 = 0;
    const ACCEPTED: u8 = 1;
    let mut request = [0; REPORT_SIZE - 1];
    request[..2].copy_from_slice(&[COMMAND, code]);
    request[8] = pages;
    send(port, &request, delay)?;
    for _ in 0..ATTEMPTS {
        let reply = receive(port)?;
        port.pause(delay);
        if reply[..2] != [COMMAND, code] {
            return Err(Error::UnexpectedReply);
        }
        match reply[3] {
            ACCEPTED => return Ok(()),
            WAIT => {}
            _ => break,
        }
    }
    Err(Error::UnexpectedReply)
}

fn read_page(port: &mut dyn Port) -> Result<Page, Error> {
    command(port, READ_LIGHTING, 1, DELAY)?;
    receive(port)
}

impl Family for Kd98 {
    fn read(&self, port: &mut dyn Port) -> Result<Settings, Error> {
        let page = read_page(port)?;
        let level = |offset: usize| Input::range(page[offset].into(), 0..=5, 1, Unit::Level);
        let colour = &page[field::COLOUR..field::COLOUR + 3];
        let mut settings = Settings::new(Storage::Device, Origin::Device)
            .with(
                Setting::Effect,
                Input::choice(page[field::EFFECT].into(), &effects()),
            )
            .with(Setting::Brightness, level(field::BRIGHTNESS))
            .with(Setting::Speed, level(field::SPEED))
            .with(
                Setting::Direction,
                Input::choice(page[field::DIRECTION].into(), &directions()),
            )
            .with(
                Setting::RandomColour,
                Input::Toggle(page[field::RANDOM_COLOUR] != 0),
            )
            .with(
                Setting::Colour(1),
                Input::Colour(Rgb(colour[0], colour[1], colour[2])),
            );
        if page[field::EFFECT] == PER_KEY {
            settings = keys::describe_colours(port, &self.places, settings);
        }
        if self.has_keys {
            settings = keys::describe_keys(port, &self.places, settings);
        }
        Ok(settings)
    }

    fn write(&self, port: &mut dyn Port, before: &Settings, after: &Settings) -> Result<(), Error> {
        let old = read_page(port)?;
        let mut page = old;
        for setting in after.changed_from(before) {
            let number = after.number(setting).unwrap_or_default() as u8;
            match setting {
                Setting::Effect => page[field::EFFECT] = number,
                Setting::Brightness => page[field::BRIGHTNESS] = number,
                Setting::Speed => page[field::SPEED] = number,
                Setting::Direction => page[field::DIRECTION] = number,
                Setting::RandomColour => {
                    page[field::RANDOM_COLOUR] = u8::from(after.is_on(setting) == Some(true));
                }
                Setting::Colour(1) => {
                    let Rgb(red, green, blue) = after.colour(setting).unwrap_or_default();
                    page[field::COLOUR..field::COLOUR + 3].copy_from_slice(&[red, green, blue]);
                }
                _ => {}
            }
        }
        if page != old {
            for (offset, marker) in field::MARKERS {
                page[offset] = marker;
            }
            command(port, BEGIN, 0, DELAY)?;
            command(port, WRITE_LIGHTING, 1, DELAY)?;
            send(port, &page, DELAY)?;
            command(port, END, 0, DELAY)?;
            command(port, APPLY, 0, DELAY)?;
        }
        keys::save_colours(port, &self.places, before, after)?;
        keys::save_keys(port, &self.places, before, after)
    }
}

fn effects() -> Arc<[Choice]> {
    Choice::list(&[
        (1, t!("device.light.static")),
        (2, t!("device.light.press_on")),
        (3, t!("device.light.press_off")),
        (4, t!("device.light.stars")),
        (5, t!("device.light.rain")),
        (6, t!("device.light.random")),
        (7, t!("device.light.breathing")),
        (8, t!("device.light.spectrum")),
        (9, t!("device.light.ring")),
        (10, t!("device.light.vertical")),
        (11, t!("device.light.horizontal")),
        (12, t!("device.light.edges")),
        (13, t!("device.light.lines")),
        (14, t!("device.light.slanted")),
        (15, t!("device.light.ripples")),
        (16, t!("device.light.sequence")),
        (17, t!("device.light.sine")),
        (18, t!("device.light.slanted_lines")),
        (19, t!("device.light.sweep")),
        (PER_KEY.into(), t!("device.light.per_key")),
    ])
}

fn directions() -> Arc<[Choice]> {
    Choice::list(&[
        (0, t!("device.direction.left")),
        (1, t!("device.direction.right")),
        (2, t!("device.direction.up")),
        (3, t!("device.direction.down")),
    ])
}

#[cfg(test)]
mod tests {
    use super::*;
    use ngine_core::device::Value;

    /// Najpierw każe chwilę poczekać, a potem przyjmuje polecenie.
    struct FakeKeyboard {
        page: Page,
        sent: Vec<Vec<u8>>,
        replies: Vec<Page>,
        expects_page: bool,
        refuses: bool,
    }

    impl FakeKeyboard {
        fn new() -> Self {
            let mut page = [0; REPORT_SIZE - 1];
            page[..4].copy_from_slice(&[1, 10, 20, 30]);
            page[20] = 7;
            Self {
                page,
                sent: Vec::new(),
                replies: Vec::new(),
                expects_page: false,
                refuses: false,
            }
        }
    }

    impl Port for FakeKeyboard {
        fn send_feature(&mut self, report: &[u8]) -> Result<(), Error> {
            assert_eq!(report.len(), REPORT_SIZE);
            let page: Page = report[1..].try_into().unwrap();
            if std::mem::take(&mut self.expects_page) {
                self.page = page;
                return Ok(());
            }
            self.sent.push(page[..2].to_vec());
            let mut waiting = page;
            waiting[3] = 0;
            let mut accepted = page;
            accepted[3] = if self.refuses { 9 } else { 1 };
            // Kolejka czytana od końca.
            self.replies = vec![self.page, accepted, waiting];
            self.expects_page = page[1] == WRITE_LIGHTING;
            Ok(())
        }

        fn feature(&mut self, _: u8, _: usize) -> Result<Vec<u8>, Error> {
            Ok([&[0], &self.replies.pop().unwrap()[..]].concat())
        }

        fn send_output(&mut self, _: &[u8]) -> Result<(), Error> {
            unreachable!()
        }

        fn input(&mut self, _: Duration) -> Result<Option<Vec<u8>>, Error> {
            unreachable!()
        }

        fn pause(&mut self, _: Duration) {}
    }

    #[test]
    fn saving_follows_the_documented_order_and_keeps_other_bytes() {
        let mut port = FakeKeyboard::new();
        let before = Kd98::by_led().read(&mut port).unwrap();
        let mut after = before.clone();
        assert!(after.set(Setting::Effect, Value::Number(15)));
        assert!(after.set(Setting::Speed, Value::Number(5)));
        port.sent.clear();
        Kd98::by_led().write(&mut port, &before, &after).unwrap();
        let codes: Vec<_> = port.sent.iter().map(|command| command[1]).collect();
        assert_eq!(codes, [READ_LIGHTING, BEGIN, WRITE_LIGHTING, END, APPLY]);
        assert_eq!((port.page[0], port.page[20]), (15, 7));
        assert_eq!(port.page[14..16], [0xaa, 0x55]);
        let saved = Kd98::by_led().read(&mut port).unwrap();
        saved.confirm(&before, &after).unwrap();
    }

    #[test]
    fn a_refused_command_stops_the_save() {
        let mut port = FakeKeyboard::new();
        port.refuses = true;
        assert_eq!(
            Kd98::by_led().read(&mut port).unwrap_err(),
            Error::UnexpectedReply
        );
    }
}
