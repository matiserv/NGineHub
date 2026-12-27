//! Co na tym komputerze stoi na drodze do nagrywania. Sam odczyt plików:
//! modułu nie ładujemy, `/dev/usbmonN` nie otwieramy, o nic nie pytamy.

use std::ffi::CString;
use std::fs;
use std::io;
use std::os::unix::ffi::OsStrExt;
use std::os::unix::fs::MetadataExt;
use std::path::{Path, PathBuf};

/// Stałe miejsce poza zasięgiem zwykłego użytkownika. Ta sama ścieżka jest
/// w pliku polkit. Zmiana sposobu wywołania pomocnika wymaga nowej nazwy, żeby
/// nowy program nie rozmawiał ze starym.
pub const HELPER: &str = "/usr/lib/nginehub/nginehub-usbmon";
pub const POLICY: &str = "/usr/share/polkit-1/actions/io.github.matiserv.nginehub.usbmon.policy";
pub const PKEXEC: &str = "/usr/bin/pkexec";

/// Skąd czytamy. Testy podstawiają drzewo na niby.
#[derive(Clone, Debug)]
pub struct Roots {
    pub root: PathBuf,
    /// Wersja działającego jądra.
    pub release: String,
    /// Właściciel plików systemowych.
    pub owner: u32,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Kernel {
    /// Moduł działa i są pliki urządzeń.
    Loaded,
    /// Moduł leży na dysku i można go załadować.
    Unloaded,
    /// Jądro zaktualizowano i na dysku nie ma już modułów działającego.
    Outdated,
    /// Jądro zbudowano bez usbmon.
    Missing,
    /// Kontener, piaskownica, WSL bez USB albo zakaz ładowania modułów.
    Closed,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Trust {
    Good,
    Missing,
    /// Mógłby go podmienić ktoś inny niż administrator.
    Doubtful,
}

impl Roots {
    pub fn system() -> Self {
        let release = fs::read_to_string("/proc/sys/kernel/osrelease");
        Self {
            root: "/".into(),
            release: release.unwrap_or_default().trim().to_owned(),
            owner: 0,
        }
    }

    fn at(&self, path: &str) -> PathBuf {
        self.root.join(path.trim_start_matches('/'))
    }

    /// Magistrale, dla których są pliki urządzeń. Bez zerowej.
    fn nodes(&self) -> Vec<u16> {
        let entries = fs::read_dir(self.at("/dev")).into_iter().flatten();
        let mut buses: Vec<u16> = entries
            .filter_map(|entry| {
                let name = entry.ok()?.file_name();
                let bus = name.to_str()?.strip_prefix("usbmon")?;
                bus.parse().ok().filter(|&bus| bus != 0)
            })
            .collect();
        buses.sort_unstable();
        buses
    }

    /// Czy konto samo może czytać tę magistralę, bo administrator tak ustawił.
    pub fn is_readable(&self, bus: u16) -> bool {
        bus != 0 && can_read(&self.at(&format!("/dev/usbmon{bus}")))
    }

    pub fn is_any_readable(&self) -> bool {
        self.nodes().into_iter().any(|bus| self.is_readable(bus))
    }

    pub fn kernel(&self) -> Kernel {
        let exists = |path: &str| self.at(path).exists();
        if !self.nodes().is_empty() {
            return Kernel::Loaded;
        }
        let sandbox = ["/.flatpak-info", "/.dockerenv", "/run/.containerenv"];
        if sandbox.into_iter().any(exists)
            || !exists("/sys/bus/usb/devices")
            // Moduł działa, a plików nie widać, więc ktoś je przed nami ukrył.
            || exists("/sys/class/usbmon")
        {
            return Kernel::Closed;
        }
        let modules = self.at("/lib/modules");
        let own = modules.join(&self.release);
        let list = |name: &str| fs::read_to_string(own.join(name)).ok();
        let Some(files) = list("modules.dep") else {
            let other = fs::read_dir(modules).is_ok_and(|mut list| list.next().is_some());
            return match other {
                true => Kernel::Outdated,
                false => Kernel::Closed,
            };
        };
        if files.lines().any(is_usbmon) {
            let locked = fs::read_to_string(self.at("/proc/sys/kernel/modules_disabled"));
            return match locked.is_ok_and(|value| value.trim() == "1") {
                true => Kernel::Closed,
                false => Kernel::Unloaded,
            };
        }
        // Wbudowany działa od startu. Bez plików w /dev i tak go nie użyjemy.
        match list("modules.builtin").is_some_and(|list| list.lines().any(is_usbmon)) {
            true => Kernel::Closed,
            false => Kernel::Missing,
        }
    }

    /// Program i jego plik polkit razem. Bez pliku polkit system pytałby
    /// ogólnym komunikatem, który nie mówi, na co użytkownik się zgadza.
    pub fn helper(&self) -> Trust {
        let paths = [HELPER, POLICY].map(|path| self.trust(path));
        match paths {
            [Trust::Good, Trust::Good] => Trust::Good,
            [Trust::Missing, _] | [_, Trust::Missing] => Trust::Missing,
            _ => Trust::Doubtful,
        }
    }

    pub fn has_polkit(&self) -> bool {
        // `pkexec` ma bit SUID. Bez niego nie podniesie uprawnień.
        fs::metadata(self.at(PKEXEC)).is_ok_and(|info| {
            info.is_file() && info.uid() == self.owner && info.mode() & 0o4000 != 0
        })
    }

    /// Plik i każdy katalog nad nim: własność administratora, bez prawa zapisu
    /// dla innych i bez dowiązań. Prawo nadane przez ACL też widać w bitach
    /// grupy.
    fn trust(&self, path: &str) -> Trust {
        let sealed = |path: &Path| {
            let info = fs::symlink_metadata(path)?;
            let own = info.uid() == self.owner && info.mode() & 0o022 == 0;
            io::Result::Ok((info, own))
        };
        let mut current = self.root.clone();
        for part in Path::new(path.trim_start_matches('/'))
            .parent()
            .into_iter()
            .flat_map(Path::components)
        {
            current.push(part);
            match sealed(&current) {
                Ok((info, true)) if info.is_dir() => {}
                Ok(_) => return Trust::Doubtful,
                Err(_) => return Trust::Missing,
            }
        }
        match sealed(&self.at(path)) {
            Ok((info, true)) if info.is_file() => Trust::Good,
            Ok(_) => Trust::Doubtful,
            Err(_) => Trust::Missing,
        }
    }
}

/// `kernel/drivers/usb/mon/usbmon.ko.zst: …` albo ta sama ścieżka bez reszty.
fn is_usbmon(line: &str) -> bool {
    let path = line.split(':').next().unwrap_or_default();
    let name = path.rsplit('/').next().unwrap_or_default();
    matches!(
        name,
        "usbmon.ko" | "usbmon.ko.xz" | "usbmon.ko.zst" | "usbmon.ko.gz"
    )
}

/// Pyta system o prawo, ale nie otwiera. Samo otwarcie włączyłoby podsłuch.
fn can_read(path: &Path) -> bool {
    let Ok(path) = CString::new(path.as_os_str().as_bytes()) else {
        return false;
    };
    // SAFETY: ścieżka kończy się zerem i żyje do końca wywołania.
    unsafe { libc::faccessat(libc::AT_FDCWD, path.as_ptr(), libc::R_OK, libc::AT_EACCESS) == 0 }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::os::unix::fs::{PermissionsExt, symlink};

    const RELEASE: &str = "6.18.0-test";

    /// Katalog znika razem z tą wartością.
    struct Machine(#[expect(dead_code)] tempfile::TempDir, Roots);

    impl Machine {
        fn new() -> Self {
            let root = tempfile::tempdir().unwrap();
            fs::set_permissions(root.path(), fs::Permissions::from_mode(0o755)).unwrap();
            let roots = Roots {
                root: root.path().into(),
                release: RELEASE.into(),
                // SAFETY: funkcja nie ma warunków.
                owner: unsafe { libc::geteuid() },
            };
            let machine = Self(root, roots);
            machine.folder("dev");
            machine.folder("sys/bus/usb/devices");
            machine
        }

        fn folder(&self, path: &str) {
            let mut current = self.1.root.clone();
            for part in path.split('/') {
                current.push(part);
                if !current.exists() {
                    fs::create_dir(&current).unwrap();
                    self.mode(&current, 0o755);
                }
            }
        }

        fn mode(&self, path: &Path, mode: u32) {
            fs::set_permissions(path, fs::Permissions::from_mode(mode)).unwrap();
        }

        fn file(&self, path: &str, text: &str, mode: u32) -> PathBuf {
            self.folder(path.rsplit_once('/').unwrap().0);
            let path = self.1.root.join(path);
            fs::write(&path, text).unwrap();
            self.mode(&path, mode);
            path
        }

        fn modules(&self, release: &str, dep: &str, builtin: &str) {
            self.file(&format!("lib/modules/{release}/modules.dep"), dep, 0o644);
            self.file(
                &format!("lib/modules/{release}/modules.builtin"),
                builtin,
                0o644,
            );
        }
    }

    const DEP: &str =
        "kernel/drivers/usb/mon/usbmon.ko.zst: kernel/drivers/usb/core/usbcore.ko.zst\n";

    #[test]
    fn a_module_on_disk_differs_from_one_that_was_never_built() {
        let machine = Machine::new();
        let state = || machine.1.kernel();
        assert_eq!(state(), Kernel::Closed);
        machine.modules("6.17.0-old", DEP, "");
        assert_eq!(state(), Kernel::Outdated);
        machine.modules(RELEASE, "kernel/drivers/usb/core/usbcore.ko:\n", "");
        assert_eq!(state(), Kernel::Missing);
        for name in ["usbmon.ko", "usbmon.ko.xz", "usbmon.ko.gz", "usbmon.ko.zst"] {
            machine.modules(
                RELEASE,
                &format!("kernel/drivers/usb/mon/{name}: a.ko\n"),
                "",
            );
            assert_eq!(state(), Kernel::Unloaded, "{name}");
        }
        // Zależność innego modułu to nie sam moduł.
        machine.modules(
            RELEASE,
            "kernel/x/other.ko: kernel/drivers/usb/mon/usbmon.ko\n",
            "",
        );
        assert_eq!(state(), Kernel::Missing);
        machine.modules(RELEASE, "\n", "kernel/drivers/usb/mon/usbmon.ko\n");
        assert_eq!(state(), Kernel::Closed);
    }

    #[test]
    fn locked_module_loading_and_sandboxes_are_not_offered() {
        let machine = Machine::new();
        machine.modules(RELEASE, DEP, "");
        assert_eq!(machine.1.kernel(), Kernel::Unloaded);
        let lock = machine.file("proc/sys/kernel/modules_disabled", "1\n", 0o644);
        assert_eq!(machine.1.kernel(), Kernel::Closed);
        fs::write(lock, "0\n").unwrap();
        assert_eq!(machine.1.kernel(), Kernel::Unloaded);
        for marker in ["run/.containerenv", ".flatpak-info", ".dockerenv"] {
            let path = machine.1.root.join(marker);
            machine.folder("run");
            fs::write(&path, "").unwrap();
            assert_eq!(machine.1.kernel(), Kernel::Closed, "{marker}");
            fs::remove_file(path).unwrap();
        }
        machine.folder("sys/class/usbmon");
        assert_eq!(machine.1.kernel(), Kernel::Closed);
        fs::remove_dir_all(machine.1.root.join("sys")).unwrap();
        assert_eq!(machine.1.kernel(), Kernel::Closed);
    }

    #[test]
    fn a_node_without_permission_differs_from_a_readable_one() {
        let machine = Machine::new();
        // Zerowa magistrala obejmuje wszystkie, więc się nie liczy.
        machine.file("dev/usbmon0", "", 0o644);
        assert_ne!(machine.1.kernel(), Kernel::Loaded);
        assert!(!machine.1.is_readable(0) && !machine.1.is_any_readable());
        machine.file("dev/usbmon3", "", 0o000);
        assert_eq!(machine.1.kernel(), Kernel::Loaded);
        // Root ma prawo do wszystkiego, więc jemu nie da się odmówić.
        if machine.1.owner != 0 {
            assert!(!machine.1.is_readable(3) && !machine.1.is_any_readable());
        }
        machine.file("dev/usbmon4", "", 0o400);
        assert!(machine.1.is_readable(4) && machine.1.is_any_readable());
        assert!(!machine.1.is_readable(5));
        assert_eq!(machine.1.nodes(), [3, 4]);
    }

    #[test]
    fn a_helper_that_others_could_replace_is_refused() {
        let machine = Machine::new();
        let state = || machine.1.helper();
        assert_eq!(state(), Trust::Missing);
        let program = machine.file(&HELPER[1..], "", 0o755);
        assert_eq!(state(), Trust::Missing);
        let policy = machine.file(&POLICY[1..], "", 0o644);
        assert_eq!(state(), Trust::Good);
        for (path, bad, good) in [
            (program.as_path(), 0o775, 0o755),
            (program.as_path(), 0o757, 0o755),
            (program.parent().unwrap(), 0o777, 0o755),
            (program.parent().unwrap(), 0o1777, 0o755),
            (&machine.1.root.join("usr"), 0o775, 0o755),
            (&policy, 0o666, 0o644),
        ] {
            machine.mode(path, bad);
            assert_eq!(state(), Trust::Doubtful, "{path:?} {bad:o}");
            machine.mode(path, good);
            assert_eq!(state(), Trust::Good);
        }
        // Plik zwykłego użytkownika w katalogu administratora.
        let foreign = Roots {
            owner: machine.1.owner + 1,
            ..machine.1.clone()
        };
        assert_eq!(foreign.helper(), Trust::Doubtful);
        let moved = machine.1.root.join("elsewhere");
        fs::rename(&program, &moved).unwrap();
        symlink(&moved, &program).unwrap();
        assert_eq!(state(), Trust::Doubtful);
    }

    /// Plik polkit jest osobno, a musi mówić o tym samym programie i słowach.
    #[test]
    fn the_policy_asks_every_time_and_only_for_this_program() {
        let policy =
            include_str!("../../../packaging/linux/io.github.matiserv.nginehub.usbmon.policy");
        assert!(POLICY.ends_with("/io.github.matiserv.nginehub.usbmon.policy"));
        let values = |start: &str, end: &str| -> Vec<&str> {
            let parts = policy.split(start).skip(1);
            parts.map(|part| part.split(end).next().unwrap()).collect()
        };
        assert_eq!(values("exec.path\">", "<"), [HELPER; 2]);
        assert_eq!(values("exec.argv1\">", "<"), ["record", "load"]);
        for scope in ["any", "inactive", "active"] {
            let start = format!("<allow_{scope}>");
            assert_eq!(values(&start, "<"), ["auth_admin"; 2]);
        }
        for language in ["pl", "de", "fr"] {
            assert_eq!(
                values(&format!("<message xml:lang=\"{language}\">"), "<").len(),
                2
            );
        }
    }

    #[test]
    fn polkit_without_the_suid_bit_does_not_count() {
        let machine = Machine::new();
        assert!(!machine.1.has_polkit());
        let program = machine.file(&PKEXEC[1..], "", 0o755);
        assert!(!machine.1.has_polkit());
        machine.mode(&program, 0o4755);
        assert!(machine.1.has_polkit());
    }
}
