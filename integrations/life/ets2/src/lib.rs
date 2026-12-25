//! Dodatek do Euro Truck Simulator 2 i American Truck Simulator. Gra sama go
//! wczytuje z folderu `bin/win_x64/plugins` i podaje mu obroty, a on wystawia
//! je w pamięci współdzielonej dla silnika LifeNgine. Niczego w grze nie
//! zmienia.
//!
//! Układ struktur odpowiada SCS Telemetry SDK 1.0 i 1.1.

use std::ffi::{CStr, c_char, c_void};
use std::sync::atomic::{AtomicPtr, AtomicU32, Ordering::Relaxed, Ordering::Release};

use windows::Win32::Foundation::{CloseHandle, INVALID_HANDLE_VALUE};
use windows::Win32::System::Memory::{
    CreateFileMappingW, FILE_MAP_WRITE, MapViewOfFile, PAGE_READWRITE,
};
use windows::core::HSTRING;

/// To samo miejsce czyta `engine/src/telemetry.rs`.
#[repr(C)]
struct Shared {
    /// Rośnie co klatkę, więc silnik widzi pauzę i zamknięcie gry.
    counter: AtomicU32,
    /// Bity liczby `f32`.
    rpm: AtomicU32,
    limit: AtomicU32,
}

static SHARED: AtomicPtr<Shared> = AtomicPtr::new(std::ptr::null_mut());

fn shared() -> Option<&'static Shared> {
    // Pamięć zostaje do zamknięcia gry.
    unsafe { SHARED.load(Relaxed).as_ref() }
}

const OK: i32 = 0;
const UNSUPPORTED: i32 = -1;
const GENERIC_ERROR: i32 = -7;
const ANY_INDEX: u32 = u32::MAX;
const FLOAT: u32 = 5;
const FRAME_END: u32 = 2;
const CONFIGURATION: u32 = 5;

#[repr(C)]
struct Value {
    kind: u32,
    _padding: u32,
    /// Największa wartość w SDK ma 40 bajtów.
    data: [u64; 5],
}

#[repr(C)]
struct NamedValue {
    name: *const c_char,
    index: u32,
    _padding: u32,
    value: Value,
}

#[repr(C)]
struct Configuration {
    id: *const c_char,
    attributes: *const NamedValue,
}

const _: () = assert!(size_of::<Value>() == 48 && size_of::<NamedValue>() == 64);

type OnEvent = unsafe extern "system" fn(u32, *const c_void, *mut c_void);
type OnChannel = unsafe extern "system" fn(*const c_char, u32, *const Value, *mut c_void);

#[repr(C)]
pub struct Parameters {
    game_name: *const c_char,
    game_id: *const c_char,
    game_version: u32,
    _padding: u32,
    log: *const c_void,
    register_event: unsafe extern "system" fn(u32, OnEvent, *mut c_void) -> i32,
    unregister_event: *const c_void,
    register_channel:
        unsafe extern "system" fn(*const c_char, u32, u32, u32, OnChannel, *mut c_void) -> i32,
    unregister_channel: *const c_void,
}

const _: () = assert!(size_of::<Parameters>() == 64);

impl Value {
    fn float(&self) -> Option<f32> {
        (self.kind == FLOAT).then(|| f32::from_bits(self.data[0] as u32))
    }
}

/// Gra woła to raz, przy wczytaniu dodatku.
///
/// # Safety
/// `parameters` musi wskazywać strukturę z SDK w podanej wersji.
#[unsafe(no_mangle)]
pub unsafe extern "system" fn scs_telemetry_init(
    version: u32,
    parameters: *const Parameters,
) -> i32 {
    // Znamy tylko pierwszą główną wersję.
    if version >> 16 != 1 {
        return UNSUPPORTED;
    }
    let Some(parameters) = (unsafe { parameters.as_ref() }) else {
        return GENERIC_ERROR;
    };
    if !share() {
        return GENERIC_ERROR;
    }
    let none = std::ptr::null_mut();
    unsafe {
        let results = [
            (parameters.register_event)(CONFIGURATION, on_configuration, none),
            (parameters.register_event)(FRAME_END, on_frame, none),
            (parameters.register_channel)(
                c"truck.engine.rpm".as_ptr(),
                ANY_INDEX,
                FLOAT,
                0,
                on_rpm,
                none,
            ),
        ];
        // Po błędzie gra sama cofa to, co zdążyliśmy zarejestrować.
        if results == [OK; 3] {
            OK
        } else {
            GENERIC_ERROR
        }
    }
}

#[unsafe(no_mangle)]
pub extern "system" fn scs_telemetry_shutdown() {
    if let Some(shared) = shared() {
        shared.rpm.store(0, Relaxed);
        shared.limit.store(0, Relaxed);
    }
}

fn share() -> bool {
    if shared().is_some() {
        return true;
    }
    unsafe {
        let size = size_of::<Shared>() as u32;
        let name = if cfg!(test) {
            HSTRING::from(format!(r"Local\LifeNgine.ETS2.test.{}", std::process::id()))
        } else {
            HSTRING::from(r"Local\LifeNgine.ETS2")
        };
        let Ok(handle) =
            CreateFileMappingW(INVALID_HANDLE_VALUE, None, PAGE_READWRITE, 0, size, &name)
        else {
            return false;
        };
        let view = MapViewOfFile(handle, FILE_MAP_WRITE, 0, 0, size_of::<Shared>());
        if view.Value.is_null() {
            let _ = CloseHandle(handle);
            return false;
        }
        // Nazwany uchwyt musi istnieć, gdy silnik dołączy dopiero po starcie gry.
        SHARED.store(view.Value.cast(), Relaxed);
        true
    }
}

unsafe extern "system" fn on_rpm(_: *const c_char, _: u32, value: *const Value, _: *mut c_void) {
    let rpm = unsafe { value.as_ref() }.and_then(Value::float);
    if let (Some(rpm), Some(shared)) = (rpm, shared()) {
        shared.rpm.store(rpm.to_bits(), Relaxed);
    }
}

unsafe extern "system" fn on_frame(_: u32, _: *const c_void, _: *mut c_void) {
    if let Some(shared) = shared() {
        shared.counter.fetch_add(1, Release);
    }
}

/// Przychodzi przy zmianie ciężarówki.
unsafe extern "system" fn on_configuration(_: u32, info: *const c_void, _: *mut c_void) {
    unsafe {
        let Some(configuration) = info.cast::<Configuration>().as_ref() else {
            return;
        };
        if configuration.id.is_null() || CStr::from_ptr(configuration.id) != c"truck" {
            return;
        }
        let mut limit = 0.0;
        let mut attribute = configuration.attributes;
        // Listę kończy wpis bez nazwy.
        while let Some(entry) = attribute.as_ref().filter(|entry| !entry.name.is_null()) {
            if CStr::from_ptr(entry.name) == c"rpm.limit" {
                limit = entry.value.float().unwrap_or(0.0);
            }
            attribute = attribute.add(1);
        }
        if let Some(shared) = shared() {
            shared.limit.store(limit.to_bits(), Relaxed);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::ptr::null;
    use std::sync::Mutex;

    static EVENTS: Mutex<Vec<(u32, OnEvent)>> = Mutex::new(Vec::new());
    static CHANNELS: Mutex<Vec<(String, OnChannel)>> = Mutex::new(Vec::new());

    unsafe extern "system" fn event(kind: u32, call: OnEvent, _: *mut c_void) -> i32 {
        EVENTS.lock().unwrap().push((kind, call));
        OK
    }

    unsafe extern "system" fn channel(
        name: *const c_char,
        _: u32,
        _: u32,
        _: u32,
        call: OnChannel,
        _: *mut c_void,
    ) -> i32 {
        let name = unsafe { CStr::from_ptr(name) }
            .to_string_lossy()
            .into_owned();
        CHANNELS.lock().unwrap().push((name, call));
        OK
    }

    fn value(kind: u32, number: f32) -> Value {
        Value {
            kind,
            _padding: 0,
            data: [u64::from(number.to_bits()), 0, 0, 0, 0],
        }
    }

    /// Udaje grę: wczytuje dodatek, podaje ciężarówkę i kilka klatek.
    #[test]
    fn the_game_fills_the_shared_memory() {
        let parameters = Parameters {
            game_name: null(),
            game_id: null(),
            game_version: 0,
            _padding: 0,
            log: null(),
            register_event: event,
            unregister_event: null(),
            register_channel: channel,
            unregister_channel: null(),
        };
        let none = std::ptr::null_mut();
        unsafe {
            assert_eq!(scs_telemetry_init(0x0002_0000, &parameters), UNSUPPORTED);
            assert_eq!(scs_telemetry_init(0x0001_0001, null()), GENERIC_ERROR);
            assert_eq!(scs_telemetry_init(0x0001_0001, &parameters), OK);
        }
        let named = |name: *const c_char, value| NamedValue {
            name,
            index: ANY_INDEX,
            _padding: 0,
            value,
        };
        let attributes = [
            named(c"brand".as_ptr(), value(12, 0.0)),
            named(c"rpm.limit".as_ptr(), value(FLOAT, 2500.0)),
            named(null(), value(0, 0.0)),
        ];
        let truck = Configuration {
            id: c"truck".as_ptr(),
            attributes: attributes.as_ptr(),
        };
        let job = Configuration {
            id: c"job".as_ptr(),
            attributes: attributes[2..].as_ptr(),
        };
        let events = EVENTS.lock().unwrap();
        let on = |kind| events.iter().find(|e| e.0 == kind).unwrap().1;
        let (name, rpm) = &CHANNELS.lock().unwrap()[0];
        assert_eq!(name, "truck.engine.rpm");
        unsafe {
            for info in [&truck, &job] {
                on(CONFIGURATION)(CONFIGURATION, (&raw const *info).cast(), none);
            }
            rpm(null(), ANY_INDEX, &value(FLOAT, 1400.0), none);
            rpm(null(), ANY_INDEX, null(), none);
            on(FRAME_END)(FRAME_END, null(), none);
        }
        let shared = shared().unwrap();
        let float = |bits: &AtomicU32| f32::from_bits(bits.load(Relaxed));
        assert_eq!((float(&shared.rpm), float(&shared.limit)), (1400.0, 2500.0));
        assert_eq!(shared.counter.load(Relaxed), 1);
        scs_telemetry_shutdown();
        assert_eq!(float(&shared.rpm), 0.0);
    }
}
