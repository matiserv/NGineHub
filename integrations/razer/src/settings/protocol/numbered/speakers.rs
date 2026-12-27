//! Presety sprzętowe. V2 X zamienia miejscami muzykę i film,
//! a przełączenie presetu potrafi w nim wyzerować własną krzywą.
use super::{Device, Session, err};
use ngine_core::{
    device::{Choice, Error, Input, Setting, Settings, Unit},
    t,
};

const PRO: u16 = 0x055a;
const V2: u16 = 0x055c;
const X: u16 = 0x055e;
const CUSTOM: u8 = 16;
const BANDS: [u16; 10] = [31, 63, 125, 250, 500, 1000, 2000, 4000, 8000, 16000];

pub(super) fn timeout(pid: u16) -> bool {
    matches!(pid, 0x054a | 0x0548 | PRO | V2)
}
pub(super) fn eq(pid: u16) -> bool {
    matches!(pid, PRO | V2 | X | 0x0570 | 0x05a2)
}

fn sleep_payload(seconds: u32) -> Result<[u8; 2], Error> {
    match seconds {
        900 | 1800 | 2700 => Ok((seconds as u16).to_be_bytes()),
        _ => Err(Error::UnexpectedReply),
    }
}

fn selector(pid: u16, value: u8) -> Option<[u8; 2]> {
    match (pid, value) {
        (PRO | X, 0) | (PRO | X | 0x0570 | 0x05a2, 1..=3) | (PRO | 0x0570 | 0x05a2, CUSTOM) => {
            Some([0, value])
        }
        (V2, 1..=3) => Some([1, value]),
        _ => None,
    }
}

fn preset(io: &mut Device) -> Result<u8, Error> {
    let pid = io.route.pid;
    let v = io.get(8, 2, &[0])?;
    match v {
        4 if pid == PRO => Ok(CUSTOM),
        CUSTOM => Ok(CUSTOM),
        0 if pid == V2 => Ok(0),
        _ if selector(pid, v).is_some() => Ok(v),
        _ => Err(Error::UnexpectedReply),
    }
}

fn curve(io: &mut Device, selected: u8) -> Result<[u8; 10], Error> {
    let reply = Session { device: io }
        .get(31, (8, 132), &[0; 11], 11)
        .map_err(err)?;
    if reply[0] != 0 || reply[1..11].iter().any(|v| *v > 24) {
        return Err(Error::UnexpectedReply);
    }
    if preset(io)? != selected {
        return Err(Error::ChangedMeanwhile);
    }
    Ok(reply[1..11].try_into().unwrap())
}

fn allow_preset(pid: u16, bands: &[u8; 10]) -> bool {
    pid != X || *bands == [12; 10]
}

pub(super) fn read(io: &mut Device, mut s: Settings) -> Result<Settings, Error> {
    let pid = io.route.pid;
    if timeout(pid) {
        let response = Session { device: io }.get(31, (7, 131), &[0; 2], 2);
        if let Ok(payload) = response {
            let seconds = u16::from_be_bytes([payload[0], payload[1]]) as u32;
            if sleep_payload(seconds).is_ok() {
                s = s.with(
                    Setting::SleepTime,
                    Input::range(seconds, 900..=2700, 900, Unit::SecondsOrOff),
                );
            }
        } else if pid == 0x054a {
            response.map_err(err)?;
        }
    }
    if !eq(pid) {
        return Ok(s);
    }
    let selected = preset(io)?;
    let bands = if io.route.clio() {
        [12; 10]
    } else {
        curve(io, selected)?
    };
    if allow_preset(pid, &bands) {
        let music = t!("razer.eq_music");
        let movie = t!("razer.eq_movie");
        let options = [
            (0, t!("razer.eq_default")),
            (1, t!("razer.eq_game")),
            (2, if pid == X { movie } else { music }),
            (3, if pid == X { music } else { movie }),
            (CUSTOM, t!("razer.eq_custom")),
        ];
        let choices = options
            .into_iter()
            .filter(|(id, _)| *id == selected || selector(pid, *id).is_some())
            .map(|(id, name)| (u32::from(id), name))
            .collect::<Vec<_>>();
        s = s.with(
            Setting::EqualiserPreset,
            Input::choice(selected.into(), &Choice::list(&choices)),
        );
    }
    if !io.route.clio() && selected == CUSTOM {
        for (freq, raw) in BANDS.into_iter().zip(bands) {
            s = s.with(
                Setting::EqualiserBand(freq),
                Input::range(raw.into(), 0..=24, 1, Unit::Level),
            );
        }
    }
    Ok(s)
}

pub(super) fn change(io: &mut Device, s: &Settings, key: Setting) -> Result<(), Error> {
    let pid = io.route.pid;
    let value = s.number(key).ok_or(Error::UnexpectedReply)?;
    match key {
        Setting::SleepTime if timeout(pid) => {
            let seconds = sleep_payload(value)?;
            Session { device: io }
                .set(31, (7, 3), &seconds)
                .map_err(err)
        }
        Setting::EqualiserPreset if eq(pid) => {
            let data = selector(
                pid,
                u8::try_from(value).map_err(|_| Error::UnexpectedReply)?,
            )
            .ok_or(Error::OtherModel)?;
            if pid == X {
                let selected = preset(io)?;
                if !allow_preset(pid, &curve(io, selected)?) {
                    return Err(Error::ChangedMeanwhile);
                }
            }
            Session { device: io }.set(31, (8, 2), &data).map_err(err)
        }
        Setting::EqualiserBand(_) if matches!(pid, PRO | V2 | X) => {
            if preset(io)? != CUSTOM {
                return Err(Error::ChangedMeanwhile);
            }
            let mut data = [0; 11];
            for (slot, freq) in data[1..].iter_mut().zip(BANDS) {
                *slot = s
                    .number(Setting::EqualiserBand(freq))
                    .filter(|n| *n <= 24)
                    .ok_or(Error::UnexpectedReply)? as u8;
            }
            Session { device: io }.set(31, (8, 4), &data).map_err(err)?;
            if curve(io, CUSTOM)? != data[1..] {
                return Err(Error::NotConfirmed);
            }
            Ok(())
        }
        _ => Err(Error::OtherModel),
    }
}

#[cfg(test)]
mod tests {
    use super::super::Route;
    use super::*;
    #[test]
    fn model_specific_bank_and_transaction_and_no_curve_erasure() {
        let mut query = [0; 90];
        query[1] = 31;
        query[5..10].copy_from_slice(&[2, 8, 2, 0, 3]);
        for (pid, tx, bank) in [(PRO, 31, 0), (V2, 31, 1), (X, 63, 0)] {
            query[8..10].copy_from_slice(&selector(pid, 3).unwrap());
            let packet = Route::for_pid(pid).unwrap().packet(&query, 5).unwrap();
            assert_eq!(packet[2], tx);
            assert_eq!(packet[9..11], [bank, 3]);
        }
        assert_eq!(selector(V2, 0), None);
        assert_eq!(selector(X, CUSTOM), None);
        assert_eq!(selector(PRO, CUSTOM), Some([0, 16]));
        assert!(!allow_preset(X, &[11; 10]));
        assert!(allow_preset(X, &[12; 10]));
        assert!(allow_preset(V2, &[11; 10]));
        assert!(selector(0x054a, 3).is_none());
    }
    #[test]
    fn inactivity_is_a_discrete_big_endian_timer() {
        assert_eq!(sleep_payload(900), Ok([3, 132]));
        assert_eq!(sleep_payload(2700), Ok([10, 140]));
        assert!(sleep_payload(0).is_err());
        assert!(sleep_payload(1200).is_err());
        assert!(!timeout(X));
    }
}
