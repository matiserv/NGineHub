//! Funkcje przycisków. Fabryczna funkcja ma ten sam numer co przycisk.

use std::sync::Arc;

use ngine_core::{
    device::{Choice, Error, Input, MouseButton, Setting, Settings, key_name},
    protocols::reports::Port,
    t,
};

use crate::link::{self, Command};

const LEFT_CLICK: u8 = 0xb0;

const BUTTONS: [(MouseButton, u8); 13] = [
    (MouseButton::Left, LEFT_CLICK),
    (MouseButton::Right, 0xb1),
    (MouseButton::Middle, 0xb2),
    (MouseButton::Back, 0xb3),
    (MouseButton::Forward, 0xb4),
    (MouseButton::TiltLeft, 0xb5),
    (MouseButton::TiltRight, 0xb6),
    // Pod spodem myszy.
    (MouseButton::Dpi, 0xb7),
    (MouseButton::Mute, 0xb8),
    (MouseButton::Sniper, 0xb9),
    (MouseButton::Light, 0xba),
    (MouseButton::WheelUp, 0xbb),
    (MouseButton::WheelDown, 0xbc),
];

/// Klawisze mają zwykłe numery HID, od A do Menu.
const KEYS: std::ops::RangeInclusive<u8> = 0x04..=0x65;
/// Tak `key_name` oznacza kod, którego nie zna.
const NAMELESS: &str = "?";
/// Osiem klawiszy Ctrl, Shift, Alt i Win, w tej samej kolejności co w HID.
const MODIFIERS: u8 = 0xa0;
const HID_MODIFIERS: u8 = 0xe0;

/// `EC` też się zdarza, ale MSI Center nie podaje jego nazwy. Panel pokazuje
/// taką funkcję jako inną i jej nie zmienia.
fn functions() -> Vec<(u32, &'static str)> {
    let mut all = vec![
        (LEFT_CLICK.into(), t!("device.key.left_click")),
        (0xb1, t!("device.key.right_click")),
        (0xb2, t!("device.key.middle_click")),
        (0xb3, t!("device.mouse.back")),
        (0xb4, t!("device.mouse.forward")),
        (0xe8, t!("device.mouse.wheel_up")),
        (0xe9, t!("device.mouse.wheel_down")),
        (0xb5, t!("device.mouse.tilt_left")),
        (0xb6, t!("device.mouse.tilt_right")),
        (0xb9, t!("device.mouse.sniper")),
        (0xba, t!("device.mouse.next_light")),
        (0xea, t!("device.mouse.dpi_up")),
        (0xeb, t!("device.mouse.dpi_down")),
        (0xf0, t!("device.key.play")),
        (0xf1, t!("binding_editor.stop_media")),
        (0xf2, t!("device.key.previous")),
        (0xf3, t!("device.key.next")),
        (0xf4, t!("device.key.mute")),
        (0xf5, t!("device.key.volume_down")),
        (0xf6, t!("device.key.volume_up")),
        (0xff, t!("device.key.disabled")),
    ];
    let keys = KEYS.map(|code| (code.into(), key_name(code)));
    all.extend(keys.filter(|(_, name)| *name != NAMELESS));
    let modifiers = (0..8).map(|n| (MODIFIERS + n, key_name(HID_MODIFIERS + n)));
    all.extend(modifiers.map(|(code, name)| (code.into(), name)));
    all
}

/// Przyciski DPI i wyciszania oraz rolka mają fabryczną funkcję tylko dla
/// siebie. Pozostałym wystarczy taka sama z listy.
fn choices(code: u8, common: &Arc<[Choice]>) -> Arc<[Choice]> {
    let code = u32::from(code);
    if common.iter().any(|choice| choice.value == code) {
        return common.clone();
    }
    let factory = Choice {
        value: code,
        label: t!("device.key.factory"),
    };
    [factory]
        .into_iter()
        .chain(common.iter().copied())
        .collect()
}

pub fn describe(port: &mut dyn Port, mut settings: Settings) -> Result<Settings, Error> {
    let common = Choice::list(&functions());
    for (button, code) in BUTTONS {
        let reply = link::ask(port, Command::Button, &[code])?;
        let &[_, function, ..] = reply.as_slice() else {
            return Err(Error::UnexpectedReply);
        };
        let input = Input::choice(function.into(), &choices(code, &common));
        settings = settings.with(Setting::Button(button), input);
    }
    Ok(settings)
}

/// Bez lewego kliku trudno byłoby cofnąć zmianę. Rolką nie da się przeciągać,
/// więc ona nie wystarczy.
pub fn can_click(settings: &Settings) -> bool {
    BUTTONS
        .iter()
        .filter(|(button, _)| !matches!(button, MouseButton::WheelUp | MouseButton::WheelDown))
        .any(|(button, _)| settings.number(Setting::Button(*button)) == Some(LEFT_CLICK.into()))
}

/// MSI Center przed każdą zmianą odpina od przycisku makro.
pub fn encode(button: MouseButton, function: u8) -> Result<Vec<(Command, Vec<u8>)>, Error> {
    let known = BUTTONS.iter().find(|(other, _)| *other == button);
    let (_, code) = *known.ok_or(Error::Unavailable)?;
    Ok(vec![
        (Command::Macro, vec![0, code]),
        (Command::Button, vec![code, function]),
    ])
}
