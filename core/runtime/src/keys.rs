//! Klawisze Apex: kod HID, kod Windows, nazwa i miejsce.

pub struct Key {
    pub hid: u8,
    pub vk: u16,
    pub name: &'static str,
    /// Środek klawisza w szerokościach zwykłego klawisza.
    pub x: f32,
    pub row: u8,
    pub width: f32,
}

const fn key(hid: u8, vk: u16, name: &'static str, x: f32, row: u8, width: f32) -> Key {
    Key {
        hid,
        vk,
        name,
        x,
        row,
        width,
    }
}

impl Key {
    /// Tych klawiszy nie mają klawiatury TKL.
    pub fn is_numpad(&self) -> bool {
        matches!(self.hid, 83..=99)
    }
}

pub const KEYS: [Key; 101] = [
    key(41, 0x1B, "Esc", 0.5, 0, 1.0),
    key(58, 0x70, "F1", 2.5, 0, 1.0),
    key(59, 0x71, "F2", 3.5, 0, 1.0),
    key(60, 0x72, "F3", 4.5, 0, 1.0),
    key(61, 0x73, "F4", 5.5, 0, 1.0),
    key(62, 0x74, "F5", 7.0, 0, 1.0),
    key(63, 0x75, "F6", 8.0, 0, 1.0),
    key(64, 0x76, "F7", 9.0, 0, 1.0),
    key(65, 0x77, "F8", 10.0, 0, 1.0),
    key(66, 0x78, "F9", 11.5, 0, 1.0),
    key(67, 0x79, "F10", 12.5, 0, 1.0),
    key(68, 0x7A, "F11", 13.5, 0, 1.0),
    key(69, 0x7B, "F12", 14.5, 0, 1.0),
    key(53, 0xC0, "`", 0.5, 1, 1.0),
    key(30, 0x31, "1", 1.5, 1, 1.0),
    key(31, 0x32, "2", 2.5, 1, 1.0),
    key(32, 0x33, "3", 3.5, 1, 1.0),
    key(33, 0x34, "4", 4.5, 1, 1.0),
    key(34, 0x35, "5", 5.5, 1, 1.0),
    key(35, 0x36, "6", 6.5, 1, 1.0),
    key(36, 0x37, "7", 7.5, 1, 1.0),
    key(37, 0x38, "8", 8.5, 1, 1.0),
    key(38, 0x39, "9", 9.5, 1, 1.0),
    key(39, 0x30, "0", 10.5, 1, 1.0),
    key(45, 0xBD, "-", 11.5, 1, 1.0),
    key(46, 0xBB, "=", 12.5, 1, 1.0),
    key(42, 0x08, "Backspace", 14.0, 1, 2.0),
    key(73, 0x2D, "Ins", 15.75, 1, 1.0),
    key(74, 0x24, "Home", 16.75, 1, 1.0),
    key(75, 0x21, "PgUp", 17.75, 1, 1.0),
    key(43, 0x09, "Tab", 0.75, 2, 1.5),
    key(20, 0x51, "Q", 2.0, 2, 1.0),
    key(26, 0x57, "W", 3.0, 2, 1.0),
    key(8, 0x45, "E", 4.0, 2, 1.0),
    key(21, 0x52, "R", 5.0, 2, 1.0),
    key(23, 0x54, "T", 6.0, 2, 1.0),
    key(28, 0x59, "Y", 7.0, 2, 1.0),
    key(24, 0x55, "U", 8.0, 2, 1.0),
    key(12, 0x49, "I", 9.0, 2, 1.0),
    key(18, 0x4F, "O", 10.0, 2, 1.0),
    key(19, 0x50, "P", 11.0, 2, 1.0),
    key(47, 0xDB, "[", 12.0, 2, 1.0),
    key(48, 0xDD, "]", 13.0, 2, 1.0),
    key(49, 0xDC, "\\", 14.25, 2, 1.5),
    key(76, 0x2E, "Del", 15.75, 2, 1.0),
    key(77, 0x23, "End", 16.75, 2, 1.0),
    key(78, 0x22, "PgDn", 17.75, 2, 1.0),
    key(57, 0x14, "Caps", 0.875, 3, 1.75),
    key(4, 0x41, "A", 2.25, 3, 1.0),
    key(22, 0x53, "S", 3.25, 3, 1.0),
    key(7, 0x44, "D", 4.25, 3, 1.0),
    key(9, 0x46, "F", 5.25, 3, 1.0),
    key(10, 0x47, "G", 6.25, 3, 1.0),
    key(11, 0x48, "H", 7.25, 3, 1.0),
    key(13, 0x4A, "J", 8.25, 3, 1.0),
    key(14, 0x4B, "K", 9.25, 3, 1.0),
    key(15, 0x4C, "L", 10.25, 3, 1.0),
    key(51, 0xBA, ";", 11.25, 3, 1.0),
    key(52, 0xDE, "'", 12.25, 3, 1.0),
    key(40, 0x0D, "Enter", 13.875, 3, 2.25),
    key(225, 0xA0, "Shift", 1.125, 4, 2.25),
    key(29, 0x5A, "Z", 2.75, 4, 1.0),
    key(27, 0x58, "X", 3.75, 4, 1.0),
    key(6, 0x43, "C", 4.75, 4, 1.0),
    key(25, 0x56, "V", 5.75, 4, 1.0),
    key(5, 0x42, "B", 6.75, 4, 1.0),
    key(17, 0x4E, "N", 7.75, 4, 1.0),
    key(16, 0x4D, "M", 8.75, 4, 1.0),
    key(54, 0xBC, ",", 9.75, 4, 1.0),
    key(55, 0xBE, ".", 10.75, 4, 1.0),
    key(56, 0xBF, "/", 11.75, 4, 1.0),
    key(229, 0xA1, "Shift P", 13.625, 4, 2.75),
    key(82, 0x26, "↑", 16.75, 4, 1.0),
    key(224, 0xA2, "Ctrl", 0.625, 5, 1.25),
    key(227, 0x5B, "Win", 1.875, 5, 1.25),
    key(226, 0xA4, "Alt", 3.125, 5, 1.25),
    key(44, 0x20, "Spacja", 6.875, 5, 6.25),
    key(230, 0xA5, "Alt P", 10.625, 5, 1.25),
    key(231, 0x5C, "Win P", 11.875, 5, 1.25),
    key(240, 0, "SteelSeries", 13.125, 5, 1.25),
    key(228, 0xA3, "Ctrl P", 14.375, 5, 1.25),
    key(80, 0x25, "←", 15.75, 5, 1.0),
    key(81, 0x28, "↓", 16.75, 5, 1.0),
    key(79, 0x27, "→", 17.75, 5, 1.0),
    key(83, 0x90, "Num", 19.0, 1, 1.0),
    key(84, 0x6F, "Num /", 20.0, 1, 1.0),
    key(85, 0x6A, "Num *", 21.0, 1, 1.0),
    key(86, 0x6D, "Num -", 22.0, 1, 1.0),
    key(95, 0x67, "Num 7", 19.0, 2, 1.0),
    key(96, 0x68, "Num 8", 20.0, 2, 1.0),
    key(97, 0x69, "Num 9", 21.0, 2, 1.0),
    key(87, 0x6B, "Num +", 22.0, 2, 1.0),
    key(92, 0x64, "Num 4", 19.0, 3, 1.0),
    key(93, 0x65, "Num 5", 20.0, 3, 1.0),
    key(94, 0x66, "Num 6", 21.0, 3, 1.0),
    key(89, 0x61, "Num 1", 19.0, 4, 1.0),
    key(90, 0x62, "Num 2", 20.0, 4, 1.0),
    key(91, 0x63, "Num 3", 21.0, 4, 1.0),
    // Oba klawisze Enter mają w Windows ten sam kod.
    key(88, 0, "Num ↵", 22.0, 4, 1.0),
    key(98, 0x60, "Num 0", 19.5, 5, 2.0),
    key(99, 0x6E, "Num .", 21.0, 5, 1.0),
];

/// Szerokość klawiatury TKL.
pub const WIDTH: f32 = 18.25;

pub fn width(full: bool) -> f32 {
    if full { 22.5 } else { WIDTH }
}

/// F13–F24 nie istnieją na klawiaturze, więc dobrze łączą przycisk myszy
/// z makrem.
pub const EXTRA: std::ops::RangeInclusive<u16> = 13..=24;

pub fn extra_vk(n: u16) -> u16 {
    0x6f + n
}

pub fn extra_hid(n: u16) -> u8 {
    (91 + n) as u8
}

/// Standardowe kody spoza układu powyżej, bez założeń o fizycznym miejscu.
const STANDARD: [(u8, u16, &str); 6] = [
    (70, 0x2c, "PrtSc"),
    (71, 0x91, "Scroll"),
    (72, 0x13, "Pause"),
    (100, 0xe2, r"ISO \"),
    (101, 0x5d, "Menu"),
    (50, 0, "ISO #"),
];

pub fn vk_name(vk: u16) -> String {
    if let Some(n) = EXTRA.clone().find(|n| extra_vk(*n) == vk) {
        return format!("F{n}");
    }
    if let Some((_, _, name)) = STANDARD.iter().find(|(_, code, _)| *code == vk && vk != 0) {
        return ngine_core::i18n::label(name).to_string();
    }
    KEYS.iter().find(|k| k.vk == vk && vk != 0).map_or_else(
        || ngine_core::t!("life.keys.vk"),
        |k| ngine_core::i18n::label(k.name).to_string(),
    )
}

/// Kod HID klawisza o tym kodzie Windows.
pub fn hid(vk: u16) -> Option<u8> {
    let extra = EXTRA.clone().find(|n| extra_vk(*n) == vk).map(extra_hid);
    extra
        .or_else(|| KEYS.iter().find(|k| k.vk == vk && vk != 0).map(|k| k.hid))
        .or_else(|| {
            STANDARD
                .iter()
                .find(|(_, code, _)| *code == vk && vk != 0)
                .map(|(hid, _, _)| *hid)
        })
}

pub fn hid_name(hid: u8) -> String {
    if let Some(n) = EXTRA.clone().find(|n| extra_hid(*n) == hid) {
        return format!("F{n}");
    }
    if let Some((_, _, name)) = STANDARD.iter().find(|(code, _, _)| *code == hid) {
        return ngine_core::i18n::label(name).to_string();
    }
    KEYS.iter().find(|k| k.hid == hid).map_or_else(
        || ngine_core::t!("life.keys.hid"),
        |k| ngine_core::i18n::label(k.name).to_string(),
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn extra_keys_have_standard_codes() {
        assert_eq!((extra_vk(13), extra_vk(24)), (0x7c, 0x87));
        assert_eq!((extra_hid(13), extra_hid(24)), (104, 115));
        assert_eq!((vk_name(0x7c), hid_name(115)), ("F13".into(), "F24".into()));
    }

    #[test]
    fn keys_are_unique_and_do_not_overlap() {
        for (i, a) in KEYS.iter().enumerate() {
            for b in &KEYS[i + 1..] {
                assert_ne!(a.hid, b.hid, "{} {}", a.name, b.name);
                assert!(a.vk != b.vk || a.vk == 0, "{} {}", a.name, b.name);
                let apart = (a.x - b.x).abs() >= (a.width + b.width) / 2.0 - 0.01;
                assert!(a.row != b.row || apart, "{} {}", a.name, b.name);
            }
            assert!(a.x + a.width / 2.0 <= width(a.is_numpad()) + 0.01);
        }
    }
}
