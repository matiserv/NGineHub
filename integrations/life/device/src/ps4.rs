//! Kierownica w trybie PS4. Windows nie widzi jej wtedy jako urządzenia HID,
//! bo sterownik z G HUB podpina ją pod WinUSB.

use std::fs::{File, OpenOptions};
use std::os::windows::fs::OpenOptionsExt;
use std::os::windows::io::AsRawHandle;

use anyhow::{Context, Result};
use lifengine_core::{Mode, Model, VENDOR};
use ngine_core::hid::{lent, usb_instance_for_hid};
use windows::Win32::Devices::Usb::{
    PIPE_TRANSFER_TIMEOUT, USB_ENDPOINT_DIRECTION_MASK, USB_INTERFACE_DESCRIPTOR,
    UsbdPipeTypeInterrupt, WINUSB_INTERFACE_HANDLE, WINUSB_PIPE_INFORMATION, WinUsb_Free,
    WinUsb_Initialize, WinUsb_QueryInterfaceSettings, WinUsb_QueryPipe, WinUsb_SetPipePolicy,
    WinUsb_WritePipe,
};
use windows::Win32::Foundation::HANDLE;
use windows::Win32::Storage::FileSystem::FILE_FLAG_OVERLAPPED;
use windows_core::GUID;

use crate::interface;

/// Interfejs, który nadaje sterownik `logi_win_usb`.
const INTERFACE: GUID = GUID::from_u128(0x2a39a05f_823b_4c2e_bcd6_e80cd927b6ef);

/// Kierownica czekająca na przełączenie.
pub struct Waiting {
    path: String,
    instance: String,
    /// Komenda, która włącza tryb natywny.
    command: [u8; 5],
}

pub fn find() -> Option<Waiting> {
    // Ten sam sterownik obsługuje też inne urządzenia Logitech.
    interface::paths(&INTERFACE).into_iter().find_map(|path| {
        let (model, mode) = Model::of(product(&path)?)?;
        let (_, command) = model.ps4.filter(|_| mode == Mode::Ps4)?;
        let instance = usb_instance_for_hid(&path)?;
        (!lent::is_leaving(&instance)).then_some(Waiting {
            path,
            instance,
            command,
        })
    })
}

/// Numer produktu Logitech zapisany w ścieżce urządzenia.
pub(crate) fn product(path: &str) -> Option<u16> {
    let path = path.to_lowercase();
    let product = path
        .split_once(&format!("vid_{VENDOR:04x}&pid_"))?
        .1
        .get(..4)?;
    u16::from_str_radix(product, 16).ok()
}

/// Przełącza na tryb natywny. Kierownica odłącza się i zgłasza od nowa.
pub fn switch(wheel: &Waiting) -> Result<()> {
    // WinUSB omija wspólną warstwę HID, więc sami pytamy, czy kierownicy nie
    // nagrywa teraz inny program.
    let _busy = permit(
        &wheel.instance,
        usb_instance_for_hid(&wheel.path).as_deref(),
    )?;
    let usb = Usb::open(&wheel.path)?;
    anyhow::ensure!(
        usb_instance_for_hid(&wheel.path).as_ref() == Some(&wheel.instance),
        ngine_core::t!("life.error.ps4_open")
    );
    let pipe = usb.output()?;
    let timeout = 1000u32;
    let mut sent = 0;
    unsafe {
        WinUsb_SetPipePolicy(
            usb.handle,
            pipe,
            PIPE_TRANSFER_TIMEOUT,
            size_of_val(&timeout) as u32,
            (&raw const timeout).cast(),
        )?;
        // Pakiet dopełniony zerami do pełnej długości kierownica pomija.
        // Bez zapisu w tle Windows wymaga miejsca na liczbę wysłanych bajtów.
        WinUsb_WritePipe(usb.handle, pipe, &wheel.command, Some(&mut sent), None)
            .context(ngine_core::t!("life.error.ps4_rejected"))
    }
}

fn permit(expected: &str, found: Option<&str>) -> Result<lent::Busy> {
    anyhow::ensure!(
        found == Some(expected),
        ngine_core::t!("life.error.ps4_open")
    );
    lent::enter(expected)?.context(ngine_core::t!("life.error.ps4_open"))
}

#[test]
fn winusb_requires_a_matching_and_available_usb_device() {
    let key = format!("{:032x}", std::process::id());
    assert!(permit(&key, None).is_err());
    assert!(permit(&key, Some("another")).is_err());
    assert!(permit(&key, Some(&key)).is_ok());
    let _lent = lent::lend(&key).unwrap();
    assert!(permit(&key, Some(&key)).is_err());
}

struct Usb {
    handle: WINUSB_INTERFACE_HANDLE,
    // WinUSB korzysta z pliku, dopóki uchwyt żyje.
    _file: File,
}

impl Usb {
    fn open(path: &str) -> Result<Self> {
        let file = OpenOptions::new()
            .read(true)
            .write(true)
            .custom_flags(FILE_FLAG_OVERLAPPED.0)
            .open(path)
            .context(ngine_core::t!("life.error.ps4_open"))?;
        let mut handle = WINUSB_INTERFACE_HANDLE::default();
        unsafe { WinUsb_Initialize(HANDLE(file.as_raw_handle()), &mut handle)? };
        Ok(Self {
            handle,
            _file: file,
        })
    }

    /// Wyjście kierownicy na komendy.
    fn output(&self) -> Result<u8> {
        let mut settings = USB_INTERFACE_DESCRIPTOR::default();
        unsafe { WinUsb_QueryInterfaceSettings(self.handle, 0, &mut settings)? };
        for index in 0..settings.bNumEndpoints {
            let mut pipe = WINUSB_PIPE_INFORMATION::default();
            unsafe { WinUsb_QueryPipe(self.handle, 0, index, &mut pipe)? };
            let outgoing = u32::from(pipe.PipeId) & USB_ENDPOINT_DIRECTION_MASK == 0;
            if outgoing && pipe.PipeType == UsbdPipeTypeInterrupt {
                return Ok(pipe.PipeId);
            }
        }
        None.context(ngine_core::t!("life.error.ps4_pipe"))
    }
}

impl Drop for Usb {
    fn drop(&mut self) {
        let _ = unsafe { WinUsb_Free(self.handle) };
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn product_is_read_from_the_path() {
        let path = |product| format!(r"\\?\USB#VID_046D&PID_{product}#6&28cf390b&0&6#{{2a39a05f}}");
        assert_eq!(product(&path("C260")), Some(0xc260));
        assert_eq!(product(&path("0ad3")), Some(0x0ad3));
        assert_eq!(product(r"\\?\hid#vid_1038&pid_c260"), None);
    }
}
