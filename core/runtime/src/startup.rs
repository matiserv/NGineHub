//! Jeden wpis autostartu na aplikację. Panel i silnik sprawdzają tę samą
//! ścieżkę, niezależnie od tego, który z nich otworzył użytkownik.
use std::{io, path::Path};
use windows::Win32::System::Registry::{
    HKEY_CURRENT_USER, REG_SZ, RRF_RT_REG_SZ, RegDeleteKeyValueW, RegGetValueW, RegSetKeyValueW,
};
use windows::core::{HSTRING, PCWSTR, w};

const RUN: PCWSTR = w!(r"Software\Microsoft\Windows\CurrentVersion\Run");

#[derive(Clone, Copy)]
pub struct Startup {
    pub name: &'static str,
    file: &'static str,
    args: &'static str,
}

impl Startup {
    pub const fn new(name: &'static str, file: &'static str, args: &'static str) -> Self {
        Self { name, file, args }
    }

    fn command(&self, exe: &Path) -> String {
        format!("\"{}\"{}", exe.display(), self.args)
    }

    fn target(&self) -> io::Result<std::path::PathBuf> {
        Ok(std::env::current_exe()?.with_file_name(self.file))
    }

    pub fn available(&self) -> bool {
        self.target().is_ok_and(|exe| exe.is_file())
    }

    pub fn enabled(&self) -> bool {
        let Ok(exe) = self.target() else { return false };
        let mut buffer = [0u16; 2048];
        let mut size = size_of_val(&buffer) as u32;
        let result = unsafe {
            RegGetValueW(
                HKEY_CURRENT_USER,
                RUN,
                &HSTRING::from(self.name),
                RRF_RT_REG_SZ,
                None,
                Some(buffer.as_mut_ptr().cast()),
                Some(&mut size),
            )
        };
        let end = buffer.iter().position(|&n| n == 0).unwrap_or(buffer.len());
        result.is_ok()
            && self.command(&exe).to_lowercase()
                == String::from_utf16_lossy(&buffer[..end]).to_lowercase()
    }

    pub fn set(&self, on: bool) -> io::Result<()> {
        let name = HSTRING::from(self.name);
        let result = if on {
            let exe = self.target()?;
            if !exe.is_file() {
                return Err(io::ErrorKind::NotFound.into());
            }
            let command = HSTRING::from(self.command(&exe));
            unsafe {
                RegSetKeyValueW(
                    HKEY_CURRENT_USER,
                    RUN,
                    &name,
                    REG_SZ.0,
                    Some(command.as_ptr().cast()),
                    (command.len() as u32 + 1) * 2,
                )
            }
        } else {
            // Nie usuwaj wpisu prowadzącego do innej instalacji.
            if !self.enabled() {
                return Ok(());
            }
            unsafe { RegDeleteKeyValueW(HKEY_CURRENT_USER, RUN, &name) }
        };
        if result.is_err() {
            return Err(io::Error::from_raw_os_error(result.0 as i32));
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn startup_quotes_the_path_before_adding_arguments() {
        let folder = Path::new(r"C:\Program Files\NGineHub");
        let app = Startup::new("Test", "app.exe", " --tray");
        assert_eq!(
            app.command(&folder.join(app.file)),
            r#""C:\Program Files\NGineHub\app.exe" --tray"#
        );
    }
}
