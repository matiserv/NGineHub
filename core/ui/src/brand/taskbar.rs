//! Windows may keep the pre-rebrand taskbar group for the same executable path.
//! Give the hub a stable identity and specify what pinning the group launches.
use windows::{
    Win32::{
        Foundation::{HWND, LPARAM, LRESULT, PROPERTYKEY, WPARAM},
        Storage::EnhancedStorage::{
            PKEY_AppUserModel_ID, PKEY_AppUserModel_RelaunchCommand,
            PKEY_AppUserModel_RelaunchDisplayNameResource, PKEY_AppUserModel_RelaunchIconResource,
        },
        System::{
            Com::StructuredStorage::{PROPVARIANT, PVCHF_DEFAULT, PropVariantChangeType},
            Variant::VT_LPWSTR,
        },
        UI::{
            Shell::{
                DefSubclassProc,
                PropertiesSystem::{IPropertyStore, SHGetPropertyStoreForWindow},
                RemoveWindowSubclass, SetWindowSubclass,
            },
            WindowsAndMessaging::{
                GCLP_HICON, GCLP_HICONSM, ICON_BIG, ICON_SMALL, SendMessageW, WM_DESTROY,
                WM_SETICON,
            },
        },
    },
    core::Result,
};

const APP_ID: &str = "NGineHub.Desktop";
// Setting the ID last tells Explorer to use the other three properties.
const KEYS: [PROPERTYKEY; 4] = [
    PKEY_AppUserModel_RelaunchCommand,
    PKEY_AppUserModel_RelaunchIconResource,
    PKEY_AppUserModel_RelaunchDisplayNameResource,
    PKEY_AppUserModel_ID,
];

pub(super) fn configure(window: HWND) -> Result<()> {
    // SAFETY: GPUI created this window on the current thread. Its shared
    // class icons outlive the window, including repeated opens from the tray.
    unsafe {
        for (kind, index) in [(ICON_BIG, GCLP_HICON), (ICON_SMALL, GCLP_HICONSM)] {
            #[cfg(target_pointer_width = "64")]
            use windows::Win32::UI::WindowsAndMessaging::GetClassLongPtrW as class_icon;
            #[cfg(target_pointer_width = "32")]
            use windows::Win32::UI::WindowsAndMessaging::GetClassLongW as class_icon;
            let icon = class_icon(window, index) as isize;
            if icon != 0 {
                SendMessageW(
                    window,
                    WM_SETICON,
                    Some(WPARAM(kind as usize)),
                    Some(LPARAM(icon)),
                );
            }
        }
        let exe = std::env::current_exe()?;
        let exe = exe.display();
        let store: IPropertyStore = SHGetPropertyStoreForWindow(window)?;
        SetWindowSubclass(window, Some(on_destroy), 1, 0).ok()?;
        // Negative IDs address an icon resource directly. core/resources.rs
        // embeds the hub logo as group 1 in installed and portable builds.
        let command = format!("\"{exe}\"");
        let icon = format!("{exe},-1");
        for (key, text) in KEYS
            .iter()
            .zip([command.as_str(), &icon, "NGineHub", APP_ID])
        {
            if let Err(error) = set_text(&store, key, text) {
                clear(&store);
                return Err(error);
            }
        }
    }
    Ok(())
}

fn set_text(store: &IPropertyStore, key: &PROPERTYKEY, text: &str) -> Result<()> {
    // PROPVARIANT::from(&str) is a BSTR. Shell string properties require LPWSTR.
    let mut value = PROPVARIANT::default();
    // SAFETY: both variants live through SetValue, which copies the value.
    unsafe {
        PropVariantChangeType(
            &mut value,
            &PROPVARIANT::from(text),
            PVCHF_DEFAULT,
            VT_LPWSTR,
        )?;
        store.SetValue(key, &value)
    }
}

fn clear(store: &IPropertyStore) {
    for key in KEYS.iter().rev() {
        // SAFETY: VT_EMPTY removes only the properties installed above.
        let _ = unsafe { store.SetValue(key, &PROPVARIANT::default()) };
    }
}

unsafe extern "system" fn on_destroy(
    window: HWND,
    message: u32,
    w: WPARAM,
    l: LPARAM,
    id: usize,
    _: usize,
) -> LRESULT {
    // SAFETY: remove the shell properties while the HWND is still valid.
    // A close request may be cancelled by the unsaved layout dialog.
    unsafe {
        if message == WM_DESTROY {
            let _ = RemoveWindowSubclass(window, Some(on_destroy), id);
            if let Ok(store) = SHGetPropertyStoreForWindow::<IPropertyStore>(window) {
                clear(&store);
            }
        }
        DefSubclassProc(window, message, w, l)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use windows::{
        Win32::{
            System::Com::{COINIT_APARTMENTTHREADED, CoInitializeEx, CoUninitialize},
            UI::WindowsAndMessaging::{CreateWindowExW, DestroyWindow, WS_POPUP},
        },
        core::w,
    };

    #[test]
    fn hub_taskbar_group_uses_its_own_icon_and_quoted_executable() {
        // SAFETY: the test owns this invisible window and its STA on this thread.
        unsafe {
            CoInitializeEx(None, COINIT_APARTMENTTHREADED).ok().unwrap();
            let hwnd = CreateWindowExW(
                Default::default(),
                w!("STATIC"),
                w!("NGineHub test"),
                WS_POPUP,
                0,
                0,
                1,
                1,
                None,
                None,
                None,
                None,
            )
            .unwrap();
            configure(hwnd).unwrap();
            let store: IPropertyStore = SHGetPropertyStoreForWindow(hwnd).unwrap();
            let exe = std::env::current_exe().unwrap();
            for (key, expected) in [
                (PKEY_AppUserModel_ID, "NGineHub.Desktop".to_owned()),
                (
                    PKEY_AppUserModel_RelaunchCommand,
                    format!("\"{}\"", exe.display()),
                ),
                (
                    PKEY_AppUserModel_RelaunchIconResource,
                    format!("{},-1", exe.display()),
                ),
                (
                    PKEY_AppUserModel_RelaunchDisplayNameResource,
                    "NGineHub".to_owned(),
                ),
            ] {
                let value = store.GetValue(&key).unwrap();
                assert_eq!(value.vt(), VT_LPWSTR);
                assert_eq!(value.to_string(), expected);
            }
            DestroyWindow(hwnd).unwrap();
            for key in &KEYS {
                assert!(store.GetValue(key).unwrap().is_empty());
            }
            drop(store);
            CoUninitialize();
        }
    }
}
