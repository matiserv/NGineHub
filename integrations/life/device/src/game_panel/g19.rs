//! Logitech G19/G19s. Existing WinUSB binding only. Do not select a new USB
//! configuration, replace a driver, or claim the interface used by keys.
//! See docs/screen-devices.md for the display format and references.
use super::{Error, hid, lcd};
use ngine_core::screen::{Display, Layout, Renderer, workers::Output};
use std::{
    fs::{File, OpenOptions},
    os::windows::{fs::OpenOptionsExt, io::AsRawHandle},
    time::Duration,
};
use windows::Win32::{
    Devices::Usb::{
        GUID_DEVINTERFACE_USB_DEVICE, PIPE_TRANSFER_TIMEOUT, USB_INTERFACE_DESCRIPTOR,
        UsbdPipeTypeBulk, WINUSB_INTERFACE_HANDLE, WINUSB_PIPE_INFORMATION, WinUsb_Free,
        WinUsb_Initialize, WinUsb_QueryInterfaceSettings, WinUsb_QueryPipe, WinUsb_SetPipePolicy,
        WinUsb_WritePipe,
    },
    Foundation::HANDLE,
    Storage::FileSystem::FILE_FLAG_OVERLAPPED,
};

pub(super) const PID: u16 = 0xc229;
pub(super) const DISPLAY: Display = Display {
    width: 320,
    height: 240,
    round: false,
    mono: false,
};
const PIPE: u8 = 2;
const HEADER: usize = 512;
const SIZE: usize = HEADER + 320 * 240 * 2;

fn packet(rgb: &[u8]) -> Result<Vec<u8>, Error> {
    if rgb.len() != 320 * 240 * 3 {
        return Err(Error::UnexpectedReply);
    }
    let mut bytes = Vec::with_capacity(SIZE);
    bytes.extend([16, 15, 0, 0x58, 2, 0, 0, 0, 0, 0, 0, 0x3f, 1, 0xef, 0, 15]);
    bytes.extend((16..HEADER).map(|pos| pos as u8));
    // The device expects a vertical scan of each column and little-endian RGB565.
    for x in 0..320 {
        for y in 0..240 {
            let at = (y * 320 + x) * 3;
            let [r, g, b] = [rgb[at], rgb[at + 1], rgb[at + 2]].map(u16::from);
            let word = ((r >> 3) << 11) | ((g >> 2) << 5) | (b >> 3);
            bytes.extend(word.to_le_bytes());
        }
    }
    Ok(bytes)
}

struct Connection {
    usb: WINUSB_INTERFACE_HANDLE,
    _file: File,
}
impl Drop for Connection {
    fn drop(&mut self) {
        // SAFETY: this type is constructed only after successful initialization.
        let _ = unsafe { WinUsb_Free(self.usb) };
    }
}
impl Connection {
    fn open(path: &str) -> Option<Self> {
        let file = OpenOptions::new()
            .read(true)
            .write(true)
            .custom_flags(FILE_FLAG_OVERLAPPED.0)
            .open(path)
            .ok()?;
        let mut handle = WINUSB_INTERFACE_HANDLE::default();
        // SAFETY: the owned file outlives WinUSB and every synchronous transfer.
        unsafe {
            WinUsb_Initialize(HANDLE(file.as_raw_handle()), &mut handle).ok()?;
        }
        let result = Self {
            usb: handle,
            _file: file,
        };
        let mut descriptor = USB_INTERFACE_DESCRIPTOR::default();
        // SAFETY: use the default alternate interface and full descriptor buffers.
        unsafe {
            WinUsb_QueryInterfaceSettings(handle, 0, &mut descriptor).ok()?;
        }
        if descriptor.bInterfaceNumber != 0 {
            return None;
        }
        for index in 0..descriptor.bNumEndpoints {
            let mut pipe = WINUSB_PIPE_INFORMATION::default();
            // SAFETY: index is within the reported interface's endpoint count.
            unsafe {
                WinUsb_QueryPipe(handle, 0, index, &mut pipe).ok()?;
            }
            if pipe.PipeType == UsbdPipeTypeBulk && pipe.PipeId == PIPE {
                let timeout = 250u32;
                // SAFETY: a DWORD timeout on the verified bulk OUT endpoint.
                unsafe {
                    WinUsb_SetPipePolicy(
                        handle,
                        PIPE,
                        PIPE_TRANSFER_TIMEOUT,
                        size_of_val(&timeout) as u32,
                        (&raw const timeout).cast(),
                    )
                    .ok()?;
                }
                return Some(result);
            }
        }
        None
    }
}

fn belongs(path: &str, id: &str) -> bool {
    crate::ps4::product(path) == Some(PID) && hid::usb_instance_for_hid(path).as_deref() == Some(id)
}

pub(super) struct Screen {
    port: Connection,
    id: String,
    path: String,
    renderer: Renderer,
    last: Vec<u8>,
}
impl Screen {
    pub(super) fn open(id: &str) -> Result<Self, Error> {
        let _held = hid::lent::enter(id)
            .map_err(|_| Error::Unavailable)?
            .ok_or(Error::Recorded)?;
        let logi = windows_core::GUID::from_u128(0x2a39a05f_823b_4c2e_bcd6_e80cd927b6ef);
        let mut matches = [logi, GUID_DEVINTERFACE_USB_DEVICE]
            .into_iter()
            .flat_map(|g| crate::interface::paths(&g))
            .filter(|path| belongs(path, id))
            .filter_map(|path| Some((Connection::open(&path)?, path)));
        let (port, path) = matches.next().ok_or(Error::Unavailable)?;
        if matches.next().is_some() {
            return Err(Error::Ambiguous);
        }
        if !belongs(&path, id) {
            return Err(Error::Unavailable);
        }
        Ok(Self {
            port,
            path,
            id: id.into(),
            renderer: Renderer::default(),
            last: Vec::new(),
        })
    }

    fn send(&self, data: &[u8]) -> Result<(), Error> {
        let _held = hid::lent::enter(&self.id)
            .map_err(|_| Error::Unavailable)?
            .ok_or(Error::Recorded)?;
        if data.len() != SIZE || !belongs(&self.path, &self.id) || lcd::blocked() {
            return Err(Error::Unavailable);
        }
        let mut sent = 0;
        // SAFETY: the verified pipe belongs to self.port. The slice and count
        // stay valid throughout this synchronous call, including timeout.
        unsafe { WinUsb_WritePipe(self.port.usb, PIPE, data, Some(&mut sent), None) }
            .map_err(|_| Error::Unavailable)?;
        if sent as usize != SIZE {
            return Err(Error::Unavailable);
        }
        Ok(())
    }
}

impl Output for Screen {
    fn draw(&mut self, layout: &Layout) -> Result<(), Error> {
        if lcd::blocked() {
            self.last.clear();
            return Err(Error::Unavailable);
        }
        let pixels = self.renderer.render(layout, DISPLAY);
        let bytes = packet(&pixels.rgb)?;
        if bytes != self.last {
            self.send(&bytes)?;
            self.last = bytes;
        }
        Ok(())
    }
    fn minimum_interval(&self) -> Duration {
        Duration::from_millis(50)
    }
}

impl Drop for Screen {
    fn drop(&mut self) {
        if !self.last.is_empty() {
            self.last[HEADER..].fill(0);
            let _ = self.send(&self.last);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn g19_is_column_major_with_little_endian_rgb565() {
        let mut rgb = vec![0; 320 * 240 * 3];
        rgb[0] = 255;
        rgb[320 * 3 + 1] = 255;
        rgb[5] = 255;
        let bytes = packet(&rgb).unwrap();
        assert_eq!(bytes.len(), 154112);
        assert_eq!(bytes[511], 255);
        assert_eq!(bytes[512..516], [0, 248, 224, 7]);
        assert_eq!(bytes[992..994], [31, 0]);
        assert!(packet(&rgb[1..]).is_err());
    }
}
