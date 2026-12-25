//! Przyciski myszy. Każdy ma własny kod, a jego działanie to kod innego
//! przycisku, funkcji multimedialnej albo klawisza HID.

use std::sync::Arc;

use ngine_core::{
    device::{Choice, Error, Input, MouseButton, Setting, Settings},
    protocols::mouse,
    t,
};

use crate::protocols::{
    command::{ButtonGroup, Change, Question},
    link::{Link, number},
};

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Buttons {
    /// Źródła podają różną kolejność przycisków albo nie podają żadnej.
    Unknown,
    Standard,
    /// Chakram X: cztery przyciski z boku zamiast wstecz i dalej.
    ChakramX,
}

struct Button {
    button: MouseButton,
    code: u16,
    group: ButtonGroup,
    /// Miejsce w odpowiedzi, liczone od zera.
    slot: usize,
}

const fn main(button: MouseButton, code: u16, slot: usize) -> Button {
    Button {
        button,
        code,
        group: ButtonGroup::Main,
        slot,
    }
}

const fn side(number: u8, code: u16, slot: usize) -> Button {
    Button {
        button: MouseButton::Extra(number),
        code,
        group: ButtonGroup::Side,
        slot,
    }
}

const LEFT_CLICK: u16 = 0x01f0;
const DISABLED: u16 = 0x01ff;

const STANDARD: [Button; 8] = [
    main(MouseButton::Left, LEFT_CLICK, 0),
    main(MouseButton::Right, 0x01f1, 1),
    main(MouseButton::Middle, 0x01f2, 2),
    main(MouseButton::Back, 0x01e4, 3),
    main(MouseButton::Forward, 0x01e5, 4),
    main(MouseButton::Dpi, 0x01e6, 5),
    main(MouseButton::WheelUp, 0x01e8, 6),
    main(MouseButton::WheelDown, 0x01e9, 7),
];

const CHAKRAM_X: [Button; 10] = [
    main(MouseButton::Left, LEFT_CLICK, 0),
    main(MouseButton::Right, 0x01f1, 1),
    main(MouseButton::Middle, 0x01f2, 2),
    main(MouseButton::Dpi, 0x01e6, 5),
    main(MouseButton::WheelUp, 0x01e8, 6),
    main(MouseButton::WheelDown, 0x01e9, 7),
    side(1, 0x01ea, 2),
    side(2, 0x01eb, 3),
    side(3, 0x01ec, 4),
    side(4, 0x01ed, 5),
];

fn actions() -> Arc<[Choice]> {
    let functions = [
        (LEFT_CLICK, t!("device.key.left_click")),
        (0x01f1, t!("device.key.right_click")),
        (0x01f2, t!("device.key.middle_click")),
        (0x01e4, t!("device.mouse.back")),
        (0x01e5, t!("device.mouse.forward")),
        (0x01e6, t!("device.mouse.next_dpi")),
        (0x01e8, t!("device.mouse.wheel_up")),
        (0x01e9, t!("device.mouse.wheel_down")),
        (0x00f0, t!("device.key.play")),
        (0x00f2, t!("device.key.previous")),
        (0x00f3, t!("device.key.next")),
        (0x00f4, t!("device.key.mute")),
        (0x00f5, t!("device.key.volume_down")),
        (0x00f6, t!("device.key.volume_up")),
        (DISABLED, t!("device.key.disabled")),
    ];
    let keys = mouse::keys().map(|(code, name)| (u16::from(code), name));
    functions
        .into_iter()
        .chain(keys)
        .map(|(value, label)| Choice {
            value: value.into(),
            label,
        })
        .collect()
}

impl Buttons {
    fn list(self) -> &'static [Button] {
        match self {
            Self::Unknown => &[],
            Self::Standard => &STANDARD,
            Self::ChakramX => &CHAKRAM_X,
        }
    }

    pub fn describe(self, settings: Settings, link: &mut Link) -> Result<Settings, Error> {
        if self == Self::Unknown {
            return Ok(settings);
        }
        let Some(main) = link.ask_if_known(Question::MouseButtons(ButtonGroup::Main))? else {
            return Ok(settings);
        };
        let side = match self {
            Self::ChakramX => link.ask_if_known(Question::MouseButtons(ButtonGroup::Side))?,
            Self::Unknown | Self::Standard => None,
        };
        let actions = actions();
        // Pierwszy lewy przycisk zostaje poza panelem. Bez niego nie dałoby się
        // kliknąć niczego, także cofnięcia zmiany.
        let mut has_left_click = false;
        let mut settings = settings;
        for button in self.list() {
            let reply = match button.group {
                ButtonGroup::Main => &main,
                ButtonGroup::Side => match &side {
                    Some(side) => side,
                    None => continue,
                },
            };
            let action = number(reply, 4 + 2 * button.slot);
            if action == LEFT_CLICK && !has_left_click {
                has_left_click = true;
                continue;
            }
            let input = Input::choice(action.into(), &actions);
            settings = settings.with(Setting::Button(button.button), input);
        }
        Ok(settings)
    }

    pub fn change(self, button: MouseButton, after: &Settings) -> Option<Change> {
        let known = self.list().iter().find(|known| known.button == button)?;
        Some(Change::MouseButton {
            button: known.code,
            action: after.number(Setting::Button(button))? as u16,
        })
    }
}
