//! Wootility uses its own keybind byte space. Translate only unambiguous
//! keyboard usages. Gamepad, consumer and vendor bindings remain opaque.
use super::{BAD, Error, Magnetic, Message, Scale, Setting, Settings};
use ngine_core::device::{
    Stroke, key_name,
    switches::{self, Phase},
};
use ngine_core::protocols::onboard::functions::{DKS, Extra, Functions, moment};
use std::sync::LazyLock;

fn binding(hid: u8) -> Option<u8> {
    Some(match hid {
        0 => 255,
        4..=49 | 51..=84 => hid - 3,
        85 => 83,
        87..=98 => hid - 2,
        99 => 82,
        100 => 97,
        101 => 119,
        104..=115 => hid + 3,
        224..=231 => hid - 125,
        _ => return None,
    })
}

pub(super) fn page() -> Functions {
    static OUTPUTS: LazyLock<Vec<u8>> = LazyLock::new(|| {
        (4..=231)
            .filter(|&key| binding(key).is_some() && key_name(key) != "?")
            .collect()
    });
    Functions {
        keys: &OUTPUTS,
        kinds: &[DKS],
        time: 0,
        has_toggle_delay: false,
        points: None,
        hides_travel: false,
    }
}

// One byte per travel point. The pair of bits at 2*n belongs to output n.
// Keep the firmware's HOLD (no state change) distinct from a new key down.
fn encode_mask(mask: u8) -> Result<[u8; 4], Error> {
    let phases = switches::phases(mask.into()).ok_or(BAD)?;
    let mut held = false;
    Ok(phases.map(|phase| match phase {
        Phase::Idle => 0,
        Phase::Hold if held => 0,
        Phase::Hold => {
            held = true;
            1
        }
        Phase::Release => {
            held = false;
            2
        }
        Phase::Tap => 3,
    }))
}

fn decode_mask(points: [u8; 4]) -> Result<u8, Error> {
    let mut held = false;
    let mut mask = 0;
    let mut canonical = points;
    for (index, action) in points.into_iter().enumerate() {
        match (held, action) {
            (_, 0) => {}
            // Some factory presets explicitly release unpressed outputs at
            // every idle point. Preserve these bits on the return trip.
            (false, 2) => canonical[index] = 0,
            (false, 1) => held = true,
            (true, 2) => held = false,
            (false, 3) => mask |= moment::TAPS[index],
            _ => return Err(BAD),
        }
        if held {
            mask |= *moment::HOLDS.get(index).ok_or(BAD)?;
        }
    }
    if encode_mask(mask)? != canonical {
        return Err(BAD);
    }
    Ok(mask)
}

pub(super) fn decode(body: &Message) -> Result<(Extra, Option<u32>), Error> {
    let keys = body.octets::<4>(1)?;
    let points = body.octets::<4>(2)?;
    let mut extra = Extra::default();
    for (i, key) in keys.into_iter().enumerate() {
        if key != 255 {
            extra.outputs[i] = page()
                .keys
                .iter()
                .copied()
                .find(|&hid| binding(hid) == Some(key))
                .ok_or(BAD)?;
        }
        extra.moments[i] = decode_mask(points.map(|v| (v >> (i * 2)) & 3))?;
    }
    let full = body.number(3)?.map(super::super::distance).transpose()?;
    Ok((extra, full))
}

pub(super) fn encode(
    mut body: Message,
    id: u16,
    saved: &Settings,
    draft: &Settings,
    scale: Scale,
) -> Result<Message, Error> {
    let number = |field| draft.number(Setting::Magnetic(id, field)).ok_or(BAD);
    let mut keys = [255; 4];
    let mut points = if body == Message::default() {
        [0; 4]
    } else {
        body.octets(2)?
    };
    let mut active = false;
    for (i, key) in keys.iter_mut().enumerate() {
        let n = (i + 1) as u8;
        let byte = |part| u8::try_from(number(Magnetic::Dks(n, part))?).map_err(|_| BAD);
        let hid = byte(Stroke::Key)?;
        *key = binding(hid).ok_or(BAD)?;
        let mask = byte(Stroke::Moment)?;
        active |= hid != 0 && mask != 0;
        if saved.number(Setting::Magnetic(id, Magnetic::Dks(n, Stroke::Moment)))
            != Some(mask.into())
        {
            for (out, action) in points.iter_mut().zip(encode_mask(mask)?) {
                *out = (*out & !(3 << (i * 2))) | (action << (i * 2));
            }
        }
    }
    if !active {
        return Err(Error::Unavailable);
    }
    body.set_octets(1, &keys);
    body.set_octets(2, &points);
    let full = Setting::Magnetic(id, Magnetic::DksFull);
    if let Some(value) = draft.number(full) {
        let start = number(Magnetic::Actuation)?;
        if value <= start || value >= 400 {
            return Err(Error::Unavailable);
        }
        if saved.number(full) != Some(value) {
            body.set(3, scale.raw(value)?);
        }
    }
    Ok(body.ordered())
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn all_four_outputs_offer_every_representable_timing_without_duplicates() {
        use ngine_core::device::Input;
        use std::collections::BTreeSet;
        let board = super::super::demo();
        for n in 1..=4 {
            let Some(Input::Choice { options, .. }) =
                board.input(Setting::Magnetic(26, Magnetic::Dks(n, Stroke::Moment)))
            else {
                panic!("missing DKS timing selector")
            };
            let choices = options
                .iter()
                .map(|o| o.value as u8)
                .collect::<BTreeSet<_>>();
            assert_eq!(choices.len(), options.len());
            assert_eq!(choices.len(), 34);
            for mask in 0..=u8::MAX {
                let encoded = encode_mask(mask);
                assert_eq!(encoded.is_ok(), choices.contains(&mask));
                if let Ok(points) = encoded {
                    assert_eq!(decode_mask(points), Ok(mask));
                }
            }
        }
    }

    #[test]
    fn four_stages_keep_independent_presses_and_releases() {
        assert_eq!(binding(4), Some(1));
        assert_eq!(binding(26), Some(23));
        assert_eq!(binding(225), Some(100));
        assert_eq!(binding(101), Some(119));
        assert_eq!(encode_mask(moment::WHOLE), Ok([1, 0, 0, 2]));
        assert_eq!(encode_mask(0x7c), Ok([0, 1, 0, 2]));
        assert_eq!(encode_mask(0x81), Ok([3, 0, 0, 3]));
        assert!(decode_mask([0, 1, 0, 0]).is_err());
        assert_eq!(decode_mask([2, 1, 2, 2]), Ok(0x1c));
        assert_eq!(decode_mask([2; 4]), Ok(0));
        for mask in [
            0, 0x01, 0x04, 0x20, 0x80, 0x03, 0x1f, 0x1c, 0x7c, 0x60, 0x05, 0x81, 0x7f,
        ] {
            assert_eq!(decode_mask(encode_mask(mask).unwrap()), Ok(mask));
        }
    }
}
