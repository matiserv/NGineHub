//! Short local notices also reach the separate SteelSeries engine.
//! This transient file is distinct from user preferences and SDK leases.
use std::{io::Write, time::Duration};

const LIFE: Duration = Duration::from_secs(5);

fn path() -> Option<std::path::PathBuf> {
    Some(
        ngine_platform::data_dir()
            .ok()?
            .join("screens")
            .join("notification.txt"),
    )
}

/// Only displays whose saved layout explicitly enables notices read this
/// layer. The producer passes a presentation string, never a device report.
pub fn notify(text: &str) {
    if !super::displays()
        .iter()
        .any(|(id, _, _)| super::saved(id).notifications)
    {
        return;
    }
    let text = text
        .split_whitespace()
        .collect::<Vec<_>>()
        .join(" ")
        .chars()
        .take(180)
        .collect::<String>();
    if text.is_empty() {
        return;
    }
    let Some(path) = path() else { return };
    let Some(parent) = path.parent() else { return };
    if std::fs::create_dir_all(parent).is_err() {
        return;
    }
    let Ok(_lock) = crate::lights::lock(&path) else {
        return;
    };
    let Ok(mut temp) = tempfile::NamedTempFile::new_in(parent) else {
        return;
    };
    if temp.write_all(text.as_bytes()).is_err() || temp.persist(&path).is_err() {
        return;
    }
    crate::lights::watch::changed();
    // If a later message has replaced this one its timestamp protects it.
    let _ = std::thread::Builder::new()
        .name("screen-notice".into())
        .spawn(move || {
            std::thread::sleep(LIFE + Duration::from_millis(100));
            if let Ok(_guard) = crate::lights::lock(&path)
                && path
                    .metadata()
                    .ok()
                    .and_then(|m| m.modified().ok())
                    .and_then(|t| t.elapsed().ok())
                    .is_some_and(|age| age >= LIFE)
            {
                let _ = std::fs::remove_file(path);
                crate::lights::watch::changed();
            }
        });
}

pub(super) fn current() -> Option<String> {
    use std::io::Read;
    let file = std::fs::File::open(path()?).ok()?;
    let info = file.metadata().ok()?;
    if info.len() > 1024 || info.modified().ok()?.elapsed().ok()? >= LIFE {
        return None;
    }
    let mut text = String::new();
    file.take(1024).read_to_string(&mut text).ok()?;
    (!text.trim().is_empty()).then_some(text)
}

pub(super) fn blank(minutes: u16) -> bool {
    if minutes == 0 {
        return false;
    }
    #[cfg(windows)]
    {
        use windows::Win32::{
            System::SystemInformation::GetTickCount,
            UI::Input::KeyboardAndMouse::{GetLastInputInfo, LASTINPUTINFO},
        };
        let mut info = LASTINPUTINFO {
            cbSize: size_of::<LASTINPUTINFO>() as u32,
            dwTime: 0,
        };
        unsafe { GetLastInputInfo(&mut info) }.as_bool()
            && unsafe { GetTickCount() }.wrapping_sub(info.dwTime) >= minutes as u32 * 60_000
    }
    #[cfg(not(windows))]
    false
}
