//! Profile w pamięci stałej myszy. Każdy zapis ma kopię, jest odczytywany z
//! powrotem i cofany, gdy coś się nie zgadza.

use anyhow::{Context, Result, bail, ensure};
use lifengine_core::gadget::Kind;
use lifengine_core::onboard::{
    Onboard, Shape, Stored, directory, enable, is_sealed, write_directory,
};

use super::{Feature, HOST_MODE, ONBOARD_MODE, Session, Talk};

/// Profile fabryczne. Tych nikt nie zapisuje.
const FACTORY: u16 = 0x0100;

/// Sektor pamięci i jego zawartość.
pub type Sector = (u16, Vec<u8>);

fn erased(bytes: &[u8]) -> bool {
    bytes.iter().all(|byte| *byte == 0xff)
}

struct Directory {
    entries: Vec<(u16, bool)>,
    bytes: Option<Vec<u8>>,
}

impl<T: Talk> Session<T> {
    pub(super) fn read_onboard(&mut self) -> Result<()> {
        // Układ znamy tylko z myszy.
        let Some(onboard) = self.onboard.filter(|_| self.gadget.kind == Kind::Mouse) else {
            return Ok(());
        };
        let Some(shape) = Shape::parse(&self.call(onboard, 0, &[])?) else {
            return Ok(());
        };
        let list = self.profiles(onboard, &shape)?.entries;
        let mut profiles = Vec::new();
        for (sector, on) in list {
            profiles.push(Stored::read(
                &self.profile(onboard, &shape, sector)?,
                &shape,
                on,
            ));
        }
        self.shape = Some(shape);
        self.gadget.onboard = Some(Onboard {
            profiles,
            shift: shape.shift,
            backup: false,
        });
        Ok(())
    }

    /// Zapisuje profil na stałe. `keep` dostaje dawną zawartość każdego
    /// sektora, zanim cokolwiek się w nim zmieni.
    pub fn save_profile(
        &mut self,
        number: u8,
        wanted: &Stored,
        keep: &mut dyn FnMut(u16, &[u8]) -> Result<()>,
    ) -> Result<()> {
        if let Some(trouble) = wanted.trouble() {
            bail!(trouble);
        }
        let known = |dpi: &u16| {
            *dpi == 0
                || self
                    .gadget
                    .dpi
                    .as_ref()
                    .is_some_and(|dial| dial.options.contains(dpi))
        };
        ensure!(
            wanted.dpi.iter().all(known),
            ngine_core::t!("life.error.dpi_unknown")
        );
        self.in_memory(|session, onboard, shape| {
            let directory = session.profiles(onboard, shape)?;
            let mut list = directory.entries;
            let entry = list
                .get_mut(usize::from(number))
                .context(ngine_core::t!("life.error.no_profile"))?;
            entry.1 = wanted.on;
            let sector = entry.0;
            let mut bytes = session.profile(onboard, shape, sector)?;
            let previous = Stored::read(&bytes, shape, wanted.on);
            ensure!(
                wanted.fits_buttons(&previous),
                ngine_core::t!("life.error.buttons")
            );
            if wanted.rate != previous.rate {
                let known_rate = session.gadget.rate.as_ref().is_some_and(|dial| {
                    dial.options.contains(&wanted.rate) && dial.options.iter().all(|hz| *hz <= 1000)
                });
                ensure!(
                    known_rate && matches!(wanted.rate, 125 | 250 | 500 | 1000),
                    ngine_core::t!("life.error.rate_unknown")
                );
            }
            wanted.write(&mut bytes, shape);
            let index = if let Some(mut index) = directory.bytes {
                enable(&mut index, number.into(), wanted.on);
                index
            } else {
                // Profil dopiero zapiszemy. Pozostałe muszą już istnieć.
                for (other, on) in &mut list {
                    if *other != sector && *on {
                        *on = is_sealed(&session.sector(onboard, *other, shape.sector)?);
                    }
                }
                write_directory(&list, shape)
            };
            ensure!(
                list.iter().any(|(_, on)| *on),
                ngine_core::t!("life.error.profile_required")
            );
            session.replace(onboard, vec![(sector, bytes), (0, index)], keep)
        })
    }

    /// Wpisuje do pamięci sektory z kopii.
    pub fn restore_memory(&mut self, mut sectors: Vec<Sector>) -> Result<()> {
        // Spis na końcu, żeby zawsze wskazywał całe profile.
        sectors.sort_by_key(|(number, _)| std::cmp::Reverse(*number));
        self.in_memory(|session, onboard, shape| {
            ensure!(!sectors.is_empty(), ngine_core::t!("life.error.no_backup"));
            ensure!(
                sectors.windows(2).all(|pair| pair[0].0 != pair[1].0),
                ngine_core::t!("life.error.duplicate_sector")
            );
            for (number, bytes) in &sectors {
                ensure!(
                    *number < shape.sectors.into() && bytes.len() == shape.sector,
                    ngine_core::t!("life.error.backup_mismatch")
                );
                if erased(bytes) {
                    continue;
                }
                ensure!(
                    is_sealed(bytes),
                    ngine_core::t!("life.error.backup_corrupt")
                );
                if *number == 0 {
                    ensure!(
                        directory(bytes, shape).is_some_and(|list| list.iter().any(|(_, on)| *on)),
                        ngine_core::t!("life.error.backup_directory")
                    );
                }
            }
            session.replace(onboard, sectors, &mut |_, _| Ok(()))
        })
    }

    /// Przełącza na profil z pamięci. Działa, gdy to ona steruje myszą.
    pub fn use_profile(&mut self, number: u8) -> Result<()> {
        ensure!(!self.host, ngine_core::t!("life.error.managed"));
        let onboard = self
            .onboard
            .context(ngine_core::t!("life.error.no_profiles"))?;
        let profiles = self
            .gadget
            .onboard
            .as_ref()
            .context(ngine_core::t!("life.error.profiles_unknown"))?;
        let profile = profiles
            .profiles
            .get(usize::from(number))
            .context(ngine_core::t!("life.error.no_profile"))?;
        ensure!(profile.on, ngine_core::t!("life.error.profile_off"));
        let slot = number
            .checked_add(1)
            .context(ngine_core::t!("life.error.no_profile"))?;
        self.call(onboard, 3, &[0, slot])?;
        self.refresh();
        Ok(())
    }

    /// Na czas zapisu mysz musi działać z własnej pamięci.
    fn in_memory(&mut self, work: impl FnOnce(&Self, Feature, &Shape) -> Result<()>) -> Result<()> {
        let (Some(onboard), Some(shape)) = (self.onboard, self.shape) else {
            bail!(ngine_core::t!("life.error.layout_unknown"));
        };
        self.release()?;
        let before = self.call(onboard, 2, &[])?[0];
        if before == HOST_MODE {
            self.call(onboard, 1, &[ONBOARD_MODE])?;
        }
        let result = work(self, onboard, &shape);
        if before == HOST_MODE {
            self.call(onboard, 1, &[HOST_MODE])?;
        }
        // Także po błędzie pokazujemy to, co naprawdę jest w pamięci.
        result.and(self.read_onboard())
    }

    /// Profile użytkownika i czy ich spis naprawdę jest w pamięci.
    fn profiles(&self, onboard: Feature, shape: &Shape) -> Result<Directory> {
        let bytes = self.sector(onboard, 0, shape.sector)?;
        if erased(&bytes) {
            let entries = (1..=shape.profiles.into()).map(|n| (n, n == 1)).collect();
            return Ok(Directory {
                entries,
                bytes: None,
            });
        }
        let entries =
            directory(&bytes, shape).context(ngine_core::t!("life.error.directory_corrupt"))?;
        Ok(Directory {
            entries,
            bytes: Some(bytes),
        })
    }

    /// Zapisany profil, a gdy go nie ma, to fabryczny.
    fn profile(&self, onboard: Feature, shape: &Shape, number: u16) -> Result<Vec<u8>> {
        let own = self.sector(onboard, number, shape.sector)?;
        if !erased(&own) {
            ensure!(
                is_sealed(&own),
                ngine_core::t!("life.error.profile_corrupt")
            );
            return Ok(own);
        }
        let factory = FACTORY | number.min(shape.factory.max(1).into());
        let bytes = self.sector(onboard, factory, shape.sector)?;
        ensure!(
            is_sealed(&bytes),
            ngine_core::t!("life.error.profile_corrupt")
        );
        Ok(bytes)
    }

    fn sector(&self, onboard: Feature, number: u16, size: usize) -> Result<Vec<u8>> {
        let mut bytes = vec![0; size];
        for start in (0..size).step_by(16) {
            // Ostatni odczyt zachodzi na poprzedni, bo dalej pamięci już nie ma.
            let start = start.min(size - 16);
            let ([a, b], [c, d]) = (number.to_be_bytes(), (start as u16).to_be_bytes());
            bytes[start..start + 16].copy_from_slice(&self.call(onboard, 5, &[a, b, c, d])?);
        }
        Ok(bytes)
    }

    /// Najpierw zbiera wszystkie kopie, dopiero potem zmienia pamięć.
    /// Po błędzie próbuje odtworzyć także sektory zapisane wcześniej.
    fn replace(
        &self,
        onboard: Feature,
        sectors: Vec<Sector>,
        keep: &mut dyn FnMut(u16, &[u8]) -> Result<()>,
    ) -> Result<()> {
        let mut changes = Vec::new();
        for (number, bytes) in sectors {
            let old = self.sector(onboard, number, bytes.len())?;
            if old != bytes {
                keep(number, &old).context(ngine_core::t!("life.error.backup_failed"))?;
                changes.push((number, old, bytes));
            }
        }
        for (n, (number, _, bytes)) in changes.iter().enumerate() {
            if let Err(error) = self.burn(onboard, *number, bytes) {
                let mut failed = Vec::new();
                for (number, old, _) in changes[..=n].iter().rev() {
                    if self.burn(onboard, *number, old).is_err() {
                        failed.push(*number);
                    }
                }
                ensure!(failed.is_empty(), ngine_core::t!("life.error.rollback"));
                return Err(error.context(ngine_core::t!("life.error.recovered")));
            }
        }
        Ok(())
    }

    fn burn(&self, onboard: Feature, number: u16, bytes: &[u8]) -> Result<()> {
        let ([a, b], [c, d]) = (number.to_be_bytes(), (bytes.len() as u16).to_be_bytes());
        self.call(onboard, 6, &[a, b, 0, 0, c, d])?;
        for part in bytes.chunks(16) {
            self.call(onboard, 7, part)?;
        }
        self.call(onboard, 8, &[])?;
        ensure!(
            self.sector(onboard, number, bytes.len())? == bytes,
            ngine_core::t!("life.error.verify")
        );
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use lifengine_core::onboard::Press;
    use std::cell::{Cell, RefCell};
    use std::collections::BTreeMap;

    const SIZE: usize = 255;

    /// Mysz z prawdziwą pamięcią: sektory, tryb i zapis po kawałku.
    #[derive(Default)]
    struct Memory {
        sectors: RefCell<BTreeMap<u16, Vec<u8>>>,
        writing: RefCell<Option<(u16, Vec<u8>)>>,
        mode: Cell<u8>,
        burned: RefCell<Vec<u16>>,
        /// Tyle następnych zapisów psuje jeden bajt.
        faulty: Cell<u32>,
        fail_once: Cell<Option<u16>>,
        read_error: Cell<Option<u16>>,
    }

    impl Talk for Memory {
        fn call(&self, index: u8, function: u8, p: &[u8]) -> Result<[u8; 16]> {
            let mut data = [0; 16];
            let word = |n: usize| u16::from_be_bytes([p[n], p[n + 1]]);
            match (index, function) {
                (0, 1) => data[..3].copy_from_slice(&[2, 0, p[2]]),
                (0, 0) => {
                    data[0] = match word(0) {
                        0x0005 => 1,
                        0x8100 => 2,
                        0x2201 => 3,
                        _ => 0,
                    }
                }
                (1, 2) => data[0] = 3,
                (3, 1) => data[..7].copy_from_slice(&[0, 0, 100, 0xe0, 50, 0x0c, 0x80]),
                (3, 2) => data[..3].copy_from_slice(&[0, 0x03, 0x20]),
                (2, 0) => data[..9].copy_from_slice(&[1, 3, 1, 3, 1, 6, 8, 0, SIZE as u8]),
                (2, 1) => self.mode.set(p[0]),
                (2, 2) => data[0] = self.mode.get(),
                (2, 5) => {
                    if self.read_error.get() == Some(word(0)) {
                        self.read_error.set(None);
                        bail!("przerwany odczyt");
                    }
                    let start = usize::from(word(2));
                    ensure!(start + 16 <= SIZE, "odczyt za końcem");
                    let sectors = self.sectors.borrow();
                    let empty = vec![0xff; SIZE];
                    data.copy_from_slice(&sectors.get(&word(0)).unwrap_or(&empty)[start..][..16]);
                }
                (2, 6) => {
                    assert_eq!((self.mode.get(), word(4)), (ONBOARD_MODE, SIZE as u16));
                    assert!(word(0) < FACTORY, "zapis w pamięci fabrycznej");
                    *self.writing.borrow_mut() = Some((word(0), Vec::new()));
                }
                (2, 7) => self.writing.borrow_mut().as_mut().unwrap().1.extend(p),
                (2, 8) => {
                    let (number, mut bytes) = self.writing.take().unwrap();
                    assert_eq!(bytes.len(), SIZE);
                    if self.faulty.get() > 0 {
                        self.faulty.set(self.faulty.get() - 1);
                        bytes[40] ^= 1;
                    }
                    if self.fail_once.get() == Some(number) {
                        self.fail_once.set(None);
                        bytes[40] ^= 1;
                    }
                    self.burned.borrow_mut().push(number);
                    self.sectors.borrow_mut().insert(number, bytes);
                }
                _ => {}
            }
            Ok(data)
        }

        fn wireless(&self) -> bool {
            false
        }
    }

    fn factory() -> Vec<u8> {
        let shape = Shape {
            profiles: 3,
            factory: 1,
            buttons: 6,
            sectors: 8,
            sector: SIZE,
            shift: false,
        };
        let mut bytes = vec![0xff; SIZE];
        bytes[0] = 1;
        let mut stored = Stored::read(&bytes, &shape, true);
        stored.dpi = [400, 800, 1600, 0, 0];
        (stored.usual, stored.shift) = (1, 0);
        stored.buttons[0] = Press::Mouse(1);
        stored.write(&mut bytes, &shape);
        bytes
    }

    fn open(own: bool) -> Session<Memory> {
        let memory = Memory::default();
        memory.mode.set(ONBOARD_MODE);
        memory.sectors.borrow_mut().insert(FACTORY | 1, factory());
        let mut session = Session::open(memory, 0xc08b).unwrap();
        if own {
            let first = session.gadget.onboard.as_ref().unwrap().profiles[0].clone();
            session
                .save_profile(
                    0,
                    &Stored {
                        name: "Moja".into(),
                        ..first
                    },
                    &mut |_, _| Ok(()),
                )
                .unwrap();
            session.talk.burned.borrow_mut().clear();
        }
        session
    }

    fn profiles(session: &Session<Memory>) -> &[Stored] {
        &session.gadget.onboard.as_ref().unwrap().profiles
    }

    #[test]
    fn looking_writes_nothing_and_a_new_mouse_shows_its_factory_profile() {
        let session = open(false);
        assert_eq!(profiles(&session).len(), 3);
        assert_eq!(profiles(&session)[0].dpi, [400, 800, 1600, 0, 0]);
        assert_eq!(
            [0, 1, 2].map(|n| profiles(&session)[n].on),
            [true, false, false]
        );
        assert!(session.talk().burned.borrow().is_empty());
    }

    #[test]
    fn the_first_save_keeps_a_copy_and_writes_the_profile_before_the_directory() {
        let mut session = open(false);
        let mut stored = profiles(&session)[1].clone();
        (stored.on, stored.dpi[0], stored.name) = (true, 450, "Snajper".into());
        let mut copies = Vec::new();
        session
            .save_profile(1, &stored, &mut |number, bytes| {
                copies.push((number, bytes.to_vec()));
                Ok(())
            })
            .unwrap();
        assert_eq!(*session.talk().burned.borrow(), [2, 0]);
        assert_eq!(copies, [(2, vec![0xff; SIZE]), (0, vec![0xff; SIZE])]);
        assert_eq!(profiles(&session)[1], stored);
        // Pierwszy profil nie jest jeszcze zapisany, więc spis go nie włącza.
        assert!(!profiles(&session)[0].on);
        session.restore_memory(copies).unwrap();
        assert_eq!(profiles(&session)[1].dpi[0], 400);
        assert!(profiles(&session)[0].on);
    }

    #[test]
    fn an_unchanged_profile_costs_no_write() {
        let mut session = open(true);
        let same = profiles(&session)[0].clone();
        assert_eq!(same.name, "Moja");
        session
            .save_profile(0, &same, &mut |_, _| panic!("kopia"))
            .unwrap();
        assert!(session.talk().burned.borrow().is_empty());
    }

    #[test]
    fn a_bad_write_is_undone() {
        let mut session = open(true);
        let before = session.talk().sectors.borrow().clone();
        let changed = Stored {
            usual: 2,
            ..profiles(&session)[0].clone()
        };
        session.talk().faulty.set(1);
        assert!(
            session
                .save_profile(0, &changed, &mut |_, _| Ok(()))
                .is_err()
        );
        assert_eq!(*session.talk().sectors.borrow(), before);
        assert_eq!(*session.talk().burned.borrow(), [1, 1]);
    }

    #[test]
    fn a_missing_directory_copy_prevents_even_the_first_write() {
        let mut session = open(false);
        let first = profiles(&session)[0].clone();
        let result = session.save_profile(0, &first, &mut |number, _| {
            ensure!(number != 0, "dysk pełny");
            Ok(())
        });
        assert!(result.is_err());
        assert!(session.talk.burned.borrow().is_empty());
    }

    #[test]
    fn a_bad_directory_write_also_rolls_back_the_previous_sector() {
        let mut session = open(false);
        let first = profiles(&session)[0].clone();
        session.talk.fail_once.set(Some(0));
        assert!(session.save_profile(0, &first, &mut |_, _| Ok(())).is_err());
        assert_eq!(*session.talk.burned.borrow(), [1, 0, 0, 1]);
        let sectors = session.talk.sectors.borrow();
        assert!(erased(&sectors[&0]) && erased(&sectors[&1]));
    }

    #[test]
    fn a_read_error_is_not_an_empty_mouse() {
        let mut session = open(true);
        let first = Stored {
            usual: 2,
            ..profiles(&session)[0].clone()
        };
        for number in [0, 1] {
            session.talk.read_error.set(Some(number));
            assert!(session.save_profile(0, &first, &mut |_, _| Ok(())).is_err());
        }
        session.talk.sectors.borrow_mut().get_mut(&0).unwrap()[5] ^= 1;
        assert!(session.save_profile(0, &first, &mut |_, _| Ok(())).is_err());
        assert!(session.talk.burned.borrow().is_empty());
    }

    #[test]
    fn the_first_save_cannot_create_a_directory_with_no_enabled_profiles() {
        let mut session = open(false);
        let disabled = profiles(&session)[1].clone();
        assert!(!disabled.on);
        assert!(
            session
                .save_profile(1, &disabled, &mut |_, _| Ok(()))
                .is_err()
        );
        assert!(session.talk.burned.borrow().is_empty());
    }

    #[test]
    fn malformed_profiles_and_backups_cannot_reach_the_mouse() {
        let mut session = open(true);
        let mut first = profiles(&session)[0].clone();
        first.buttons[0] = Press::Nothing;
        first.buttons.push(Press::Mouse(1));
        assert!(session.save_profile(0, &first, &mut |_, _| Ok(())).is_err());
        assert!(session.use_profile(u8::MAX).is_err());
        assert!(session.use_profile(1).is_err());
        assert!(
            session
                .restore_memory(vec![(2, factory()), (1, vec![0; SIZE])])
                .is_err()
        );
        assert!(
            session
                .restore_memory(vec![(1, factory()), (1, factory())])
                .is_err()
        );
        assert!(session.talk.burned.borrow().is_empty());
    }

    #[test]
    fn nothing_is_written_without_a_copy_or_with_a_wrong_value() {
        let mut session = open(true);
        let good = profiles(&session)[0].clone();
        let changed = Stored {
            usual: 2,
            ..good.clone()
        };
        let refuse = &mut |_: u16, _: &[u8]| -> Result<()> { bail!("dysk pełny") };
        assert!(session.save_profile(0, &changed, refuse).is_err());
        let odd = Stored {
            dpi: [401, 800, 1600, 0, 0],
            ..good.clone()
        };
        assert!(session.save_profile(0, &odd, &mut |_, _| Ok(())).is_err());
        let alone = Stored { on: false, ..good };
        assert!(session.save_profile(0, &alone, &mut |_, _| Ok(())).is_err());
        assert!(session.restore_memory(vec![(9, vec![0; SIZE])]).is_err());
        assert!(session.talk().burned.borrow().is_empty());
        assert_eq!(session.talk().mode.get(), ONBOARD_MODE);
    }
}
