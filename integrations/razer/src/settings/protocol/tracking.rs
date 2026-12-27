//! A tracking-distance write selects symmetric operation. The asymmetric
//! pair uses a separate store. No getter for the active mode is known.
use super::{Fault, Reply, Session, confirm, optional, status};
use ngine_core::device::{Error, Input, Setting, Settings, Unit};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) struct Tracking {
    symmetric: u8,
    pair: Option<(u8, u8)>,
}

impl Tracking {
    fn query(pid: u16, session: &mut Session) -> Reply<Self> {
        if !matches!(pid, 0x00b8 | 0x00c1) {
            return Err(Fault::Refused);
        }
        let d = session.get(31, (11, 0x85), &[0; 5], 5)?;
        if d[..5] == [0; 5] || d[2] > 2 {
            return Err(Fault::Refused);
        }
        let pair = (pid == 0x00c1 && d[3] <= 25 && d[4] < d[3]).then_some((d[3], d[4]));
        Ok(Self {
            symmetric: d[2],
            pair,
        })
    }

    pub(super) fn read(pid: u16, session: &mut Session) -> Result<Option<Self>, Error> {
        optional(Self::query(pid, session))
    }

    pub(super) fn describe(self, mut settings: Settings) -> Settings {
        let range = |n: u8, min, max| Input::range(u32::from(n) + 1, min..=max, 1, Unit::Level);
        settings = settings.with(Setting::TrackingDistance, range(self.symmetric, 1, 3));
        if let Some((lift, land)) = self.pair {
            settings = settings
                .with(Setting::LiftOff, range(lift, 2, 26))
                .with(Setting::Landing, range(land, 1, 25));
        }
        settings
    }
    pub(super) fn apply(&mut self, settings: &Settings) {
        if let Some(n @ 1..=3) = settings.number(Setting::TrackingDistance) {
            self.symmetric = n as u8 - 1;
        }
        if self.pair.is_some()
            && let (Some(lift @ 2..=26), Some(land @ 1..=25)) = (
                settings.number(Setting::LiftOff),
                settings.number(Setting::Landing),
            )
        {
            self.pair = Some((lift as u8 - 1, land as u8 - 1));
        }
    }
    pub(super) fn write(self, previous: Self, pid: u16, session: &mut Session) -> Reply<()> {
        if self.pair != previous.pair {
            let (lift, land) = self.pair.ok_or(Fault::Refused)?;
            if pid != 0x00c1
                || previous.pair.is_none()
                || lift <= land
                || lift > 25
                || self.symmetric != previous.symmetric
            {
                return Err(Fault::Refused);
            }
            // Do not retry rejected writes or issue calibration commands.
            strict(session, 11, &[0, 4, 4, 1])?;
            strict(session, 5, &[0, 4, lift, land, 0, 0, 0, 0, 0, 0])?;
        } else {
            strict(session, 11, &[0, 4, 1, self.symmetric])?;
        }
        confirm(&self, || Self::query(pid, session))
    }
}

fn strict(session: &mut Session, op: u8, data: &[u8]) -> Reply<()> {
    match session.exchange(31, (11, op), data)?[0] {
        status::DONE => Ok(()),
        code => Err(super::refusal(code)),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::settings::protocol::{Report, Transport, checksum};
    struct Sensor([u8; 5], usize);
    impl Transport for Sensor {
        fn exchange(&mut self, q: &Report) -> Result<Report, Error> {
            self.1 += 1;
            let mut r = *q;
            r[0] = status::DONE;
            if q[7] == 0x85 {
                r[8..13].copy_from_slice(&self.0);
            }
            r[88] = checksum(&r);
            Ok(r)
        }
    }
    #[test]
    fn no_basilisk_probe_no_zero_probe_no_ack_only_success() {
        let mut dev = Sensor([0; 5], 0);
        assert_eq!(
            Tracking::read(0x0083, &mut Session { device: &mut dev }),
            Ok(None)
        );
        assert_eq!(dev.1, 0);
        assert_eq!(
            Tracking::read(0x00b8, &mut Session { device: &mut dev }),
            Ok(None)
        );
        dev.0 = [0, 0, 1, 14, 9];
        let mut session = Session { device: &mut dev };
        let old = Tracking::query(0x00c1, &mut session).unwrap();
        let invalid = Tracking {
            pair: Some((3, 4)),
            ..old
        };
        assert_eq!(
            invalid.write(old, 0x00c1, &mut session),
            Err(Fault::Refused)
        );
        let changed = Tracking {
            pair: Some((12, 8)),
            ..old
        };
        assert_eq!(
            changed.write(old, 0x00c1, &mut session),
            Err(Fault::Broken(Error::NotConfirmed))
        );
    }
}
