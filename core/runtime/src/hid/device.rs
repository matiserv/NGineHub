//! Otwarte urządzenie HID. Każda operacja trafia do dziennika, więc raport
//! użytkownika pokazuje rozmowę z urządzeniem bez zmian w kodzie marki.

use std::sync::Mutex;
use std::time::Instant;

use hidapi::{DeviceInfo, HidError, HidResult};

use super::lent::{Held, Watched};
use crate::trace::{self, Kind, LinkId, Outcome, replay::Replay};

enum Source {
    Device(hidapi::HidDevice, Watched),
    /// Rozmowa z raportu, tylko w testach.
    Recording(Mutex<Replay>),
}

/// Ma te same metody co `hidapi::HidDevice`. Nowe marki używają tylko jego.
pub struct HidDevice {
    source: Source,
    link: LinkId,
    #[cfg(windows)]
    output: Option<usize>,
}

fn complete_write(sent: usize, all: usize) -> HidResult<()> {
    // hidapi 2.6.7 windows-native zwraca 0 przy synchronicznym sukcesie
    // WriteFile, a przy asynchronicznym może doliczyć dopełnienie raportu.
    if sent >= all || (cfg!(windows) && sent == 0) {
        Ok(())
    } else {
        Err(HidError::IncompleteSendError { sent, all })
    }
}

fn failed<T>(result: &HidResult<T>) -> Option<Outcome> {
    let error = result.as_ref().err()?;
    Some(Outcome::Failed(error.to_string()))
}

impl HidDevice {
    pub(super) fn new(
        device: hidapi::HidDevice,
        link: LinkId,
        watched: Watched,
        _path: &str,
    ) -> Self {
        Self {
            source: Source::Device(device, watched),
            link,
            #[cfg(windows)]
            output: super::win::output_length(_path),
        }
    }

    /// Urządzenie, które odpowiada tak jak w nagraniu. Inny raport niż nagrany
    /// kończy test.
    pub fn replay(recording: Replay) -> Self {
        Self {
            source: Source::Recording(Mutex::new(recording)),
            link: None,
            #[cfg(windows)]
            output: None,
        }
    }

    /// Ile nagranych operacji jeszcze zostało. Zero dla prawdziwego urządzenia.
    pub fn left(&self) -> usize {
        match &self.source {
            Source::Device(..) => 0,
            Source::Recording(recording) => recording.lock().unwrap().left(),
        }
    }

    /// Oddane urządzenie nie dostaje raportów. Nie zapisujemy tego jako błędu,
    /// bo to nie jest problem z urządzeniem.
    fn check(&self) -> HidResult<()> {
        match &self.source {
            Source::Device(_, watched) => watched.check(),
            Source::Recording(_) => Ok(()),
        }
    }

    /// Zgoda na wysłanie czegoś do urządzenia. Oddanie poczeka, aż to wyjdzie.
    fn enter(&self) -> HidResult<Option<Held<'_>>> {
        match &self.source {
            Source::Device(_, watched) => watched.enter().map(Some),
            Source::Recording(_) => Ok(None),
        }
    }

    fn put(
        &self,
        kind: Kind,
        report: &[u8],
        send: impl FnOnce(&hidapi::HidDevice) -> HidResult<()>,
    ) -> HidResult<()> {
        if matches!(self.source, Source::Device(..)) && crate::openrgb::native_write_blocked() {
            return Err(HidError::HidApiError {
                message: "OpenRGB owns the lighting device".into(),
            });
        }
        let _held = self.enter()?;
        let since = Instant::now();
        let result = match &self.source {
            Source::Device(device, _) => send(device),
            Source::Recording(recording) => {
                let sent = recording.lock().unwrap().send(kind, report);
                sent.map_err(|message| HidError::HidApiError { message })
            }
        };
        #[cfg(windows)]
        if let (Source::Device(_, watched), Kind::Write, Some(held)) = (&self.source, kind, _held) {
            watched.written(held, result.as_ref().err());
        }
        let outcome = failed(&result).unwrap_or(Outcome::Done);
        trace::record(self.link, kind, report, outcome, since);
        result
    }

    fn take(
        &self,
        kind: Kind,
        buffer: &mut [u8],
        receive: impl FnOnce(&hidapi::HidDevice, &mut [u8]) -> HidResult<usize>,
    ) -> HidResult<usize> {
        // Czekanie na raport niczego nie wysyła i bywa długie.
        let _held = if kind == Kind::Read {
            self.check()?;
            None
        } else {
            self.enter()?
        };
        let since = Instant::now();
        // Numer raportu, o który pytamy, bywa jedynym śladem po błędzie.
        let asked = buffer.first().copied().unwrap_or_default();
        let result = match &self.source {
            Source::Device(device, _) => receive(device, buffer),
            Source::Recording(recording) => {
                let received = recording.lock().unwrap().receive(kind);
                received
                    .map_err(|message| HidError::HidApiError { message })
                    .map(|data| {
                        let data = data.unwrap_or_default();
                        let length = data.len().min(buffer.len());
                        buffer[..length].copy_from_slice(&data[..length]);
                        length
                    })
            }
        };
        match &result {
            Ok(0) => trace::record(self.link, kind, &[], Outcome::Silent, since),
            Ok(length) => {
                let data = &buffer[..(*length).min(buffer.len())];
                trace::record(self.link, kind, data, Outcome::Done, since);
            }
            Err(_) => {
                let outcome = failed(&result).expect("an error");
                let data = [asked];
                let data = if kind == Kind::GetFeature {
                    &data[..]
                } else {
                    &[]
                };
                trace::record(self.link, kind, data, outcome, since);
            }
        }
        result
    }

    pub fn write(&self, report: &[u8]) -> HidResult<usize> {
        let mut written = report.len();
        self.put(Kind::Write, report, |device| {
            #[cfg(windows)]
            if self.output.is_some_and(|max| report.len() > max) {
                return Err(HidError::IncompleteSendError {
                    sent: 0,
                    all: report.len(),
                });
            }
            written = device.write(report)?;
            complete_write(written, report.len())
        })?;
        Ok(written)
    }

    pub fn send_feature_report(&self, report: &[u8]) -> HidResult<()> {
        self.put(Kind::SetFeature, report, |device| {
            device.send_feature_report(report)
        })
    }

    /// Pierwszy bajt bufora to numer raportu, o który pytamy.
    pub fn get_feature_report(&self, buffer: &mut [u8]) -> HidResult<usize> {
        self.take(Kind::GetFeature, buffer, |device, buffer| {
            device.get_feature_report(buffer)
        })
    }

    /// Zero oznacza, że w podanym czasie nic nie przyszło.
    pub fn read_timeout(&self, buffer: &mut [u8], milliseconds: i32) -> HidResult<usize> {
        self.take(Kind::Read, buffer, |device, buffer| {
            device.read_timeout(buffer, milliseconds)
        })
    }

    /// Stan gałek i przycisków kontrolera. Przychodzi setki razy na sekundę,
    /// więc wyparłby z dziennika wszystko inne, a niczego by nie wyjaśnił.
    pub fn read_pad(&self, buffer: &mut [u8], milliseconds: i32) -> HidResult<usize> {
        self.check()?;
        match &self.source {
            Source::Device(device, _) => device.read_timeout(buffer, milliseconds.clamp(0, 50)),
            Source::Recording(_) => self.read_timeout(buffer, milliseconds),
        }
    }

    /// Raporty nacisku mogą ujawnić wpisywany tekst. Nigdy nie zapisujemy
    /// ich w dzienniku ani w historii konfiguracji.
    pub fn read_key_travel(&self, buffer: &mut [u8], milliseconds: i32) -> HidResult<usize> {
        self.check()?;
        match &self.source {
            Source::Device(device, _) => device.read_timeout(buffer, milliseconds.clamp(0, 50)),
            Source::Recording(_) => Err(HidError::HidApiErrorEmpty),
        }
    }

    /// Raport Input na żądanie. Pod Windows ten sam odczyt wykonuje Requests.
    #[cfg(target_os = "linux")]
    pub fn get_input_report(&self, buffer: &mut [u8]) -> HidResult<usize> {
        self.take(Kind::Read, buffer, |device, buffer| {
            device.get_input_report(buffer)
        })
    }

    pub fn get_report_descriptor(&self, buffer: &mut [u8]) -> HidResult<usize> {
        match &self.source {
            Source::Device(device, _) => device.get_report_descriptor(buffer),
            Source::Recording(_) => Err(HidError::HidApiErrorEmpty),
        }
    }

    pub fn get_device_info(&self) -> HidResult<DeviceInfo> {
        match &self.source {
            Source::Device(device, _) => device.get_device_info(),
            Source::Recording(_) => Err(HidError::HidApiErrorEmpty),
        }
    }
}

/// Raporty wejściowe pobierane na żądanie. W Windows nie ma ich w `hidapi`,
/// stąd drugi uchwyt. Nie prosi o prawa dostępu, więc nikomu nie przeszkadza.
#[cfg(windows)]
pub struct Requests {
    file: std::fs::File,
    link: LinkId,
    watched: Watched,
}

#[cfg(windows)]
impl Requests {
    pub fn open(path: &str) -> std::io::Result<Self> {
        Self::open_checked(path, None)
    }

    pub fn open_checked(path: &str, expected: Option<&str>) -> std::io::Result<Self> {
        use std::os::windows::fs::OpenOptionsExt;
        const SHARE_READ_AND_WRITE: u32 = 3;
        let watched = Watched::new(path, expected).map_err(std::io::Error::other)?;
        let held = watched.enter().map_err(std::io::Error::other)?;
        let file = std::fs::OpenOptions::new()
            .access_mode(0)
            .share_mode(SHARE_READ_AND_WRITE)
            .open(path)?;
        watched
            .confirm(super::instance_for_hid(path).as_deref(), expected)
            .map_err(std::io::Error::other)?;
        let link = super::link(path);
        drop(held);
        Ok(Self {
            file,
            link,
            watched,
        })
    }

    /// Pierwszy bajt bufora to numer raportu, o który pytamy.
    pub fn input(&self, report: &mut [u8]) -> std::io::Result<()> {
        use std::os::windows::io::AsRawHandle;
        use windows::Win32::Devices::HumanInterfaceDevice::HidD_GetInputReport;
        use windows::Win32::Foundation::HANDLE;
        let _held = self.watched.enter().map_err(std::io::Error::other)?;
        let since = Instant::now();
        // SAFETY: bufor i uchwyt żyją do końca wywołania, a długość jest bufora.
        let received = unsafe {
            HidD_GetInputReport(
                HANDLE(self.file.as_raw_handle()),
                report.as_mut_ptr().cast(),
                report.len() as u32,
            )
        };
        if received {
            trace::polled(self.link, report, Outcome::Done, since);
            return Ok(());
        }
        let error = std::io::Error::last_os_error();
        let outcome = Outcome::Failed(error.to_string());
        trace::polled(self.link, &[], outcome, since);
        Err(error)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_partial_hid_report_is_not_a_completed_write() {
        assert!(matches!(
            complete_write(3, 5),
            Err(HidError::IncompleteSendError { sent: 3, all: 5 })
        ));
        assert!(complete_write(5, 5).is_ok());
        assert_eq!(complete_write(0, 5).is_ok(), cfg!(windows));
        #[cfg(windows)]
        assert!(complete_write(64, 5).is_ok());
    }

    #[test]
    fn a_recorded_device_answers_like_the_real_one() {
        let report =
            "[traffic 1234:5678#1]\n-3 > 0.1 01 02 +1\n-2 < 1.0 01 AA\n-1 <f 1.0 07 ! gone";
        let device = HidDevice::replay(Replay::from_report(report, "1234:5678").unwrap());
        assert_eq!(device.write(&[1, 2, 0]).unwrap(), 3);
        let mut buffer = [0; 8];
        assert_eq!(device.read_timeout(&mut buffer, 100).unwrap(), 2);
        assert_eq!(buffer[..2], [1, 0xaa]);
        assert_eq!(device.read_timeout(&mut buffer, 100).unwrap(), 0);
        buffer[0] = 7;
        let error = device.get_feature_report(&mut buffer).unwrap_err();
        assert!(error.to_string().contains("gone"));
        assert_eq!(device.left(), 0);
    }
}
