//! Klawisze. Klawiatura nazywa je numerem miejsca z układu IBM, a nie kodem HID.

use std::sync::Arc;

use ngine_core::{
    device::{Choice, Error, Input, Setting, Settings, key_name},
    t,
};

use crate::protocols::{
    command::Question,
    link::{Link, number},
};

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Keys {
    All,
    WithoutNumpad,
}

const DISABLED: u16 = 0;
/// Klawisz działa tak, jak go opisano.
const FACTORY: u16 = 255;

/// Kod HID i miejsce klawisza.
const POSITIONS: [(u8, u16); 105] = [
    (0x29, 110),
    (0x3a, 112),
    (0x3b, 113),
    (0x3c, 114),
    (0x3d, 115),
    (0x3e, 116),
    (0x3f, 117),
    (0x40, 118),
    (0x41, 119),
    (0x42, 120),
    (0x43, 121),
    (0x44, 122),
    (0x45, 123),
    (0x46, 124),
    (0x47, 125),
    (0x48, 126),
    (0x35, 1),
    (0x1e, 2),
    (0x1f, 3),
    (0x20, 4),
    (0x21, 5),
    (0x22, 6),
    (0x23, 7),
    (0x24, 8),
    (0x25, 9),
    (0x26, 10),
    (0x27, 11),
    (0x2d, 12),
    (0x2e, 13),
    (0x2a, 15),
    (0x2b, 16),
    (0x14, 17),
    (0x1a, 18),
    (0x08, 19),
    (0x15, 20),
    (0x17, 21),
    (0x1c, 22),
    (0x18, 23),
    (0x0c, 24),
    (0x12, 25),
    (0x13, 26),
    (0x2f, 27),
    (0x30, 28),
    (0x31, 29),
    (0x39, 30),
    (0x04, 31),
    (0x16, 32),
    (0x07, 33),
    (0x09, 34),
    (0x0a, 35),
    (0x0b, 36),
    (0x0d, 37),
    (0x0e, 38),
    (0x0f, 39),
    (0x33, 40),
    (0x34, 41),
    (0x32, 42),
    (0x28, 43),
    (0xe1, 44),
    (0x64, 45),
    (0x1d, 46),
    (0x1b, 47),
    (0x06, 48),
    (0x19, 49),
    (0x05, 50),
    (0x11, 51),
    (0x10, 52),
    (0x36, 53),
    (0x37, 54),
    (0x38, 55),
    (0xe5, 57),
    (0xe0, 58),
    (0xe3, 59),
    (0xe2, 60),
    (0x2c, 61),
    (0xe6, 62),
    (0xe4, 64),
    (0x65, 65),
    (0x49, 75),
    (0x4c, 76),
    (0x50, 79),
    (0x4a, 80),
    (0x4d, 81),
    (0x52, 83),
    (0x51, 84),
    (0x4b, 85),
    (0x4e, 86),
    (0x4f, 89),
    (0x53, 90),
    (0x5f, 91),
    (0x5c, 92),
    (0x59, 93),
    (0x54, 95),
    (0x60, 96),
    (0x5d, 97),
    (0x5a, 98),
    (0x62, 99),
    (0x55, 100),
    (0x61, 101),
    (0x5e, 102),
    (0x5b, 103),
    (0x63, 104),
    (0x56, 105),
    (0x57, 106),
    (0x58, 108),
];

pub fn position(hid: u8) -> Option<u16> {
    let found = POSITIONS.iter().find(|(code, _)| *code == hid);
    found.map(|(_, position)| *position)
}

impl Keys {
    fn has(self, hid: u8, iso: bool) -> bool {
        match hid {
            0x53..=0x63 => self == Self::All,
            0x32 | 0x64 => iso,
            0x31 => !iso,
            _ => true,
        }
    }

    pub fn describe(self, settings: Settings, link: &mut Link) -> Result<Settings, Error> {
        const ISO: u8 = 2;
        let Some(layout) = link.ask_if_known(Question::KeyboardLayout)? else {
            return Ok(settings);
        };
        let actions = actions();
        let mut settings = settings;
        for &(hid, position) in &POSITIONS {
            if !self.has(hid, layout[4] == ISO) {
                continue;
            }
            // Klawisza, którego dany układ nie ma, klawiatura nie zna.
            let Some(reply) = link.ask_one_of_many(Question::KeyBinding { key: position })? else {
                continue;
            };
            let action = match number(&reply, 4) {
                FACTORY => position,
                action => action,
            };
            let input = Input::choice(action.into(), &actions);
            settings = settings.with(Setting::Key(hid), input);
        }
        Ok(settings)
    }
}

fn actions() -> Arc<[Choice]> {
    let functions = [
        (DISABLED, t!("device.key.disabled")),
        (183, t!("device.key.play")),
        (181, t!("device.key.previous")),
        (180, t!("device.key.next")),
        (184, t!("device.key.mute")),
        (188, t!("device.key.volume_down")),
        (187, t!("device.key.volume_up")),
        (496, t!("device.key.left_click")),
        (497, t!("device.key.right_click")),
        (498, t!("device.key.middle_click")),
        (484, t!("device.mouse.back")),
        (485, t!("device.mouse.forward")),
    ];
    let keys = POSITIONS.map(|(hid, position)| (position, key_name(hid)));
    keys.into_iter()
        .chain(functions)
        .map(|(value, label)| Choice {
            value: value.into(),
            label,
        })
        .collect()
}
