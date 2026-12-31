//! E1, direct and via VXD02. The receiver can also pair with other mice.
use super::{Family, sheet, verified_edits};
use ngine_core::{
    device::{Battery, Choice, Error, Identity, Input, Setting as S, Settings, Unit},
    protocols::{
        mouse,
        reports::{Place, Port},
    },
};
use std::time::Duration;

pub struct E1 {
    /// VXD02 reaches 4000 Hz, the cable 1000 Hz.
    pub radio: bool,
}

const RATES: [(u32, u8); 4] = [(500, 1), (1000, 2), (2000, 3), (4000, 4)];

fn reply(r: &[u8], op: u8, length: u8, write: bool) -> Result<&[u8], Error> {
    let tag = if write { 3 } else { 1 };
    if r.len() != 64 || r[..5] != [14, 165, op, tag, length] || (write && r[5] != 1) {
        return Err(Error::UnexpectedReply);
    }
    r.get(5..5 + length as usize).ok_or(Error::UnexpectedReply)
}

fn exchange(port: &mut dyn Port, op: u8, read_len: u8, args: &[u8]) -> Result<Vec<u8>, Error> {
    let mut request = [0; 64];
    let write = read_len == 0;
    request[..5].copy_from_slice(&[
        14,
        165,
        op,
        if write { 2 } else { 1 },
        if write { args.len() as u8 } else { read_len },
    ]);
    request[5..5 + args.len()].copy_from_slice(args);
    // A competing reader can leave a stale reply. Only retry reads.
    for _ in 0..if write { 1 } else { 2 } {
        port.send_feature(&request)?;
        port.pause(Duration::from_millis(100));
        let r = port.feature(14, 64)?;
        if let Ok(data) = reply(&r, op, if write { 1 } else { read_len }, write) {
            if op == 4 && !write && data.first() != args.first() {
                continue;
            }
            return Ok(data.to_vec());
        }
    }
    Err(if write {
        Error::NotConfirmed
    } else {
        Error::UnexpectedReply
    })
}
fn identify(port: &mut dyn Port) -> Result<(), Error> {
    if port.feature_size(14) != Some(64) || exchange(port, 10, 2, &[])? != [16, 16] {
        return Err(Error::OtherModel);
    }
    Ok(())
}
fn power(port: &mut dyn Port) -> Result<Option<Battery>, Error> {
    let steps = exchange(port, 11, 1, &[])?[0];
    if steps > 20 {
        return Ok(None);
    }
    let charging = match exchange(port, 16, 1, &[])
        .ok()
        .and_then(|r| r.first().copied())
    {
        Some(0) => Some(false),
        Some(1) => Some(true),
        _ => None,
    };
    Ok(Some(Battery {
        percent: steps * 5,
        charging,
    }))
}
fn stage(port: &mut dyn Port, index: u8) -> Result<u32, Error> {
    let r = exchange(port, 4, 3, &[index])?;
    let dpi = u16::from_le_bytes([r[1], r[2]]) as u32;
    if !(100..=26000).contains(&dpi) || !dpi.is_multiple_of(50) {
        return Err(Error::UnexpectedReply);
    }
    Ok(dpi)
}

impl E1 {
    fn rate(&self, port: &mut dyn Port) -> Result<Input, Error> {
        let code = exchange(port, 7, 1, &[])?[0];
        let hertz = mouse::rate_from_code(&RATES, code).ok_or(Error::UnexpectedReply)?;
        // Standard tracking (2 and 4) stops at 1000 Hz. Leave the mode alone.
        let competitive = matches!(exchange(port, 8, 1, &[])?[0], 1 | 3);
        let highest = if self.radio && competitive {
            4000
        } else {
            1000
        };
        let offered: Vec<_> = mouse::RATES
            .into_iter()
            .filter(|(rate, _)| (500..=highest).contains(rate))
            .collect();
        Ok(Input::choice(hertz, &Choice::list(&offered)))
    }
}

/// Starsze modele. Czytamy tylko baterię, bo reszty ustawień nikt nie sprawdził.
pub struct Basic;

impl Family for Basic {
    fn place(&self) -> Place {
        E1 { radio: false }.place()
    }
    fn read(&self, port: &mut dyn Port) -> Result<Settings, Error> {
        power(port)?
            .map(|battery| sheet(Some(battery)))
            .ok_or(Error::UnexpectedReply)
    }
}

impl Family for E1 {
    fn place(&self) -> Place {
        Place {
            interface: None,
            usages: &[(0xff05, Some(1))],
        }
    }
    fn battery(&self, port: &mut dyn Port) -> Result<Option<Battery>, Error> {
        identify(port)?;
        power(port)
    }
    fn read(&self, port: &mut dyn Port) -> Result<Settings, Error> {
        identify(port)?;
        let mut s = sheet(power(port).ok().flatten());
        s.identity = Identity::Own("vaxee:1010".into());
        s.own_name = Some("VAXEE E1 Wireless");
        if let Ok(rate) = self.rate(port) {
            s = s.with(S::PollingRate, rate);
        }
        let active = exchange(port, 2, 1, &[])?[0];
        let enabled = exchange(port, 3, 4, &[])?;
        if enabled != [1; 4] || !(1..=4).contains(&active) {
            return Ok(s);
        }
        for i in 1..=4 {
            s = s.with(S::DpiStage(i), mouse::dpi(stage(port, i)?, 100..=26000, 50));
        }
        Ok(s.with(
            S::ActiveDpiStage,
            Input::range(active.into(), 1..=4, 1, Unit::Level),
        ))
    }
    fn write(&self, port: &mut dyn Port, before: &Settings, draft: &Settings) -> Result<(), Error> {
        let now = self.read(port)?;
        let edits = verified_edits(&now, before, draft)?;
        // Missing when some stages are off. The polling rate still works then.
        let active = draft.number(S::ActiveDpiStage).map(|level| level as u8);
        let mut apply = edits.contains(&S::ActiveDpiStage);
        for key in edits {
            match key {
                S::DpiStage(i) => {
                    let value = draft.number(key).ok_or(Error::UnexpectedReply)?;
                    let [lo, hi] = (value as u16).to_le_bytes();
                    identify(port)?;
                    exchange(port, 4, 0, &[i, lo, hi])?;
                    if stage(port, i)? != value {
                        return Err(Error::NotConfirmed);
                    }
                    apply |= active == Some(i);
                }
                S::ActiveDpiStage => {}
                S::PollingRate => {
                    let code = draft
                        .number(key)
                        .and_then(|hertz| mouse::rate_code(&RATES, hertz))
                        .ok_or(Error::UnexpectedReply)?;
                    identify(port)?;
                    exchange(port, 7, 0, &[code])?;
                }
                _ => return Err(Error::Unavailable),
            }
        }
        if apply {
            identify(port)?;
            exchange(port, 2, 0, &[active.ok_or(Error::Unavailable)?])?;
        }
        Ok(())
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn readback_rejects_stale_commands_truncation_and_negative_ack() {
        let mut packet = [0; 64];
        packet[..6].copy_from_slice(&[14, 165, 2, 1, 1, 4]);
        assert_eq!(reply(&packet, 2, 1, false).unwrap(), [4]);
        assert!(reply(&packet, 11, 1, false).is_err());
        assert!(reply(&packet[..6], 2, 1, false).is_err());
        assert!(reply(&packet, 2, 1, true).is_err());
        packet[3] = 3;
        packet[5] = 0;
        assert!(reply(&packet, 2, 1, true).is_err());
        packet[5] = 1;
        assert!(reply(&packet, 2, 1, true).is_ok());
    }
    /// Odpowiada wartością zapisaną pod numerem polecenia.
    struct Mouse {
        rate: u8,
        mode: u8,
        asked: u8,
    }
    impl Port for Mouse {
        fn send_feature(&mut self, report: &[u8]) -> Result<(), Error> {
            assert_eq!(report[3], 1, "sam odczyt odpytywania");
            self.asked = report[2];
            Ok(())
        }
        fn feature(&mut self, _: u8, length: usize) -> Result<Vec<u8>, Error> {
            let value = match self.asked {
                7 => self.rate,
                8 => self.mode,
                other => panic!("nieznane polecenie {other}"),
            };
            let mut packet = vec![0; length];
            packet[..6].copy_from_slice(&[14, 165, self.asked, 1, 1, value]);
            Ok(packet)
        }
        fn send_output(&mut self, _: &[u8]) -> Result<(), Error> {
            unreachable!()
        }
        fn input(&mut self, _: u8, _: Duration) -> Result<Option<Vec<u8>>, Error> {
            unreachable!()
        }
        fn pause(&mut self, _: Duration) {}
    }
    #[test]
    fn fast_polling_needs_the_receiver_and_the_competitive_mode() {
        for (radio, mode, highest) in [(true, 1, 4000), (true, 2, 1000), (false, 3, 1000)] {
            let mut mouse = Mouse {
                rate: 2,
                mode,
                asked: 0,
            };
            let input = E1 { radio }.rate(&mut mouse).unwrap();
            let Input::Choice { selected, options } = input else {
                panic!("odpytywanie nie jest listą");
            };
            assert_eq!(selected, 1000);
            assert_eq!(options.last().unwrap().value, highest);
        }
    }
}
