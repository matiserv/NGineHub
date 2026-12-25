//! Kliknięcia w efektach RGB. Raw Input zachowuje identyfikator myszy
//! i widzi także naciśnięcia krótsze niż odstęp między dwiema klatkami.
use std::collections::HashMap;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{Receiver, SyncSender, sync_channel};
use std::sync::{Arc, Mutex};
use std::thread::{self, JoinHandle};
use windows::Win32::Foundation::{HANDLE, HWND, LPARAM, WPARAM};
use windows::Win32::System::SystemInformation::GetTickCount64;
use windows::Win32::System::Threading::GetCurrentThreadId;
use windows::Win32::UI::Input::{
    GetRawInputData, GetRawInputDeviceInfoW, GetRegisteredRawInputDevices, HRAWINPUT, RAWINPUT,
    RAWINPUTDEVICE, RAWINPUTHEADER, RID_INPUT, RIDEV_DEVNOTIFY, RIDEV_INPUTSINK, RIDEV_REMOVE,
    RIDI_DEVICENAME, RIM_TYPEMOUSE, RegisterRawInputDevices,
};
use windows::Win32::UI::WindowsAndMessaging::{
    CreateWindowExW, DefWindowProcW, DestroyWindow, DispatchMessageW, GetMessageW, HWND_MESSAGE,
    MSG, PostThreadMessageW, RI_MOUSE_BUTTON_4_DOWN, RI_MOUSE_BUTTON_5_DOWN,
    RI_MOUSE_LEFT_BUTTON_DOWN, RI_MOUSE_MIDDLE_BUTTON_DOWN, RI_MOUSE_RIGHT_BUTTON_DOWN, WM_INPUT,
    WM_INPUT_DEVICE_CHANGE, WM_NULL,
};
use windows::core::w;

const CAPACITY: usize = 48;

#[derive(Debug, Clone)]
pub(super) struct Click {
    pub(super) millis: u64,
    pub(super) device: Option<String>,
    /// Lewy, prawy, środkowy, X1, X2.
    pub(super) button: u8,
}

pub(super) struct Listener {
    clicks: Receiver<Click>,
    stop: Arc<AtomicBool>,
    id: u32,
    thread: Option<JoinHandle<()>>,
}

impl Listener {
    pub(super) fn start() -> Option<Self> {
        let (send, clicks) = sync_channel(CAPACITY);
        let (ready, result) = sync_channel(1);
        let stop = Arc::new(AtomicBool::new(false));
        let stopping = stop.clone();
        let thread = thread::Builder::new()
            .name("rgb-mouse".into())
            .spawn(move || {
                let Some(window) = Window::register() else {
                    return;
                };
                if ready.send(unsafe { GetCurrentThreadId() }).is_ok() {
                    window.listen(&stopping, &send);
                }
            })
            .ok()?;
        Some(Self {
            clicks,
            stop,
            id: result.recv().ok()?,
            thread: Some(thread),
        })
    }

    pub(super) fn drain(&mut self) -> Vec<Click> {
        self.clicks.try_iter().take(CAPACITY).collect()
    }
}

impl Drop for Listener {
    fn drop(&mut self) {
        self.stop.store(true, Ordering::Release);
        // Obudź GetMessageW również wtedy, gdy mysz jest nieruchoma.
        let _ = unsafe { PostThreadMessageW(self.id, WM_NULL, WPARAM(0), LPARAM(0)) };
        if let Some(thread) = self.thread.take() {
            let _ = thread.join();
        }
    }
}

// Windows dopuszcza jednego odbiorcę danej klasy w obrębie procesu.
// Nie przejmujemy rejestracji np. z okna interfejsu ani całej strony HID.
static REGISTRATION: Mutex<()> = Mutex::new(());
const ENTRY_SIZE: u32 = size_of::<RAWINPUTDEVICE>() as u32;
const DESKTOP: u16 = 1;
const MOUSE: u16 = 2;

fn mouse_target() -> windows::core::Result<Option<HWND>> {
    let mut entries = [RAWINPUTDEVICE::default(); 64];
    let mut n = entries.len() as u32;
    let count =
        unsafe { GetRegisteredRawInputDevices(Some(entries.as_mut_ptr()), &mut n, ENTRY_SIZE) };
    let entries = entries
        .get(..count as usize)
        .ok_or_else(windows::core::Error::from_thread)?;
    Ok(entries
        .iter()
        .find(|e| e.usUsagePage == DESKTOP && matches!(e.usUsage, 0 | MOUSE))
        .map(|e| e.hwndTarget))
}

struct Window(HWND);

impl Window {
    fn register() -> Option<Self> {
        let _lock = REGISTRATION.lock().ok()?;
        if mouse_target().ok()?.is_some() {
            return None;
        }
        // Wbudowana klasa, bez widocznego okna i bez globalnego hooka.
        let hwnd = unsafe {
            CreateWindowExW(
                Default::default(),
                w!("STATIC"),
                w!("NGineHub RGB"),
                Default::default(),
                0,
                0,
                0,
                0,
                Some(HWND_MESSAGE),
                None,
                None,
                None,
            )
        }
        .ok()?;
        let mouse = RAWINPUTDEVICE {
            usUsagePage: DESKTOP,
            usUsage: MOUSE,
            dwFlags: RIDEV_INPUTSINK | RIDEV_DEVNOTIFY,
            hwndTarget: hwnd,
        };
        if unsafe { RegisterRawInputDevices(&[mouse], ENTRY_SIZE) }.is_err() {
            let _ = unsafe { DestroyWindow(hwnd) };
            return None;
        }
        Some(Self(hwnd))
    }

    fn listen(&self, stop: &AtomicBool, send: &SyncSender<Click>) {
        let mut devices = HashMap::new();
        let mut message = MSG::default();
        while !stop.load(Ordering::Acquire)
            && unsafe { GetMessageW(&mut message, None, 0, 0) }.0 > 0
        {
            if message.hwnd == self.0 && message.message == WM_INPUT {
                if let Some((device, flags)) = read_buttons(message.lParam) {
                    let millis = timestamp(unsafe { GetTickCount64() }, message.time);
                    let id = devices
                        .entry(device.0 as usize)
                        .or_insert_with(|| instance(device));
                    for button in buttons(flags) {
                        let _ = send.try_send(Click {
                            millis,
                            device: id.clone(),
                            button,
                        });
                    }
                }
                // Windows zwalnia dane wejścia pierwszoplanowego w DefWindowProcW.
                unsafe { DefWindowProcW(self.0, WM_INPUT, message.wParam, message.lParam) };
            } else {
                if message.hwnd == self.0 && message.message == WM_INPUT_DEVICE_CHANGE {
                    devices.remove(&(message.lParam.0 as usize));
                }
                unsafe { DispatchMessageW(&message) };
            }
        }
    }
}

impl Drop for Window {
    fn drop(&mut self) {
        let _lock = REGISTRATION.lock().ok();
        if mouse_target() == Ok(Some(self.0)) {
            let remove = RAWINPUTDEVICE {
                usUsagePage: DESKTOP,
                usUsage: MOUSE,
                dwFlags: RIDEV_REMOVE,
                hwndTarget: HWND::default(),
            };
            let _ = unsafe { RegisterRawInputDevices(&[remove], ENTRY_SIZE) };
        }
        let _ = unsafe { DestroyWindow(self.0) };
    }
}

fn timestamp(now: u64, message_time: u32) -> u64 {
    // MSG.time zawija się co ok. 49 dni. Silniki mają wspólny zegar GetTickCount64.
    let delta = (now as u32).wrapping_sub(message_time) as i32;
    now.saturating_sub(delta.max(0) as u64)
}

fn buttons(flags: u16) -> impl Iterator<Item = u8> {
    [
        RI_MOUSE_LEFT_BUTTON_DOWN,
        RI_MOUSE_RIGHT_BUTTON_DOWN,
        RI_MOUSE_MIDDLE_BUTTON_DOWN,
        RI_MOUSE_BUTTON_4_DOWN,
        RI_MOUSE_BUTTON_5_DOWN,
    ]
    .into_iter()
    .enumerate()
    .filter_map(move |(i, mask)| (u32::from(flags) & mask != 0).then_some(i as u8))
}

fn read_buttons(param: LPARAM) -> Option<(HANDLE, u16)> {
    let mut raw = RAWINPUT::default();
    let mut size = size_of::<RAWINPUT>() as u32;
    let copied = unsafe {
        GetRawInputData(
            HRAWINPUT(param.0 as _),
            RID_INPUT,
            Some(std::ptr::from_mut(&mut raw).cast()),
            &mut size,
            size_of::<RAWINPUTHEADER>() as u32,
        )
    };
    if copied != size_of::<RAWINPUT>() as u32 || raw.header.dwType != RIM_TYPEMOUSE.0 {
        return None;
    }
    // SAFETY: sprawdziliśmy rozmiar i rodzaj raportu przed odczytem unii.
    let flags = unsafe { raw.data.mouse.Anonymous.Anonymous.usButtonFlags };
    // Sam ruch nie powoduje żadnych alokacji, blokad ani zapytań o USB.
    (flags != 0 && buttons(flags).next().is_some()).then_some((raw.header.hDevice, flags))
}

fn instance(device: HANDLE) -> Option<String> {
    if device.is_invalid() {
        return None;
    }
    // RIDI_DEVICENAME podaje rozmiar w znakach UTF-16, nie w bajtach.
    let mut chars = 0;
    unsafe { GetRawInputDeviceInfoW(Some(device), RIDI_DEVICENAME, None, &mut chars) };
    if !(1..=32768).contains(&chars) {
        return None;
    }
    let mut name = vec![0u16; chars as usize];
    let result = unsafe {
        GetRawInputDeviceInfoW(
            Some(device),
            RIDI_DEVICENAME,
            Some(name.as_mut_ptr().cast()),
            &mut chars,
        )
    };
    if result == u32::MAX {
        return None;
    }
    let path = interface_path(crate::adapters::display_name(&name)?);
    crate::hid::usb_instance_for_hid(&path)
}

fn interface_path(mut path: String) -> String {
    // Raw Input może zwrócić prefiks NT. Configuration Manager wymaga Win32.
    if path.starts_with(r"\??\") {
        path.replace_range(..4, r"\\?\");
    }
    path
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn button_down_only_including_simultaneous_clicks() {
        assert_eq!(buttons(0x155).collect::<Vec<_>>(), [0, 1, 2, 3, 4]);
        assert_eq!(buttons(0x104).collect::<Vec<_>>(), [1, 4]);
        assert_eq!(buttons(0x2aa | 0xc00).count(), 0);
        assert_eq!(buttons(0).count(), 0);
    }

    #[test]
    fn normalizes_only_the_nt_prefix_preserving_the_device_identity() {
        let expected = r"\\?\HID#VID_1038&PID_183C#5&0";
        assert_eq!(
            interface_path(r"\??\HID#VID_1038&PID_183C#5&0".into()),
            expected
        );
        assert_eq!(interface_path(expected.into()), expected);
    }

    #[test]
    fn message_time_includes_queue_delay_across_wraparound() {
        assert_eq!(timestamp((1 << 32) + 10, u32::MAX - 4), (1 << 32) - 5);
        assert_eq!(timestamp(100, 103), 100);
        assert_eq!(timestamp(150, 100), 100);
    }

    #[test]
    fn registration_is_exclusive_and_released_on_stop() {
        let listener = Listener::start().expect("Raw Input");
        let target = mouse_target().unwrap().unwrap();
        assert!(Listener::start().is_none());
        assert_eq!(mouse_target().unwrap(), Some(target));
        drop(listener);
        assert!(mouse_target().unwrap().is_none());
    }

    #[test]
    #[ignore = "Wymaga myszy USB. Sprawdza listę Raw Input bez odczytu kliknięć."]
    fn raw_mice_match_physical_usb_instances() {
        use windows::Win32::UI::Input::{GetRawInputDeviceList, RAWINPUTDEVICELIST};
        let size = size_of::<RAWINPUTDEVICELIST>() as u32;
        let mut count = 0;
        assert_eq!(unsafe { GetRawInputDeviceList(None, &mut count, size) }, 0);
        assert!((1..=4096).contains(&count));
        let mut devices = vec![RAWINPUTDEVICELIST::default(); count as usize];
        let found = unsafe { GetRawInputDeviceList(Some(devices.as_mut_ptr()), &mut count, size) };
        assert!(found as usize <= devices.len());
        let usb = crate::hid::usb_instances();
        let mut hits = 0;
        for raw in &devices[..found as usize] {
            if raw.dwType == RIM_TYPEMOUSE
                && let Some(id) = instance(raw.hDevice)
            {
                let device = usb.iter().find(|d| d.id == id).expect("Identyfikator USB");
                eprintln!("Raw Input ↔ USB {:04X}:{:04X}", device.vid, device.pid);
                hits += 1;
            }
        }
        assert!(hits > 0);
    }
}
