//! Sektory sprzed pierwszego zapisu. Stare, nieopisane pliki zostają obok
//! katalogu v2 i nie kwalifikują się do odtwarzania w urządzeniu.

use std::fs;
use std::io::{ErrorKind, Read, Write};
use std::path::{Path, PathBuf};
use std::sync::OnceLock;
use std::time::{SystemTime, UNIX_EPOCH};

use anyhow::{Context, Result, ensure};
use lifengine_core::config::Config;
use lifengine_core::gadget::Gadget;
use lifengine_core::onboard::{Shape, is_sealed};
use lifengine_device::gadget::Sector;
use ngine_core::t;

pub struct Copies {
    folder: PathBuf,
    owner: String,
    shape: Shape,
    verified: bool,
}

impl Copies {
    pub fn for_mouse(gadget: &Gadget, shape: Shape) -> Self {
        Self::at(&Config::path().with_file_name("kopie"), gadget, shape)
    }

    fn at(root: &Path, gadget: &Gadget, shape: Shape) -> Self {
        // Do ścieżki nie trafiają bezpośrednio łańcuchy z urządzenia.
        let hex = |s: &str| {
            s.as_bytes()
                .iter()
                .map(|b| format!("{b:02x}"))
                .collect::<String>()
        };
        let model = if gadget.model.is_empty() {
            &gadget.name
        } else {
            &gadget.model
        };
        // Nazwa zastępcza „Logitech C547” opisuje odbiornik, nie mysz.
        // Tylko przy kablu PID jest numerem samego urządzenia.
        let wired = !gadget.instance.is_empty() && gadget.instance == gadget.usb_id();
        let verified = gadget.legacy_id().is_some()
            && !model.trim().is_empty()
            && (wired || !gadget.model.trim().is_empty());
        let sectors = gadget
            .memory()
            .map(|memory| &memory.sectors[..])
            .unwrap_or_default();
        let map = sectors
            .iter()
            .map(|n| format!("{n:04X}"))
            .collect::<String>();
        let layout = format!(
            "{}-{}-{}-{}-{}-{}-{}-{}-{}-{}",
            shape.format,
            shape.sector,
            shape.sectors,
            shape.profiles,
            shape.factory,
            shape.buttons,
            u8::from(shape.shift),
            u8::from(shape.animations),
            u8::from(shape.lift),
            map
        );
        let unit = hex(&gadget.id);
        let model = hex(model);
        let mut owner = format!("LogiNGine v2 {unit} {model} {layout}");
        if !verified {
            // Nie znamy egzemplarza. Rozdzielamy kopie nawet przy ponownym
            // otwarciu tego samego gniazda w następnym procesie.
            static START: OnceLock<u128> = OnceLock::new();
            let start = START.get_or_init(|| {
                SystemTime::now()
                    .duration_since(UNIX_EPOCH)
                    .unwrap_or_default()
                    .as_nanos()
            });
            let session = format!("session-{start}-{}", gadget.connection);
            owner.push_str(&session);
        }
        // Krótka ścieżka również na Windows. FNV-1a jest tylko indeksem,
        // o zgodności decyduje pełny nagłówek każdego sektora.
        let key = owner.bytes().fold(0xcbf29ce484222325_u64, |h, b| {
            (h ^ u64::from(b)).wrapping_mul(0x100000001b3)
        });
        Self {
            folder: root.join("v2").join(format!("{key:016x}")),
            owner,
            shape,
            verified,
        }
    }

    fn header(&self, sector: u16) -> String {
        format!("{} {sector:04X}\n", self.owner)
    }

    fn unpack(&self, path: &Path, sector: u16) -> Result<Vec<u8>> {
        let header = self.header(sector);
        let size = header.len() + self.shape.sector;
        let mut bytes = Vec::with_capacity(size);
        fs::File::open(path)?
            .take(size as u64 + 1)
            .read_to_end(&mut bytes)?;
        ensure!(
            bytes.len() == size
                && bytes.starts_with(header.as_bytes())
                && sector < u16::from(self.shape.sectors),
            t!("life.error.backup_mismatch")
        );
        let data = bytes.split_off(header.len());
        let number = sector;
        ensure!(
            is_sealed(&data) || data.iter().all(|b| *b == 0xff),
            t!("life.error.backup_corrupt")
        );
        Ok(data)
    }

    /// Dopiero utrwalona, kompletna kopia ze zgodnym nagłówkiem pozwala pisać.
    pub fn keep(&self, sector: u16, bytes: &[u8]) -> Result<()> {
        ensure!(
            bytes.len() == self.shape.sector && sector < u16::from(self.shape.sectors),
            t!("life.error.backup_mismatch")
        );
        let path = self.folder.join(format!("{sector:04X}.sector"));
        fs::create_dir_all(&self.folder)?;
        if !path.try_exists()? {
            let mut file = tempfile::NamedTempFile::new_in(&self.folder)?;
            file.write_all(self.header(sector).as_bytes())?;
            file.write_all(bytes)?;
            file.as_file().sync_all()?;
            if let Err(error) = file.persist_noclobber(&path)
                && error.error.kind() != ErrorKind::AlreadyExists
            {
                return Err(error.error.into());
            }
        }
        self.unpack(&path, sector)?;
        Ok(())
    }

    /// Do pierwszej kopii nie dokładamy stanu sprzed późniejszego przywracania.
    pub fn before_restore(&self) -> Result<Self> {
        let folder = tempfile::Builder::new()
            .prefix("before-restore-")
            .tempdir_in(&self.folder)?
            .keep();
        Ok(Self {
            folder,
            owner: self.owner.clone(),
            shape: self.shape,
            verified: self.verified,
        })
    }

    pub fn read(&self) -> Result<Vec<Sector>> {
        ensure!(self.verified, t!("life.error.backup_mismatch"));
        let files = match fs::read_dir(&self.folder) {
            Err(error) if error.kind() == ErrorKind::NotFound => return Ok(Vec::new()),
            files => files?,
        };
        let mut list = Vec::new();
        for file in files {
            let path = file?.path();
            if path.extension().is_some_and(|e| e == "sector") {
                let name = path.file_stem().unwrap_or_default().to_string_lossy();
                let sector =
                    u16::from_str_radix(&name, 16).context(t!("life.error.backup_file"))?;
                ensure!(
                    name == format!("{sector:04X}"),
                    t!("life.error.backup_file")
                );
                list.push((sector, self.unpack(&path, sector)?));
            }
        }
        Ok(list)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use lifengine_core::onboard::{Onboard, write_directory};

    fn owner(model: &str, unit: u32, connection: u64) -> Gadget {
        let mut gadget = Gadget {
            id: format!("C547-{unit:08X}"),
            model: model.to_owned(),
            onboard: Some(Onboard {
                sectors: vec![1, 2],
                ..Default::default()
            }),
            ..Default::default()
        };
        gadget.bind("receiver", 1, connection);
        gadget
    }

    fn shape(format: u8) -> Shape {
        Shape {
            format,
            sector: 255,
            sectors: 3,
            profiles: 2,
            ..Default::default()
        }
    }

    #[test]
    fn the_first_copy_stays_and_restore_keeps_a_separate_copy() {
        let dir = tempfile::tempdir().unwrap();
        let gadget = owner("A", 1, 1);
        let original = write_directory(&[(1, true), (2, false)], &shape(7));
        let changed = write_directory(&[(1, false), (2, true)], &shape(7));
        let copies = Copies::at(dir.path(), &gadget, shape(7));
        copies.keep(0, &original).unwrap();
        copies.keep(0, &changed).unwrap();
        let undo = copies.before_restore().unwrap();
        undo.keep(0, &changed).unwrap();
        assert_eq!(copies.read().unwrap(), [(0, original)]);
        assert_eq!(undo.read().unwrap(), [(0, changed)]);
    }

    #[test]
    fn a_receiver_name_cannot_verify_a_repeated_unit_number_without_a_model() {
        let dir = tempfile::tempdir().unwrap();
        let mut mouse = owner("", 5, 1);
        mouse.name = "Logitech C547".into();
        let a = Copies::at(dir.path(), &mouse, shape(7));
        let data = write_directory(&[(1, true)], &shape(7));
        a.keep(1, &data).unwrap();
        assert!(a.read().is_err());
        mouse.bind("receiver", 1, 2);
        let b = Copies::at(dir.path(), &mouse, shape(7));
        assert_ne!(a.folder, b.folder);
        assert!(b.read().is_err());
    }

    #[test]
    fn copied_files_cannot_cross_models_formats_or_ambiguous_units() {
        let dir = tempfile::tempdir().unwrap();
        let data = write_directory(&[(1, true)], &shape(7));
        let old = dir.path().join("C547-00000000~receiver-01");
        fs::create_dir_all(&old).unwrap();
        fs::write(old.join("0001.bin"), &data).unwrap();
        for unit in [0, 5] {
            let a = Copies::at(dir.path(), &owner("A", unit, 1), shape(7));
            a.keep(1, &data).unwrap();
            let raw = fs::read(a.folder.join("0001.sector")).unwrap();
            for (model, format) in [("B", 7), ("A", 3)] {
                let b = Copies::at(dir.path(), &owner(model, unit, 2), shape(format));
                assert_ne!(a.folder, b.folder);
                assert!(b.read().unwrap_or_default().is_empty());
                let own = vec![0xff; 255];
                b.keep(1, &own).unwrap();
                let path = b.folder.join("0001.sector");
                assert_eq!(b.unpack(&path, 1).unwrap(), own);
                fs::write(&path, &raw).unwrap();
                assert!(b.read().is_err());
                assert!(b.keep(1, &own).is_err());
            }
            if unit == 0 {
                assert!(a.read().is_err());
                let again = Copies::at(dir.path(), &owner("A", unit, 3), shape(7));
                assert_ne!(a.folder, again.folder);
            } else {
                assert_eq!(a.read().unwrap(), [(1, data.clone())]);
            }
        }
        assert_eq!(fs::read(old.join("0001.bin")).unwrap(), data);
    }
}
