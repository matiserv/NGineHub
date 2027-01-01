//! Wysyłanie i odbieranie raportów. Pierwszy bajt to zawsze numer raportu,
//! a zero oznacza raport bez numeru.

use std::{thread::sleep, time::Duration};

use ngine_core::{
    device::Error,
    hid::{self, HidDevice},
};

pub trait Port {
    fn send_feature(&mut self, report: &[u8]) -> Result<(), Error>;
    /// Czyta raport o podanym numerze i długości.
    fn feature(&mut self, id: u8, length: usize) -> Result<Vec<u8>, Error>;
    fn send_output(&mut self, report: &[u8]) -> Result<(), Error>;
    /// `None` oznacza, że w podanym czasie nic nie przyszło.
    fn input(&mut self, wait: Duration) -> Result<Option<Vec<u8>>, Error>;
    /// Live key pressure must not be added to the device trace.
    fn pressure(&mut self, wait: Duration) -> Result<Option<Vec<u8>>, Error> {
        self.input(wait)
    }
    fn pause(&mut self, time: Duration);
}

pub struct HidPort(pub HidDevice);

impl Port for HidPort {
    fn send_feature(&mut self, report: &[u8]) -> Result<(), Error> {
        hid::send(&self.0, report, true).map_err(|_| Error::Unavailable)
    }

    fn feature(&mut self, id: u8, length: usize) -> Result<Vec<u8>, Error> {
        let mut report = vec![0; length];
        report[0] = id;
        let received = self
            .0
            .get_feature_report(&mut report)
            .map_err(|_| Error::Unavailable)?;
        report.truncate(received);
        Ok(report)
    }

    fn send_output(&mut self, report: &[u8]) -> Result<(), Error> {
        hid::send(&self.0, report, false).map_err(|_| Error::Unavailable)
    }

    fn input(&mut self, wait: Duration) -> Result<Option<Vec<u8>>, Error> {
        let mut report = [0; 64];
        let received = self
            .0
            .read_timeout(&mut report, wait.as_millis() as i32)
            .map_err(|_| Error::Unavailable)?;
        Ok((received > 0).then(|| report[..received].to_vec()))
    }

    fn pressure(&mut self, wait: Duration) -> Result<Option<Vec<u8>>, Error> {
        let mut report = [0; 64];
        let received = self
            .0
            .read_key_travel(&mut report, wait.as_millis() as i32)
            .map_err(|_| Error::Unavailable)?;
        Ok((received > 0).then(|| report[..received].to_vec()))
    }

    fn pause(&mut self, time: Duration) {
        sleep(time);
    }
}
