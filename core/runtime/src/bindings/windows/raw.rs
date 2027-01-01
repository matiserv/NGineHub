//! Windows przydziela jedno okno Raw Input na klasę w procesie. Obsługa
//! przypisań i efekty RGB współdzielą mysz. Klawiaturę rejestrujemy oddzielnie
//! tylko na życzenie. Brak RIDEV_NOLEGACY pozostawia oryginalne wejście.
use super::{Event, OUR_INPUT, Pump, sided_key, source, wheel};
use std::collections::HashMap;
use std::io;
use std::panic::{AssertUnwindSafe, catch_unwind};
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};
use windows::Win32::Foundation::{HANDLE, HWND, LPARAM};
use windows::Win32::System::SystemInformation::GetTickCount64;
use windows::Win32::UI::Input::{
    GetRawInputData, GetRawInputDeviceInfoW, GetRegisteredRawInputDevices, HRAWINPUT,
    MOUSE_MOVE_ABSOLUTE, RAWINPUT, RAWINPUTDEVICE, RAWINPUTHEADER, RAWKEYBOARD, RAWMOUSE,
    RID_INPUT, RIDEV_DEVNOTIFY, RIDEV_INPUTSINK, RIDEV_REMOVE, RIDI_DEVICENAME, RIM_TYPEKEYBOARD,
    RIM_TYPEMOUSE, RegisterRawInputDevices,
};
use windows::Win32::UI::WindowsAndMessaging::{
    CreateWindowExW, DefWindowProcW, DestroyWindow, DispatchMessageW, HWND_MESSAGE, MSG,
    RI_KEY_BREAK, RI_KEY_E0, RI_MOUSE_BUTTON_4_DOWN, RI_MOUSE_BUTTON_4_UP, RI_MOUSE_BUTTON_5_DOWN,
    RI_MOUSE_BUTTON_5_UP, RI_MOUSE_LEFT_BUTTON_DOWN, RI_MOUSE_LEFT_BUTTON_UP,
    RI_MOUSE_MIDDLE_BUTTON_DOWN, RI_MOUSE_MIDDLE_BUTTON_UP, RI_MOUSE_RIGHT_BUTTON_DOWN,
    RI_MOUSE_RIGHT_BUTTON_UP, RI_MOUSE_WHEEL, WM_INPUT, WM_INPUT_DEVICE_CHANGE,
};
use windows::core::w;

const ENTRY_SIZE: u32 = size_of::<RAWINPUTDEVICE>() as u32;
const DESKTOP: u16 = 1;
const MOUSE: u16 = 2;
const KEYBOARD: u16 = 6;

// RGB and recorders share this Raw Input window. In the common case of no
// gesture in progress discard pure movement before locking or resolving USB.
static TRACKING: AtomicUsize = AtomicUsize::new(0);

pub(in crate::bindings) struct Motion(());

impl Motion {
    pub(in crate::bindings) fn start() -> Self {
        TRACKING.fetch_add(1, Ordering::Relaxed);
        Self(())
    }
}

impl Drop for Motion {
    fn drop(&mut self) {
        TRACKING.fetch_sub(1, Ordering::Relaxed);
    }
}

type Callback = Box<dyn FnMut(Option<&str>, Event, u32) + Send>;

struct Listener {
    id: usize,
    callback: Callback,
}

struct Receiver {
    listeners: Arc<Mutex<Vec<Listener>>>,
    _pump: Pump,
}

fn receiver(usage: u16) -> &'static Mutex<Option<Receiver>> {
    static POINTER: Mutex<Option<Receiver>> = Mutex::new(None);
    static KEYS: Mutex<Option<Receiver>> = Mutex::new(None);
    if usage == MOUSE { &POINTER } else { &KEYS }
}

pub struct Raw {
    usage: u16,
    id: usize,
}

impl Raw {
    pub(in crate::bindings) fn profile(
        mouse: bool,
        mut receive: impl FnMut(&str, Event) + Send + 'static,
    ) -> io::Result<Self> {
        Self::subscribe(
            if mouse { MOUSE } else { KEYBOARD },
            Box::new(move |device, event, _| {
                if let Some(id) = device {
                    receive(id, event);
                }
            }),
        )
    }

    pub fn start(
        mouse: bool,
        mut on_input: impl FnMut(&str, u16, bool) + Send + 'static,
    ) -> io::Result<Self> {
        let usage = if mouse { MOUSE } else { KEYBOARD };
        Self::subscribe(
            usage,
            Box::new(move |device, event, _| {
                if let Some(id) = device {
                    event.dispatch(&mut |vk, down| {
                        on_input(id, vk, down);
                        false
                    });
                }
            }),
        )
    }

    /// Efekty potrzebują także lewego przycisku i zwykłych myszy bez rodzica USB.
    pub(crate) fn clicks(
        mut on_click: impl FnMut(Option<&str>, u8, u64) + Send + 'static,
    ) -> io::Result<Self> {
        Self::subscribe(
            MOUSE,
            Box::new(move |device, event, time| {
                if let Some(button) = click(event) {
                    on_click(device, button, timestamp(unsafe { GetTickCount64() }, time));
                }
            }),
        )
    }

    fn subscribe(usage: u16, callback: Callback) -> io::Result<Self> {
        static NEXT: AtomicUsize = AtomicUsize::new(1);
        let id = NEXT.fetch_add(1, Ordering::Relaxed);
        let mut slot = receiver(usage).lock().unwrap();
        if let Some(shared) = &*slot {
            shared
                .listeners
                .lock()
                .unwrap()
                .push(Listener { id, callback });
        } else {
            let listeners = Arc::new(Mutex::new(vec![Listener { id, callback }]));
            let clients = listeners.clone();
            let pump = Pump::start(
                if usage == MOUSE {
                    "raw-mouse"
                } else {
                    "raw-keyboard"
                },
                move || Window::register(usage),
                move |window, message| window.handle(message, &clients),
            )?;
            *slot = Some(Receiver {
                listeners,
                _pump: pump,
            });
        }
        Ok(Self { usage, id })
    }
}

impl Drop for Raw {
    fn drop(&mut self) {
        let mut slot = receiver(self.usage).lock().unwrap();
        if let Some(shared) = &*slot {
            let mut listeners = shared.listeners.lock().unwrap();
            listeners.retain(|subscriber| subscriber.id != self.id);
            let stop = listeners.is_empty();
            drop(listeners);
            if stop {
                // Przed ponowną rejestracją tej klasy poczekaj na RIDEV_REMOVE.
                *slot = None;
            }
        }
    }
}

fn target(entries: &[RAWINPUTDEVICE], usage: u16) -> Option<HWND> {
    entries
        .iter()
        .find(|e| e.usUsagePage == DESKTOP && (e.usUsage == 0 || e.usUsage == usage))
        .map(|e| e.hwndTarget)
}

fn registered(usage: u16) -> io::Result<Option<HWND>> {
    let mut entries = [RAWINPUTDEVICE::default(); 64];
    let mut n = entries.len() as u32;
    let count =
        unsafe { GetRegisteredRawInputDevices(Some(entries.as_mut_ptr()), &mut n, ENTRY_SIZE) };
    let entries = entries
        .get(..count as usize)
        .ok_or_else(io::Error::last_os_error)?;
    Ok(target(entries, usage))
}

struct Window {
    handle: HWND,
    usage: u16,
    devices: HashMap<usize, Option<String>>,
}

impl Window {
    fn register(usage: u16) -> io::Result<Self> {
        if registered(usage)?.is_some() {
            return Err(io::ErrorKind::AddrInUse.into());
        }
        let handle = unsafe {
            CreateWindowExW(
                Default::default(),
                w!("STATIC"),
                w!("NGineHub Raw Input"),
                Default::default(),
                0,
                0,
                0,
                0,
                Some(HWND_MESSAGE),
                None,
                None,
                None,
            )?
        };
        let window = Self {
            handle,
            usage,
            devices: HashMap::new(),
        };
        let entry = RAWINPUTDEVICE {
            usUsagePage: DESKTOP,
            usUsage: usage,
            dwFlags: RIDEV_INPUTSINK | RIDEV_DEVNOTIFY,
            hwndTarget: handle,
        };
        unsafe { RegisterRawInputDevices(&[entry], ENTRY_SIZE)? };
        Ok(window)
    }

    fn handle(&mut self, message: &MSG, clients: &Mutex<Vec<Listener>>) {
        if message.hwnd == self.handle && message.message == WM_INPUT {
            if let Some(packet) = read(message.lParam, self.usage) {
                let device = packet.header.hDevice;
                let id = self
                    .devices
                    .entry(device.0 as usize)
                    .or_insert_with(|| instance(device));
                let mut listeners = clients.lock().unwrap();
                decode(&packet, |event| {
                    notify(&mut listeners, id.as_deref(), event, message.time)
                });
            }
            // Zwalnia pamięć należącą do komunikatu pierwszoplanowego.
            unsafe { DefWindowProcW(self.handle, WM_INPUT, message.wParam, message.lParam) };
        } else {
            if message.hwnd == self.handle
                && message.message == WM_INPUT_DEVICE_CHANGE
                && let Some(Some(id)) = self.devices.remove(&(message.lParam.0 as usize))
            {
                notify(
                    &mut clients.lock().unwrap(),
                    Some(&id),
                    Event::Removed,
                    message.time,
                );
            }
            unsafe { DispatchMessageW(message) };
        }
    }
}

fn notify(listeners: &mut Vec<Listener>, id: Option<&str>, event: Event, time: u32) {
    listeners.retain_mut(|listener| {
        catch_unwind(AssertUnwindSafe(|| (listener.callback)(id, event, time))).is_ok()
    });
}

fn relative(mouse: &RAWMOUSE) -> bool {
    mouse.usFlags.0 & MOUSE_MOVE_ABSOLUTE.0 == 0 && (mouse.lLastX != 0 || mouse.lLastY != 0)
}

impl Drop for Window {
    fn drop(&mut self) {
        if let Ok(Some(target)) = registered(self.usage)
            && target == self.handle
        {
            let remove = RAWINPUTDEVICE {
                usUsagePage: DESKTOP,
                usUsage: self.usage,
                dwFlags: RIDEV_REMOVE,
                hwndTarget: HWND::default(),
            };
            let _ = unsafe { RegisterRawInputDevices(&[remove], ENTRY_SIZE) };
        }
        let _ = unsafe { DestroyWindow(self.handle) };
    }
}

fn read(param: LPARAM, usage: u16) -> Option<RAWINPUT> {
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
    accepts(&raw, usage, copied).then_some(raw)
}

fn accepts(raw: &RAWINPUT, usage: u16, copied: u32) -> bool {
    if copied != raw.header.dwSize
        || copied as usize > size_of::<RAWINPUT>()
        || raw.header.hDevice.is_invalid()
    {
        return false;
    }
    let payload = (copied as usize).saturating_sub(size_of::<RAWINPUTHEADER>());
    // SAFETY: przed odczytem wariantu unii sprawdzamy typ i długość raportu.
    if usage == MOUSE && raw.header.dwType == RIM_TYPEMOUSE.0 && payload >= size_of::<RAWMOUSE>() {
        let mouse = unsafe { raw.data.mouse };
        mouse.ulExtraInformation != OUR_INPUT
            && (unsafe { mouse.Anonymous.Anonymous.usButtonFlags } != 0
                || TRACKING.load(Ordering::Relaxed) != 0 && relative(&mouse))
    } else if usage == KEYBOARD
        && raw.header.dwType == RIM_TYPEKEYBOARD.0
        && payload >= size_of::<RAWKEYBOARD>()
    {
        let key = unsafe { raw.data.keyboard };
        key.ExtraInformation != OUR_INPUT
            && key.MakeCode != 0xff
            && (8..=254).contains(&key.VKey)
            && source(key_code(key))
    } else {
        false
    }
}

fn key_code(key: RAWKEYBOARD) -> u16 {
    sided_key(
        key.VKey,
        key.MakeCode,
        u32::from(key.Flags) & RI_KEY_E0 != 0,
    )
}

const BUTTONS: [(u16, u32, u32); 5] = [
    (1, RI_MOUSE_LEFT_BUTTON_DOWN, RI_MOUSE_LEFT_BUTTON_UP),
    (2, RI_MOUSE_RIGHT_BUTTON_DOWN, RI_MOUSE_RIGHT_BUTTON_UP),
    (4, RI_MOUSE_MIDDLE_BUTTON_DOWN, RI_MOUSE_MIDDLE_BUTTON_UP),
    (5, RI_MOUSE_BUTTON_4_DOWN, RI_MOUSE_BUTTON_4_UP),
    (6, RI_MOUSE_BUTTON_5_DOWN, RI_MOUSE_BUTTON_5_UP),
];

fn click(event: Event) -> Option<u8> {
    let Event::Button(key, true) = event else {
        return None;
    };
    BUTTONS
        .iter()
        .position(|&(vk, _, _)| vk == key)
        .map(|i| i as u8)
}

fn decode(raw: &RAWINPUT, mut emit: impl FnMut(Event)) {
    // SAFETY: read() przekazuje raport sprawdzony przez accepts().
    if raw.header.dwType == RIM_TYPEKEYBOARD.0 {
        let key = unsafe { raw.data.keyboard };
        emit(Event::Button(
            key_code(key),
            u32::from(key.Flags) & RI_KEY_BREAK == 0,
        ));
    } else if raw.header.dwType == RIM_TYPEMOUSE.0 {
        let mouse = unsafe { raw.data.mouse };
        if relative(&mouse) && TRACKING.load(Ordering::Relaxed) != 0 {
            // Count the last movement in the packet before resolving a release.
            emit(Event::Motion(mouse.lLastX, mouse.lLastY));
        }
        let buttons = unsafe { mouse.Anonymous.Anonymous };
        let flags = u32::from(buttons.usButtonFlags);
        for (vk, down, up) in BUTTONS {
            if flags & down != 0 {
                emit(Event::Button(vk, true));
            }
            if flags & up != 0 {
                emit(Event::Button(vk, false));
            }
        }
        if flags & RI_MOUSE_WHEEL != 0
            && let Some(event) = wheel(buttons.usButtonData as i16)
        {
            emit(event);
        }
    }
}

fn timestamp(now: u64, message_time: u32) -> u64 {
    // MSG.time zawija się co ok. 49 dni. Silniki mają wspólny zegar GetTickCount64.
    let delta = (now as u32).wrapping_sub(message_time) as i32;
    now.saturating_sub(delta.max(0) as u64)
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
    use crate::bindings::WHEEL_DOWN;
    use windows::Win32::UI::Input::{RAWINPUT_0, RAWMOUSE_0, RAWMOUSE_0_0};

    fn header(kind: u32, bytes: usize) -> RAWINPUTHEADER {
        // Wyłącznie lokalny identyfikator testowy. Nie przekazujemy go do Win32.
        RAWINPUTHEADER {
            dwType: kind,
            dwSize: (size_of::<RAWINPUTHEADER>() + bytes) as u32,
            hDevice: HANDLE(std::ptr::without_provenance_mut(42)),
            ..Default::default()
        }
    }

    fn mouse(flags: u16, delta: i16, tag: u32) -> RAWINPUT {
        RAWINPUT {
            header: header(RIM_TYPEMOUSE.0, size_of::<RAWMOUSE>()),
            data: RAWINPUT_0 {
                mouse: RAWMOUSE {
                    Anonymous: RAWMOUSE_0 {
                        Anonymous: RAWMOUSE_0_0 {
                            usButtonFlags: flags,
                            usButtonData: delta as u16,
                        },
                    },
                    ulExtraInformation: tag,
                    ..Default::default()
                },
            },
        }
    }

    #[test]
    fn button_down_only_including_simultaneous_clicks() {
        let buttons = |flags| {
            let mut selected = Vec::new();
            decode(&mouse(flags, -120, 0), |event| {
                selected.extend(click(event))
            });
            selected
        };
        assert_eq!(buttons(0x155), [0, 1, 2, 3, 4]);
        assert_eq!(buttons(0x104), [1, 4]);
        assert!(buttons(0x2aa | 0xc00).is_empty());
        assert!(buttons(0).is_empty());
    }

    #[test]
    fn raw_mouse_keeps_releases_for_bindings_and_skips_synthetic_packets() {
        let mut packet = mouse(0x400 | 0x40 | 0x200, -120, 0);
        let size = packet.header.dwSize;
        assert!(accepts(&packet, MOUSE, size));
        let mut events = Vec::new();
        decode(&packet, |event| events.push(event));
        assert_eq!(
            events,
            [
                Event::Button(5, true),
                Event::Button(6, false),
                Event::Wheel(WHEEL_DOWN)
            ]
        );
        assert!(!accepts(&packet, KEYBOARD, size));
        assert!(!accepts(&packet, MOUSE, size - 1));
        assert!(!accepts(&mouse(0x40, 0, OUR_INPUT), MOUSE, size));
        assert!(!accepts(&mouse(0, 0, 0), MOUSE, size));
        packet.header.hDevice = HANDLE::default();
        assert!(!accepts(&packet, MOUSE, size));
    }

    #[test]
    fn only_relative_hardware_motion_counts_and_the_last_packet_precedes_release() {
        let _demand = Motion::start();
        let mut moved = mouse(0, 0, 0);
        moved.data.mouse.lLastX = 50;
        assert!(accepts(&moved, MOUSE, moved.header.dwSize));
        let mut last = mouse(0x80, 0, 0);
        last.data.mouse.lLastY = -120;
        let mut events = vec![];
        decode(&last, |event| events.push(event));
        assert_eq!(events, [Event::Motion(0, -120), Event::Button(5, false)]);
        moved.data.mouse.usFlags = MOUSE_MOVE_ABSOLUTE;
        assert!(!accepts(&moved, MOUSE, moved.header.dwSize));
        let mut ours = mouse(0, 0, OUR_INPUT);
        ours.data.mouse.lLastX = 99;
        assert!(!accepts(&ours, MOUSE, ours.header.dwSize));
    }

    #[test]
    fn raw_keyboard_uses_its_own_packet_size_and_rejects_invalid_keys() {
        let keyboard = |vk, scan, tag| RAWINPUT {
            header: header(RIM_TYPEKEYBOARD.0, size_of::<RAWKEYBOARD>()),
            data: RAWINPUT_0 {
                keyboard: RAWKEYBOARD {
                    VKey: vk,
                    MakeCode: scan,
                    Flags: (RI_KEY_E0 | RI_KEY_BREAK) as u16,
                    ExtraInformation: tag,
                    ..Default::default()
                },
            },
        };
        let packet = keyboard(0x11, 0x1d, 0);
        let size = packet.header.dwSize;
        assert!(accepts(&packet, KEYBOARD, size));
        let mut events = Vec::new();
        decode(&packet, |event| events.push(event));
        assert_eq!(events, [Event::Button(0xa3, false)]);
        assert!(!accepts(&packet, MOUSE, size));
        assert!(!accepts(&keyboard(0x11, 0x1d, OUR_INPUT), KEYBOARD, size));
        assert!(!accepts(&keyboard(0xff, 0, 0), KEYBOARD, size));
        assert!(!accepts(&keyboard(0x41, 0xff, 0), KEYBOARD, size));
    }

    #[test]
    fn does_not_overwrite_another_window_or_an_entire_desktop_usage_page() {
        let entry = |usage| RAWINPUTDEVICE {
            usUsagePage: DESKTOP,
            usUsage: usage,
            ..Default::default()
        };
        assert!(target(&[], MOUSE).is_none());
        assert!(target(&[entry(KEYBOARD)], MOUSE).is_none());
        assert!(target(&[entry(MOUSE)], KEYBOARD).is_none());
        for usage in [MOUSE, KEYBOARD] {
            assert!(target(&[entry(0)], usage).is_some());
            assert!(target(&[entry(usage)], usage).is_some());
        }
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
