//! Profile i współdzielone grupy edytora RGB. Silniki nadal dostają zwykłe
//! desk.json i layout.json, bez odczytu całej biblioteki w pętli animacji.
use super::{
    SyncMode, SyncProfile,
    media::{self, Clip},
    sync,
};
use crate::{
    layout::{Element, Layout, Slot},
    scenes::{self, Scenes},
};
use serde::{Deserialize, Serialize};
use std::{
    collections::{BTreeMap, HashSet},
    fs::File,
    io::{self, ErrorKind, Read},
    path::{Path, PathBuf},
};

pub const MAX_PROFILES: usize = 64;
pub const MAX_GROUPS: usize = 64;
pub const MAX_NAME: usize = 60;
const MAX_MEMBERS: usize = 256;
const MAX_BYTES: u64 = 8 * 1024 * 1024;
const FILE: &str = "rgb-studio.json";
const VERSION: u8 = 1;

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Profile {
    pub id: u32,
    pub name: String,
    pub sync: SyncProfile,
    /// Pełna geometria, łącznie z urządzeniami poza wybranymi grupami.
    pub layout: Layout,
    pub groups: Vec<u32>,
    /// Ustawienia zostają po odpięciu grupy od profilu.
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub effects: BTreeMap<u32, SyncProfile>,
}

#[derive(Clone, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Member {
    pub element: Element,
    /// Brak klucza oznacza wspólny punkt na mapie, np. całą klawiaturę.
    pub instance: Option<String>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Group {
    pub id: u32,
    pub name: String,
    pub members: Vec<Member>,
}

impl Group {
    pub fn contains(&self, layout: &Layout, slot: Slot) -> bool {
        let id = layout.instance_id(slot);
        self.members
            .iter()
            .any(|member| member.element == slot.element && member.instance.as_deref() == id)
    }
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct Output {
    sync: SyncProfile,
    layout: Layout,
}

impl Output {
    fn read(dir: &Path) -> io::Result<Self> {
        Ok(Self {
            sync: SyncProfile::read(&dir.join("desk.json"))?,
            layout: Layout::load_from(&dir.join("layout.json"))?,
        })
    }
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Library {
    version: u8,
    revision: u64,
    pub active: u32,
    pub profiles: Vec<Profile>,
    pub groups: Vec<Group>,
    /// Stan zastany przy otwieraniu. Oddzielny od roboczego profilu, bo
    /// samo zapisanie biblioteki nie zmienia jeszcze światła na urządzeniach.
    output: Output,
}

impl Default for Library {
    fn default() -> Self {
        Self::new(SyncProfile::default(), Layout::default())
    }
}

fn valid_name(name: &str) -> bool {
    !name.is_empty()
        && name.trim() == name
        && name.chars().count() <= MAX_NAME
        && !name.chars().any(char::is_control)
}

fn available<'a>(name: &str, mut others: impl Iterator<Item = &'a str>) -> bool {
    let lower = name.to_lowercase();
    valid_name(name) && others.all(|other| other.to_lowercase() != lower)
}

fn free_id(ids: impl Iterator<Item = u32>) -> Option<u32> {
    ids.max().unwrap_or(0).checked_add(1)
}

fn toggle<T: PartialEq>(items: &mut Vec<T>, item: T, limit: usize) -> bool {
    if let Some(i) = items.iter().position(|old| *old == item) {
        items.remove(i);
    } else if items.len() < limit {
        items.push(item);
    } else {
        return false;
    }
    true
}

impl Library {
    pub fn new(sync: SyncProfile, layout: Layout) -> Self {
        Self {
            version: VERSION,
            revision: 0,
            active: 1,
            profiles: vec![Profile {
                id: 1,
                name: "A".into(),
                sync,
                layout: layout.clone(),
                groups: Vec::new(),
                effects: BTreeMap::new(),
            }],
            groups: Vec::new(),
            output: Output { sync, layout },
        }
    }

    pub fn active(&self) -> &Profile {
        self.profiles
            .iter()
            .find(|p| p.id == self.active)
            .expect("active RGB profile")
    }

    pub fn active_mut(&mut self) -> &mut Profile {
        self.profiles
            .iter_mut()
            .find(|p| p.id == self.active)
            .expect("active RGB profile")
    }

    pub fn output_profile(&self) -> SyncProfile {
        self.output.sync
    }

    pub fn output_layout(&self) -> &Layout {
        &self.output.layout
    }

    pub fn select(&mut self, id: u32) -> bool {
        if !self.profiles.iter().any(|profile| profile.id == id) {
            return false;
        }
        self.active = id;
        true
    }

    /// Nowy profil dziedziczy położenie sprzętu, bez efektów i grup.
    pub fn new_profile(&mut self, name: &str) -> Option<u32> {
        let id = self.duplicate(name)?;
        let profile = self.active_mut();
        profile.sync = SyncProfile::default();
        profile.groups.clear();
        profile.effects.clear();
        Some(id)
    }

    pub fn duplicate(&mut self, name: &str) -> Option<u32> {
        let name = name.trim();
        if self.profiles.len() >= MAX_PROFILES
            || !available(name, self.profiles.iter().map(|p| p.name.as_str()))
        {
            return None;
        }
        let id = free_id(self.profiles.iter().map(|p| p.id))?;
        self.profiles.push(Profile {
            id,
            name: name.into(),
            ..self.active().clone()
        });
        self.active = id;
        Some(id)
    }

    pub fn rename_profile(&mut self, id: u32, name: &str) -> bool {
        let name = name.trim();
        let others = self
            .profiles
            .iter()
            .filter(|p| p.id != id)
            .map(|p| p.name.as_str());
        if available(name, others)
            && let Some(p) = self.profiles.iter_mut().find(|p| p.id == id)
        {
            p.name = name.into();
            return true;
        }
        false
    }

    pub fn remove_profile(&mut self, id: u32) -> bool {
        if self.profiles.len() < 2 {
            return false;
        }
        let Some(index) = self.profiles.iter().position(|p| p.id == id) else {
            return false;
        };
        self.profiles.remove(index);
        if self.active == id {
            self.active = self.profiles[index.min(self.profiles.len() - 1)].id;
        }
        true
    }

    pub fn add_group(&mut self, name: &str) -> Option<u32> {
        let name = name.trim();
        if self.groups.len() >= MAX_GROUPS
            || !available(name, self.groups.iter().map(|g| g.name.as_str()))
        {
            return None;
        }
        let id = free_id(self.groups.iter().map(|g| g.id))?;
        self.groups.push(Group {
            id,
            name: name.into(),
            members: Vec::new(),
        });
        Some(id)
    }

    pub fn rename_group(&mut self, id: u32, name: &str) -> bool {
        let name = name.trim();
        let others = self
            .groups
            .iter()
            .filter(|g| g.id != id)
            .map(|g| g.name.as_str());
        if available(name, others)
            && let Some(g) = self.groups.iter_mut().find(|g| g.id == id)
        {
            g.name = name.into();
            return true;
        }
        false
    }

    pub fn remove_group(&mut self, id: u32) -> bool {
        let Some(index) = self.groups.iter().position(|g| g.id == id) else {
            return false;
        };
        self.groups.remove(index);
        for profile in &mut self.profiles {
            profile.groups.retain(|group| *group != id);
            profile.effects.remove(&id);
        }
        true
    }

    pub fn toggle_group(&mut self, id: u32) -> bool {
        self.toggle_group_in(self.active, id)
    }

    /// Przypisanie grupy w kilku profilach bez przełączania aktywnego efektu.
    pub fn toggle_group_in(&mut self, profile: u32, id: u32) -> bool {
        self.groups.iter().any(|group| group.id == id)
            && self
                .profiles
                .iter_mut()
                .find(|p| p.id == profile)
                .is_some_and(|p| toggle(&mut p.groups, id, MAX_GROUPS))
    }

    pub fn toggle_member(&mut self, id: u32, slot: Slot) -> bool {
        let layout = &self.active().layout;
        if !layout.slots(slot.element).any(|s| slot == s) {
            return false;
        }
        let member = Member {
            element: slot.element,
            instance: layout.instance_id(slot).map(str::to_owned),
        };
        self.groups
            .iter_mut()
            .find(|g| g.id == id)
            .is_some_and(|group| toggle(&mut group.members, member, MAX_MEMBERS))
    }

    /// Brak grup daje cały widoczny układ. Przypisanie pustej grupy, bez
    /// innych grup, celowo nie wybiera żadnego urządzenia.
    pub fn project(&self, layout: &Layout) -> Layout {
        let profile = self.active();
        let selected = &profile.groups;
        let mut output = layout.clone();
        output.clear_effects();
        if selected.is_empty() {
            return output;
        }
        let groups: Vec<_> = self
            .groups
            .iter()
            .filter(|g| selected.contains(&g.id))
            .collect();
        for element in Element::ALL {
            // Przyszłe, jeszcze nieprzypisane sztuki nie dziedziczą zgody
            // niezależnie od widoczności już wybranych egzemplarzy.
            if layout
                .slots(element)
                .any(|s| layout.instance_id(s).is_some())
            {
                output.set_visible(element, false);
            }
            for slot in layout.slots(element) {
                if !layout.get(slot).visible {
                    continue;
                }
                let mut included = false;
                for group in &groups {
                    if !group.contains(layout, slot) {
                        continue;
                    }
                    included = true;
                    if let Some(&effect) = profile.effects.get(&group.id)
                        && effect.valid_group_effect()
                    {
                        output.assign_effect(slot, group.id, effect);
                        break;
                    }
                }
                if !included {
                    output.set_visible(slot, false);
                }
            }
        }
        output
    }

    pub fn effective_layout(&self) -> Layout {
        self.project(&self.active().layout)
    }

    pub fn load() -> io::Result<Self> {
        Self::load_in(&sync::path("")?)
    }

    fn load_in(dir: &Path) -> io::Result<Self> {
        let _lock = media::desk_lock(dir)?;
        let output = Output::read(dir)?;
        let Some(mut library) = Self::read(dir)? else {
            return Ok(Self::new(output.sync, output.layout));
        };
        // Zmiana np. przez API lub osobne okno nie nadpisuje zapisanego
        // szkicu, który nigdy nie był zastosowany.
        if output.sync != library.output.sync && library.active().sync == library.output.sync {
            library.active_mut().sync = output.sync;
        }
        if output.layout != library.output.layout
            && library.effective_layout() == library.output.layout
        {
            let mut merged = output.layout.clone();
            merged.clear_effects();
            let base = &library.active().layout;
            for element in Element::ALL {
                for slot in output.layout.slots(element) {
                    let id = output.layout.instance_id(slot);
                    if !output.layout.get(slot).visible
                        && !library.output.layout.includes(element, id)
                        && base.includes(element, id)
                    {
                        merged.set_visible(slot, true);
                    }
                }
            }
            library.active_mut().layout = merged;
        }
        library.output = output;
        Ok(library)
    }

    fn read(dir: &Path) -> io::Result<Option<Self>> {
        let file = match File::open(dir.join(FILE)) {
            Ok(file) => file,
            Err(error) if error.kind() == ErrorKind::NotFound => return Ok(None),
            Err(error) => return Err(error),
        };
        let mut bytes = Vec::new();
        file.take(MAX_BYTES + 1).read_to_end(&mut bytes)?;
        if bytes.len() as u64 > MAX_BYTES {
            return Err(ErrorKind::InvalidData.into());
        }
        let value: Self = serde_json::from_slice(&bytes)
            .map_err(|error| io::Error::new(ErrorKind::InvalidData, error))?;
        value.validate()?;
        Ok(Some(value))
    }

    fn validate(&self) -> io::Result<()> {
        if self.version != VERSION
            || self.profiles.len() > MAX_PROFILES
            || self.groups.len() > MAX_GROUPS
            || !self.profiles.iter().any(|p| p.id == self.active)
        {
            return Err(ErrorKind::InvalidData.into());
        }
        self.output.sync.validate()?;
        let mut group_ids = HashSet::new();
        let mut names = HashSet::new();
        for group in &self.groups {
            let mut members = HashSet::new();
            if group.id == 0
                || !group_ids.insert(group.id)
                || !valid_name(&group.name)
                || !names.insert(group.name.to_lowercase())
                || group.members.len() > MAX_MEMBERS
                || group.members.iter().any(|member| {
                    !members.insert(member)
                        || member.instance.as_ref().is_some_and(|id| {
                            id.trim().is_empty()
                                || id.len() > 256
                                || id.chars().any(char::is_control)
                        })
                })
            {
                return Err(ErrorKind::InvalidData.into());
            }
        }
        let mut profile_ids = HashSet::new();
        names.clear();
        for profile in &self.profiles {
            let mut groups = HashSet::new();
            if profile.id == 0
                || !profile_ids.insert(profile.id)
                || !valid_name(&profile.name)
                || !names.insert(profile.name.to_lowercase())
                || profile
                    .effects
                    .iter()
                    .any(|(id, effect)| !group_ids.contains(id) || !effect.valid_group_effect())
                || profile
                    .groups
                    .iter()
                    .any(|id| !group_ids.contains(id) || !groups.insert(id))
            {
                return Err(ErrorKind::InvalidData.into());
            }
            profile.sync.validate()?;
        }
        Ok(())
    }

    fn files(&self, dir: &Path) -> Vec<PathBuf> {
        self.profiles
            .iter()
            .flat_map(|p| p.sync.files(dir))
            .collect()
    }

    pub(super) fn retained_files(dir: &Path) -> io::Result<Vec<PathBuf>> {
        Ok(Self::read(dir)?.map_or_else(Vec::new, |library| library.files(dir)))
    }

    /// Kopia źródła bieżącego szkicu pozwala przełączyć profil i wrócić
    /// do niego bez ponownego wybierania pliku. Nie zmienia stanu silników.
    pub fn store_source(&self, clip: Option<&Clip>, script: Option<&str>) -> io::Result<()> {
        // Niedokończony szkic (np. przed wybraniem pliku) nie może blokować
        // przejścia do innego profilu. Zastosowanie nadal sprawdza źródło.
        if clip.is_none() && script.is_none() {
            return Ok(());
        }
        let dir = sync::path("")?;
        let _lock = media::desk_lock(&dir)?;
        self.store_source_in(&dir, clip, script)
    }

    fn store_source_in(
        &self,
        dir: &Path,
        clip: Option<&Clip>,
        script: Option<&str>,
    ) -> io::Result<()> {
        let profile = self.active().sync;
        match profile.mode {
            SyncMode::Image if !profile.screen => {
                if let Some(clip) = clip {
                    clip.save(dir, profile.image_id)?;
                } else if profile.enabled
                    && (profile.image_id == 0
                        || !profile.files(dir).iter().all(|path| path.is_file()))
                {
                    return Err(ErrorKind::InvalidInput.into());
                }
            }
            SyncMode::Script(wanted) => {
                if let Some(source) = script {
                    wanted.save(dir, source)?;
                } else if profile.enabled && !wanted.path(dir).is_file() {
                    return Err(ErrorKind::InvalidInput.into());
                }
            }
            _ => {}
        }
        Ok(())
    }

    /// Zapisuje szkice profili i przypisania bez włączania podświetlenia.
    pub fn save(&mut self) -> io::Result<()> {
        self.write(&sync::path("")?, false, None, None)
    }

    pub fn apply(&mut self, clip: Option<&Clip>, script: Option<&str>) -> io::Result<()> {
        self.write(&sync::path("")?, true, clip, script)
    }

    /// Wyłączenie zatrzymuje dotychczasowe światła. Szkic i jego mapa
    /// pozostają w edytorze, bez zapisywania ich w plikach wykonawczych.
    pub fn disable(&mut self) -> io::Result<()> {
        self.disable_in(&sync::path("")?)
    }

    fn disable_in(&mut self, dir: &Path) -> io::Result<()> {
        let _lock = media::desk_lock(dir)?;
        self.check_output(dir)?;
        if self.output.sync.enabled {
            let stopped = SyncProfile {
                enabled: false,
                ..self.output.sync
            };
            stopped.save_to(&dir.join("desk.json"))?;
            self.output.sync = stopped;
        }
        Ok(())
    }

    fn check_output(&self, dir: &Path) -> io::Result<Option<Self>> {
        let before = Self::read(dir)?;
        if before.as_ref().map_or(0, |library| library.revision) != self.revision
            || Output::read(dir)? != self.output
        {
            return Err(ErrorKind::WouldBlock.into());
        }
        Ok(before)
    }

    /// Skan USB uwzględnia też pozostałe profile. Zmiana portu nie powinna
    /// zgubić pozycji urządzenia ani jego przynależności do grup.
    pub fn follow_devices(update: impl Fn(&mut Layout)) -> io::Result<()> {
        Self::follow_in(&sync::path("")?, update)
    }

    fn follow_in(dir: &Path, update: impl Fn(&mut Layout)) -> io::Result<()> {
        let _lock = media::desk_lock(dir)?;
        let path = dir.join("layout.json");
        let saved = Layout::load_from(&path)?;
        let mut live = saved.clone();
        let Some(mut library) = Self::read(dir)? else {
            if Element::ALL
                .into_iter()
                .any(|part| saved.slots(part).any(|s| s != part.into()))
            {
                update(&mut live);
                if saved != live {
                    sync::replace(&path, &live.encoded()?)?;
                }
            }
            return Ok(());
        };
        let projected = library.effective_layout() == saved;
        let mut changed = false;
        for profile in &mut library.profiles {
            let old = profile.layout.clone();
            update(&mut profile.layout);
            if profile.layout == old {
                continue;
            }
            changed = true;
            for group in &mut library.groups {
                let mut unique = HashSet::new();
                group.members.retain_mut(|member| {
                    if let Some(new) = profile.layout.moved_instance(
                        &old,
                        member.element,
                        member.instance.as_deref(),
                    ) {
                        member.instance = Some(new.to_owned());
                    }
                    unique.insert(member.clone())
                });
            }
        }
        if projected {
            live = library.effective_layout();
        } else {
            update(&mut live);
        }
        let mut changes = Vec::new();
        if live != saved {
            changes.push((path, live.encoded()?));
            if library.output.layout == saved {
                library.output.layout = live;
                changed = true;
            }
        }
        if changed {
            changes.push((dir.join(FILE), library.next_bytes()?));
        }
        commit(changes)
    }

    fn next_bytes(&mut self) -> io::Result<Vec<u8>> {
        self.revision = self.revision.checked_add(1).ok_or(ErrorKind::InvalidData)?;
        let bytes = serde_json::to_vec_pretty(self)?;
        if bytes.len() as u64 > MAX_BYTES {
            return Err(ErrorKind::InvalidData.into());
        }
        Ok(bytes)
    }

    fn write(
        &mut self,
        dir: &Path,
        apply: bool,
        clip: Option<&Clip>,
        script: Option<&str>,
    ) -> io::Result<()> {
        let _lock = media::desk_lock(dir)?;
        self.validate()?;
        let before = self.check_output(dir)?;
        let mut next = self.clone();
        if apply {
            next.output = Output {
                sync: self.active().sync,
                layout: self.effective_layout(),
            };
        }
        let bytes = next.next_bytes()?;
        let mut changes = Vec::new();
        if next.output.layout != self.output.layout {
            changes.push((dir.join("layout.json"), next.output.layout.encoded()?));
        }
        if next.output.sync != self.output.sync {
            changes.push((
                dir.join("desk.json"),
                serde_json::to_vec_pretty(&next.output.sync)?,
            ));
        }
        changes.push((dir.join(FILE), bytes));
        if apply {
            self.store_source_in(dir, clip, script)?;
        }
        commit(changes)?;
        let mut previous = self.output.sync.files(dir);
        if let Some(before) = before {
            previous.extend(before.files(dir));
        }
        *self = next;
        if !previous.is_empty()
            && let Ok(scenes) = Scenes::read(&dir.join(scenes::FILE))
        {
            let mut kept = scenes.files(dir);
            kept.extend(self.output.sync.files(dir));
            media::remove_unused(previous, &kept);
        }
        Ok(())
    }
}

/// Przy zwykłym błędzie zapisu przywróć także pliki, których wcześniejsze
/// podmiany się udały. Każda podmiana jest atomowa dla czytających silników.
fn commit(changes: Vec<(PathBuf, Vec<u8>)>) -> io::Result<()> {
    let mut previous = Vec::new();
    for (path, bytes) in changes {
        let result = (|| {
            let before = match std::fs::read(&path) {
                Ok(data) => Some(data),
                Err(error) if error.kind() == ErrorKind::NotFound => None,
                Err(error) => return Err(error),
            };
            sync::replace(&path, &bytes)?;
            previous.push((path, before));
            Ok(())
        })();
        if let Err(error) = result {
            for (file, old) in previous.into_iter().rev() {
                match old {
                    Some(bytes) => sync::replace(&file, &bytes)?,
                    None => std::fs::remove_file(file)?,
                }
            }
            return Err(error);
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests;
