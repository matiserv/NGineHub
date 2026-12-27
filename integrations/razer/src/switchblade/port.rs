//! Windows. Otwieramy jedynie już zarejestrowany interfejs WinUSB.
//! Uchwyt pozostaje we wspólnym wątku ScreenNGine, po jednym na urządzenie.
use super::{Target, supports};
use ngine_core::{
    adapters::UsbInstance,
    device::Error,
    hid,
    screen::{Layout, Renderer, workers::Output},
};
use std::{
    cell::{Cell, RefCell},
    collections::{BTreeMap, BTreeSet},
    fs::{File, OpenOptions},
    os::windows::{fs::OpenOptionsExt, io::AsRawHandle},
    rc::{Rc, Weak},
    time::Duration,
};
use windows::{
    Win32::{
        Devices::{
            DeviceAndDriverInstallation::{
                CM_GET_DEVICE_INTERFACE_LIST_PRESENT, CM_GETIDLIST_FILTER_PRESENT,
                CM_GETIDLIST_FILTER_SERVICE, CM_Get_Device_ID_ListW, CM_Get_Device_Interface_ListW,
                CR_SUCCESS,
            },
            Usb::*,
        },
        Foundation::HANDLE,
        Storage::FileSystem::FILE_FLAG_OVERLAPPED,
        System::Registry::{HKEY_LOCAL_MACHINE, RRF_RT_REG_MULTI_SZ, RRF_RT_REG_SZ, RegGetValueW},
    },
    core::{GUID, HSTRING, w},
};

fn strings(list: &[u16]) -> impl Iterator<Item = String> + '_ {
    list.split(|c| *c == 0)
        .take_while(|s| !s.is_empty())
        .filter_map(|s| String::from_utf16(s).ok())
}

fn guid(text: &str) -> Option<GUID> {
    let s = text.trim_matches(['{', '}']).replace('-', "");
    (s.len() == 32).then_some(())?;
    Some(GUID::from_u128(u128::from_str_radix(&s, 16).ok()?))
}

fn path(pid: u16, id: &str) -> Option<String> {
    let mut list = vec![0; 65536];
    // SAFETY: CM only fills the sized buffer with the IDs of live WinUSB nodes.
    let result = unsafe {
        CM_Get_Device_ID_ListW(
            w!("WinUSB"),
            &mut list,
            CM_GETIDLIST_FILTER_PRESENT | CM_GETIDLIST_FILTER_SERVICE,
        )
    };
    if result != CR_SUCCESS {
        return None;
    }
    let prefix = format!("USB\\VID_1532&PID_{pid:04X}&MI_03\\");
    let mut paths = BTreeSet::new();
    for node in strings(&list).filter(|n| n.to_ascii_uppercase().starts_with(&prefix)) {
        let key = HSTRING::from(format!(
            "SYSTEM\\CurrentControlSet\\Enum\\{node}\\Device Parameters"
        ));
        let mut classes = std::collections::HashSet::new();
        for field in [w!("DeviceInterfaceGUIDs"), w!("DeviceInterfaceGUID")] {
            let mut ids = [0u16; 1024];
            let mut len = size_of_val(&ids) as u32;
            // SAFETY: registry values are read-only and capacity is supplied in bytes.
            if unsafe {
                RegGetValueW(
                    HKEY_LOCAL_MACHINE,
                    &key,
                    field,
                    RRF_RT_REG_MULTI_SZ | RRF_RT_REG_SZ,
                    None,
                    Some(ids.as_mut_ptr().cast()),
                    Some(&mut len),
                )
            }
            .is_ok()
            {
                classes.extend(strings(&ids).filter_map(|s| guid(&s)));
            }
        }
        for class in classes {
            let mut interfaces = [0u16; 4096];
            // SAFETY: the query is restricted to this node and one class GUID.
            let r = unsafe {
                CM_Get_Device_Interface_ListW(
                    &class,
                    &HSTRING::from(node.as_str()),
                    &mut interfaces,
                    CM_GET_DEVICE_INTERFACE_LIST_PRESENT,
                )
            };
            if r == CR_SUCCESS {
                paths.extend(
                    strings(&interfaces)
                        .filter(|p| hid::usb_instance_for_hid(p).as_deref() == Some(id)),
                );
            }
        }
    }
    (paths.len() == 1).then(|| paths.pop_first()).flatten()
}

struct Port {
    handle: WINUSB_INTERFACE_HANDLE,
    _file: File,
    path: String,
    failed: Cell<bool>,
    _hold: hid::lent::Busy,
}
impl Drop for Port {
    fn drop(&mut self) {
        // SAFETY: construction requires a successful Initialize, file drops last.
        let _ = unsafe { WinUsb_Free(self.handle) };
    }
}
impl Port {
    fn connect(pid: u16, id: &str) -> Option<Self> {
        let hold = ready(id).ok()?;
        let path = path(pid, id)?;
        let file = OpenOptions::new()
            .read(true)
            .write(true)
            .share_mode(0)
            .custom_flags(FILE_FLAG_OVERLAPPED.0)
            .open(&path)
            .ok()?;
        let mut handle = WINUSB_INTERFACE_HANDLE::default();
        // SAFETY: the file outlives every operation on the WinUSB interface.
        unsafe {
            WinUsb_Initialize(HANDLE(file.as_raw_handle()), &mut handle).ok()?;
        }
        let port = Self {
            handle,
            _file: file,
            path,
            failed: Cell::new(false),
            _hold: hold,
        };
        let mut descriptor = USB_INTERFACE_DESCRIPTOR::default();
        // SAFETY: query only the default alternate interface into a full descriptor.
        unsafe {
            WinUsb_QueryInterfaceSettings(handle, 0, &mut descriptor).ok()?;
        }
        if (
            descriptor.bInterfaceNumber,
            descriptor.bAlternateSetting,
            descriptor.bInterfaceClass,
            descriptor.bInterfaceSubClass,
            descriptor.bInterfaceProtocol,
            descriptor.bNumEndpoints,
        ) != (3, 0, 255, 240, 0, 2)
        {
            return None;
        }
        let mut found = 0;
        for index in 0..2 {
            let mut info = WINUSB_PIPE_INFORMATION::default();
            // SAFETY: the interface advertises exactly two endpoints.
            unsafe {
                WinUsb_QueryPipe(handle, 0, index, &mut info).ok()?;
            }
            if info.PipeType != UsbdPipeTypeBulk
                || !matches!(info.PipeId, 1 | 2)
                || info.MaximumPacketSize != 512
            {
                return None;
            }
            found |= info.PipeId;
            let timeout = 1000u32;
            // SAFETY: DWORD transfer timeout on the validated bulk OUT pipe.
            unsafe {
                WinUsb_SetPipePolicy(
                    handle,
                    info.PipeId,
                    PIPE_TRANSFER_TIMEOUT,
                    4,
                    (&raw const timeout).cast(),
                )
                .ok()?;
            }
        }
        (found == 3).then_some(port)
    }
    fn write(&self, pipe: u8, bytes: &[u8]) -> Option<usize> {
        let mut count = 0;
        // SAFETY: synchronous transfer. Buffer and handle live until return.
        unsafe {
            if WinUsb_WritePipe(self.handle, pipe, bytes, Some(&mut count), None).is_err() {
                return Some((count as usize).min(bytes.len().saturating_sub(1)));
            }
        }
        Some(count as usize)
    }
}

thread_local! {
    static PORTS:RefCell<BTreeMap<String,Weak<Port>>>=const{RefCell::new(BTreeMap::new())};
}
static FAILED: std::sync::Mutex<BTreeSet<String>> = std::sync::Mutex::new(BTreeSet::new());

// Never resume a partial bulk frame on the same connection. A scan that
// observed the physical unit disappear clears its quarantine.
pub(crate) fn retain_connected(devices: &[UsbInstance]) {
    FAILED.lock().unwrap().retain(|id| {
        devices
            .iter()
            .any(|d| d.vid == 0x1532 && supports(d.pid) && d.id == *id)
    });
}
#[test]
fn disconnect_clears_failed_screen() {
    let usb = UsbInstance {
        vid: 0x1532,
        pid: 0x0114,
        id: "failed-screen-test".into(),
    };
    FAILED.lock().unwrap().insert(usb.id.clone());
    retain_connected(std::slice::from_ref(&usb));
    assert!(FAILED.lock().unwrap().contains(&usb.id));
    retain_connected(&[]);
    assert!(!FAILED.lock().unwrap().contains(&usb.id));
}
struct Panel {
    id: String,
    target: Target,
    port: Rc<Port>,
    renderer: Renderer,
    last: Vec<u8>,
}
fn ready(id: &str) -> Result<hid::lent::Busy, Error> {
    if ngine_ui::synapse_active() || ngine_core::openrgb::external_active() {
        return Err(Error::Unavailable);
    }
    hid::lent::enter(id)
        .map_err(|_| Error::Unavailable)?
        .ok_or(Error::Recorded)
}
pub(super) fn open(usb: &UsbInstance) -> Result<Box<dyn Output>, Error> {
    if usb.vid != 0x1532 || !supports(usb.pid) {
        return Err(Error::OtherModel);
    }
    let (n, id) = usb
        .id
        .strip_prefix("switchblade:")
        .and_then(|s| s.split_once(':'))
        .ok_or(Error::Unavailable)?;
    let target = n
        .parse()
        .ok()
        .and_then(Target::new)
        .ok_or(Error::Unavailable)?;
    let _hold = ready(id)?;
    if FAILED.lock().unwrap().contains(id) {
        return Err(Error::Unavailable);
    }
    let port = PORTS
        .with(|slots| {
            let mut slots = slots.borrow_mut();
            slots.retain(|_, p| p.strong_count() > 0);
            if let Some(p) = slots.get(id).and_then(Weak::upgrade) {
                return Some(p);
            }
            let p = Rc::new(Port::connect(usb.pid, id)?);
            slots.insert(id.into(), Rc::downgrade(&p));
            Some(p)
        })
        .ok_or(Error::Unavailable)?;
    Ok(Box::new(Panel {
        id: id.into(),
        target,
        port,
        renderer: Renderer::default(),
        last: Vec::new(),
    }))
}
impl Output for Panel {
    fn minimum_interval(&self) -> Duration {
        Duration::from_millis(500)
    }
    fn draw(&mut self, layout: &Layout) -> Result<(), Error> {
        if self.port.failed.get() {
            return Err(Error::Unavailable);
        }
        let _hold = ready(&self.id)?;
        let image = self.renderer.render(layout, self.target.display);
        let pixels = self
            .target
            .encode(&image.rgb)
            .ok_or(Error::UnexpectedReply)?;
        if self.last == pixels {
            return Ok(());
        }
        if hid::usb_instance_for_hid(&self.port.path).as_deref() != Some(&self.id) {
            return Err(Error::Unavailable);
        }
        let mut partial = false;
        if !self.target.send(&pixels, |ep, data| {
            let count = self.port.write(ep, data);
            partial |= count.is_some_and(|n| n > 0);
            count
        }) {
            // Po urwanym nagłówku urządzenie może nadal oczekiwać pikseli.
            self.port.failed.set(true);
            if partial {
                FAILED.lock().unwrap().insert(self.id.clone());
            }
            return Err(Error::NotConfirmed);
        }
        self.last = pixels;
        Ok(())
    }
}
#[test]
fn registry_class_and_multisz_are_checked() {
    let id = guid("{a5dcbf10-6530-11d2-901f-00c04fb951ed}").unwrap();
    assert_eq!(id, GUID_DEVINTERFACE_USB_DEVICE);
    assert!(guid("{invalid}").is_none());
    assert_eq!(
        strings(&[97, 0, 98, 0, 0, 99]).collect::<Vec<_>>(),
        ["a", "b"]
    );
}
