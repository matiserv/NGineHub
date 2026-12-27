//! P25 profile zero. Eight signed whole-dB bands (not the 10-band speaker
//! presets). An unsupported curve must not prevent microphone control.
use super::{Device, Error, Input, Session, Setting, Settings, Unit, err};
use crate::settings::protocol::optional;

pub(super) fn supported(pid: u16) -> bool {
    matches!(pid, 0x058c | 0x058e | 0x05a6)
}

const HZ: [u16; 8] = [31, 63, 125, 250, 500, 1000, 2000, 4000];
fn decode(payload: &[u8]) -> Result<[u8; 8], Error> {
    if payload.len() != 9
        || payload[0] != 0
        || payload[1..]
            .iter()
            .any(|b| !(-12..=12).contains(&(*b as i8)))
    {
        return Err(Error::UnexpectedReply);
    }
    Ok(std::array::from_fn(|i| {
        ((payload[i + 1] as i8) + 12) as u8 * 2
    }))
}
fn curve(io: &mut Device) -> Result<Option<[u8; 8]>, Error> {
    optional(Session { device: io }.get(31, (8, 0x84), &[0; 9], 9))?
        .map(|r| decode(&r[..9]))
        .transpose()
}
pub(super) fn read(io: &mut Device, mut state: Settings) -> Result<Settings, Error> {
    if let Some(levels) = curve(io)? {
        for (freq, level) in HZ.into_iter().zip(levels) {
            state = state.with(
                Setting::EqualiserBand(freq),
                Input::range(level.into(), 0..=48, 2, Unit::HalfDecibels { zero: 24 }),
            );
        }
    }
    Ok(state)
}
fn set_one(levels: &mut [u8; 8], hz: u16, value: u32) -> Result<[u8; 9], Error> {
    let index = HZ.iter().position(|v| *v == hz).ok_or(Error::OtherModel)?;
    if value > 48 || !value.is_multiple_of(2) {
        return Err(Error::UnexpectedReply);
    }
    levels[index] = value as u8;
    let mut packet = [0; 9];
    for (out, v) in packet[1..].iter_mut().zip(levels) {
        *out = (*v / 2).wrapping_sub(12);
    }
    Ok(packet)
}
pub(super) fn change(io: &mut Device, state: &Settings, hz: u16) -> Result<(), Error> {
    let mut fresh = curve(io)?.ok_or(Error::OtherModel)?;
    let value = state
        .number(Setting::EqualiserBand(hz))
        .ok_or(Error::UnexpectedReply)?;
    let data = set_one(&mut fresh, hz, value)?;
    Session { device: io }.set(31, (8, 4), &data).map_err(err)?;
    if curve(io)? != Some(fresh) {
        return Err(Error::NotConfirmed);
    }
    Ok(())
}
#[test]
fn eight_preserves_untouched_signed_bands_without_selecting_a_preset() {
    let mut raw = [0, 244, 245, 0, 1, 2, 3, 4, 12];
    let mut levels = decode(&raw).unwrap();
    assert_eq!(levels, [0, 2, 24, 26, 28, 30, 32, 48]);
    raw[4] = 255;
    assert_eq!(set_one(&mut levels, 250, 22).unwrap(), raw);
    assert!(set_one(&mut levels, 250, 23).is_err());
    assert!(set_one(&mut levels, 8000, 0).is_err());
    raw[4] = 13;
    assert!(decode(&raw).is_err());
    raw[0] = 1;
    assert!(decode(&raw).is_err());
}
