//! Wentylatorami NGineHub nie steruje. Sprawdza tylko, czy robi to FanControl,
//! osobny darmowy program (<https://getfancontrol.com>).

#[cfg(any(test, windows))]
use std::path::Path;
#[cfg(windows)]
use std::path::PathBuf;

pub const SITE: &str = "https://getfancontrol.com/";

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum FanControl {
    Missing,
    Installed,
    Running,
}

/// Wersja z archiwum nie ma wpisu na liście programów, więc szukamy procesu
/// i skrótu w menu Start.
#[cfg(windows)]
pub fn detect() -> FanControl {
    let running = crate::process::list().is_ok_and(|all| {
        all.iter()
            .any(|(_, name)| name.eq_ignore_ascii_case("FanControl.exe"))
    });
    let menus = ["ProgramData", "APPDATA"].map(|root| {
        let root = std::env::var_os(root).map(PathBuf::from)?;
        Some(root.join(r"Microsoft\Windows\Start Menu\Programs"))
    });
    state(running, menus.iter().flatten().map(PathBuf::as_path))
}

#[cfg(target_os = "linux")]
pub fn detect() -> FanControl {
    FanControl::Missing
}

#[cfg(any(test, windows))]
fn state<'a>(running: bool, mut menus: impl Iterator<Item = &'a Path>) -> FanControl {
    let shortcut = |menu: &Path| {
        ["FanControl.lnk", "Fan Control.lnk"].iter().any(|name| {
            // Instalator może dać skrót we własnym folderze.
            let folder = Path::new(name).with_extension("");
            menu.join(name).is_file() || menu.join(folder).join(name).is_file()
        })
    };
    if running {
        FanControl::Running
    } else if menus.any(shortcut) {
        FanControl::Installed
    } else {
        FanControl::Missing
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_shortcut_means_installed_and_a_process_means_running() {
        let menu = tempfile::tempdir().unwrap();
        let find = |running| state(running, [menu.path()].into_iter());
        assert_eq!(find(false), FanControl::Missing);
        // Wersja bez instalatora działa bez żadnego skrótu.
        assert_eq!(find(true), FanControl::Running);
        std::fs::create_dir(menu.path().join("FanControl")).unwrap();
        std::fs::write(menu.path().join("FanControl/FanControl.lnk"), "").unwrap();
        assert_eq!(find(false), FanControl::Installed);
    }
}
