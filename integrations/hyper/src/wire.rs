//! Rozmowa z jednym interfejsem HID, w której każdy krok czeka na poprzedni.
//! Zapis do pamięci urządzenia potrzebuje kolejności i potwierdzeń.

use std::ffi::c_void;
use std::fs::{File, OpenOptions};
use std::os::windows::fs::OpenOptionsExt;
use std::os::windows::io::AsRawHandle;
use std::time::{Duration, Instant};

use ngine_core::device::Error;
use ngine_core::hid::HidDevice;
use windows::Win32::Devices::HumanInterfaceDevice::HidD_GetInputReport;
use windows::Win32::Foundation::HANDLE;

use crate::protocol::Packet;

/// Najdłuższy raport funkcji, jakiego używa HyperX (Alloy FPS RGB).
const LONGEST: usize = 264;

/// Praca zlecona wątkowi, który trzyma urządzenie.
pub type Job = Box<dyn FnOnce(&mut dyn Wire) + Send>;

/// Interfejs, do którego trafia praca.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Port {
    Control,
    /// Niektóre mikrofony mają osobny kontroler diod.
    Lights,
}

pub trait Wire {
    fn send(&mut self, packet: &Packet) -> Result<(), Error>;

    /// Następny raport albo `None` po upływie czasu.
    fn receive(&mut self, patience: Duration) -> Result<Option<Vec<u8>>, Error>;

    /// Raport funkcji o podanym numerze. Numer zostaje na początku.
    fn feature(&mut self, id: u8, length: usize) -> Result<Vec<u8>, Error>;

    /// Raport wejściowy pobrany na żądanie, a nie przysłany przez urządzenie.
    fn input(&mut self, id: u8, length: usize) -> Result<Vec<u8>, Error>;

    fn pause(&mut self, time: Duration);
}

impl dyn Wire + '_ {
    /// Czeka na raport, który pasuje. Pozostałe to zdarzenia i cudze odpowiedzi.
    pub fn expect<T>(
        &mut self,
        patience: Duration,
        mut matching: impl FnMut(&[u8]) -> Option<T>,
    ) -> Result<T, Error> {
        let deadline = Instant::now() + patience;
        loop {
            let left = deadline.saturating_duration_since(Instant::now());
            let Some(report) = self.receive(left)? else {
                return Err(Error::Unavailable);
            };
            if let Some(found) = matching(&report) {
                return Ok(found);
            }
            if left.is_zero() {
                return Err(Error::Unavailable);
            }
        }
    }
}

impl Wire for HidDevice {
    fn send(&mut self, packet: &Packet) -> Result<(), Error> {
        crate::hid::send(self, packet).map_err(|_| Error::Unavailable)
    }

    fn receive(&mut self, patience: Duration) -> Result<Option<Vec<u8>>, Error> {
        let mut report = [0; 256];
        let patience = i32::try_from(patience.as_millis()).unwrap_or(i32::MAX);
        let length = self
            .read_timeout(&mut report, patience)
            .map_err(|_| Error::Unavailable)?;
        Ok((length > 0).then(|| report[..length].to_vec()))
    }

    fn feature(&mut self, id: u8, length: usize) -> Result<Vec<u8>, Error> {
        let mut report = [0; LONGEST];
        report[0] = id;
        let read = self
            .get_feature_report(&mut report[..length])
            .map_err(|_| Error::Unavailable)?;
        Ok(report[..read.min(length)].to_vec())
    }

    /// Biblioteka HID nie ma tego żądania w Windows, więc wysyłamy je
    /// własnym uchwytem do tej samej ścieżki.
    fn input(&mut self, id: u8, length: usize) -> Result<Vec<u8>, Error> {
        let info = self.get_device_info().map_err(|_| Error::Unavailable)?;
        let path = info.path().to_str().map_err(|_| Error::Unavailable)?;
        let device = open_for_requests(path).map_err(|_| Error::Unavailable)?;
        let mut report = vec![0; length];
        report[0] = id;
        // Bufor i uchwyt żyją do końca wywołania, a długość jest jego.
        let received = unsafe {
            HidD_GetInputReport(
                HANDLE(device.as_raw_handle()),
                report.as_mut_ptr().cast::<c_void>(),
                length as u32,
            )
        };
        received.then_some(report).ok_or(Error::Unavailable)
    }

    fn pause(&mut self, time: Duration) {
        std::thread::sleep(time);
    }
}

/// Uchwyt bez prawa odczytu i zapisu wystarcza do żądań i nikomu nie
/// przeszkadza.
fn open_for_requests(path: &str) -> std::io::Result<File> {
    const SHARE_READ_AND_WRITE: u32 = 3;
    OpenOptions::new()
        .access_mode(0)
        .share_mode(SHARE_READ_AND_WRITE)
        .open(path)
}

#[cfg(test)]
pub mod fake {
    use super::*;
    use std::collections::VecDeque;

    /// Aktualizacja, przywracanie ustawień fabrycznych i mapa klawiszy.
    /// Żaden zapis sprawdzany w testach nie może od nich zacząć raportu.
    const FORBIDDEN: [&[u8]; 7] = [
        &[0xDF],
        &[0xA0],
        &[0xA1],
        &[0x10, 0x02],
        &[0x66, 0x1E],
        &[0x04, 0xFD],
        &[0x07, 0x03],
    ];

    type Answers = Box<dyn FnMut(&Packet) -> Vec<Vec<u8>> + Send>;

    /// Urządzenie z testu: zapisuje, co dostało, i odpowiada według skryptu.
    /// Odpowiedź na raport funkcji trafia do kolejki `feature`.
    pub struct FakeWire {
        pub sent: Vec<Packet>,
        answers: Answers,
        replies: VecDeque<Vec<u8>>,
    }

    impl FakeWire {
        pub fn new(answers: impl FnMut(&Packet) -> Vec<Vec<u8>> + Send + 'static) -> Self {
            Self {
                sent: vec![],
                answers: Box::new(answers),
                replies: VecDeque::new(),
            }
        }

        pub fn bytes(&self) -> Vec<&[u8]> {
            self.sent.iter().map(Packet::bytes).collect()
        }
    }

    impl Wire for FakeWire {
        fn send(&mut self, packet: &Packet) -> Result<(), Error> {
            let bytes = packet.bytes();
            let command = bytes.strip_prefix(&[0]).unwrap_or(bytes);
            assert!(!FORBIDDEN.iter().any(|start| command.starts_with(start)));
            self.sent.push(packet.clone());
            self.replies.extend((self.answers)(packet));
            Ok(())
        }

        fn receive(&mut self, _: Duration) -> Result<Option<Vec<u8>>, Error> {
            Ok(self.replies.pop_front())
        }

        fn feature(&mut self, _: u8, _: usize) -> Result<Vec<u8>, Error> {
            self.replies.pop_front().ok_or(Error::Unavailable)
        }

        fn input(&mut self, _: u8, _: usize) -> Result<Vec<u8>, Error> {
            self.replies.pop_front().ok_or(Error::Unavailable)
        }

        fn pause(&mut self, _: Duration) {}
    }
}
