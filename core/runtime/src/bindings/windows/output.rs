//! Jeden zdarzeniowy zapis na polecenie odtwarzacza. Bez opóźnień i ponowień.
use super::{OUR_INPUT, WHEEL_DOWN, WHEEL_UP};
use crate::bindings::valid_output;
use windows::Win32::UI::Input::KeyboardAndMouse::{
    INPUT, INPUT_0, INPUT_KEYBOARD, INPUT_MOUSE, KEYBD_EVENT_FLAGS, KEYBDINPUT,
    KEYEVENTF_EXTENDEDKEY, KEYEVENTF_KEYUP, KEYEVENTF_SCANCODE, MAPVK_VK_TO_VSC_EX,
    MOUSEEVENTF_LEFTDOWN, MOUSEEVENTF_LEFTUP, MOUSEEVENTF_MIDDLEDOWN, MOUSEEVENTF_MIDDLEUP,
    MOUSEEVENTF_RIGHTDOWN, MOUSEEVENTF_RIGHTUP, MOUSEEVENTF_WHEEL, MOUSEEVENTF_XDOWN,
    MOUSEEVENTF_XUP, MOUSEINPUT, MapVirtualKeyW, SendInput, VIRTUAL_KEY,
};
use windows::Win32::UI::WindowsAndMessaging::{WHEEL_DELTA, XBUTTON1, XBUTTON2};

pub fn send(vk: u16, down: bool) -> bool {
    if !valid_output(vk) {
        return false;
    }
    if !down && matches!(vk, WHEEL_UP | WHEEL_DOWN) {
        return true;
    }
    let Some(input) = packet(vk, down, |vk| unsafe {
        MapVirtualKeyW(u32::from(vk), MAPVK_VK_TO_VSC_EX)
    }) else {
        return false;
    };
    unsafe { SendInput(&[input], size_of::<INPUT>() as i32) == 1 }
}

fn text_packets(text: &str, enter: bool) -> Vec<INPUT> {
    use windows::Win32::UI::Input::KeyboardAndMouse::KEYEVENTF_UNICODE;
    let mut out = Vec::new();
    for unit in text.encode_utf16() {
        for flag in [KEYEVENTF_UNICODE, KEYEVENTF_UNICODE | KEYEVENTF_KEYUP] {
            out.push(INPUT {
                r#type: INPUT_KEYBOARD,
                Anonymous: INPUT_0 {
                    ki: KEYBDINPUT {
                        wScan: unit,
                        dwFlags: flag,
                        dwExtraInfo: OUR_INPUT as usize,
                        ..Default::default()
                    },
                },
            });
        }
    }
    if enter {
        out.extend([keyboard(13, true, 0), keyboard(13, false, 0)]);
    }
    out
}
pub(crate) fn type_text(text: &str, enter: bool) -> bool {
    let inputs = text_packets(text, enter);
    unsafe { SendInput(&inputs, size_of::<INPUT>() as i32) as usize == inputs.len() }
}

#[test]
fn command_inserts_unicode_and_only_sends_enter_when_requested() {
    let plain = text_packets("ą🚲", false);
    assert_eq!(plain.len(), 6);
    let submit = text_packets("/help", true);
    assert_eq!(submit.len(), 12);
    unsafe {
        assert_eq!(plain[0].Anonymous.ki.wScan, 'ą' as u16);
        assert_eq!(submit[10].Anonymous.ki.wVk.0, 13);
        assert!(submit[11].Anonymous.ki.dwFlags.contains(KEYEVENTF_KEYUP));
    }
}

fn packet(vk: u16, down: bool, scan: impl FnOnce(u16) -> u32) -> Option<INPUT> {
    let (flags, data) = match vk {
        1 => (
            if down {
                MOUSEEVENTF_LEFTDOWN
            } else {
                MOUSEEVENTF_LEFTUP
            },
            0,
        ),
        2 => (
            if down {
                MOUSEEVENTF_RIGHTDOWN
            } else {
                MOUSEEVENTF_RIGHTUP
            },
            0,
        ),
        4 => (
            if down {
                MOUSEEVENTF_MIDDLEDOWN
            } else {
                MOUSEEVENTF_MIDDLEUP
            },
            0,
        ),
        5 | 6 => (
            if down {
                MOUSEEVENTF_XDOWN
            } else {
                MOUSEEVENTF_XUP
            },
            u32::from(if vk == 5 { XBUTTON1 } else { XBUTTON2 }),
        ),
        WHEEL_UP if down => (MOUSEEVENTF_WHEEL, WHEEL_DELTA),
        WHEEL_DOWN if down => (MOUSEEVENTF_WHEEL, WHEEL_DELTA.wrapping_neg()),
        8..=254 => return Some(keyboard(vk, down, scan(vk))),
        _ => return None,
    };
    Some(INPUT {
        r#type: INPUT_MOUSE,
        Anonymous: INPUT_0 {
            mi: MOUSEINPUT {
                dwFlags: flags,
                mouseData: data,
                dwExtraInfo: OUR_INPUT as usize,
                ..Default::default()
            },
        },
    })
}

fn keyboard(vk: u16, down: bool, scan: u32) -> INPUT {
    let mut flags = KEYBD_EVENT_FLAGS(0);
    // Zwykłe klawisze wysyłamy kodem skanowania. Pause ma prefiks E1,
    // a multimedia bywają mapowane na różne kody zależnie od sterownika.
    let physical = scan & 0xff != 0 && scan >> 8 != 0xe1 && !matches!(vk, 0x13 | 0xa6..=0xb7);
    if physical {
        flags |= KEYEVENTF_SCANCODE;
    }
    if scan >> 8 == 0xe0
        || matches!(vk, 0x21..=0x28 | 0x2c..=0x2e | 0x5b..=0x5d | 0x6f | 0x90 | 0xa3 | 0xa5 | 0xa6..=0xb7)
    {
        flags |= KEYEVENTF_EXTENDEDKEY;
    }
    if !down {
        flags |= KEYEVENTF_KEYUP;
    }
    INPUT {
        r#type: INPUT_KEYBOARD,
        Anonymous: INPUT_0 {
            ki: KEYBDINPUT {
                wVk: VIRTUAL_KEY(if physical { 0 } else { vk }),
                wScan: if physical { (scan & 0xff) as u16 } else { 0 },
                dwFlags: flags,
                dwExtraInfo: OUR_INPUT as usize,
                ..Default::default()
            },
        },
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn pointer_packets_use_the_correct_data_and_never_move_the_cursor() {
        for (vk, down, flags, data) in [
            (1, true, MOUSEEVENTF_LEFTDOWN, 0),
            (2, false, MOUSEEVENTF_RIGHTUP, 0),
            (4, false, MOUSEEVENTF_MIDDLEUP, 0),
            (5, true, MOUSEEVENTF_XDOWN, 1),
            (6, false, MOUSEEVENTF_XUP, 2),
            (WHEEL_UP, true, MOUSEEVENTF_WHEEL, 120),
            (WHEEL_DOWN, true, MOUSEEVENTF_WHEEL, -120),
        ] {
            let input = packet(vk, down, |_| panic!()).unwrap();
            assert_eq!(input.r#type, INPUT_MOUSE);
            let mouse = unsafe { input.Anonymous.mi };
            assert_eq!((mouse.dx, mouse.dy), (0, 0));
            assert_eq!((mouse.dwFlags, mouse.mouseData as i32), (flags, data));
            assert_eq!(mouse.dwExtraInfo, OUR_INPUT as usize);
        }
        assert!(packet(WHEEL_UP, false, |_| panic!()).is_none());
        assert!(packet(WHEEL_DOWN, false, |_| panic!()).is_none());
        assert!(packet(65535, true, |_| panic!()).is_none());
    }

    #[test]
    fn scan_codes_keep_left_and_right_modifiers_distinct_and_media_uses_vk() {
        for (vk, scan, expected_vk, expected_scan, extended) in [
            (0xa2, 0x1d, 0, 0x1d, false),
            (0xa3, 0xe01d, 0, 0x1d, true),
            (0x25, 0x4b, 0, 0x4b, true),
            (0x64, 0x4b, 0, 0x4b, false),
            (0x13, 0xe11d, 0x13, 0, false),
            (0xb3, 0xe022, 0xb3, 0, true),
            (0x87, 0, 0x87, 0, false),
        ] {
            for down in [true, false] {
                let input = packet(vk, down, |_| scan).unwrap();
                assert_eq!(input.r#type, INPUT_KEYBOARD);
                let key = unsafe { input.Anonymous.ki };
                assert_eq!((key.wVk.0, key.wScan), (expected_vk, expected_scan));
                assert_eq!(key.dwFlags.contains(KEYEVENTF_EXTENDEDKEY), extended);
                assert_eq!(key.dwFlags.contains(KEYEVENTF_SCANCODE), expected_vk == 0);
                assert_eq!(key.dwFlags.contains(KEYEVENTF_KEYUP), !down);
                assert_eq!(key.dwExtraInfo, OUR_INPUT as usize);
            }
        }
    }
}
