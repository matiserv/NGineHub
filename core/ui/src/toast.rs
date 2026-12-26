//! Powiadomienia Windows. Program bez paczki sklepowej musi podać nazwę
//! i ikonę w rejestrze użytkownika, inaczej system je po cichu odrzuci.

use std::collections::VecDeque;
use std::path::PathBuf;
use std::sync::{LazyLock, Mutex};

use ngine_core::badge::Badge;
use windows::{
    Data::Xml::Dom::XmlDocument,
    Foundation::TypedEventHandler,
    UI::Notifications::{ToastNotification, ToastNotificationManager},
    Win32::System::Registry::{HKEY_CURRENT_USER, REG_SZ, RegSetKeyValueW},
    core::{HSTRING, IInspectable},
};

const APP: &str = "NGineHub";
const KEY: &str = r"Software\Classes\AppUserModelId\NGineHub";
/// Kliknięcie działa, dopóki żyje obiekt powiadomienia.
const KEPT: usize = 16;

fn escape(text: &str) -> String {
    let mut safe = String::with_capacity(text.len());
    for c in text.chars() {
        match c {
            '&' => safe.push_str("&amp;"),
            '<' => safe.push_str("&lt;"),
            '>' => safe.push_str("&gt;"),
            '"' => safe.push_str("&quot;"),
            // XML nie przyjmuje znaków sterujących z nazw urządzeń.
            c if c.is_control() => safe.push(' '),
            c => safe.push(c),
        }
    }
    safe
}

fn document(title: &str, text: &str, sound: bool) -> String {
    let silent = if sound {
        ""
    } else {
        r#"<audio silent="true"/>"#
    };
    format!(
        r#"<toast><visual><binding template="ToastGeneric"><text>{}</text><text>{}</text></binding></visual>{silent}</toast>"#,
        escape(title),
        escape(text),
    )
}

fn picture() -> Option<PathBuf> {
    let folder = PathBuf::from(std::env::var_os("LOCALAPPDATA")?).join(APP);
    // Osobna ścieżka odświeża też pamięć podręczną ikon powiadomień Windows.
    let path = folder.join("nginehub-ng.png");
    if !path.is_file() {
        let pixels = image::RgbaImage::from_raw(64, 64, Badge::Hub.rgba(64, true, false))?;
        std::fs::create_dir_all(folder).ok()?;
        pixels.save(&path).ok()?;
    }
    Some(path)
}

fn register() -> windows::core::Result<()> {
    let mut values = vec![("DisplayName", APP.to_owned())];
    if let Some(path) = picture() {
        values.push(("IconUri", path.display().to_string()));
    }
    for (name, value) in values {
        let value = HSTRING::from(value);
        let bytes = (value.len() as u32 + 1) * 2;
        // SAFETY: tekst z zerem na końcu żyje do końca wywołania.
        unsafe {
            RegSetKeyValueW(
                HKEY_CURRENT_USER,
                &HSTRING::from(KEY),
                &HSTRING::from(name),
                REG_SZ.0,
                Some(value.as_ptr().cast()),
                bytes,
            )
            .ok()?;
        }
    }
    Ok(())
}

pub(crate) fn show(
    title: &str,
    text: &str,
    sound: bool,
    open: impl Fn() + Send + 'static,
) -> windows::core::Result<()> {
    static SHOWN: LazyLock<Mutex<VecDeque<ToastNotification>>> = LazyLock::new(Mutex::default);
    static READY: LazyLock<bool> = LazyLock::new(|| register().is_ok());
    if !*READY {
        return Err(windows::core::Error::from_thread());
    }
    let xml = XmlDocument::new()?;
    xml.LoadXml(&HSTRING::from(document(title, text, sound)))?;
    let toast = ToastNotification::CreateToastNotification(&xml)?;
    let open = Mutex::new(open);
    toast.Activated(&TypedEventHandler::<ToastNotification, IInspectable>::new(
        move |_, _| {
            if let Ok(open) = open.lock() {
                open();
            }
            Ok(())
        },
    ))?;
    ToastNotificationManager::CreateToastNotifierWithId(&HSTRING::from(APP))?.Show(&toast)?;
    let mut shown = SHOWN.lock().unwrap_or_else(|e| e.into_inner());
    shown.push_back(toast);
    if shown.len() > KEPT {
        shown.pop_front();
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn device_names_cannot_break_the_notification() {
        let text = document("Mysz <G&\"5\u{1}>", "10%", false);
        assert!(text.contains("Mysz &lt;G&amp;&quot;5 &gt;") && text.contains("silent"));
        assert!(!document("a", "b", true).contains("audio"));
        let xml = XmlDocument::new().unwrap();
        xml.LoadXml(&HSTRING::from(text)).unwrap();
    }
}
