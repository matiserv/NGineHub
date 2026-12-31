//! Identify the desktop Discord process, including when its window is hidden.
//! WASAPI includes all descendants. Never select one of Electron's children,
//! an arbitrary process with a matching basename, or the game's own tree.
use super::Process;
use std::collections::{HashMap, HashSet};
use std::os::windows::io::{FromRawHandle, OwnedHandle};
use std::path::Path;
use windows::Win32::{
    Foundation::ERROR_NO_MORE_FILES,
    System::{Diagnostics::ToolHelp::*, RemoteDesktop::ProcessIdToSessionId},
};

pub struct DiscordProcess(Process);

const APPS: [&str; 3] = ["Discord", "DiscordPTB", "DiscordCanary"];

fn app(name: &str) -> Option<&'static str> {
    let (stem, ext) = name.rsplit_once('.')?;
    APPS.into_iter()
        .find(|app| stem.eq_ignore_ascii_case(app) && ext.eq_ignore_ascii_case("exe"))
}

fn installed(local: &Path, image: &Path) -> bool {
    let Some(app) = image.file_name().and_then(|s| s.to_str()).and_then(app) else {
        return false;
    };
    let Some(dir) = image.parent() else {
        return false;
    };
    let Some(folder) = dir
        .file_name()
        .and_then(|s| s.to_str())
        .and_then(|name| name.strip_prefix("app-"))
    else {
        return false;
    };
    let Some(base) = dir.parent() else {
        return false;
    };
    folder.contains('.')
        && folder
            .split('.')
            .all(|n| !n.is_empty() && n.bytes().all(|c| c.is_ascii_digit()))
        && base
            .as_os_str()
            .eq_ignore_ascii_case(local.join(app).as_os_str())
}

type Parents = HashMap<u32, u32>;

fn separate(parents: &Parents, mut pid: u32, other: u32) -> bool {
    for _ in 0..64 {
        if pid == other {
            return false;
        }
        match parents.get(&pid) {
            Some(parent) if *parent != 0 => pid = *parent,
            _ => return true,
        }
    }
    false // unresolved or cyclic ancestry
}

fn root(parents: &Parents, candidates: &HashSet<u32>, game: u32) -> Option<u32> {
    if !parents.contains_key(&game) {
        return None;
    }
    let mut roots = candidates
        .iter()
        .copied()
        .filter(|pid| parents.get(pid).is_some_and(|p| !candidates.contains(p)));
    let pid = roots.next()?;
    (roots.next().is_none() && separate(parents, pid, game) && separate(parents, game, pid))
        .then_some(pid)
}

fn session(pid: u32) -> Option<u32> {
    let mut id = 0;
    // SAFETY: the session query writes one DWORD synchronously.
    unsafe { ProcessIdToSessionId(pid, &mut id).ok()? };
    Some(id)
}

impl DiscordProcess {
    /// A disconnect or ambiguous installation is silence. The recorder can
    /// retry later, retaining ownership of the old handle until then.
    pub fn find(game: u32) -> Option<Self> {
        let local = crate::absolute("LOCALAPPDATA")?;
        let current = session(std::process::id())?;
        let mut parents = Parents::new();
        let mut candidates = HashSet::new();
        let mut entry = PROCESSENTRY32W {
            dwSize: size_of::<PROCESSENTRY32W>() as u32,
            ..Default::default()
        };
        // SAFETY: a private read-only snapshot, owned until enumeration
        // ends. Process32*W only accesses the size-tagged entry in scope.
        unsafe {
            let raw = CreateToolhelp32Snapshot(TH32CS_SNAPPROCESS, 0).ok()?;
            let _snapshot = OwnedHandle::from_raw_handle(raw.0);
            Process32FirstW(raw, &mut entry).ok()?;
            loop {
                let pid = entry.th32ProcessID;
                parents.insert(pid, entry.th32ParentProcessID);
                let end = entry.szExeFile.iter().position(|v| *v == 0)?;
                if end <= 20
                    && app(&String::from_utf16_lossy(&entry.szExeFile[..end])).is_some()
                    && session(pid) == Some(current)
                {
                    candidates.insert(pid);
                }
                if let Err(e) = Process32NextW(raw, &mut entry) {
                    if e.code() != ERROR_NO_MORE_FILES.to_hresult() {
                        return None;
                    }
                    break;
                }
            }
        }
        let pid = root(&parents, &candidates, game)?;
        let process = Process::open(pid)?;
        (session(pid) == Some(current) && installed(&local, &process.image()?) && process.alive())
            .then_some(Self(process))
    }

    pub fn pid(&self) -> u32 {
        self.0.pid
    }
    pub fn alive(&self) -> bool {
        self.0.alive()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_a_desktop_installation_under_the_user_profile_matches() {
        let base = Path::new(r"C:\local");
        for name in APPS {
            assert!(installed(
                base,
                &base
                    .join(name)
                    .join("app-1.0.9001")
                    .join(format!("{name}.exe"))
            ));
        }
        for path in [
            r"D:\local\Discord\app-1.0.9\Discord.exe",
            r"C:\local\Discord.exe",
            r"C:\local\Discord\app-1x\Discord.exe",
            r"C:\local\Discord\app-1.2\DiscordCanary.exe",
            r"C:\local\Discord\app-1.2\Discord.exe.bak",
            r"C:\local\Browser\app-1.2\Discord.exe",
        ] {
            assert!(!installed(base, Path::new(path)));
        }
    }

    #[test]
    fn root_is_unique_and_cannot_intersect_the_game() {
        let mut parents = Parents::from([(1, 0), (2, 1), (3, 2), (4, 3), (5, 1), (6, 5), (7, 6)]);
        let candidates = HashSet::from([5, 6, 7]);
        assert_eq!(root(&parents, &candidates, 4), Some(5));
        assert_eq!(root(&parents, &HashSet::new(), 4), None);
        assert_eq!(root(&parents, &HashSet::from([2, 5]), 4), None);
        for game in [1, 5, 6, 7, 8] {
            assert_eq!(root(&parents, &candidates, game), None);
        }
        parents.insert(5, 4);
        assert_eq!(root(&parents, &candidates, 2), None);
        parents.insert(5, 1);
        parents.insert(2, 7);
        assert_eq!(root(&parents, &candidates, 4), None);
    }
}
