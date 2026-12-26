//! Podświetlenie w protokole VIA: każda wartość to osobne polecenie. Od wersji
//! 11 każda część podświetlenia ma swój kanał, a wcześniej były to same numery.

use super::port::{GET_LIGHTING, Port, SAVE_LIGHTING, SET_LIGHTING, request};
use super::{Light, vial_rgb};
use crate::device::Error;
use crate::t;

const BREATHING: u16 = 6;

/// Numery efektów, których nazwa zależy od opcji kompilacji firmware'u.
const NUMBERED: [&str; 44] = [
    "#0", "#1", "#2", "#3", "#4", "#5", "#6", "#7", "#8", "#9", "#10", "#11", "#12", "#13", "#14",
    "#15", "#16", "#17", "#18", "#19", "#20", "#21", "#22", "#23", "#24", "#25", "#26", "#27",
    "#28", "#29", "#30", "#31", "#32", "#33", "#34", "#35", "#36", "#37", "#38", "#39", "#40",
    "#41", "#42", "#43",
];

/// Czym steruje firmware.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Part {
    /// Osobna dioda RGB pod każdym klawiszem.
    Matrix,
    /// Jeden efekt RGB dla całej klawiatury.
    Underglow,
    /// Diody jednego koloru z efektami.
    WhiteMatrix,
    /// Diody jednego koloru, które najwyżej pulsują.
    Backlight,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Wire {
    pub part: Part,
    has_channels: bool,
}

/// Numery w obrębie kanału.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Field {
    Brightness = 1,
    Effect,
    Speed,
    Colour,
}

impl Wire {
    pub(super) const MATRIX: Self = Self {
        part: Part::Matrix,
        has_channels: true,
    };

    /// Szuka podświetlenia bez zmieniania czegokolwiek.
    pub(super) fn find(port: &mut dyn Port, version: u16) -> Result<Option<Self>, Error> {
        const FIRST_WITH_CHANNELS: u16 = 11;
        let has_channels = version >= FIRST_WITH_CHANNELS;
        let parts: &[Part] = match has_channels {
            true => &[
                Part::Matrix,
                Part::Underglow,
                Part::WhiteMatrix,
                Part::Backlight,
            ],
            false => &[Part::Underglow, Part::Backlight],
        };
        for &part in parts {
            let wire = Self { part, has_channels };
            if wire.answers(port)? {
                return Ok(Some(wire));
            }
        }
        Ok(None)
    }

    /// Firmware bez danej części odsyła pytanie bez zmian albo odmawia. Dwa
    /// różne wypełnienia odróżniają takie echo od prawdziwej jasności.
    fn answers(self, port: &mut dyn Port) -> Result<bool, Error> {
        let mut values = [0; 2];
        for (value, filling) in values.iter_mut().zip([0x5a, 0xa5]) {
            let packet = self.packet(GET_LIGHTING, Field::Brightness, [filling; 2]);
            *value = match port.exchange(request(&packet)) {
                Ok(reply) => reply[packet.len() - 2],
                Err(Error::UnexpectedReply) => return Ok(false),
                Err(error) => return Err(error),
            };
        }
        Ok(values[0] == values[1])
    }

    fn channel(self) -> u8 {
        match self.part {
            Part::Backlight => 1,
            Part::Underglow => 2,
            Part::Matrix => 3,
            Part::WhiteMatrix => 5,
        }
    }

    fn packet(self, command: u8, field: Field, value: [u8; 2]) -> Vec<u8> {
        let number = field as u8;
        let [first, second] = value;
        if self.has_channels {
            return vec![command, self.channel(), number, first, second];
        }
        let base = match self.part {
            Part::Backlight => 0x08,
            _ => 0x7f,
        };
        vec![command, base + number, first, second]
    }

    fn get(self, port: &mut dyn Port, field: Field) -> Result<[u8; 2], Error> {
        let packet = self.packet(GET_LIGHTING, field, [0; 2]);
        let reply = port.exchange(request(&packet))?;
        Ok([reply[packet.len() - 2], reply[packet.len() - 1]])
    }

    pub(super) fn set(
        self,
        port: &mut dyn Port,
        field: Field,
        value: [u8; 2],
    ) -> Result<(), Error> {
        let packet = self.packet(SET_LIGHTING, field, value);
        port.exchange(request(&packet)).map(drop)
    }

    pub(super) fn save(self, port: &mut dyn Port) -> Result<(), Error> {
        let packet = match self.has_channels {
            true => request(&[SAVE_LIGHTING, self.channel()]),
            false => request(&[SAVE_LIGHTING]),
        };
        port.exchange(packet).map(drop)
    }

    pub fn has_colour(self) -> bool {
        matches!(self.part, Part::Matrix | Part::Underglow)
    }

    /// Podświetlenie obudowy przyjmuje tempo, ale większość jego efektów ma je
    /// wpisane w numer efektu.
    pub(super) fn has_speed(self) -> bool {
        matches!(self.part, Part::Matrix | Part::WhiteMatrix)
    }

    /// Numery według menu VIA. Firmware przyjmuje tylko efekty, z którymi go
    /// zbudowano, dlatego przed zapisem sprawdzamy, co z tego wyszło.
    pub(super) fn effects(self) -> Vec<u16> {
        let count = match self.part {
            Part::Backlight => return vec![vial_rgb::SOLID, BREATHING],
            Part::Matrix => 44,
            Part::Underglow => 43,
            Part::WhiteMatrix => 24,
        };
        // Starsze VIA nie mówi, że podświetlenie jest zgaszone, więc gasi je
        // jasność 0%.
        let first = u8::from(!self.has_channels);
        (first..count)
            .map(|effect| self.shown_effect(effect))
            .collect()
    }

    pub(super) fn effect_name(self, effect: u16) -> Option<&'static str> {
        match effect {
            0 => Some(t!("device.light.off")),
            vial_rgb::SOLID => Some(t!("device.light.static")),
            BREATHING if self.part == Part::Backlight => Some(t!("device.light.breathing")),
            _ => NUMBERED.get(usize::from(self.sent_effect(effect))).copied(),
        }
    }

    /// Vial wstawia tryb sterowania na żywo między wyłączony a stały kolor.
    fn shown_effect(self, effect: u8) -> u16 {
        match (self.part, effect) {
            (Part::Backlight, 0) => vial_rgb::SOLID,
            (Part::Backlight, 1) => BREATHING,
            _ => u16::from(effect) + u16::from(effect > 0),
        }
    }

    pub(super) fn sent_effect(self, effect: u16) -> u8 {
        match self.part {
            Part::Backlight => u8::from(effect == BREATHING),
            _ => effect.saturating_sub(1) as u8,
        }
    }

    pub(super) fn light(self, port: &mut dyn Port) -> Result<Light, Error> {
        let [effect, _] = self.get(port, Field::Effect)?;
        let [speed, _] = match self.has_speed() {
            true => self.get(port, Field::Speed)?,
            false => [0; 2],
        };
        let [hue, saturation] = match self.has_colour() {
            true => self.get(port, Field::Colour)?,
            false => [0; 2],
        };
        let [value, _] = self.get(port, Field::Brightness)?;
        Ok(Light {
            effect: self.shown_effect(effect),
            speed,
            hue,
            saturation,
            value,
        })
    }

    pub(super) fn set_light(self, port: &mut dyn Port, light: Light) -> Result<(), Error> {
        let effect = [self.sent_effect(light.effect), 0];
        // Zgaszone podświetlenie nie przyjmuje koloru, więc gasimy na końcu.
        if light.effect != 0 {
            self.set(port, Field::Effect, effect)?;
        }
        if self.has_speed() {
            self.set(port, Field::Speed, [light.speed, 0])?;
        }
        if self.has_colour() {
            self.set(port, Field::Colour, [light.hue, light.saturation])?;
        }
        self.set(port, Field::Brightness, [light.value, 0])?;
        if light.effect == 0 {
            self.set(port, Field::Effect, effect)?;
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::config::Rgb;
    use crate::device::{Setting, Settings, Value};
    use crate::protocols::qmk::port::Report;
    use crate::protocols::qmk::{Firmware, read, write};

    /// Podświetlenie obudowy według QMK: dziesięć efektów i zgaszone nie
    /// przyjmuje koloru.
    struct Underglow {
        has_channels: bool,
        values: [[u8; 2]; 5],
        stored: Option<[[u8; 2]; 5]>,
    }

    fn underglow(has_channels: bool) -> Underglow {
        Underglow {
            has_channels,
            values: [[0; 2], [200, 0], [1, 0], [2, 0], [10, 250]],
            stored: None,
        }
    }

    impl Port for Underglow {
        fn exchange(&mut self, request: Report) -> Result<Report, Error> {
            let mut reply = request;
            let at = match (self.has_channels, request[1], request[2]) {
                _ if request[0] == SAVE_LIGHTING => {
                    self.stored = Some(self.values);
                    return Ok(reply);
                }
                (true, 2, field) => Some((usize::from(field), 3)),
                (true, ..) => return Err(Error::UnexpectedReply),
                (false, id @ 0x80..=0x83, _) => Some((usize::from(id - 0x7f), 2)),
                (false, ..) => None,
            };
            let Some((field, at)) = at else {
                return Ok(reply);
            };
            let sent = [request[at], request[at + 1]];
            if request[0] == GET_LIGHTING {
                reply[at..at + 2].copy_from_slice(&self.values[field]);
            } else if field == Field::Effect as usize {
                self.values[field] = [sent[0].min(10), 0];
            } else if self.values[Field::Effect as usize][0] != 0 {
                self.values[field] = sent;
            }
            Ok(reply)
        }
    }

    fn found(port: &mut Underglow) -> Firmware {
        let version = if port.has_channels { 12 } else { 9 };
        Firmware::Other(Wire::find(port, version).unwrap().unwrap())
    }

    fn change(settings: &Settings, setting: Setting, value: Value) -> Settings {
        let mut after = settings.clone();
        assert!(after.set(setting, value));
        after
    }

    #[test]
    fn both_versions_find_the_underglow_and_save_its_colour() {
        for has_channels in [true, false] {
            let mut port = underglow(has_channels);
            let firmware = found(&mut port);
            let before = read(firmware, &mut port, None).unwrap();
            assert_eq!(before.number(Setting::Effect), Some(2));
            assert_eq!(before.number(Setting::Speed), None);
            let blue = Value::Colour(Rgb(0, 0, 255));
            let after = change(&before, Setting::Colour(1), blue);
            write(firmware, &mut port, None, &before, &after).unwrap();
            assert_eq!(port.stored.unwrap()[4], [171, 255]);
        }
    }

    #[test]
    fn an_effect_missing_from_the_firmware_is_not_saved() {
        let mut port = underglow(true);
        let firmware = found(&mut port);
        let before = read(firmware, &mut port, None).unwrap();
        let after = change(&before, Setting::Effect, Value::Number(31));
        let written = write(firmware, &mut port, None, &before, &after);
        assert_eq!(written, Err(Error::NotConfirmed));
        assert_eq!((port.values[2], port.stored), ([1, 0], None));
    }

    #[test]
    fn lights_can_be_turned_off_only_when_the_firmware_reports_it() {
        let mut port = underglow(true);
        let firmware = found(&mut port);
        let before = read(firmware, &mut port, None).unwrap();
        let after = change(&before, Setting::Effect, Value::Number(0));
        write(firmware, &mut port, None, &before, &after).unwrap();
        assert_eq!(port.stored.unwrap()[2], [0, 0]);
        let mut old = underglow(false);
        let firmware = found(&mut old);
        let mut settings = read(firmware, &mut old, None).unwrap();
        assert!(!settings.set(Setting::Effect, Value::Number(0)));
    }

    #[test]
    fn a_keyboard_that_repeats_questions_has_no_lights() {
        struct Echo;
        impl Port for Echo {
            fn exchange(&mut self, request: Report) -> Result<Report, Error> {
                Ok(request)
            }
        }
        for version in [9, 12] {
            assert_eq!(Wire::find(&mut Echo, version), Ok(None));
        }
    }
}
