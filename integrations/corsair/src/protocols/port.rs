//! Raporty HID kolekcji producenta. Długości podaje sam Windows, bo Corsair ma
//! raporty od 64 do 1024 bajtów i nie zależą one tylko od modelu.

use std::{thread::sleep, time::Duration};

use ngine_core::{
    adapters::UsbInstance,
    device::Error,
    hid::{self, HidDevice},
};
use windows::{
    Win32::{
        Devices::HumanInterfaceDevice::{
            HIDP_CAPS, HIDP_STATUS_SUCCESS, HidD_FreePreparsedData, HidD_GetPreparsedData,
            HidP_GetCaps, PHIDP_PREPARSED_DATA,
        },
        Foundation::HANDLE,
        Storage::FileSystem::{
            CreateFileW, FILE_FLAGS_AND_ATTRIBUTES, FILE_SHARE_READ, FILE_SHARE_WRITE,
            OPEN_EXISTING,
        },
    },
    core::HSTRING,
};

/// Rozmowa z urządzeniem. Testy podstawiają urządzenie w pamięci.
pub trait Port {
    /// Tyle bajtów danych mieści raport wyjściowy, bez swojego numeru.
    fn room(&self) -> usize;
    /// Numer zero oznacza raport bez numeru.
    fn send(&mut self, number: u8, data: &[u8]) -> Result<(), Error>;
    /// Raport z numerem na początku, a bez numeru same dane. `None` oznacza,
    /// że w podanym czasie nic nie przyszło.
    fn receive(&mut self, wait: Duration) -> Result<Option<Vec<u8>>, Error>;
    fn send_feature(&mut self, number: u8, data: &[u8]) -> Result<(), Error>;
    /// Same dane, bez numeru raportu.
    fn feature(&mut self, number: u8) -> Result<Vec<u8>, Error>;
    fn pause(&mut self, time: Duration);
}

/// Strona HID i funkcja kolekcji. `None`, gdy źródła podają tylko stronę.
pub type Usage = (u16, Option<u16>);

/// Długości najdłuższych raportów razem z bajtem numeru.
struct Lengths {
    input: usize,
    output: usize,
    feature: usize,
}

impl Lengths {
    fn of(device: &HidDevice) -> Option<Self> {
        use std::os::windows::io::{AsRawHandle, FromRawHandle, OwnedHandle};
        let info = device.get_device_info().ok()?;
        let path = HSTRING::from(info.path().to_str().ok()?);
        let mut caps = HIDP_CAPS::default();
        // SAFETY: uchwyt bez praw dostępu zamyka OwnedHandle, opis zwalniamy
        // raz, a struktura żyje do końca wywołania.
        let read = unsafe {
            let share = FILE_SHARE_READ | FILE_SHARE_WRITE;
            let plain = FILE_FLAGS_AND_ATTRIBUTES(0);
            let file = CreateFileW(&path, 0, share, None, OPEN_EXISTING, plain, None).ok()?;
            let file = OwnedHandle::from_raw_handle(file.0);
            let mut description = PHIDP_PREPARSED_DATA::default();
            if !HidD_GetPreparsedData(HANDLE(file.as_raw_handle()), &mut description) {
                return None;
            }
            let status = HidP_GetCaps(description, &mut caps);
            HidD_FreePreparsedData(description);
            status == HIDP_STATUS_SUCCESS
        };
        read.then(|| Self {
            input: caps.InputReportByteLength.into(),
            output: caps.OutputReportByteLength.into(),
            feature: caps.FeatureReportByteLength.into(),
        })
    }
}

struct Collection {
    device: HidDevice,
    lengths: Lengths,
}

impl Collection {
    /// Otwiera kolekcję dokładnie tego egzemplarza USB. Numer interfejsu różni
    /// się między źródłami, więc decyduje strona HID.
    fn open(
        usb: &UsbInstance,
        (page, usage): Usage,
        fits: fn(&Lengths) -> bool,
    ) -> Result<Self, Error> {
        let mut found = hid::instance_collections(usb.vid, usb.pid, &usb.id)?
            .into_iter()
            .filter(|info| info.usage_page() == page)
            .filter(|info| usage.is_none_or(|usage| usage == info.usage()))
            .filter_map(|info| {
                let device = hid::open_instance_path(info.path().to_str().ok()?, &usb.id).ok()?;
                let lengths = Lengths::of(&device)?;
                fits(&lengths).then_some(Self { device, lengths })
            });
        let first = found.next().ok_or(Error::Unavailable)?;
        match found.next() {
            Some(_) => Err(Error::Ambiguous),
            None => Ok(first),
        }
    }
}

pub struct HidPort {
    main: Collection,
    /// Kolekcja z raportami Feature, gdy leżą osobno.
    features: Option<Collection>,
}

impl HidPort {
    /// Nowsze urządzenia rozróżniamy po interfejsie i rzeczywistej długości
    /// wyjścia. Nie wolno trafić w kolekcję klawiatury, myszy ani multimediów.
    pub fn vendor(usb: &UsbInstance, interface: i32, room: usize) -> Result<Self, Error> {
        if super::rival() {
            return Err(Error::Unavailable);
        }
        let mut matches = hid::instance_collections(usb.vid, usb.pid, &usb.id)?
            .into_iter()
            .filter(|info| info.interface_number() == interface && info.usage_page() >= 0xff00)
            .filter_map(|info| {
                let device = hid::open_instance_path(info.path().to_str().ok()?, &usb.id).ok()?;
                let lengths = Lengths::of(&device)?;
                (lengths.output == room + 1).then_some(Collection { device, lengths })
            });
        let main = matches.next().ok_or(Error::Unavailable)?;
        if matches.next().is_some() {
            return Err(Error::Ambiguous);
        }
        Ok(Self {
            main,
            features: None,
        })
    }

    pub fn product(&self) -> Result<String, Error> {
        self.main
            .device
            .get_device_info()
            .ok()
            .and_then(|info| info.product_string().map(str::to_owned))
            .ok_or(Error::OtherModel)
    }

    pub fn open(usb: &UsbInstance, main: Usage, features: Option<Usage>) -> Result<Self, Error> {
        Ok(Self {
            main: Collection::open(usb, main, |lengths| lengths.output > 1)?,
            // Nie każdy wariant ma tę kolekcję, a reszta działa bez niej.
            features: features
                .and_then(|place| Collection::open(usb, place, |sizes| sizes.feature > 1).ok()),
        })
    }

    fn with_features(&self) -> &Collection {
        self.features.as_ref().unwrap_or(&self.main)
    }
}

fn numbered(number: u8, data: &[u8]) -> Vec<u8> {
    [&[number], data].concat()
}

impl Port for HidPort {
    fn room(&self) -> usize {
        self.main.lengths.output - 1
    }

    /// Krótszy raport hidapi dopełnia zerami, a dłuższy po cichu by obciął.
    fn send(&mut self, number: u8, data: &[u8]) -> Result<(), Error> {
        if super::rival() || data.len() > self.room() {
            return Err(Error::Unavailable);
        }
        hid::send(&self.main.device, &numbered(number, data), false).map_err(|_| Error::Unavailable)
    }

    fn receive(&mut self, wait: Duration) -> Result<Option<Vec<u8>>, Error> {
        let mut report = vec![0; self.main.lengths.input.max(1)];
        let received = self
            .main
            .device
            .read_timeout(&mut report, wait.as_millis() as i32)
            .map_err(|_| Error::Unavailable)?;
        report.truncate(received);
        Ok((received > 0).then_some(report))
    }

    fn send_feature(&mut self, number: u8, data: &[u8]) -> Result<(), Error> {
        let collection = self.with_features();
        if super::rival() || collection.lengths.feature <= data.len() {
            return Err(Error::Unavailable);
        }
        hid::send(&collection.device, &numbered(number, data), true).map_err(|_| Error::Unavailable)
    }

    fn feature(&mut self, number: u8) -> Result<Vec<u8>, Error> {
        let collection = self.with_features();
        let mut report = vec![0; collection.lengths.feature.max(1)];
        report[0] = number;
        let received = collection
            .device
            .get_feature_report(&mut report)
            .map_err(|_| Error::Unavailable)?;
        if received == 0 || report[0] != number {
            return Err(Error::UnexpectedReply);
        }
        report.truncate(received);
        Ok(report.split_off(1))
    }

    fn pause(&mut self, time: Duration) {
        sleep(time);
    }
}
