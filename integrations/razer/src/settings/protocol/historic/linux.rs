//! usbfs permits inbound class queries only where the current access
//! policy and interface ownership allow them. No detach, reset or rebind.
use super::{Error, Request, UsbInstance};
use ngine_core::adapters::usb_node;
use std::{
    fs,
    io::Read,
    os::{fd::AsRawFd, unix::fs::FileTypeExt},
    path::Path,
};

fn address(node: &Path) -> Option<(u16, u16)> {
    let number = |field: &str| {
        fs::read_to_string(node.join(field))
            .ok()?
            .trim()
            .parse::<u16>()
            .ok()
    };
    match (number("busnum")?, number("devnum")?) {
        (bus @ 1..=999, device @ 1..=127) => Some((bus, device)),
        _ => None,
    }
}

fn matches(bytes: &[u8; 18], usb: &UsbInstance) -> bool {
    bytes[..2] == [18, 1]
        && bytes[8..10] == usb.vid.to_le_bytes()
        && bytes[10..12] == usb.pid.to_le_bytes()
}

#[repr(C)]
struct Transfer {
    direction: u8,
    request: u8,
    value: u16,
    index: u16,
    size: u16,
    timeout_ms: u32,
    buffer: *mut u8,
}

unsafe extern "C" {
    fn ioctl(fd: std::ffi::c_int, request: std::ffi::c_ulong, ...) -> std::ffi::c_int;
}

pub(super) fn read(usb: &UsbInstance, q: Request) -> Result<[u8; 2], Error> {
    // USBDEVFS_CONTROL on targets following the asm-generic ioctl layout.
    if !cfg!(any(
        target_arch = "x86_64",
        target_arch = "x86",
        target_arch = "aarch64",
        target_arch = "arm",
        target_arch = "riscv64"
    )) {
        return Err(Error::Unavailable);
    }
    let node = usb_node(&usb.id).ok_or(Error::Unavailable)?;
    let (bus, device) = address(&node).ok_or(Error::Unavailable)?;
    let path = format!("/dev/bus/usb/{bus:03}/{device:03}");
    // usbfs requires writable access even for inbound requests.
    let mut file = fs::OpenOptions::new()
        .read(true)
        .write(true)
        .open(path)
        .map_err(|_| Error::Unavailable)?;
    if !file
        .metadata()
        .is_ok_and(|m| m.file_type().is_char_device())
    {
        return Err(Error::Unavailable);
    }
    let mut descriptor = [0; 18];
    file.read_exact(&mut descriptor)
        .map_err(|_| Error::Unavailable)?;
    if !matches(&descriptor, usb)
        || address(&node) != Some((bus, device))
        || usb_node(&usb.id).as_ref() != Some(&node)
    {
        return Err(Error::ChangedMeanwhile);
    }
    let mut result = [0; 2];
    let mut control = Transfer {
        direction: q.kind,
        request: 1,
        value: q.value,
        index: 0,
        size: q.bytes,
        timeout_ms: 300,
        buffer: result.as_mut_ptr(),
    };
    const CONTROL: u32 = 0xc000_5500 | ((size_of::<Transfer>() as u32) << 16);
    // SAFETY: USBDEVFS_CONTROL is synchronous. The private command table
    // permits one or two IN bytes into result, alive throughout this call.
    let actual = unsafe { ioctl(file.as_raw_fd(), CONTROL.into(), &raw mut control) };
    if actual < 0 {
        return Err(Error::Unavailable);
    }
    if actual != i32::from(q.bytes) {
        return Err(Error::UnexpectedReply);
    }
    Ok(result)
}

#[test]
fn reenumeration_checks_descriptor_in_open_file() {
    let usb = UsbInstance {
        vid: 0x1532,
        pid: 0x0101,
        id: "port".into(),
    };
    let mut bytes = [0; 18];
    bytes[..2].copy_from_slice(&[18, 1]);
    bytes[8..12].copy_from_slice(&[0x32, 0x15, 1, 1]);
    assert!(matches(&bytes, &usb));
    for position in [0, 1, 8, 9, 10, 11] {
        let mut other = bytes;
        other[position] ^= 1;
        assert!(!matches(&other, &usb));
    }
}
