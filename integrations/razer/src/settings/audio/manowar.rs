//! ManO'War 0A02 encapsulates older Chroma commands in a numbered
//! Avnera feature report. Do not send Nari presence or audio commands.
use super::*;
use ngine_core::{config::Rgb, device::Choice, t};

const COLOUR: Setting = Setting::Colour(1);
fn open(instance: &str) -> Result<HidDevice, Error> {
    crate::settings::connection::feature_endpoint(0x0a02, instance, Some(3), 255, 64)
}
fn state(origin: Origin, mode: u32, rgb: Rgb) -> Settings {
    Settings::new(Storage::UntilReconnected, origin)
        .with(
            Setting::Effect,
            Input::choice(
                mode,
                &Choice::list(&[
                    (0, t!("device.light.off")),
                    (6, t!("device.light.static")),
                    (3, t!("device.light.breathing")),
                    (4, t!("device.light.spectrum")),
                ]),
            ),
        )
        .with(COLOUR, Input::Colour(rgb))
}
pub(super) fn read(instance: &str) -> Result<Settings, Error> {
    open(instance)?;
    Ok(state(Origin::Assumed, u32::MAX, Rgb(255, 255, 255)))
}
fn wrap(data: &[u8]) -> [u8; 64] {
    let mut q = [0; 64];
    q[..10].copy_from_slice(&[255, 10, 0, 253, 4, 2, 241, 20, 0, 154]);
    q[13..13 + data.len()].copy_from_slice(data);
    q[25] = xor(&q[13..25]);
    q
}
fn colour(mode: u32, Rgb(r, g, b): Rgb) -> Result<[u8; 64], Error> {
    match mode {
        0 | 4 => Ok(wrap(&[1, 3, 10, mode as u8])),
        6 => Ok(wrap(&[4, 3, 10, 6, r, g, b])),
        3 => Ok(wrap(&[8, 3, 10, 3, 1, r, g, b])),
        _ => Err(Error::OtherModel),
    }
}
fn confirmed(sent: &[u8; 64], response: &[u8]) -> bool {
    response.len() == 64
        && response[..10] == [255, 27, 5, 254, 2, 4, 31, 20, 2, 154]
        && response[10..26] == sent[10..26]
}
fn transfer(device: &HidDevice, q: [u8; 64]) -> Result<(), Error> {
    send(device, &q, true)?;
    for _ in 0..3 {
        std::thread::sleep(std::time::Duration::from_millis(100));
        let mut answer = [0; 64];
        answer[0] = 255;
        let n = device
            .get_feature_report(&mut answer)
            .map_err(|_| Error::Unavailable)?;
        if confirmed(&q, &answer[..n]) {
            return Ok(());
        }
    }
    Err(Error::NotConfirmed)
}
pub(super) fn write(id: &str, before: &Settings, after: &Settings) -> Result<Settings, Error> {
    let mode = after.number(Setting::Effect).ok_or(Error::OtherModel)?;
    let rgb = after.colour(COLOUR).ok_or(Error::OtherModel)?;
    let changed = after.changed_from(before);
    if changed.is_empty() {
        return Ok(before.clone());
    }
    if changed
        .iter()
        .any(|k| !matches!(*k, Setting::Effect | COLOUR))
        || (changed.contains(&COLOUR) && !matches!(mode, 3 | 6))
    {
        return Err(Error::OtherModel);
    }
    let frame = colour(mode, rgb)?;
    let h = open(id)?;
    if mode != 0 {
        transfer(&h, wrap(&[3, 3, 0, 1, 5, 1]))?;
    }
    transfer(&h, frame)?;
    state(Origin::Remembered, mode, rgb).confirm(before, after)
}

#[test]
fn avnera_ignores_padding_but_requires_matching_command_and_checksum() {
    for mode in [0, 3, 4, 6] {
        let q = colour(mode, Rgb(9, 8, 7)).unwrap();
        assert_eq!(xor(&q[13..=25]), 0);
        assert_eq!(&q[26..], &[0; 38]);
        let mut response = q;
        response[..10].copy_from_slice(&[255, 27, 5, 254, 2, 4, 31, 20, 2, 154]);
        response[60] = 253;
        assert!(confirmed(&q, &response));
        assert!(!confirmed(&q, &response[..63]));
        response[25] ^= 1;
        assert!(!confirmed(&q, &response));
    }
    assert!(colour(255, Rgb(0, 0, 0)).is_err());
}
