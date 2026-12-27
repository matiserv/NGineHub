//! Profile w pamięci stałej myszy. Każdy zapis ma kopię, jest odczytywany z
//! powrotem i cofany, gdy coś się nie zgadza.

use anyhow::{Context, Result, bail, ensure};
use lifengine_core::gadget::Kind;
use lifengine_core::onboard::{
    Lock, NEWER, Onboard, Press, ProfileTarget, Shape, Stored, directory, enable, is_sealed,
    write_directory,
};

use super::{Feature, HOST_MODE, ONBOARD_MODE, Refused, Session, Talk, feature};

/// Profile fabryczne. Tych nikt nie zapisuje.
const FACTORY: u16 = 0x0100;

/// Sektor pamięci i jego zawartość.
pub type Sector = (u16, Vec<u8>);

fn erased(bytes: &[u8]) -> bool {
    bytes.iter().all(|byte| *byte == 0xff)
}

fn is_never_written(error: &anyhow::Error) -> bool {
    matches!(
        error.downcast_ref(),
        Some(Refused(Refused::INVALID_ARGUMENT))
    )
}

struct Directory {
    entries: Vec<(u16, bool)>,
    bytes: Option<Vec<u8>>,
}

/// Mysz bez profilu użytkownika może zwrócić zero. Taki odczyt ma
/// jednoznaczne znaczenie wyłącznie przy jednym włączonym profilu.
fn active_index(list: &[(u16, bool)], page: u16) -> Result<u8> {
    let found = list.iter().position(|(sector, _)| *sector == page);
    let place = found.or_else(|| {
        let mut enabled = list.iter().enumerate().filter(|(_, (_, on))| *on);
        let (first, _) = enabled.next()?;
        (page == 0 && enabled.next().is_none()).then_some(first)
    });
    place
        .and_then(|index| u8::try_from(index).ok())
        .context(ngine_core::t!("life.error.directory_corrupt"))
}

impl<T: Talk> Session<T> {
    pub(super) fn read_onboard(&mut self) -> Result<()> {
        // Układ znamy tylko z myszy.
        let Some(onboard) = self.onboard.filter(|_| self.gadget.kind == Kind::Mouse) else {
            return Ok(());
        };
        let about = self.call(onboard, 0, &[])?;
        let Some(mut shape) = Shape::parse(&about) else {
            self.note(format_args!("unknown memory layout {about:02X?}"));
            ensure!(
                self.shape.is_none(),
                ngine_core::t!("life.error.layout_unknown")
            );
            return Ok(());
        };
        let name = self.gadget.name.to_uppercase();
        shape.animations = ["G502 X PLUS", "G705"]
            .iter()
            .any(|model| name.contains(model));
        let Directory {
            entries: list,
            bytes,
        } = self.profiles(onboard, &shape)?;
        let blank = shape.newer() && (bytes.is_none() || !list.iter().any(|(_, on)| *on));
        ensure!(
            !list.is_empty(),
            ngine_core::t!("life.error.directory_corrupt")
        );
        let cable = shape.newer() && !self.talk.wireless();
        let mut rates = Vec::new();
        if shape.newer() {
            rates = self.link_rates(cable).unwrap_or_default();
            shape.lift = self.sensor_lifts().unwrap_or_default();
        }
        let lock = match shape.format {
            NEWER => Some(Lock::Format),
            _ if blank => Some(Lock::Empty),
            _ => None,
        };
        let known = self.gadget.onboard.as_ref().and_then(|known| known.lock);
        if let Some(lock) = lock.filter(|_| lock != known) {
            let format = shape.format;
            self.note(format_args!(
                "memory is read only: {lock:?}, format {format}"
            ));
        }
        let page = u16::from(self.current_page(onboard)?);
        let active = active_index(&list, page)?;
        let sectors = list.iter().map(|(sector, _)| *sector).collect();
        let mut profiles = Vec::new();
        for (sector, on) in list {
            profiles.push(match self.readable_profile(onboard, &shape, sector)? {
                Some(bytes) => Stored::read(&bytes, &shape, on),
                None => Stored {
                    unreadable: true,
                    on,
                    ..Stored::default()
                },
            });
        }
        // Pamięć fabryczna się nie zmienia, więc czytamy ją raz.
        let factory = match self.gadget.onboard.take() {
            Some(known) => known.factory,
            None => self.factory_presses(onboard, &shape).unwrap_or_default(),
        };
        self.shape = Some(shape);
        self.gadget.onboard = Some(Onboard {
            factory,
            profiles,
            sectors,
            active,
            shift: shape.shift,
            backup: false,
            lock,
            rates,
            cable,
        });
        Ok(())
    }

    fn sensor_lifts(&self) -> Result<bool> {
        let Some(sensor) = self.find(feature::DPI_EXTENDED)? else {
            return Ok(false);
        };
        Ok(self.call(sensor, 1, &[0])?[2] & 2 != 0)
    }

    /// Fabryczne działania przycisków, a po nich widać, gdzie który leży.
    fn factory_presses(&self, onboard: Feature, shape: &Shape) -> Result<Vec<Press>> {
        let bytes = self.sector(onboard, FACTORY | 1, shape.sector)?;
        if shape.factory == 0 || erased(&bytes) {
            return Ok(Vec::new());
        }
        Ok(Stored::read(&bytes, shape, true).buttons)
    }

    fn check_target(&self, target: ProfileTarget) -> Result<()> {
        ensure!(
            self.gadget
                .memory()
                .and_then(|memory| memory.target(target.number))
                == Some(target),
            ngine_core::t!("life.error.directory_corrupt")
        );
        Ok(())
    }

    /// Zapisuje profil na stałe. `keep` dostaje dawną zawartość każdego
    /// sektora, zanim cokolwiek się w nim zmieni.
    pub fn save_profile(
        &mut self,
        target: ProfileTarget,
        wanted: &Stored,
        keep: &mut dyn FnMut(u16, &[u8]) -> Result<()>,
    ) -> Result<()> {
        self.check_target(target)?;
        let number = target.number;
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
        self.in_memory(|session, onboard, shape, directory| {
            let mut list = directory.entries;
            let memory = session
                .gadget
                .memory()
                .context(ngine_core::t!("life.error.memory_locked"))?;
            let active = active_index(&list, session.current_page(onboard)?.into())?;
            ensure!(
                active == memory.active
                    && list[usize::from(active)].0 == target.active
                    && list.iter().map(|(sector, _)| sector).eq(&memory.sectors),
                ngine_core::t!("life.error.directory_corrupt")
            );
            let entry = list
                .get_mut(usize::from(number))
                .context(ngine_core::t!("life.error.no_profile"))?;
            ensure!(
                entry.0 == target.sector,
                ngine_core::t!("life.error.directory_corrupt")
            );
            entry.1 = wanted.on;
            let sector = entry.0;
            let mut bytes = session
                .readable_profile(onboard, shape, sector)?
                .context(ngine_core::t!("life.error.profile_corrupt"))?;
            let previous = Stored::read(&bytes, shape, wanted.on);
            ensure!(
                wanted.fits_buttons(&previous),
                ngine_core::t!("life.error.buttons")
            );
            if shape.newer() {
                let rates = [
                    (false, Some(wanted.rate), Some(previous.rate)),
                    (true, wanted.wired, previous.wired),
                ];
                for (cable, new, old) in rates {
                    let allowed = new == old
                        || match new {
                            Some(hz) => session.link_rates(cable)?.contains(&hz),
                            None => false,
                        };
                    ensure!(allowed, ngine_core::t!("life.error.rate_unknown"));
                }
            } else if wanted.rate != previous.rate {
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
            session.replace(onboard, shape, vec![(sector, bytes), (0, index)], keep)
        })
    }

    pub fn backup_shape(&self) -> Option<Shape> {
        self.gadget.memory()?;
        self.shape
    }

    #[cfg(test)]
    fn restore_memory(&mut self, sectors: Vec<Sector>) -> Result<()> {
        self.restore_with_backup(sectors, &mut |_, _| Ok(()))
    }

    /// Wpisuje do pamięci sektory z kopii, zachowując bieżący stan osobno.
    pub fn restore_with_backup(
        &mut self,
        mut sectors: Vec<Sector>,
        keep: &mut dyn FnMut(u16, &[u8]) -> Result<()>,
    ) -> Result<()> {
        // Spis na końcu, żeby zawsze wskazywał całe profile.
        sectors.sort_by_key(|(number, _)| std::cmp::Reverse(*number));
        self.in_memory(|session, onboard, shape, _| {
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
                    // Nowsza mysz bez spisu straciłaby przyciski.
                    ensure!(
                        *number != 0 || !shape.newer(),
                        ngine_core::t!("life.error.backup_directory")
                    );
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
            session.replace(onboard, shape, sectors, keep)
        })
    }

    /// Przełącza na profil z pamięci i oddaje jej na to sterowanie myszą.
    pub fn use_profile(&mut self, target: ProfileTarget) -> Result<()> {
        self.check_target(target)?;
        let number = target.number;
        let (Some(onboard), Some(shape)) = (self.onboard, self.shape) else {
            bail!(ngine_core::t!("life.error.layout_unknown"));
        };
        self.unlocked(onboard, &shape)?;
        self.release()?;
        let entries = self.unlocked(onboard, &shape)?.entries;
        let active = active_index(&entries, self.current_page(onboard)?.into())?;
        let (sector, on) = *entries
            .get(usize::from(number))
            .context(ngine_core::t!("life.error.no_profile"))?;
        ensure!(
            sector == target.sector && entries[usize::from(active)].0 == target.active,
            ngine_core::t!("life.error.directory_corrupt")
        );
        ensure!(on, ngine_core::t!("life.error.profile_off"));
        ensure!(
            self.readable_profile(onboard, &shape, sector)?.is_some(),
            ngine_core::t!("life.error.profile_corrupt")
        );
        self.select(onboard, &shape, sector)?;
        self.read_onboard()?;
        self.refresh();
        Ok(())
    }

    /// Na czas zapisu mysz musi działać z własnej pamięci.
    fn in_memory(
        &mut self,
        work: impl FnOnce(&Self, Feature, &Shape, Directory) -> Result<()>,
    ) -> Result<()> {
        let (Some(onboard), Some(shape)) = (self.onboard, self.shape) else {
            bail!(ngine_core::t!("life.error.layout_unknown"));
        };
        self.unlocked(onboard, &shape)?;
        self.release()?;
        let before = self.call(onboard, 2, &[])?[0];
        // Oddawanie kontroli mogło właśnie wykryć utratę spisu. Zweryfikowany
        // spis jest potrzebny także przy przywracaniu kopii.
        if before == HOST_MODE {
            self.unlocked(onboard, &shape)?;
            self.call(onboard, 1, &[ONBOARD_MODE])?;
        }
        let result = self
            .unlocked(onboard, &shape)
            .and_then(|directory| work(self, onboard, &shape, directory))
            .and_then(|()| self.reload_active(onboard, &shape));
        if before == HOST_MODE {
            self.call(onboard, 1, &[HOST_MODE])?;
        }
        // Także po błędzie pokazujemy to, co naprawdę jest w pamięci.
        result.and(self.read_onboard())
    }

    /// Pamięć nowszej myszy zmieniamy tylko w formacie 7 i tylko wtedy, gdy ma
    /// ona już spis profili. Pyta o niego od nowa, zanim zmieni się tryb.
    fn unlocked(&self, onboard: Feature, shape: &Shape) -> Result<Directory> {
        let fresh = Shape::parse(&self.call(onboard, 0, &[])?)
            .context(ngine_core::t!("life.error.layout_unknown"))?;
        let expected = Shape {
            lift: false,
            animations: false,
            ..*shape
        };
        ensure!(
            fresh == expected,
            ngine_core::t!("life.error.backup_mismatch")
        );
        let known = self
            .gadget
            .memory()
            .context(ngine_core::t!("life.error.memory_locked"))?;
        let directory = self.profiles(onboard, shape)?;
        let same = directory.entries.iter().copied().eq(known
            .sectors
            .iter()
            .copied()
            .zip(known.profiles.iter().map(|profile| profile.on)));
        ensure!(same, ngine_core::t!("life.error.directory_corrupt"));
        if shape.newer() {
            ensure!(
                shape.format > NEWER
                    && directory.bytes.is_some()
                    && directory.entries.iter().any(|(_, on)| *on),
                ngine_core::t!("life.error.memory_locked")
            );
        }
        Ok(directory)
    }

    /// Mysz o formacie 6 lub nowszym bez spisu profili traci w trybie pamięci
    /// wszystkie przyciski, aż do odłączenia.
    pub(super) fn lacks_directory(&self, onboard: Feature) -> Result<bool> {
        let about = self.call(onboard, 0, &[])?;
        let Some(shape) = Shape::parse(&about) else {
            return Ok(true);
        };
        if !shape.newer() {
            return Ok(false);
        }
        let bytes = self.sector(onboard, 0, shape.sector)?;
        Ok(directory(&bytes, &shape).is_none_or(|entries| !entries.iter().any(|(_, on)| *on)))
    }

    fn select(&self, onboard: Feature, shape: &Shape, sector: u16) -> Result<()> {
        self.finish(onboard, shape, 3, &sector.to_be_bytes())
    }

    /// Wybór profilu i koniec zapisu. Nowsze myszy dostają je tak, jak w każdym
    /// potwierdzonym zapisie, czyli w krótkim pakiecie. G305 X innego odmawia.
    fn finish(
        &self,
        onboard: Feature,
        shape: &Shape,
        function: u8,
        parameters: &[u8],
    ) -> Result<()> {
        if shape.newer() {
            self.talk.call_short(onboard.index, function, parameters)?;
        } else {
            self.call(onboard, function, parameters)?;
        }
        Ok(())
    }

    /// Numer działającego profilu, liczony od jedynki. Starszy bajt mówi
    /// tylko, czy pochodzi on z pamięci fabrycznej.
    fn current_page(&self, onboard: Feature) -> Result<u8> {
        Ok(self.call(onboard, 4, &[])?[1])
    }

    /// Mysz pracuje na kopii profilu, więc nowy zapis musi wczytać od nowa.
    fn reload_active(&self, onboard: Feature, shape: &Shape) -> Result<()> {
        let page = u16::from(self.current_page(onboard)?);
        if self
            .profiles(onboard, shape)?
            .entries
            .contains(&(page, true))
        {
            self.select(onboard, shape, page)?;
        }
        Ok(())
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

    /// Zapisany profil, a gdy go nie ma, to fabryczny. Fabryczne nie mają sumy.
    fn readable_profile(
        &self,
        onboard: Feature,
        shape: &Shape,
        number: u16,
    ) -> Result<Option<Vec<u8>>> {
        let own = self.sector(onboard, number, shape.sector)?;
        if !erased(&own) {
            return Ok(is_sealed(&own).then_some(own));
        }
        let factory = FACTORY | number.min(shape.factory.max(1).into());
        let bytes = self.sector(onboard, factory, shape.sector)?;
        Ok((!erased(&bytes)).then_some(bytes))
    }

    fn sector(&self, onboard: Feature, number: u16, size: usize) -> Result<Vec<u8>> {
        let mut bytes = vec![0; size];
        for start in (0..size).step_by(16) {
            // Ostatni odczyt zachodzi na poprzedni, bo dalej pamięci już nie ma.
            let start = start.min(size - 16);
            let ([a, b], [c, d]) = (number.to_be_bytes(), (start as u16).to_be_bytes());
            let part = match self.call(onboard, 5, &[a, b, c, d]) {
                // Tak część myszy, na przykład G305, mówi o miejscu,
                // w którym nikt jeszcze nic nie zapisał.
                Err(error) if number < FACTORY && is_never_written(&error) => {
                    return Ok(vec![0xff; size]);
                }
                part => part?,
            };
            bytes[start..start + 16].copy_from_slice(&part);
        }
        Ok(bytes)
    }

    /// Najpierw zbiera wszystkie kopie, dopiero potem zmienia pamięć.
    /// Po błędzie próbuje odtworzyć także sektory zapisane wcześniej.
    fn replace(
        &self,
        onboard: Feature,
        shape: &Shape,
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
            if let Err(error) = self.burn(onboard, shape, *number, bytes) {
                let mut failed = Vec::new();
                for (number, old, _) in changes[..=n].iter().rev() {
                    if self.burn(onboard, shape, *number, old).is_err() {
                        failed.push(*number);
                    }
                }
                let what = format!("write of sector {number}, not restored {failed:?}");
                self.complain(&what, &error);
                ensure!(failed.is_empty(), ngine_core::t!("life.error.rollback"));
                return Err(error.context(ngine_core::t!("life.error.recovered")));
            }
        }
        Ok(())
    }

    fn burn(&self, onboard: Feature, shape: &Shape, number: u16, bytes: &[u8]) -> Result<()> {
        let ([a, b], [c, d]) = (number.to_be_bytes(), (bytes.len() as u16).to_be_bytes());
        self.call(onboard, 6, &[a, b, 0, 0, c, d])?;
        for part in bytes.chunks(16) {
            self.call(onboard, 7, part)?;
        }
        // Niektóre myszy zgłaszają tu błąd po udanym zapisie. Rozstrzyga odczyt.
        let finished = self.finish(onboard, shape, 8, &[]);
        if self.sector(onboard, number, bytes.len())? == bytes {
            return Ok(());
        }
        finished?;
        bail!(ngine_core::t!("life.error.verify"))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use ngine_core::device::MouseButton;
    use std::cell::{Cell, RefCell};
    use std::collections::BTreeMap;

    const SIZE: usize = 255;

    /// Obie atrapy zaczynają z sektorem 1 i kolejnymi sektorami w spisie.
    fn address(number: u8) -> ProfileTarget {
        ProfileTarget {
            number,
            sector: u16::from(number) + 1,
            active: 1,
        }
    }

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
        /// Odmawia odczytu sektorów, których nikt jeszcze nie zapisał.
        refuses_empty: bool,
        current: Cell<[u8; 2]>,
        selected: RefCell<Vec<Vec<u8>>>,
        read_error: Cell<Option<u16>>,
        /// Zero to mysz w formacie 3.
        format: u8,
        wireless: bool,
        /// Czułość i numer częstotliwości, które ustawił program.
        live: Cell<(u16, u8)>,
        /// Mysz przeszła na własną pamięć bez spisu profili.
        lost_buttons: Cell<bool>,
        missing_about: Cell<bool>,
        erase_after_probes: Cell<u8>,
        no_name: bool,
    }

    impl Memory {
        fn newer(&self) -> bool {
            self.format >= NEWER
        }

        /// Funkcje, które mają tylko nowsze myszy.
        fn newer_call(&self, index: u8, function: u8, p: &[u8]) -> [u8; 16] {
            let mut data = [0; 16];
            let (dpi, rate) = self.live.get();
            match (index, function) {
                (4, 1) => data[2] = 3,
                // Od 100 co 50 do 32000.
                (4, 2) => data[3..9].copy_from_slice(&[0, 100, 0xe0, 50, 0x7d, 0]),
                (4, 5) => data[1..3].copy_from_slice(&dpi.to_be_bytes()),
                (4, 6) => self.live.set((u16::from_be_bytes([p[1], p[2]]), rate)),
                // Odbiornik daje 8000 Hz, a kabel 1000 Hz.
                (5, 0) => data[1] = if p[0] == 1 { 0x7f } else { 0x0f },
                (5, 1) => data[1] = 0x0f,
                (5, 2) => data[0] = rate,
                (5, 3) => self.live.set((dpi, p[0])),
                _ => {}
            }
            data
        }
    }

    impl Talk for Memory {
        fn call(&self, index: u8, function: u8, p: &[u8]) -> Result<[u8; 16]> {
            // Tak odpowiada G305 X.
            if self.newer() && index == 2 && matches!(function, 3 | 8) {
                bail!(Refused(Refused::INVALID_ARGUMENT));
            }
            self.call_short(index, function, p)
        }

        fn call_short(&self, index: u8, function: u8, p: &[u8]) -> Result<[u8; 16]> {
            if index > 3 {
                return Ok(self.newer_call(index, function, p));
            }
            let mut data = [0; 16];
            let word = |n: usize| u16::from_be_bytes([p[n], p[n + 1]]);
            match (index, function) {
                (0, 1) => data[..3].copy_from_slice(&[2, 0, p[2]]),
                (0, 0) => {
                    data[0] = match word(0) {
                        0x0005 if !self.no_name => 1,
                        0x8100 => 2,
                        0x2201 if !self.newer() => 3,
                        0x2202 if self.newer() => 4,
                        0x8061 if self.newer() => 5,
                        _ => 0,
                    }
                }
                (1, 2) => data[0] = 3,
                (3, 1) => data[..7].copy_from_slice(&[0, 0, 100, 0xe0, 50, 0x0c, 0x80]),
                (3, 2) => data[..3].copy_from_slice(&[0, 0x03, 0x20]),
                (2, 0) if self.missing_about.replace(false) => bail!("chwilowy brak odpowiedzi"),
                (2, 0) if self.newer() => {
                    let left = self.erase_after_probes.get();
                    if left > 0 {
                        self.erase_after_probes.set(left - 1);
                        if left == 1 {
                            self.sectors.borrow_mut().remove(&0);
                        }
                    }
                    let about = [1, self.format, 1, 3, 1, 6, 1, 0, SIZE as u8];
                    data[..9].copy_from_slice(&about);
                }
                (2, 0) => data[..9].copy_from_slice(&[1, 3, 1, 3, 1, 6, 8, 0, SIZE as u8]),
                (2, 1) => {
                    let blank = self.newer() && !self.sectors.borrow().contains_key(&0);
                    if blank && p[0] == ONBOARD_MODE {
                        self.lost_buttons.set(true);
                    }
                    self.mode.set(p[0]);
                }
                (2, 2) => data[0] = self.mode.get(),
                (2, 3) => {
                    assert_eq!(self.mode.get(), ONBOARD_MODE);
                    self.current.set([p[0], p[1]]);
                    self.selected.borrow_mut().push(p.to_vec());
                }
                (2, 4) => data[..2].copy_from_slice(&self.current.get()),
                (2, 5) => {
                    if self.read_error.get() == Some(word(0)) {
                        self.read_error.set(None);
                        bail!("przerwany odczyt");
                    }
                    let start = usize::from(word(2));
                    ensure!(start + 16 <= SIZE, "odczyt za końcem");
                    let sectors = self.sectors.borrow();
                    if self.refuses_empty && !sectors.contains_key(&word(0)) {
                        bail!(Refused(Refused::INVALID_ARGUMENT));
                    }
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
            self.wireless
        }
    }

    fn factory() -> Vec<u8> {
        let shape = Shape {
            profiles: 3,
            factory: 1,
            buttons: 6,
            sectors: 8,
            sector: SIZE,
            ..Default::default()
        };
        let mut bytes = vec![0xff; SIZE];
        bytes[0] = 1;
        let mut stored = Stored::read(&bytes, &shape, true);
        stored.dpi = [400, 800, 1600, 0, 0];
        (stored.usual, stored.shift) = (1, 0);
        stored.buttons[0] = Press::Mouse(1);
        stored.write(&mut bytes, &shape);
        // Profile fabryczne nie mają sumy kontrolnej.
        bytes[SIZE - 2..].fill(0xff);
        bytes
    }

    fn sealed(mut bytes: Vec<u8>) -> Vec<u8> {
        let shape = Shape {
            buttons: 6,
            ..Default::default()
        };
        Stored::read(&bytes, &shape, true).write(&mut bytes, &shape);
        bytes
    }

    fn open(own: bool) -> Session<Memory> {
        let memory = Memory::default();
        memory.current.set([1, 1]);
        memory.mode.set(ONBOARD_MODE);
        memory.sectors.borrow_mut().insert(FACTORY | 1, factory());
        let mut session = Session::open(memory, 0xc08b).unwrap();
        if own {
            let first = session.gadget.onboard.as_ref().unwrap().profiles[0].clone();
            session
                .save_profile(
                    address(0),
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

    /// Profil w nowszym układzie: 1600 DPI, 2000 Hz przez odbiornik, 1000 Hz
    /// na kablu, tryb BHOP i cudze bajty, które mają zostać na miejscu.
    fn newer_profile() -> Vec<u8> {
        let mut bytes: Vec<u8> = (0..SIZE).map(|n| (n * 5 + 1) as u8).collect();
        bytes[..4].copy_from_slice(&[4, 3, 0, 0]);
        bytes[4..29].fill(0);
        bytes[4..9].copy_from_slice(&[0x40, 0x06, 0x40, 0x06, 2]);
        bytes[37] = 10;
        for (n, place) in bytes[48..72].chunks_mut(4).enumerate() {
            place.copy_from_slice(&[0x80, 1, 0, 1 << n]);
        }
        bytes[160..208].fill(0);
        let shape = Shape {
            format: 7,
            buttons: 6,
            ..Default::default()
        };
        Stored::read(&bytes, &shape, true).write(&mut bytes, &shape);
        bytes
    }

    /// Mysz z formatem 6 lub nowszym. Bez `own` nikt jeszcze nic w niej nie
    /// zapisał, a o spisie mówi wtedy, że argument jest zły.
    fn newer(format: u8, own: bool, wireless: bool) -> Session<Memory> {
        open_newer(format, own, wireless, false, false)
    }

    fn open_newer(
        format: u8,
        own: bool,
        wireless: bool,
        first_fails: bool,
        no_name: bool,
    ) -> Session<Memory> {
        let memory = Memory {
            missing_about: Cell::new(first_fails),
            no_name,
            format,
            wireless,
            refuses_empty: true,
            live: Cell::new((1600, if wireless { 4 } else { 3 })),
            ..Default::default()
        };
        memory.current.set([0, 1]);
        memory.mode.set(ONBOARD_MODE);
        let mut factory = newer_profile();
        factory[SIZE - 2..].fill(0xff);
        memory.sectors.borrow_mut().insert(FACTORY | 1, factory);
        if own {
            let shape = Shape {
                sector: SIZE,
                ..Default::default()
            };
            // G HUB zostawia w czwartym bajcie wpisu 0xff.
            let mut index = write_directory(&[(1, true), (2, false), (3, false)], &shape);
            for entry in 0..3 {
                index[entry * 4 + 3] = 0xff;
            }
            enable(&mut index, 0, true);
            let mut sectors = memory.sectors.borrow_mut();
            sectors.insert(0, index);
            sectors.insert(1, newer_profile());
        }
        Session::open(memory, if no_name { 0xc547 } else { 0xc09b }).unwrap()
    }

    fn lock(session: &Session<Memory>) -> Option<Lock> {
        session.gadget.onboard.as_ref().unwrap().lock
    }

    #[test]
    fn a_newer_mouse_shows_its_profile_and_the_rates_of_its_connection() {
        for (wireless, rate, fastest) in [(true, 2000, 8000), (false, 1000, 1000)] {
            let session = newer(7, true, wireless);
            let onboard = session.gadget.onboard.as_ref().unwrap();
            let first = &onboard.profiles[0];
            assert_eq!((onboard.lock, onboard.profiles.len()), (None, 3));
            assert_eq!((onboard.cable, onboard.rate(first)), (!wireless, rate));
            assert_eq!(onboard.rates.last(), Some(&fastest));
            assert_eq!((first.rate, first.wired), (2000, Some(1000)));
            assert_eq!(first.dpi, [1600, 0, 0, 0, 0]);
            assert_eq!(first.buttons, [1, 2, 3, 4, 5, 6].map(Press::Mouse));
            assert!(session.talk().burned.borrow().is_empty());
        }
    }

    #[test]
    fn a_newer_save_changes_only_its_own_bytes_and_reloads_the_profile() {
        let mut session = newer(7, true, true);
        let before = session.talk().sectors.borrow().clone();
        let mut stored = profiles(&session)[0].clone();
        (stored.rate, stored.dpi[1], stored.usual) = (8000, 3200, 1);
        stored.buttons[4] = Press::Media(0xcd);
        let mut copies = Vec::new();
        session
            .save_profile(address(0), &stored, &mut |number, bytes| {
                copies.push((number, bytes.to_vec()));
                Ok(())
            })
            .unwrap();
        // Spis się nie zmienił, więc go nie zapisujemy.
        assert_eq!(*session.talk().burned.borrow(), [1]);
        assert_eq!(copies, [(1, before[&1].clone())]);
        assert_eq!(profiles(&session)[0], stored);
        assert_eq!(*session.talk().selected.borrow(), [[0, 1]]);
        let after = session.talk().sectors.borrow()[&1].clone();
        let allowed = |n| matches!(n, 0 | 2 | 9..14 | 64..68 | 253..255);
        for n in 0..SIZE {
            assert!(before[&1][n] == after[n] || allowed(n), "bajt {n}");
        }
        session.restore_memory(copies).unwrap();
        assert_eq!(*session.talk().sectors.borrow(), before);
    }

    #[test]
    fn a_changed_or_unidentified_active_page_never_receives_an_edit() {
        let mut session = newer(7, true, true);
        let mut second = profiles(&session)[1].clone();
        second.on = true;
        session
            .save_profile(address(1), &second, &mut |_, _| Ok(()))
            .unwrap();
        session.talk().burned.borrow_mut().clear();
        let mut wanted = profiles(&session)[0].clone();
        wanted.dpi[0] = 800;
        for page in [0, 2, 9] {
            session.talk().current.set([0, page]);
            assert!(
                session
                    .save_profile(address(0), &wanted, &mut |_, _| panic!("backup"))
                    .is_err()
            );
            assert!(session.talk().burned.borrow().is_empty());
        }
    }

    #[test]
    fn enabling_a_newer_profile_keeps_the_rest_of_the_directory() {
        let mut session = newer(7, true, true);
        let mut second = profiles(&session)[1].clone();
        second.on = true;
        session
            .save_profile(address(1), &second, &mut |_, _| Ok(()))
            .unwrap();
        assert_eq!(*session.talk().burned.borrow(), [2, 0]);
        let index = session.talk().sectors.borrow()[&0].clone();
        assert_eq!(index[..12], [0, 1, 1, 0xff, 0, 2, 1, 0xff, 0, 3, 0, 0xff]);
        session.use_profile(address(1)).unwrap();
        assert_eq!(session.gadget.onboard.as_ref().unwrap().active, 1);
    }

    #[test]
    fn each_connection_takes_only_the_rates_it_carries() {
        let mut session = newer(7, true, true);
        let good = profiles(&session)[0].clone();
        for (rate, wired) in [(2000, Some(2000)), (3000, Some(1000)), (2000, None)] {
            let odd = Stored {
                rate,
                wired,
                ..good.clone()
            };
            assert!(
                session
                    .save_profile(address(0), &odd, &mut |_, _| Ok(()))
                    .is_err()
            );
        }
        assert!(session.talk().burned.borrow().is_empty());
        let cable = Stored {
            wired: Some(500),
            ..good
        };
        session
            .save_profile(address(0), &cable, &mut |_, _| Ok(()))
            .unwrap();
        assert_eq!(session.talk().sectors.borrow()[&1][..2], [4, 2]);
    }

    #[test]
    fn a_newer_mouse_without_a_directory_never_loses_its_buttons() {
        // Format 8 znamy tylko z nazwy, ale grozi mu to samo.
        for format in [6, 7, 8] {
            let mut session = newer(format, false, true);
            if format == 7 {
                assert_eq!(lock(&session), Some(Lock::Empty));
                let first = profiles(&session)[0].clone();
                assert!(
                    session
                        .save_profile(address(0), &first, &mut |_, _| Ok(()))
                        .is_err()
                );
            }
            assert!(session.use_profile(address(0)).is_err());
            assert!(session.restore_memory(vec![(1, newer_profile())]).is_err());
            session.change_dpi(800).unwrap();
            assert_eq!(session.talk().live.get().0, 800);
            assert_eq!(session.talk().mode.get(), HOST_MODE);
            session.release().unwrap();
            assert!(!session.talk().lost_buttons.get());
            assert_eq!(session.talk().mode.get(), HOST_MODE);
            // Bez programu wraca czułość z profilu, o ile umiemy go odczytać.
            let expected = if format == 8 { 800 } else { 1600 };
            assert_eq!(session.talk().live.get().0, expected);
            assert!(session.talk().burned.borrow().is_empty());
        }
    }

    #[test]
    fn an_unknown_receiver_device_with_no_directory_stays_in_host_mode() {
        let mut session = open_newer(7, false, true, false, true);
        assert_eq!(session.gadget.kind, Kind::Other);
        session.change_dpi(800).unwrap();
        session.release().unwrap();
        assert_eq!(session.talk().mode.get(), HOST_MODE);
        assert!(!session.talk().lost_buttons.get());
    }

    #[test]
    fn a_directory_lost_during_release_stops_the_second_mode_switch() {
        let mut session = newer(7, true, true);
        let mut wanted = profiles(&session)[0].clone();
        wanted.dpi[0] = 800;
        session.change_dpi(800).unwrap();
        // Pierwszy odczyt dopuszcza zapis, dopiero drugi wykrywa utratę spisu.
        session.talk().erase_after_probes.set(2);
        assert!(
            session
                .save_profile(address(0), &wanted, &mut |_, _| panic!("backup"))
                .is_err()
        );
        assert_eq!(session.talk().erase_after_probes.get(), 0);
        assert_eq!(session.talk().mode.get(), HOST_MODE);
        assert!(!session.talk().lost_buttons.get());
        assert!(session.talk().burned.borrow().is_empty());
    }

    #[test]
    fn losing_the_directory_during_release_also_stops_selection_and_restore() {
        for restore in [false, true] {
            let mut session = newer(7, true, true);
            session.change_dpi(800).unwrap();
            session.talk().erase_after_probes.set(2);
            let result = if restore {
                session.restore_memory(vec![(1, newer_profile())])
            } else {
                session.use_profile(address(0))
            };
            assert!(result.is_err());
            assert_eq!(session.talk().mode.get(), HOST_MODE);
            assert!(!session.talk().lost_buttons.get());
            assert!(session.talk().selected.borrow().is_empty());
            assert!(session.talk().burned.borrow().is_empty());
        }
    }

    #[test]
    fn a_reordered_or_unreadable_directory_invalidates_a_queued_command() {
        let mut session = newer(7, true, true);
        let old = session.gadget.memory().unwrap().target(0).unwrap();
        let mut wanted = profiles(&session)[0].clone();
        wanted.dpi[0] = 800;
        session.talk().missing_about.set(true);
        assert!(session.refresh_memory().is_err());
        assert!(session.gadget.memory().is_none());
        assert!(session.backup_shape().is_none());
        assert!(
            session
                .save_profile(old, &wanted, &mut |_, _| panic!("backup"))
                .is_err()
        );
        session.refresh_memory().unwrap();
        assert_eq!(session.gadget.memory().unwrap().target(0), Some(old));
        let index = write_directory(&[(2, true), (1, true), (3, false)], &session.shape.unwrap());
        session.talk().sectors.borrow_mut().insert(0, index);
        for page in [1, 2] {
            session.talk().current.set([0, page]);
            session.refresh_memory().unwrap();
            let fresh = session.gadget.memory().unwrap().target(0).unwrap();
            assert_eq!(fresh.sector, 2);
            assert_eq!(fresh.active, u16::from(page));
            assert!(
                session
                    .save_profile(old, &wanted, &mut |_, _| panic!("backup"))
                    .is_err()
            );
            assert!(session.use_profile(old).is_err());
        }
        assert!(session.talk().burned.borrow().is_empty());
        assert!(session.talk().selected.borrow().is_empty());
    }

    #[test]
    fn release_rechecks_after_a_failed_probe_or_a_lost_directory() {
        for own in [false, true] {
            let mut session = open_newer(7, own, true, true, false);
            assert!(session.gadget.onboard.is_none());
            session.change_dpi(800).unwrap();
            session.release().unwrap();
            assert_eq!(
                session.talk().mode.get(),
                if own { ONBOARD_MODE } else { HOST_MODE }
            );
            assert!(!session.talk().lost_buttons.get());
        }
        for empty in [true, false] {
            let mut session = newer(7, true, true);
            session.change_dpi(800).unwrap();
            if empty {
                session.talk().sectors.borrow_mut().remove(&0);
            } else {
                enable(
                    session.talk().sectors.borrow_mut().get_mut(&0).unwrap(),
                    0,
                    false,
                );
            }
            session.release().unwrap();
            assert_eq!(session.talk().mode.get(), HOST_MODE);
            assert!(!session.talk().lost_buttons.get());
        }
        let mut unknown = newer(8, true, true);
        unknown.change_dpi(800).unwrap();
        unknown.release().unwrap();
        assert_eq!(unknown.talk().mode.get(), HOST_MODE);
    }

    #[test]
    fn a_newer_mouse_with_a_directory_gets_its_memory_back() {
        for format in [6, 7] {
            let mut session = newer(format, true, true);
            session.change_dpi(800).unwrap();
            session.release().unwrap();
            assert_eq!(session.talk().mode.get(), ONBOARD_MODE);
        }
    }

    #[test]
    fn format_six_is_only_shown() {
        let mut session = newer(6, true, true);
        assert_eq!(lock(&session), Some(Lock::Format));
        assert!(session.gadget.memory().is_none());
        let first = profiles(&session)[0].clone();
        assert_eq!((first.rate, first.dpi[0]), (2000, 1600));
        let changed = Stored {
            rate: 1000,
            ..first
        };
        assert!(
            session
                .save_profile(address(0), &changed, &mut |_, _| Ok(()))
                .is_err()
        );
        assert!(session.talk().burned.borrow().is_empty());
        assert_eq!(session.talk().mode.get(), ONBOARD_MODE);
    }

    #[test]
    fn an_erased_directory_is_never_restored_to_a_newer_mouse() {
        let mut session = newer(7, true, true);
        let empty = vec![(0, vec![0xff; SIZE])];
        assert!(session.restore_memory(empty).is_err());
        assert!(session.talk().burned.borrow().is_empty());
    }

    fn profiles(session: &Session<Memory>) -> &[Stored] {
        &session.gadget.onboard.as_ref().unwrap().profiles
    }

    #[test]
    fn looking_writes_nothing_and_a_new_mouse_shows_its_factory_profile() {
        let session = open(false);
        assert_eq!(profiles(&session).len(), 3);
        assert_eq!(profiles(&session)[0].dpi, [400, 800, 1600, 0, 0]);
        let names = session.gadget.onboard.as_ref().unwrap().names();
        assert_eq!(names[..2], [MouseButton::Left, MouseButton::Extra(2)]);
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
            .save_profile(address(1), &stored, &mut |number, bytes| {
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
    fn a_saved_active_profile_is_loaded_again() {
        let session = open(true);
        // Mysz działała na profilu fabrycznym, a teraz ma własny.
        assert_eq!(*session.talk().selected.borrow(), [[0, 1]]);
        let mut session = session;
        let mut second = profiles(&session)[1].clone();
        second.on = true;
        session
            .save_profile(address(1), &second, &mut |_, _| Ok(()))
            .unwrap();
        session.use_profile(address(1)).unwrap();
        assert_eq!(session.gadget.onboard.as_ref().unwrap().active, 1);
        assert_eq!(session.talk().selected.borrow().last().unwrap(), &[0, 2]);
    }

    #[test]
    fn a_mouse_that_refuses_to_read_empty_memory_is_a_new_mouse() {
        let mut memory = Memory {
            refuses_empty: true,
            ..Default::default()
        };
        memory.mode = Cell::new(ONBOARD_MODE);
        memory.sectors.borrow_mut().insert(FACTORY | 1, factory());
        let mut session = Session::open(memory, 0xc08b).unwrap();
        assert_eq!(profiles(&session).len(), 3);
        let first = profiles(&session)[0].clone();
        session
            .save_profile(address(0), &first, &mut |_, _| Ok(()))
            .unwrap();
        assert_eq!(*session.talk().burned.borrow(), [1, 0]);
    }

    #[test]
    fn an_unchanged_profile_costs_no_write() {
        let mut session = open(true);
        let same = profiles(&session)[0].clone();
        assert_eq!(same.name, "Moja");
        session
            .save_profile(address(0), &same, &mut |_, _| panic!("kopia"))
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
                .save_profile(address(0), &changed, &mut |_, _| Ok(()))
                .is_err()
        );
        assert_eq!(*session.talk().sectors.borrow(), before);
        assert_eq!(*session.talk().burned.borrow(), [1, 1]);
    }

    #[test]
    fn a_missing_directory_copy_prevents_even_the_first_write() {
        let mut session = open(false);
        let first = profiles(&session)[0].clone();
        let result = session.save_profile(address(0), &first, &mut |number, _| {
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
        assert!(
            session
                .save_profile(address(0), &first, &mut |_, _| Ok(()))
                .is_err()
        );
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
            assert!(
                session
                    .save_profile(address(0), &first, &mut |_, _| Ok(()))
                    .is_err()
            );
        }
        session.talk.sectors.borrow_mut().get_mut(&0).unwrap()[5] ^= 1;
        assert!(
            session
                .save_profile(address(0), &first, &mut |_, _| Ok(()))
                .is_err()
        );
        assert!(session.talk.burned.borrow().is_empty());
    }

    #[test]
    fn the_first_save_cannot_create_a_directory_with_no_enabled_profiles() {
        let mut session = open(false);
        let disabled = profiles(&session)[1].clone();
        assert!(!disabled.on);
        assert!(
            session
                .save_profile(address(1), &disabled, &mut |_, _| Ok(()))
                .is_err()
        );
        assert!(session.talk.burned.borrow().is_empty());
    }

    #[test]
    fn corrupt_profile_preserves_the_directory_and_can_be_recovered() {
        let mut session = open(true);
        let backup = session.talk().sectors.borrow()[&1].clone();
        session.talk().sectors.borrow_mut().get_mut(&1).unwrap()[5] ^= 0x40;
        session.read_onboard().unwrap();
        let memory = session.gadget.memory().unwrap();
        assert!(memory.profiles[0].unreadable);
        assert!(memory.target(0).is_none());
        assert!(session.use_profile(address(0)).is_err());
        session.restore_memory(vec![(1, backup.clone())]).unwrap();
        assert!(!profiles(&session)[0].unreadable);
        assert_eq!(session.talk().sectors.borrow()[&1], backup);
    }

    #[test]
    fn malformed_profiles_and_backups_cannot_reach_the_mouse() {
        let mut session = open(true);
        let mut first = profiles(&session)[0].clone();
        first.buttons[0] = Press::Nothing;
        first.buttons.push(Press::Mouse(1));
        assert!(
            session
                .save_profile(address(0), &first, &mut |_, _| Ok(()))
                .is_err()
        );
        assert!(session.use_profile(address(u8::MAX)).is_err());
        assert!(session.use_profile(address(1)).is_err());
        assert!(
            session
                .restore_memory(vec![(2, sealed(factory())), (1, vec![0; SIZE])])
                .is_err()
        );
        assert!(
            session
                .restore_memory(vec![(1, sealed(factory())), (1, sealed(factory()))])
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
        assert!(session.save_profile(address(0), &changed, refuse).is_err());
        let odd = Stored {
            dpi: [401, 800, 1600, 0, 0],
            ..good.clone()
        };
        assert!(
            session
                .save_profile(address(0), &odd, &mut |_, _| Ok(()))
                .is_err()
        );
        let alone = Stored { on: false, ..good };
        assert!(
            session
                .save_profile(address(0), &alone, &mut |_, _| Ok(()))
                .is_err()
        );
        assert!(session.restore_memory(vec![(9, vec![0; SIZE])]).is_err());
        assert!(session.talk().burned.borrow().is_empty());
        assert_eq!(session.talk().mode.get(), ONBOARD_MODE);
    }
}
