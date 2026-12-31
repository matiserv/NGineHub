//! Fixed-size public Chroma C layouts, translated into owned REST payloads.
use crate::{BAD_PARAM, Guid, Result, UNSUPPORTED, check};
use serde_json::{Value, json};
use std::ffi::c_void;

pub const DESKTOP: Guid = Guid(
    0xeb96ab11,
    0xe327,
    0x4bc0,
    [0xb3, 0xe3, 0x86, 0x2b, 0xbb, 0x96, 0x3b, 0x5d],
);

#[derive(Clone, Copy)]
pub enum Surface {
    Keyboard,
    Mouse,
    Mousepad,
    Headset,
    Keypad,
    Link,
    Desktop,
}

pub struct Effect {
    pub resource: &'static str,
    pub body: Vec<u8>,
}

fn matrix(words: &[u32], width: usize) -> Value {
    json!(words.chunks_exact(width).collect::<Vec<_>>())
}

impl Surface {
    fn resource(self) -> &'static str {
        match self {
            Self::Keyboard => "keyboard",
            Self::Mouse => "mouse",
            Self::Mousepad => "mousepad",
            Self::Headset => "headset",
            Self::Keypad => "keypad",
            Self::Link => "chromalink",
            Self::Desktop => "devid=EB96AB11-E327-4BC0-B3E3-862BBB963B5D",
        }
    }

    /// SAFETY: for the chosen effect the caller supplies the corresponding
    /// initialized DWORD layout, readable throughout this call.
    pub unsafe fn decode(self, kind: i32, param: *const c_void) -> Result<Effect> {
        use Surface::*;
        // All lengths are fixed by the ABI, never read from client memory.
        let read = |count: usize| -> Result<Vec<u32>> {
            let ptr = param.cast::<u32>();
            check(ptr, count, false)?;
            // SAFETY: covered by decode's contract. Neither this slice nor a
            // pointer into it escapes the call.
            Ok(unsafe { std::slice::from_raw_parts(ptr, count) }.to_vec())
        };
        let colors = |count| -> Result<Vec<u32>> {
            let values = read(count)?;
            validate_colors(&values, 0xffffff)?;
            Ok(values)
        };
        let solid = |color| json!({"effect":"CHROMA_STATIC","param":{"color":color}});
        let custom = |data: Value| json!({"effect":"CHROMA_CUSTOM","param":data});
        let payload = match (self, kind) {
            (_, 0) => json!({"effect":"CHROMA_NONE"}),
            (Keyboard | Mousepad, 4)
            | (Headset, 1)
            | (Keypad, 5)
            | (Link, 2)
            | (Mouse, 9)
            | (Desktop, 6) => solid(colors(1)?[0]),
            // The original mouse layout includes an LED selector before
            // the colour. Never fan an individual LED request out to all LEDs.
            (Mouse, 6) => {
                let pair = colors(2)?;
                if pair[0] != 0xffff {
                    return Err(UNSUPPORTED);
                }
                solid(pair[1])
            }
            (Keyboard, 2) => custom(matrix(&colors(6 * 22)?, 22)),
            (Keyboard, 8 | 9) => {
                let (cells, width, name) = if kind == 8 {
                    (6 * 22, 22, "CHROMA_CUSTOM_KEY")
                } else {
                    (8 * 24, 24, "CHROMA_CUSTOM2")
                };
                let data = read(cells + 6 * 22)?;
                let (base, keys) = data.split_at(cells);
                validate_colors(base, 0xffffff)?;
                validate_colors(keys, 0x1ffffff)?;
                json!({"effect": name, "param":{"color":matrix(base,width),"key":matrix(keys,22)}})
            }
            (Mouse, 8) => json!({"effect":"CHROMA_CUSTOM2","param":matrix(&colors(9*7)?,7)}),
            (Mousepad, 2) => custom(json!(colors(15)?)),
            (Mousepad, 6) => custom(json!(colors(20)?)),
            (Headset, 4) | (Link, 1) => custom(json!(colors(5)?)),
            (Keypad, 2) => custom(matrix(&colors(4 * 5)?, 5)),
            (Desktop, 7) => custom(matrix(&colors(19 * 37)?, 37)),
            _ => return Err(UNSUPPORTED),
        };
        Ok(Effect {
            resource: self.resource(),
            body: payload.to_string().into_bytes(),
        })
    }
}

fn validate_colors(words: &[u32], mask: u32) -> Result<()> {
    if words.iter().any(|&v| v > mask) {
        return Err(BAD_PARAM);
    }
    Ok(())
}
