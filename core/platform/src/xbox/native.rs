//! NGinePad private writer. Closing the handle unpublishes this port.
//! The discovery packet is neutral. It does not move a stick in another app.
use super::{Error, read};
use std::ffi::OsString;
use std::fs::{File, OpenOptions};
use std::hash::{BuildHasher, RandomState};
use std::os::windows::{ffi::OsStringExt, io::AsRawHandle};
use std::time::{Duration, Instant};
use windows::Win32::Devices::DeviceAndDriverInstallation::{
    CM_GET_DEVICE_INTERFACE_LIST_PRESENT, CM_Get_Device_Interface_List_SizeW,
    CM_Get_Device_Interface_ListW, CR_BUFFER_SMALL, CR_SUCCESS,
};
use windows::Win32::{Foundation::HANDLE, System::IO::DeviceIoControl};
use windows::core::{GUID, PCWSTR};

// drivers/nginepad/control.h and driver.cpp. A port accepts one writer only.
const INTERFACE: GUID = GUID::from_u128(0x3e231253_1518_47d5_90a9_8825fa5c01b6);
const CLAIM: u32 = 0x8011a000;
const SUBMIT: u32 = 0x8011a004;

fn paths() -> Result<Vec<OsString>, Error> {
    let flags = CM_GET_DEVICE_INTERFACE_LIST_PRESENT;
    for _ in 0..3 {
        let mut count = 0;
        // SAFETY: CM writes a length into count. No device ID filter.
        let rc = unsafe {
            CM_Get_Device_Interface_List_SizeW(&mut count, &INTERFACE, PCWSTR::null(), flags)
        };
        if rc != CR_SUCCESS || count > 65536 {
            return Err(Error::Unavailable);
        }
        if count <= 1 {
            return Ok(vec![]);
        }
        let mut buffer = vec![0u16; count as usize];
        // SAFETY: windows-rs passes the length of the allocated slice in WCHARs.
        let rc = unsafe {
            CM_Get_Device_Interface_ListW(&INTERFACE, PCWSTR::null(), &mut buffer, flags)
        };
        if rc == CR_BUFFER_SMALL {
            continue;
        }
        if rc != CR_SUCCESS {
            return Err(Error::Unavailable);
        }
        return Ok(buffer
            .split(|&v| v == 0)
            .take_while(|s| !s.is_empty())
            .map(OsString::from_wide)
            .collect());
    }
    Err(Error::Unavailable)
}

fn write(port: &File, code: u32, data: &[u8]) -> Result<(), Error> {
    let mut count = 0;
    // SAFETY: this is a synchronous, buffered request. The handle, immutable
    // input and writable completion count all outlive the call.
    unsafe {
        DeviceIoControl(
            HANDLE(port.as_raw_handle()),
            code,
            Some(data.as_ptr().cast()),
            data.len() as u32,
            None,
            0,
            Some(&mut count),
            None,
        )
    }
    .map_err(|_| Error::Unavailable)
}

fn encode(sticks: [i16; 4], triggers: [u8; 2]) -> [u8; 10] {
    let mut data = [0; 10];
    for (dst, value) in data[..8].as_chunks_mut::<2>().0.iter_mut().zip(sticks) {
        dst.copy_from_slice(&value.to_le_bytes());
    }
    data[8..].copy_from_slice(&triggers);
    data
}

fn identify(packet: u32, mut sample: impl FnMut(u32) -> Option<u32>) -> Option<u32> {
    let mut matches = (0..4).filter(|&i| sample(i) == Some(packet));
    let index = matches.next()?;
    matches.next().is_none().then_some(index)
}

pub(super) struct Port {
    file: File,
    sent: Instant,
    last: [u8; 10],
}

impl Port {
    pub(super) fn acquire() -> Result<Option<(Self, u32)>, Error> {
        let paths = paths()?;
        if paths.is_empty() {
            return Ok(None);
        }
        for path in paths {
            let Ok(file) = OpenOptions::new().read(true).write(true).open(path) else {
                continue;
            };
            let token = (RandomState::new().hash_one(Instant::now()) as u32) | 0x80000000;
            let mut hello = *b"NGP1\0\0\0\0";
            hello[4..].copy_from_slice(&token.to_le_bytes());
            if write(&file, CLAIM, &hello).is_err() {
                continue;
            }
            let mut port = Self {
                file,
                sent: Instant::now(),
                last: [0; 10],
            };
            let lookup = |packet| identify(packet, |i| read(i).map(|s| s.dwPacketNumber));
            // Confirm two successive packet numbers on the same slot. A
            // simultaneous physical hotplug is not evidence of ownership.
            let mut candidate = None;
            for _ in 0..120 {
                if let Some(index) = candidate {
                    if lookup(token.wrapping_add(1)) == Some(index) {
                        return Ok(Some((port, index)));
                    }
                } else if let Some(index) = lookup(token) {
                    port.send([0; 4], [0; 2])?;
                    candidate = Some(index);
                }
                std::thread::sleep(Duration::from_millis(15));
            }
            // An installed but unusable NGinePad must be diagnosed. Do not
            // silently create a second target through a different driver.
            return Err(Error::Unavailable);
        }
        Err(Error::Unavailable)
    }

    pub(super) fn send(&mut self, sticks: [i16; 4], triggers: [u8; 2]) -> Result<(), Error> {
        let data = encode(sticks, triggers);
        write(&self.file, SUBMIT, &data)?;
        self.sent = Instant::now();
        self.last = data;
        Ok(())
    }

    pub(super) fn refresh(&mut self) -> Result<(), Error> {
        if self.last != [0; 10] && self.sent.elapsed() >= Duration::from_millis(150) {
            write(&self.file, SUBMIT, &self.last)?;
            self.sent = Instant::now();
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn native_packet_is_little_endian_and_requires_a_unique_player() {
        assert_eq!(
            encode([i16::MIN, i16::MAX, -2, 1], [128, 255]),
            [0, 128, 255, 127, 254, 255, 1, 0, 128, 255]
        );
        assert_eq!(
            identify(7, |i| [Some(0), None, Some(7), None][i as usize]),
            Some(2)
        );
        assert_eq!(identify(7, |_| Some(7)), None);
        assert_eq!(identify(7, |_| Some(0)), None);
    }
}
