//! G400s (C24C) używa transferu vendor USB. Nie przechwytujemy interfejsu
//! HID i nie instalujemy WinUSB. Dostęp tylko przez już działający WinUSB.
use super::{Choice, DPI, Error, Input, Origin, SAMPLES, Settings, Storage, hid, t};
use std::fs::{File, OpenOptions};
use std::os::windows::{fs::OpenOptionsExt, io::AsRawHandle};
use windows::Win32::{
    Devices::Usb::{
        GUID_DEVINTERFACE_USB_DEVICE, USB_INTERFACE_DESCRIPTOR, WINUSB_INTERFACE_HANDLE,
        WINUSB_SETUP_PACKET, WinUsb_ControlTransfer, WinUsb_Free, WinUsb_GetAssociatedInterface,
        WinUsb_Initialize, WinUsb_QueryInterfaceSettings,
    },
    Foundation::HANDLE,
    Storage::FileSystem::FILE_FLAG_OVERLAPPED,
};

struct Handle(WINUSB_INTERFACE_HANDLE);
impl Drop for Handle {
    fn drop(&mut self) {
        // SAFETY: wyłącznie uchwyty utworzone w open, po zakończeniu transferu.
        let _ = unsafe { WinUsb_Free(self.0) };
    }
}
struct Port {
    associated: Option<Handle>,
    root: Handle,
    _file: File,
}
impl Port {
    fn open(path: &str) -> Option<Self> {
        let file = OpenOptions::new()
            .read(true)
            .write(true)
            .custom_flags(FILE_FLAG_OVERLAPPED.0)
            .open(path)
            .ok()?;
        let mut raw = WINUSB_INTERFACE_HANDLE::default();
        // SAFETY: uchwyt pliku żyje dłużej niż oba interfejsy WinUSB.
        unsafe { WinUsb_Initialize(HANDLE(file.as_raw_handle()), &mut raw).ok()? }
        let mut usb = Self {
            root: Handle(raw),
            associated: None,
            _file: file,
        };
        let settings = |handle| -> Option<u8> {
            let mut info = USB_INTERFACE_DESCRIPTOR::default();
            // SAFETY: aktualny interfejs i pełny bufor deskryptora.
            unsafe { WinUsb_QueryInterfaceSettings(handle, 0, &mut info).ok()? }
            Some(info.bInterfaceNumber)
        };
        match settings(raw)? {
            1 => (),
            0 => {
                let mut other = WINUSB_INTERFACE_HANDLE::default();
                // SAFETY: raw pozostaje własnością usb.root.
                unsafe { WinUsb_GetAssociatedInterface(raw, 0, &mut other).ok()? }
                usb.associated = Some(Handle(other));
                if settings(other)? != 1 {
                    return None;
                }
            }
            _ => return None,
        }
        Some(usb)
    }
}

fn request(dpi: u32) -> Result<WINUSB_SETUP_PACKET, Error> {
    let pos = SAMPLES
        .iter()
        .position(|v| u32::from(*v) == dpi)
        .ok_or(Error::UnexpectedReply)?;
    // Bit 7 steruje przechwyceniem przycisków DPI. Zawsze zostają w myszy.
    Ok(WINUSB_SETUP_PACKET {
        RequestType: 0x40,
        Request: 2,
        Value: 0x8e,
        Index: 3 + pos as u16,
        Length: 0,
    })
}

pub(super) fn connect(id: &str, change: Option<(&Settings, &Settings)>) -> Result<Settings, Error> {
    let _turn = hid::lent::enter(id)
        .map_err(|_| Error::Unavailable)?
        .ok_or(Error::Recorded)?;
    let logi = windows_core::GUID::from_u128(0x2a39a05f_823b_4c2e_bcd6_e80cd927b6ef);
    let belongs = |p: &str| {
        crate::ps4::product(p) == Some(0xc24c)
            && hid::usb_instance_for_hid(p).as_deref() == Some(id)
    };
    let mut paths = [logi, GUID_DEVINTERFACE_USB_DEVICE]
        .into_iter()
        .flat_map(|g| crate::interface::paths(&g))
        .filter(|p| belongs(p))
        .filter_map(|path| Some((Port::open(&path)?, path)));
    let (port, path) = paths.next().ok_or(Error::Unavailable)?;
    if paths.next().is_some() {
        return Err(Error::Ambiguous);
    }
    if let Some((before, after)) = change {
        if after.changed_from(before) != [DPI] || !belongs(&path) {
            return Err(Error::ChangedMeanwhile);
        }
        let command = request(after.number(DPI).ok_or(Error::UnexpectedReply)?)?;
        let mut transferred = 0;
        // SAFETY: pojedyncze polecenie z zerową długością danych. Plik i uchwyty
        // istnieją przez cały synchroniczny transfer na kanale sterującym.
        unsafe { WinUsb_ControlTransfer(port.root.0, command, None, Some(&mut transferred), None) }
            .map_err(|_| Error::Unavailable)?;
        if transferred != 0 {
            return Err(Error::UnexpectedReply);
        }
        return Ok(after.clone());
    }
    let options = Choice::list(&[
        (0, "—"),
        (400, "400 DPI"),
        (800, "800 DPI"),
        (1800, "1800 DPI"),
        (3600, "3600 DPI"),
    ]);
    let mut s = Settings::new(Storage::UntilReconnected, Origin::Assumed)
        .with(DPI, Input::choice(0, &options));
    s.not_reported.push(DPI);
    s.notice = Some(t!("life.g400s"));
    Ok(s)
}

#[test]
fn no_hid_report_or_button_takeover_on_c24c() {
    for (n, dpi) in SAMPLES.into_iter().enumerate() {
        let q = request(dpi.into()).unwrap();
        let data = (q.RequestType, q.Request, q.Value, q.Index, q.Length);
        assert_eq!(data, (0x40, 2, 0x8e, 3 + n as u16, 0));
    }
    assert!(request(0).is_err());
    assert!(request(4000).is_err());
}
