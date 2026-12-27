//! Use the already bound driver only. Never install or replace a driver.
//! The DANew control object has no instance selector.
use super::{Error, Request, UsbInstance, hid};
use ::windows::Win32::{
    Devices::{
        DeviceAndDriverInstallation::{
            CM_Get_DevNode_PropertyW, CM_Get_Device_Interface_PropertyW, CM_LOCATE_DEVNODE_NORMAL,
            CM_Locate_DevNodeW, CR_SUCCESS, MAX_DEVICE_ID_LEN,
        },
        Properties::{
            DEVPKEY_Device_InstanceId, DEVPKEY_Device_LowerFilters, DEVPROP_TYPE_STRING,
            DEVPROP_TYPE_STRING_LIST, DEVPROPTYPE,
        },
        Usb::{
            GUID_DEVINTERFACE_USB_DEVICE, USB_INTERFACE_DESCRIPTOR, WINUSB_INTERFACE_HANDLE,
            WINUSB_SETUP_PACKET, WinUsb_ControlTransfer, WinUsb_Free, WinUsb_Initialize,
            WinUsb_QueryInterfaceSettings,
        },
    },
    Foundation::HANDLE,
    Storage::FileSystem::FILE_FLAG_OVERLAPPED,
    System::IO::DeviceIoControl,
};
use ::windows::core::{HSTRING, PCWSTR};
use std::fs::OpenOptions;
use std::os::windows::{fs::OpenOptionsExt, io::AsRawHandle};

fn lower_filter(path: &str) -> bool {
    let mut node = 0;
    let mut kind = DEVPROPTYPE::default();
    let mut id = [0u16; MAX_DEVICE_ID_LEN as usize];
    let mut size = size_of_val(&id) as u32;
    let mut filters = [0u16; 1024];
    // SAFETY: CM writes bounded UTF-16 properties, with sizes in bytes.
    // The node lookup only follows a terminated device instance ID.
    unsafe {
        if CM_Get_Device_Interface_PropertyW(
            &HSTRING::from(path),
            &DEVPKEY_Device_InstanceId,
            &mut kind,
            Some(id.as_mut_ptr().cast()),
            &mut size,
            0,
        ) != CR_SUCCESS
            || kind != DEVPROP_TYPE_STRING
            || !id.contains(&0)
            || CM_Locate_DevNodeW(&mut node, PCWSTR(id.as_ptr()), CM_LOCATE_DEVNODE_NORMAL)
                != CR_SUCCESS
        {
            return false;
        }
        size = size_of_val(&filters) as u32;
        if CM_Get_DevNode_PropertyW(
            node,
            &DEVPKEY_Device_LowerFilters,
            &mut kind,
            Some(filters.as_mut_ptr().cast()),
            &mut size,
            0,
        ) != CR_SUCCESS
            || kind != DEVPROP_TYPE_STRING_LIST
        {
            return false;
        }
    }
    filters
        .split(|v| *v == 0)
        .take_while(|s| !s.is_empty())
        .any(|s| String::from_utf16_lossy(s).eq_ignore_ascii_case("danewFltr"))
}

fn unique(usb: &UsbInstance, devices: &[UsbInstance]) -> bool {
    let mut candidates = devices
        .iter()
        .filter(|d| d.vid == usb.vid && matches!(d.pid, 0x0007 | 0x0016 | 0x0029));
    usb.pid == 0x0016 && candidates.next() == Some(usb) && candidates.next().is_none()
}

fn firmware(usb: &UsbInstance) -> Result<[u8; 2], Error> {
    if !unique(usb, &hid::usb_instances()) {
        return Err(Error::Ambiguous);
    }
    let file = OpenOptions::new()
        .read(true)
        .access_mode(0)
        .share_mode(3)
        .open(r"\\.\DANew")
        .map_err(|_| Error::Unavailable)?;
    let mut output = [0u8; 2];
    let mut count = 0;
    // SAFETY: synchronous, zero input, only the firmware query. The two
    // output bytes and byte count stay allocated until the driver returns.
    unsafe {
        DeviceIoControl(
            HANDLE(file.as_raw_handle()),
            0x222510,
            None,
            0,
            Some(output.as_mut_ptr().cast()),
            2,
            Some(&mut count),
            None,
        )
    }
    .map_err(|_| Error::Unavailable)?;
    if count != 2 {
        return Err(Error::UnexpectedReply);
    }
    if !unique(usb, &hid::usb_instances()) {
        return Err(Error::ChangedMeanwhile);
    }
    Ok(output)
}

struct Interface(WINUSB_INTERFACE_HANDLE);
impl Drop for Interface {
    fn drop(&mut self) {
        // SAFETY: owns a successful WinUsb_Initialize, file still in scope.
        let _ = unsafe { WinUsb_Free(self.0) };
    }
}

pub(super) fn read(usb: &UsbInstance, q: Request) -> Result<[u8; 2], Error> {
    let paths = hid::interface_paths(&GUID_DEVINTERFACE_USB_DEVICE).ok_or(Error::Unavailable)?;
    let product = format!(r"\\?\usb#vid_{:04x}&pid_{:04x}#", usb.vid, usb.pid);
    let belongs = |p: &str| {
        p.to_ascii_lowercase().starts_with(&product)
            && hid::usb_instance_for_hid(p).as_deref() == Some(usb.id.as_str())
    };
    let mut selected = paths.iter().filter(|p| belongs(p));
    let path = selected.next().ok_or(Error::Unavailable)?;
    if selected.next().is_some() {
        return Err(Error::Ambiguous);
    }
    if usb.pid == 0x0016 && lower_filter(path) {
        return firmware(usb);
    }
    let file = OpenOptions::new()
        .read(true)
        .write(true)
        .custom_flags(FILE_FLAG_OVERLAPPED.0)
        .open(path)
        .map_err(|_| Error::Unavailable)?;
    let mut handle = WINUSB_INTERFACE_HANDLE::default();
    // SAFETY: file is borrowed until after Interface has been dropped.
    unsafe { WinUsb_Initialize(HANDLE(file.as_raw_handle()), &mut handle) }
        .map_err(|_| Error::Unavailable)?;
    let interface = Interface(handle);
    let mut descriptor = USB_INTERFACE_DESCRIPTOR::default();
    // SAFETY: query descriptor for existing default alternate setting.
    unsafe { WinUsb_QueryInterfaceSettings(interface.0, 0, &mut descriptor) }
        .map_err(|_| Error::Unavailable)?;
    if descriptor.bInterfaceNumber != 0 || !belongs(path) {
        return Err(Error::OtherModel);
    }
    let packet = WINUSB_SETUP_PACKET {
        RequestType: q.kind,
        Request: 1,
        Value: q.value,
        Index: 0,
        Length: q.bytes,
    };
    let mut result = [0; 2];
    let mut count = 0;
    // SAFETY: synchronous, fixed inbound setup and exactly matched slice.
    unsafe {
        WinUsb_ControlTransfer(
            interface.0,
            packet,
            Some(&mut result[..usize::from(q.bytes)]),
            Some(&mut count),
            None,
        )
    }
    .map_err(|_| Error::Unavailable)?;
    if count != u32::from(q.bytes) {
        return Err(Error::UnexpectedReply);
    }
    Ok(result)
}

#[test]
fn shared_driver_rejects_all_ambiguous_mice() {
    let device = |pid, id: &str| UsbInstance {
        pid,
        vid: crate::catalog::VID,
        id: id.to_owned(),
    };
    let selected = device(0x0016, "a");
    assert!(unique(&selected, std::slice::from_ref(&selected)));
    assert!(!unique(&selected, &[device(0x0016, "b")]));
    for pid in [0x0007, 0x0016, 0x0029] {
        assert!(!unique(&selected, &[selected.clone(), device(pid, "b")]));
    }
}
