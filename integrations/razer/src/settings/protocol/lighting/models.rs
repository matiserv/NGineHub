//! Diody, efekty i transakcje poszczególnych modeli. Listy PID pochodzą
//! ze źródeł wymienionych w docs/razer-settings.md.

use super::{BrightnessLeds, Kind, Lighting};
use Kind::*;

mod led {
    pub const WHOLE: u8 = 0x00;
    pub const WHEEL: u8 = 0x01;
    pub const LOGO: u8 = 0x04;
    pub const BACKLIGHT: u8 = 0x05;
    pub const UNDERGLOW: u8 = 0x0a;
    pub const DOCK: u8 = 0x0f;
    pub const RIGHT: u8 = 0x10;
    pub const LEFT: u8 = 0x11;
    pub const CHANNELS: [u8; 6] = [0x1a, 0x1b, 0x1c, 0x1d, 0x1e, 0x1f];
}

const RIGHT_THEN_LEFT: [u8; 2] = [1, 2];
/// Część klawiatur numeruje kierunki od zera.
const FROM_ZERO: [u8; 2] = [1, 0];
const MIRRORED: [u8; 2] = [2, 1];

const STILL: &[Kind] = &[Off, Static, Breathing];
const NO_REACTION: &[Kind] = &[Off, Static, Breathing, Spectrum];
const NO_WAVE: &[Kind] = &[Off, Static, Breathing, Spectrum, Reactive];
const CALM: &[Kind] = &[Off, Static, Breathing, Spectrum, Wave];
const COMMON: &[Kind] = &[Off, Static, Breathing, Spectrum, Wave, Reactive];
const BASILISK: &[Kind] = &[Off, Static, Spectrum, Wave];
const WITH_STARS: &[Kind] = &[Off, Static, Breathing, Spectrum, Wave, Reactive, Starlight];
const ALL: &[Kind] = &[
    Off, Static, Breathing, Spectrum, Wave, Reactive, Starlight, Wheel,
];

impl Lighting {
    pub fn for_pid(pid: u16) -> Option<Self> {
        mouse(pid)
            .or_else(|| keyboard(pid))
            .or_else(|| accessory(pid))
    }

    /// Jasność czytana i zapisywana na tych samych diodach co efekt.
    const fn new(transaction: u8, leds: &'static [u8], effects: &'static [Kind]) -> Self {
        Self {
            transaction,
            exceptions: &[],
            leds,
            readable_leds: &[],
            fixed_echo: None,
            effects,
            brightness: Some(BrightnessLeds {
                write: leds,
                read: Some(leds[0]),
            }),
            directions: RIGHT_THEN_LEFT,
            leave_program_mode: None,
        }
    }

    const fn readable(self, readable_leds: &'static [u8]) -> Self {
        Self {
            readable_leds,
            ..self
        }
    }

    const fn brightness(self, write: &'static [u8], read: Option<u8>) -> Self {
        Self {
            brightness: Some(BrightnessLeds { write, read }),
            ..self
        }
    }

    const fn directions(self, directions: [u8; 2]) -> Self {
        Self { directions, ..self }
    }

    const fn exceptions(self, exceptions: &'static [(Kind, u8)]) -> Self {
        Self { exceptions, ..self }
    }
}

fn mouse(pid: u16) -> Option<Lighting> {
    use led::*;
    let new = Lighting::new;
    let around: &[u8] = &[WHEEL, LOGO, RIGHT, LEFT];
    Some(match pid {
        0x0060 => new(0x3f, around, COMMON).readable(&[WHEEL, LOGO, RIGHT, LEFT]),
        0x0059 | 0x005a | 0x006f | 0x0070 => new(0x3f, around, COMMON),
        0x006c => new(0x1f, around, COMMON),
        0x0086 | 0x0088 => new(0x1f, around, NO_WAVE),
        0x0064 => new(0x3f, &[WHEEL, LOGO], NO_WAVE).readable(&[WHEEL, LOGO]),
        0x005c | 0x0072 | 0x0073 | 0x0084 => new(0x3f, &[WHEEL, LOGO], NO_WAVE),
        0x0085 => new(0x1f, &[WHEEL, LOGO], NO_WAVE),
        0x006e | 0x0071 => new(0x3f, &[WHEEL, LOGO], STILL),
        0x0098 => new(0x3f, &[LOGO], STILL),
        0x0065 | 0x006a | 0x006b | 0x0078 | 0x007a | 0x007b | 0x007c | 0x007d | 0x008a | 0x008c => {
            new(0x3f, &[LOGO], NO_WAVE)
        }
        0x0091 | 0x00a1 => new(0x1f, &[LOGO], NO_WAVE),
        0x00a3 => new(0x1f, &[LOGO], NO_WAVE).exceptions(&[(Breathing, 0x3f)]),
        0x008d => new(0x1f, &[WHEEL, LOGO, RIGHT], COMMON),
        0x008f | 0x0090 => new(0x1f, &[WHEEL, LOGO], COMMON),
        0x0096 => new(0x1f, &[WHEEL, LEFT], COMMON),
        0x00b9 => new(0x1f, &[WHEEL], COMMON).readable(&[WHEEL]),
        // Jasność całej myszy zapisuje dioda 00, ale odczyt podaje tylko logo.
        0x00a7 | 0x00a8 => new(0x1f, &[LOGO, BACKLIGHT], COMMON)
            .readable(&[LOGO, BACKLIGHT])
            .brightness(&[WHOLE], Some(LOGO)),
        0x00e7 | 0x00e8 => {
            new(0x1f, &[WHEEL, LOGO, BACKLIGHT], COMMON).readable(&[WHEEL, LOGO, BACKLIGHT])
        }
        0x00aa | 0x00ab | 0x00cb => {
            new(0x1f, &[WHEEL, LOGO, UNDERGLOW], BASILISK).readable(&[WHEEL, LOGO, UNDERGLOW])
        }
        // Źródła nie podają wyłączania światła na przewodowym Basilisk V3.
        0x0099 => new(0x1f, &[WHOLE], &[Static, Spectrum, Wave]),
        0x00af | 0x00b0 | 0x00c7 | 0x00c8 | 0x00cc | 0x00cd | 0x00d0 | 0x00d1 | 0x00d6 | 0x00d7
        | 0x00da | 0x00db => new(0x1f, &[WHOLE], BASILISK),
        0x00ea => new(0x1f, &[WHOLE], NO_REACTION)
            .readable(&[UNDERGLOW])
            .brightness(&[WHOLE], Some(UNDERGLOW)),
        0x00eb => new(0x1f, &[UNDERGLOW], CALM).readable(&[UNDERGLOW]),
        _ => return None,
    })
}

fn keyboard(pid: u16) -> Option<Lighting> {
    let transaction = match pid {
        0x021e | 0x021f | 0x0226 | 0x0227 | 0x022a | 0x022c | 0x0235 | 0x0237 | 0x023f | 0x0241
        | 0x0243 | 0x024e | 0x0257 | 0x025a | 0x0269 | 0x0292 | 0x0295 | 0x0298 | 0x0a24 => 0x3f,
        0x0228 | 0x022b | 0x0244 | 0x0258 | 0x025d | 0x025e | 0x0266 | 0x026b | 0x026c | 0x0282
        | 0x0287 | 0x028d | 0x028f | 0x0293 | 0x0294 | 0x02a1 | 0x02a2 | 0x02a3 | 0x02a5
        | 0x02a6 | 0x02a7 | 0x02b0 | 0x02b9 | 0x02cd | 0x02cf | 0x02d4 | 0x02d7 | 0x02e3
        | 0x02ea => 0x1f,
        0x025c | 0x0271 | 0x0290 | 0x0296 | 0x02ba | 0x02d2 | 0x02d5 => 0x9f,
        _ => return None,
    };
    let effects = match pid {
        0x0235 => STILL,
        0x0237 => &[Off, Static, Breathing, Wave],
        0x023f | 0x0294 | 0x02a2 => NO_REACTION,
        0x021f => &[Off, Static, Breathing, Wave, Reactive, Starlight],
        0x028f | 0x02a1 => CALM,
        0x0266 | 0x0282 | 0x02a3 => COMMON,
        0x0287 | 0x028d | 0x0293 | 0x02a5 => ALL,
        _ => WITH_STARS,
    };
    let directions = match pid {
        0x021e | 0x021f | 0x0226 | 0x0227 | 0x022a | 0x022c | 0x0243 | 0x0257 | 0x025e | 0x0269
        | 0x02b0 => FROM_ZERO,
        0x028f | 0x02a1 => MIRRORED,
        _ => RIGHT_THEN_LEFT,
    };
    let lighting = Lighting::new(transaction, &[led::BACKLIGHT], effects).directions(directions);
    Some(match pid {
        0x0257 => lighting.readable(&[led::BACKLIGHT]),
        0x022b => lighting
            .brightness(&[led::WHOLE], Some(led::WHOLE))
            .exceptions(&[(Breathing, 0x3f)]),
        0x0244 => lighting
            .readable(&[led::BACKLIGHT])
            .brightness(&[led::WHOLE], Some(led::WHOLE))
            .exceptions(&[(Breathing, 0x3f)]),
        0x0293 | 0x02e3 => lighting.exceptions(&[(Static, 0x3f), (Reactive, 0x3f)]),
        // Źródła opisują zapis jasności, ale odczytują ją innym poleceniem.
        0x0266 | 0x0282 | 0x02a6 | 0x02b0 | 0x02cf | 0x02ea => Lighting {
            brightness: None,
            ..lighting
        },
        _ => lighting,
    })
}

fn accessory(pid: u16) -> Option<Lighting> {
    use led::*;
    let blind = |transaction, effects| {
        Lighting::new(transaction, &[WHOLE], effects).brightness(&[WHOLE], None)
    };
    Some(match pid {
        0x007e => blind(0x3f, NO_REACTION),
        0x0068 | 0x0c01 | 0x0c02 | 0x0c06 => blind(0x3f, NO_WAVE),
        0x0c04 | 0x0c05 | 0x0c08 => blind(0x3f, COMMON),
        0x0517 | 0x0518 | 0x0f08 | 0x0f09 => blind(0x3f, CALM),
        0x0f1f => blind(0x3f, CALM).brightness(&CHANNELS, Some(CHANNELS[0])),
        0x0f0d | 0x0f12 | 0x0f13 | 0x0f17 | 0x0f1d | 0x0f20 | 0x0f28 | 0x0f2b => blind(0x1f, CALM),
        0x0f19 => blind(0x1f, WITH_STARS_NO_REACTION),
        0x0f1a => blind(0x1f, WITH_STARS_NO_REACTION).directions(MIRRORED),
        0x0f26 => Lighting {
            leave_program_mode: Some(0x3f),
            ..blind(0x1f, CALM).directions(MIRRORED)
        },
        // Stacja odpowiada wyłącznie na transakcję FF i zawsze odsyła diodę 0F.
        0x00a4 => Lighting {
            fixed_echo: Some(DOCK),
            ..blind(0xff, CALM)
        }
        .readable(&[WHOLE])
        .brightness(&[WHOLE], Some(DOCK))
        .directions(MIRRORED),
        0x00f1 => blind(0xff, CALM)
            .brightness(&[WHOLE], Some(DOCK))
            .directions(MIRRORED),
        _ => return None,
    })
}

const WITH_STARS_NO_REACTION: &[Kind] = &[Off, Static, Breathing, Spectrum, Wave, Starlight];
