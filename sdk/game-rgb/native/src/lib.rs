//! NGineHub's optional native lighting provider.
//! See README.md for the C ABI, supported layouts and ownership rules.
mod effect;
#[cfg(test)]
mod tests;
mod transport;

use effect::{Effect, Surface};
use std::{
    collections::HashMap,
    ffi::c_void,
    panic::{AssertUnwindSafe, catch_unwind},
    sync::{
        Mutex,
        atomic::{AtomicU64, Ordering},
    },
};
use transport::Connection;

const UNSUPPORTED: i32 = 50;
const BAD_PARAM: i32 = 87;
const OFFLINE: i32 = 1062;
const NOT_FOUND: i32 = 1168;
const ALREADY_INITIALIZED: i32 = 1247;
const UNAVAILABLE: i32 = 4319;
const INVALID_STATE: i32 = 5023;
const FAILED: i32 = 0x80004005_u32 as i32;
const LIMIT: usize = 1024;
type Result<T> = std::result::Result<T, i32>;

#[derive(Clone, Copy, Debug, Eq, Hash, PartialEq)]
#[repr(C)]
pub struct Guid(pub u32, pub u16, pub u16, pub [u8; 8]);

/// Unicode APPINFOTYPE. Only the title is read and sent.
#[repr(C)]
pub struct AppInfo {
    pub title: [u16; 256],
    pub description: [u16; 1024],
    pub author: [u16; 256],
    pub contact: [u16; 256],
    pub supported: u32,
    pub category: u32,
}

// Null, alignment, overflow and page checks do not replace the C caller's
// obligation to supply a live, properly sized, initialized object.
fn check<T>(ptr: *const T, count: usize, write: bool) -> Result<()> {
    let bytes = size_of::<T>().checked_mul(count).ok_or(BAD_PARAM)?;
    let end = ptr.addr().checked_add(bytes).ok_or(BAD_PARAM)?;
    if ptr.addr() < 65536 || !ptr.is_aligned() || bytes > isize::MAX as usize {
        return Err(BAD_PARAM);
    }
    #[cfg(windows)]
    {
        use windows::Win32::System::Memory::*;
        let mut cursor = ptr.addr();
        while cursor < end {
            let mut page = MEMORY_BASIC_INFORMATION::default();
            // SAFETY: VirtualQuery examines this process's page descriptors.
            // Its only output is a stack object of the specified size.
            let n = unsafe {
                VirtualQuery(Some(cursor as *const c_void), &mut page, size_of_val(&page))
            };
            if n == 0 || page.State != MEM_COMMIT || page.Protect.contains(PAGE_GUARD) {
                return Err(BAD_PARAM);
            }
            let flags = PAGE_PROTECTION_FLAGS(page.Protect.0 & 255);
            let writable = matches!(
                flags,
                PAGE_READWRITE | PAGE_WRITECOPY | PAGE_EXECUTE_READWRITE | PAGE_EXECUTE_WRITECOPY
            );
            if !writable && (write || !matches!(flags, PAGE_READONLY | PAGE_EXECUTE_READ)) {
                return Err(BAD_PARAM);
            }
            cursor = page
                .BaseAddress
                .addr()
                .checked_add(page.RegionSize)
                .filter(|&v| v > cursor)
                .ok_or(BAD_PARAM)?;
        }
    }
    #[cfg(not(windows))]
    let _ = (end, write);
    Ok(())
}

struct State {
    connection: Connection,
    effects: HashMap<Guid, Effect>,
}

static STATE: Mutex<Option<State>> = Mutex::new(None);
static NEXT_ID: AtomicU64 = AtomicU64::new(1);

fn boundary(f: impl FnOnce() -> Result<()>) -> i32 {
    match catch_unwind(AssertUnwindSafe(f)) {
        Ok(Ok(())) => 0,
        Ok(Err(code)) => code,
        Err(_) => FAILED,
    }
}

fn active(f: impl FnOnce(&mut State) -> Result<()>) -> i32 {
    boundary(|| {
        let mut slot = STATE.lock().map_err(|_| FAILED)?;
        f(slot.as_mut().ok_or(INVALID_STATE)?)
    })
}

fn init(port: u16, title: &str) -> Result<()> {
    let mut slot = STATE.lock().map_err(|_| FAILED)?;
    if slot.is_some() {
        return Err(ALREADY_INITIALIZED);
    }
    let mut title: String = title.trim().chars().take(64).collect();
    while title.len() > 128 {
        title.pop();
    }
    if title.is_empty() || title.chars().any(char::is_control) {
        return Err(BAD_PARAM);
    }
    *slot = Some(State {
        connection: Connection::new(port, &title)?,
        effects: HashMap::new(),
    });
    Ok(())
}

#[unsafe(no_mangle)]
pub extern "C" fn Init() -> i32 {
    boundary(|| {
        let app = std::env::current_exe().ok();
        let title = app
            .as_ref()
            .and_then(|p| p.file_name()?.to_str())
            .unwrap_or("NGine");
        init(transport::port()?, title)
    })
}

/// # Safety
/// Pass a live Unicode APPINFOTYPE with a terminated UTF-16 title.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn InitSDK(info: *const AppInfo) -> i32 {
    boundary(|| {
        check(info, 1, false)?;
        let mut units = Vec::new();
        for i in 0..256 {
            // SAFETY: title is the first field of AppInfo. Stop before any
            // uninitialized tail and never read description or author details.
            let unit = unsafe { info.cast::<u16>().add(i).read() };
            if unit == 0 {
                let title = String::from_utf16(&units).map_err(|_| BAD_PARAM)?;
                return init(transport::port()?, &title);
            }
            units.push(unit);
        }
        Err(BAD_PARAM)
    })
}

#[unsafe(no_mangle)]
pub extern "C" fn UnInit() -> i32 {
    boundary(|| {
        let mut slot = STATE.lock().map_err(|_| FAILED)?;
        let state = slot.take().ok_or(INVALID_STATE)?;
        state.connection.close()
    })
}

unsafe fn create(surface: Surface, kind: i32, param: *const c_void, output: *mut Guid) -> i32 {
    active(|state| {
        if !output.is_null() {
            check(output, 1, true)?;
            if state.effects.len() >= LIMIT {
                return Err(259);
            }
        }
        // SAFETY: all exported wrappers require this exact layout.
        let effect = unsafe { surface.decode(kind, param)? };
        if output.is_null() {
            return state.connection.apply(effect.resource, &effect.body);
        }
        // Opaque IDs are local to the loaded library, independent of expiring
        // HTTP sessions. A later Init cannot reuse an old caller's ID.
        let number = NEXT_ID.fetch_add(1, Ordering::Relaxed);
        let id = Guid(0x4e47494e, 0x4552, 0x4742, number.to_be_bytes());
        state.effects.insert(id, effect);
        // SAFETY: output is the caller's writable GUID, checked above.
        unsafe { output.write(id) };
        Ok(())
    })
}

macro_rules! device {
    ($name:ident, $surface:ident) => {
        /// # Safety
        /// Supply the documented parameter block for this device and effect.
        /// A non-null output must point to a separate writable GUID.
        #[unsafe(no_mangle)]
        pub unsafe extern "C" fn $name(kind: i32, param: *const c_void, output: *mut Guid) -> i32 {
            unsafe { create(Surface::$surface, kind, param, output) }
        }
    };
}
device!(CreateKeyboardEffect, Keyboard);
device!(CreateMouseEffect, Mouse);
device!(CreateMousepadEffect, Mousepad);
device!(CreateHeadsetEffect, Headset);
device!(CreateKeypadEffect, Keypad);
device!(CreateChromaLinkEffect, Link);

/// # Safety
/// For the desktop device pass the matching Desktop parameter block.
/// A non-null output must point to a separate writable GUID.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn CreateEffect(
    device: Guid,
    kind: i32,
    param: *const c_void,
    output: *mut Guid,
) -> i32 {
    if device != effect::DESKTOP {
        return active(|_| Err(UNAVAILABLE));
    }
    unsafe { create(Surface::Desktop, kind, param, output) }
}

#[unsafe(no_mangle)]
pub extern "C" fn SetEffect(id: Guid) -> i32 {
    active(|s| {
        let effect = s.effects.get(&id).ok_or(NOT_FOUND)?;
        s.connection.apply(effect.resource, &effect.body)
    })
}

#[unsafe(no_mangle)]
pub extern "C" fn DeleteEffect(id: Guid) -> i32 {
    active(|s| s.effects.remove(&id).map(|_| ()).ok_or(NOT_FOUND))
}

// Optional discovery/notification symbols: never pretend a physical device
// or callback is available to this software-only output.
#[unsafe(no_mangle)]
pub extern "C" fn QueryDevice(_: Guid, _: *mut c_void) -> i32 {
    UNSUPPORTED
}
#[unsafe(no_mangle)]
pub extern "C" fn RegisterEventNotification(_: *mut c_void) -> i32 {
    UNSUPPORTED
}
#[unsafe(no_mangle)]
pub extern "C" fn UnregisterEventNotification() -> i32 {
    UNSUPPORTED
}
