//! Machine-wide LED SDK provider for the shared game editor. The elevated
//! branch accepts only a fixed operation. Its files are part of the executable.
mod registry;

use registry::{Binding, Entry, Transaction};
use std::{
    fs::{self, File},
    io::{self, ErrorKind, Write},
    os::windows::fs::{MetadataExt, OpenOptionsExt},
    path::{Path, PathBuf},
    process::ExitCode,
};
use windows::{
    Win32::{
        Foundation::{CloseHandle, ERROR_CANCELLED, WAIT_OBJECT_0},
        Storage::FileSystem::FILE_ATTRIBUTE_REPARSE_POINT,
        System::{
            Com::{COINIT_APARTMENTTHREADED, CoInitializeEx, CoTaskMemFree, CoUninitialize},
            Threading::{GetExitCodeProcess, INFINITE, WaitForSingleObject},
        },
        UI::{
            Shell::{
                FOLDERID_ProgramFilesX64, IsUserAnAdmin, KF_FLAG_DEFAULT, SEE_MASK_NOASYNC,
                SEE_MASK_NOCLOSEPROCESS, SHELLEXECUTEINFOW, SHGetKnownFolderPath, ShellExecuteExW,
            },
            WindowsAndMessaging::SW_HIDE,
        },
    },
    core::{HSTRING, w},
};

const ENABLE: &str = "--lightsync-enable";
const DISABLE: &str = "--lightsync-disable";
// Bits 0 and 1 record which views must have backups. A previous version
// understands only v1 and must not remove a provider with saved G HUB data.
const MARKERS: [&[u8]; 4] = [
    b"NGineHub LED SDK provider v1\n",
    b"NGineHub LED SDK provider v2\nG HUB x86\n",
    b"NGineHub LED SDK provider v2\nG HUB x64\n",
    b"NGineHub LED SDK provider v2\nG HUB x86 x64\n",
];
const GHUB: [&str; 2] = ["sdk_legacy_led_x86.dll", "sdk_legacy_led_x64.dll"];
const FILES: [(&str, &[u8]); 2] = [
    (
        "ngine_led_x86.dll",
        include_bytes!(concat!(env!("OUT_DIR"), "/ngine_led_x86.dll")),
    ),
    (
        "ngine_led_x64.dll",
        include_bytes!(concat!(env!("OUT_DIR"), "/ngine_led_x64.dll")),
    ),
];

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Status {
    Off,
    GHub,
    On,
    OnWithBackup,
    Conflict,
    RecoveryRequired,
    Partial,
    Update,
}

impl Status {
    pub fn can_enable(self) -> bool {
        matches!(self, Self::Off | Self::GHub)
    }

    pub fn active(self) -> bool {
        matches!(self, Self::On | Self::OnWithBackup)
    }

    pub fn owned(self) -> bool {
        self.active() || matches!(self, Self::Update | Self::Partial | Self::RecoveryRequired)
    }
}

struct Provider {
    dir: PathBuf,
    registry: [Entry; 2],
}

fn metadata(path: &Path) -> io::Result<Option<fs::Metadata>> {
    match fs::symlink_metadata(path) {
        Ok(meta) if meta.file_attributes() & FILE_ATTRIBUTE_REPARSE_POINT.0 != 0 => {
            Err(ErrorKind::PermissionDenied.into())
        }
        Ok(meta) => Ok(Some(meta)),
        Err(e) if e.kind() == ErrorKind::NotFound => Ok(None),
        Err(e) => Err(e),
    }
}

fn same_file(path: &Path, expected: &[u8]) -> io::Result<bool> {
    let Some(m) = metadata(path)? else {
        return Ok(false);
    };
    Ok(m.is_file() && m.len() == expected.len() as u64 && fs::read(path)? == expected)
}

impl Provider {
    fn system() -> io::Result<Self> {
        // Use the known folder, never ProgramFiles or a path from the command line.
        let root = unsafe {
            let raw = SHGetKnownFolderPath(&FOLDERID_ProgramFilesX64, KF_FLAG_DEFAULT, None)?;
            let path = raw.to_string();
            CoTaskMemFree(Some(raw.0.cast()));
            PathBuf::from(path.map_err(|_| ErrorKind::InvalidData)?)
        };
        if !root.is_absolute() || !metadata(&root)?.is_some_and(|m| m.is_dir()) {
            return Err(ErrorKind::PermissionDenied.into());
        }
        Ok(Self {
            dir: root.join("NGineHub LED"),
            registry: registry::providers(),
        })
    }

    fn slots(&self) -> impl Iterator<Item = (&Entry, PathBuf, PathBuf)> {
        let sdk = self.dir.with_file_name("LGHUB").join("sdks");
        self.registry
            .iter()
            .enumerate()
            .map(move |(i, entry)| (entry, self.dir.join(FILES[i].0), sdk.join(GHUB[i])))
    }

    fn marker(&self) -> io::Result<Option<usize>> {
        let path = self.dir.join("owner");
        if !metadata(&path)?.is_some_and(|m| m.is_file() && m.len() <= 128) {
            return Ok(None);
        }
        let bytes = fs::read(&path)?;
        Ok(MARKERS.iter().position(|m| *m == bytes))
    }

    fn status(&self) -> io::Result<Status> {
        let dir = metadata(&self.dir)?;
        let backups = if dir.as_ref().is_some_and(|m| m.is_dir()) {
            self.marker()?
        } else {
            None
        };
        let mut ours = 0;
        let mut available = Status::Off;
        for (i, (entry, file, ghub)) in self.slots().enumerate() {
            let expected = backups.map(|mask| mask & (1 << i) != 0);
            match entry.binding(&file, &ghub, expected)? {
                Binding::Ours => ours += 1,
                Binding::Damaged => return Ok(Status::RecoveryRequired),
                Binding::Other => available = Status::Conflict,
                Binding::GHub if available == Status::Off => available = Status::GHub,
                Binding::GHub | Binding::Free => {}
            }
        }
        if dir.is_none() {
            return Ok(if ours != 0 {
                Status::Partial
            } else {
                available
            });
        }
        let Some(backups) = backups else {
            return Ok(if ours != 0 {
                Status::RecoveryRequired
            } else {
                Status::Conflict
            });
        };
        if ours != 2 {
            return Ok(Status::Partial);
        }
        for (name, bytes) in FILES {
            let file = self.dir.join(name);
            if !metadata(&file)?.is_some_and(|m| m.is_file()) {
                return Ok(Status::Partial);
            }
            if !same_file(&file, bytes)? {
                return Ok(Status::Update);
            }
        }
        Ok(if backups != 0 {
            Status::OnWithBackup
        } else {
            Status::On
        })
    }

    fn enable(&self) -> io::Result<()> {
        if !self.status()?.can_enable() {
            return Err(ErrorKind::AlreadyExists.into());
        }
        let tx = Transaction::new()?;
        let mut backups = 0;
        for (i, (entry, path, ghub)) in self.slots().enumerate() {
            if entry.enable(&tx, &path, &ghub)? {
                backups |= 1 << i;
            }
        }
        // Create exclusively beneath Program Files. Never write into a
        // pre-existing directory. The registrations remain invisible until
        // both payloads and the owner marker are safely on disk. Without
        // registry transactions they are visible at once and undone on failure.
        fs::create_dir(&self.dir)?;
        let mut created = Vec::new();
        let result = (|| {
            for (name, bytes) in [("owner", MARKERS[backups])].into_iter().chain(FILES) {
                let path = self.dir.join(name);
                let mut file = File::create_new(&path)?;
                created.push(path);
                file.write_all(bytes)?;
                file.sync_all()?;
            }
            tx.commit()
        })();
        if result.is_err() {
            for path in created.into_iter().rev() {
                let _ = fs::remove_file(path);
            }
            let _ = fs::remove_dir(&self.dir);
        }
        result
    }

    fn disable(&self) -> io::Result<()> {
        let current = self.status()?;
        if current == Status::RecoveryRequired {
            return Err(ErrorKind::InvalidData.into());
        }
        if !current.owned() {
            return Ok(());
        }
        // Refuse to detach a provider still held by a running game. Lock the
        // fixed files against replacement until the registry commit finishes.
        let backups = self.marker()?;
        let mut held = Vec::new();
        for name in FILES.map(|(name, _)| name).into_iter().chain(["owner"]) {
            let path = self.dir.join(name);
            if let Some(meta) = metadata(&path)? {
                if !meta.is_file() {
                    return Err(ErrorKind::InvalidData.into());
                }
                let handle = File::options().read(true).share_mode(0).open(&path)?;
                held.push((path, handle));
            }
        }
        let tx = Transaction::new()?;
        for (i, (entry, path, ghub)) in self.slots().enumerate() {
            let expected = backups.map(|mask| mask & (1 << i) != 0);
            entry.disable(&tx, &path, &ghub, expected)?;
        }
        tx.commit()?;
        // Marker is last, so a failed deletion can be retried from the hub.
        for (path, file) in held {
            drop(file);
            fs::remove_file(path)?;
        }
        if let Err(e) = fs::remove_dir(&self.dir)
            && !matches!(e.kind(), ErrorKind::NotFound | ErrorKind::DirectoryNotEmpty)
        {
            return Err(e);
        }
        Ok(())
    }
}

pub fn status() -> io::Result<Status> {
    Provider::system()?.status()
}

/// Called from a background task only. The hub itself remains unelevated.
pub fn set(enable: bool) -> io::Result<()> {
    let current = status()?;
    if current == Status::RecoveryRequired {
        return Err(ErrorKind::InvalidData.into());
    }
    if current.active() && enable || !enable && !current.owned() {
        return Ok(());
    }
    if enable && !current.can_enable() {
        return Err(ErrorKind::AlreadyExists.into());
    }
    let exe = std::env::current_exe()?;
    if !exe
        .file_name()
        .is_some_and(|n| n.eq_ignore_ascii_case("nginehub.exe"))
    {
        return Err(ErrorKind::Unsupported.into());
    }
    // ShellExecuteEx may use STA extensions. The UI executor need not be STA.
    std::thread::Builder::new()
        .name("led-setup".into())
        .spawn(move || {
            unsafe { CoInitializeEx(None, COINIT_APARTMENTTHREADED).ok()? };
            let result = elevate(&exe, if enable { ENABLE } else { DISABLE });
            unsafe { CoUninitialize() };
            result
        })?
        .join()
        .map_err(|_| io::Error::other("LED setup thread failed"))??;
    let after = status()?;
    if (enable && !after.active()) || (!enable && after.owned()) {
        return Err(io::Error::other("LED registration did not change"));
    }
    Ok(())
}

fn elevate(exe: &Path, operation: &str) -> io::Result<()> {
    let file = HSTRING::from(exe);
    let args = HSTRING::from(operation);
    let mut launch = SHELLEXECUTEINFOW {
        cbSize: size_of::<SHELLEXECUTEINFOW>() as u32,
        fMask: SEE_MASK_NOCLOSEPROCESS | SEE_MASK_NOASYNC,
        lpVerb: w!("runas"),
        lpFile: windows::core::PCWSTR(file.as_ptr()),
        lpParameters: windows::core::PCWSTR(args.as_ptr()),
        nShow: SW_HIDE.0,
        ..Default::default()
    };
    // SAFETY: the two strings outlive the call. Only this process handle
    // is waited on, and the handle is closed on every return path.
    unsafe {
        if let Err(e) = ShellExecuteExW(&mut launch) {
            if e.code() == ERROR_CANCELLED.to_hresult() {
                return Err(ErrorKind::Interrupted.into());
            }
            return Err(e.into());
        }
        if launch.hProcess.is_invalid() {
            return Err(ErrorKind::NotFound.into());
        }
        let mut code = 1;
        let ok = WaitForSingleObject(launch.hProcess, INFINITE) == WAIT_OBJECT_0
            && GetExitCodeProcess(launch.hProcess, &mut code).is_ok()
            && code == 0;
        CloseHandle(launch.hProcess)?;
        if !ok {
            return Err(io::Error::other("LED setup failed"));
        }
    }
    Ok(())
}

/// Handle only an exact, fixed operation before initializing UI, RGB or IPC.
pub fn command() -> Option<ExitCode> {
    let mut args = std::env::args_os().skip(1);
    let arg = args.next()?;
    let op = arg.to_str()?;
    if !matches!(op, ENABLE | DISABLE | "--remove-lightsync") {
        return None;
    }
    if args.next().is_some() {
        return Some(ExitCode::FAILURE);
    }
    let result = if op == "--remove-lightsync" {
        set(false)
    } else if unsafe { IsUserAnAdmin() }.as_bool() {
        Provider::system().and_then(|p| {
            if op == ENABLE {
                p.enable()
            } else {
                p.disable()
            }
        })
    } else {
        Err(ErrorKind::PermissionDenied.into())
    };
    Some(if result.is_ok() {
        ExitCode::SUCCESS
    } else {
        ExitCode::FAILURE
    })
}

#[cfg(test)]
mod tests;
