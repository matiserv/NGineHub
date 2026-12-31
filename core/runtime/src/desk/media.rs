//! Silniki otrzymują wyłącznie małe klatki w układzie biurka.
//! Dekodowanie obrazu z dysku należy do edytora, poza pętlą sprzętową.
use super::{Point, SyncProfile, speed_factor, sync};
use crate::config::{Rgb, Tint};
use crate::scenes::{self, Scenes};
use std::io::{self, Read};
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex, Weak};

#[cfg(windows)]
mod screen;

pub const WIDTH: usize = 64;
pub const HEIGHT: usize = 36;
pub const PIXELS: usize = WIDTH * HEIGHT * 4;
pub const MAX_FRAMES: usize = 300;
const FRAME_BYTES: usize = PIXELS + 4;

#[derive(Clone, Debug)]
pub struct ImageFrame(Arc<[u8]>);

impl ImageFrame {
    pub fn from_rgba(bytes: Vec<u8>) -> io::Result<Self> {
        if bytes.len() != PIXELS {
            return Err(io::ErrorKind::InvalidData.into());
        }
        Ok(Self(bytes.into()))
    }

    pub(super) fn black() -> Self {
        Self(vec![0; PIXELS].into())
    }

    /// Bufor na następny obraz. Kopię dostaje tylko wtedy, gdy poprzedni
    /// jest jeszcze na którymś urządzeniu.
    pub(super) fn pixels_mut(&mut self) -> &mut [u8] {
        Arc::make_mut(&mut self.0)
    }

    pub fn pixel(&self, x: usize, y: usize) -> (Rgb, u8) {
        let i = (y.min(HEIGHT - 1) * WIDTH + x.min(WIDTH - 1)) * 4;
        (Rgb(self.0[i], self.0[i + 1], self.0[i + 2]), self.0[i + 3])
    }

    pub(super) fn sample(&self, p: &SyncProfile, at: Point, base: Rgb) -> Rgb {
        let u = (at.x / crate::layout::WIDTH).clamp(0., 1.);
        let v = (at.y / crate::layout::HEIGHT).clamp(0., 1.);
        let x = if p.reverse { 1. - u } else { u };
        let (source, alpha) = self.pixel((x * WIDTH as f32) as usize, (v * HEIGHT as f32) as usize);
        let Rgb(r, g, b) = source;
        let light = (0.2126 * r as f32 + 0.7152 * g as f32 + 0.0722 * b as f32) / 255.;
        let color = match p.tint {
            Tint::Original => source,
            Tint::Dual => p.color.mix(p.accent, light),
            Tint::Gradient => {
                let t = crate::effects::desktop_axis(at, p.axis);
                p.color.mix(p.accent, t).scale(light)
            }
        };
        base.mix(color, alpha as f32 / 255.)
    }

    /// Obraz skryptu jest gładki, więc diody między punktami dostają kolor
    /// pośredni. Kierunek uwzględnił już sam skrypt.
    pub(super) fn blend(&self, p: &SyncProfile, at: Point, base: Rgb) -> Rgb {
        let place = |v: f32, size: f32, count: usize| {
            let v = (v / size * count as f32 - 0.5).clamp(0., (count - 1) as f32);
            (v as usize, v.fract())
        };
        let (x, u) = place(at.x, crate::layout::WIDTH, WIDTH);
        let (y, v) = place(at.y, crate::layout::HEIGHT, HEIGHT);
        let mut sum = [0.; 4];
        for (dx, dy, share) in [
            (0, 0, (1. - u) * (1. - v)),
            (1, 0, u * (1. - v)),
            (0, 1, (1. - u) * v),
            (1, 1, u * v),
        ] {
            let (Rgb(r, g, b), a) = self.pixel(x + dx, y + dy);
            for (sum, value) in sum.iter_mut().zip([r, g, b, a]) {
                *sum += share * f32::from(value);
            }
        }
        let [r, g, b, alpha] = sum;
        let color = match p.tint {
            Tint::Original => Rgb(r.round() as u8, g.round() as u8, b.round() as u8),
            // Ciemne miejsca wzoru zostają ciemne, zmienia się tylko barwa.
            tint => {
                let t = if tint == Tint::Dual {
                    (0.2126 * r + 0.7152 * g + 0.0722 * b) / 255.
                } else {
                    crate::effects::desktop_axis(at, p.axis)
                };
                p.color.mix(p.accent, t).scale(r.max(g).max(b) / 255.)
            }
        };
        base.mix(color, alpha / 255.)
    }
}

#[derive(Default)]
pub struct Clip {
    // Rosnące czasy końca klatek pozwalają wyszukać obraz bez dekodowania GIF.
    frames: Vec<(u32, ImageFrame)>,
}

impl Clip {
    pub fn push(&mut self, delay_ms: u32, frame: ImageFrame) -> io::Result<()> {
        if self.len() >= MAX_FRAMES || !(20..=600_000).contains(&delay_ms) {
            return Err(io::ErrorKind::InvalidData.into());
        }
        let end = self.duration() + delay_ms;
        self.frames.push((end, frame));
        Ok(())
    }

    pub fn len(&self) -> usize {
        self.frames.len()
    }

    pub fn is_empty(&self) -> bool {
        self.frames.is_empty()
    }

    fn duration(&self) -> u32 {
        self.frames.last().map_or(0, |(time, _)| *time)
    }

    pub fn frame(&self, millis: u64, speed: f32) -> Option<ImageFrame> {
        let duration = self.duration();
        if duration == 0 {
            return None;
        }
        let time = ((millis as f64 * speed_factor(speed) as f64) % duration as f64) as u32;
        let i = self.frames.partition_point(|(end, _)| *end <= time);
        Some(self.frames[i].1.clone())
    }

    fn path(dir: &Path, id: u64) -> PathBuf {
        dir.join(format!("rgb-image-{id:016x}.bin"))
    }

    pub(super) fn save(&self, dir: &Path, id: u64) -> io::Result<()> {
        if self.is_empty() || id == 0 {
            return Err(io::ErrorKind::InvalidData.into());
        }
        let mut bytes = Vec::with_capacity(self.len() * FRAME_BYTES);
        let mut previous = 0;
        for (end, frame) in &self.frames {
            bytes.extend((end - previous).to_le_bytes());
            bytes.extend_from_slice(&frame.0);
            previous = *end;
        }
        sync::replace(&Self::path(dir, id), &bytes)
    }

    /// The editor needs the frame count even while another effect is selected.
    /// Each saved frame has a fixed-size delay and pixel payload.
    pub fn animated(id: u64) -> io::Result<bool> {
        let bytes = std::fs::metadata(Self::path(&sync::path("")?, id))?.len();
        Ok(bytes > FRAME_BYTES as u64)
    }

    pub fn load(id: u64) -> io::Result<Self> {
        Self::read(std::fs::File::open(Self::path(&sync::path("")?, id))?)
    }

    /// Klip waży do 3 MB, a hub ma osobny wątek dla każdego urządzenia.
    /// Wszystkie korzystają z jednej kopii, ostatni ją zwalnia.
    fn shared(id: u64, load: impl FnOnce(u64) -> io::Result<Self>) -> io::Result<Arc<Self>> {
        static CURRENT: Mutex<(u64, Weak<Clip>)> = Mutex::new((0, Weak::new()));
        let mut current = CURRENT.lock().unwrap_or_else(|e| e.into_inner());
        if current.0 == id
            && let Some(clip) = current.1.upgrade()
        {
            return Ok(clip);
        }
        let clip = Arc::new(load(id)?);
        *current = (id, Arc::downgrade(&clip));
        Ok(clip)
    }

    fn read(file: impl Read) -> io::Result<Self> {
        let mut bytes = Vec::new();
        file.take((FRAME_BYTES * MAX_FRAMES + 1) as u64)
            .read_to_end(&mut bytes)?;
        if bytes.is_empty() || !bytes.len().is_multiple_of(FRAME_BYTES) {
            return Err(io::ErrorKind::InvalidData.into());
        }
        let mut clip = Self::default();
        for row in bytes.as_chunks::<FRAME_BYTES>().0 {
            let delay = u32::from_le_bytes(row[..4].try_into().unwrap());
            clip.push(delay, ImageFrame::from_rgba(row[4..].to_vec())?)?;
        }
        Ok(clip)
    }
}

/// Zapis innego programu trwa krótko, więc chwilę na niego czekamy. W Linuksie
/// blokadę trzyma też przez moment każdy właśnie uruchamiany program.
pub(crate) fn desk_lock(dir: &Path) -> io::Result<std::fs::File> {
    std::fs::create_dir_all(dir)?;
    crate::lights::lock(&dir.join("desk.lock"))
}

impl Scenes {
    /// Nowy obraz lub skrypt może jeszcze nie być zastosowany na biurku.
    /// Zapisujemy kopię razem z wyglądem, bez zmieniania desk.json.
    pub fn save_look(
        &mut self,
        name: &str,
        profile: SyncProfile,
        clip: Option<&Clip>,
        script: Option<&str>,
    ) -> io::Result<()> {
        self.save_look_in(&sync::path("")?, name, profile, clip, script)
    }

    fn save_look_in(
        &mut self,
        dir: &Path,
        name: &str,
        mut profile: SyncProfile,
        clip: Option<&Clip>,
        script: Option<&str>,
    ) -> io::Result<()> {
        let _lock = desk_lock(dir)?;
        let mut next = self.clone();
        if profile.mode != super::SyncMode::Image || profile.screen {
            profile.image_id = 0;
        }
        next.keep(name, profile)
            .ok_or(io::ErrorKind::InvalidInput)?;
        if profile.mode == super::SyncMode::Image && !profile.screen {
            clip.ok_or(io::ErrorKind::InvalidInput)?
                .save(dir, profile.image_id)?;
        } else if let super::SyncMode::Script(wanted) = profile.mode {
            wanted.save(dir, script.ok_or(io::ErrorKind::InvalidInput)?)?;
        }
        if let Err(error) = next.write(&dir.join(scenes::FILE)) {
            if let Ok(current) = SyncProfile::read(&dir.join("desk.json")) {
                let mut kept = self.files(dir);
                kept.extend(current.files(dir));
                remove_unused(profile.files(dir), &kept);
            }
            return Err(error);
        }
        *self = next;
        Ok(())
    }
}

impl SyncProfile {
    /// Zmiana profilu i sprzątanie klatek są wspólne dla huba i paneli.
    /// Blokada obejmuje tylko zapis. Silniki czytają poprzedni albo nowy plik.
    pub fn apply(&mut self, clip: Option<&Clip>, script: Option<&str>) -> io::Result<()> {
        self.apply_in(&sync::path("")?, clip, script)
    }

    pub(super) fn apply_in(
        &mut self,
        dir: &Path,
        clip: Option<&Clip>,
        script: Option<&str>,
    ) -> io::Result<()> {
        let _lock = desk_lock(dir)?;
        let path = dir.join("desk.json");
        let saved = Self::read(&path)?;
        if !self.enabled {
            // Drugie okno mogło zmienić źródło od ostatniego odświeżenia.
            *self = Self {
                enabled: false,
                ..saved
            };
        } else if self.mode == super::SyncMode::Image && !self.screen {
            // Zapisujemy też klip z pamięci starszego okna, którego kopia
            // mogła zostać usunięta przez zmianę źródła w innym procesie.
            clip.ok_or(io::ErrorKind::InvalidInput)?
                .save(dir, self.image_id)?;
        } else {
            self.image_id = saved.image_id;
            if let super::SyncMode::Script(wanted) = self.mode {
                wanted.save(dir, script.ok_or(io::ErrorKind::InvalidInput)?)?;
            }
        }

        let result = self.save_to(&path);
        let (kept, obsolete) = if result.is_ok() {
            (&*self, &saved)
        } else {
            (&saved, &*self)
        };
        // Bez listy wyglądów nie wiadomo, co jest jeszcze potrzebne.
        if let Ok(scenes) = Scenes::read(&dir.join(scenes::FILE)) {
            let mut kept = kept.files(dir);
            kept.extend(scenes.files(dir));
            remove_unused(obsolete.files(dir), &kept);
        }
        result
    }

    /// Pliki w folderze danych, z których korzysta profil.
    pub(crate) fn files(&self, dir: &Path) -> Vec<PathBuf> {
        let clip = (self.image_id != 0).then(|| Clip::path(dir, self.image_id));
        let script = match self.mode {
            super::SyncMode::Script(script) => Some(script.path(dir)),
            _ => None,
        };
        clip.into_iter().chain(script).collect()
    }
}

pub(crate) fn remove_unused(files: Vec<PathBuf>, kept: &[PathBuf]) {
    let Some(dir) = files.first().and_then(|path| path.parent()) else {
        return;
    };
    // Również nieaktywny profil może wciąż używać tych samych klatek lub
    // skryptu. Przy nieczytelnej bibliotece nie wolno zgadywać, co usunąć.
    let Ok(profiles) = super::studio::Library::retained_files(dir) else {
        return;
    };
    for file in files {
        if !kept.contains(&file) && !profiles.contains(&file) {
            let _ = std::fs::remove_file(file);
        }
    }
}

/// Kolejne klatki tego samego źródła nie otwierają pliku ponownie.
#[derive(Default)]
pub(super) struct Input {
    #[cfg(test)]
    pub(super) queries: Option<usize>,
    file: Option<(u64, Arc<Clip>)>,
    retry: Option<(u64, u64)>,
    #[cfg(windows)]
    screen: Option<screen::Feed>,
}

impl Input {
    pub(super) fn frame(&mut self, p: &SyncProfile, now: u64) -> Option<ImageFrame> {
        if !p.enabled || p.mode != super::SyncMode::Image || p.brightness == 0. || p.intensity == 0.
        {
            *self = Self::default();
            return None;
        }
        if p.screen {
            self.file = None;
            self.retry = None;
            #[cfg(test)]
            if let Some(queries) = &mut self.queries {
                *queries += 1;
                return None;
            }
            #[cfg(windows)]
            return self.screen.get_or_insert_default().latest();
            #[cfg(not(windows))]
            return None;
        }
        #[cfg(windows)]
        {
            self.screen = None;
        }
        self.file_frame(p, now, |id| Clip::shared(id, Clip::load))
    }

    fn file_frame(
        &mut self,
        p: &SyncProfile,
        now: u64,
        load: impl FnOnce(u64) -> io::Result<Arc<Clip>>,
    ) -> Option<ImageFrame> {
        if self.file.as_ref().is_none_or(|(id, _)| *id != p.image_id) {
            if self
                .retry
                .is_some_and(|(id, at)| id == p.image_id && now < at)
            {
                return None;
            }
            let Ok(clip) = load(p.image_id) else {
                self.file = None;
                self.retry = Some((p.image_id, now.saturating_add(1000)));
                return None;
            };
            self.file = Some((p.image_id, clip));
            self.retry = None;
        }
        self.file.as_ref()?.1.frame(now, p.speed)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{
        desk::{SyncFrame, SyncMode},
        layout::Layout,
    };

    fn solid(value: u8) -> ImageFrame {
        ImageFrame::from_rgba([value, 0, 0, 255].repeat(WIDTH * HEIGHT)).unwrap()
    }

    fn single_frame() -> Clip {
        let mut clip = Clip::default();
        clip.push(70, solid(1)).unwrap();
        clip
    }

    #[test]
    fn disabled_profile_releases_the_image_source() {
        let mut input = Input {
            file: Some((1, Arc::new(single_frame()))),
            ..Default::default()
        };
        let p = SyncProfile {
            mode: SyncMode::Image,
            image_id: 1,
            ..Default::default()
        };
        assert!(input.frame(&p, 0).is_none());
        assert!(input.file.is_none());
    }

    #[test]
    fn transient_read_failure_retries_without_polling_on_every_frame() {
        let mut input = Input::default();
        let p = SyncProfile {
            image_id: 1,
            ..Default::default()
        };
        assert!(
            input
                .file_frame(&p, 0, |_| Err(io::ErrorKind::Interrupted.into()))
                .is_none()
        );
        assert!(input.file_frame(&p, 900, |_| panic!()).is_none());
        let clip = Arc::new(single_frame());
        assert!(input.file_frame(&p, 1000, |_| Ok(clip)).is_some());
        assert!(input.file_frame(&p, 1010, |_| panic!()).is_some());
    }

    #[test]
    fn devices_share_one_copy_of_a_clip_and_the_last_one_frees_it() {
        let id = 0xb1f5_0000_0001;
        let first = Clip::shared(id, |_| Ok(single_frame())).unwrap();
        let second = Clip::shared(id, |_| panic!("wczytany drugi raz")).unwrap();
        assert!(Arc::ptr_eq(&first, &second));
        drop((first, second));
        assert!(Clip::shared(id, |_| Err(io::ErrorKind::NotFound.into())).is_err());
    }

    #[test]
    fn two_editors_can_reapply_a_replaced_image_and_stop_the_latest_profile() {
        let temp = tempfile::tempdir().unwrap();
        let dir = temp.path();
        let mut a = SyncProfile {
            enabled: true,
            mode: SyncMode::Image,
            image_id: 1,
            ..Default::default()
        };
        let mut b = SyncProfile { image_id: 2, ..a };
        let clip = single_frame();
        a.apply_in(dir, Some(&clip), None).unwrap();
        b.apply_in(dir, Some(&clip), None).unwrap();
        assert!(!Clip::path(dir, 1).exists());
        a.apply_in(dir, Some(&clip), None).unwrap();
        assert!(Clip::path(dir, 1).is_file());
        assert!(!Clip::path(dir, 2).exists());
        b.enabled = false;
        b.apply_in(dir, None, None).unwrap();
        assert_eq!(
            b,
            SyncProfile {
                enabled: false,
                ..a
            }
        );
        assert_eq!(SyncProfile::read(&dir.join("desk.json")).unwrap(), b);
        assert!(Clip::path(dir, 1).is_file());
    }

    #[test]
    fn a_new_look_stores_its_own_image_or_script_without_activating_it() {
        let temp = tempfile::tempdir().unwrap();
        let dir = temp.path();
        let mut scenes = Scenes::default();
        let image = SyncProfile {
            mode: SyncMode::Image,
            image_id: 55,
            ..Default::default()
        };
        assert!(scenes.save_look_in(dir, "Look", image, None, None).is_err());
        assert!(scenes.list.is_empty());
        scenes
            .save_look_in(dir, "Look", image, Some(&single_frame()), None)
            .unwrap();
        let picture = Clip::path(dir, 55);
        assert!(picture.is_file());
        let source = "color = white";
        let script = crate::desk::script::Program::parse(source)
            .unwrap()
            .script();
        let custom = SyncProfile {
            mode: SyncMode::Script(script),
            ..image
        };
        assert!(
            scenes
                .save_look_in(dir, "Look", custom, None, Some("bad"))
                .is_err()
        );
        assert_eq!(scenes.list[0].profile, image);
        scenes
            .save_look_in(dir, "Look", custom, None, Some(source))
            .unwrap();
        assert!(!picture.exists());
        assert_eq!(std::fs::read_to_string(script.path(dir)).unwrap(), source);
        assert!(!dir.join("desk.json").exists());
        assert_eq!(Scenes::read(&dir.join(scenes::FILE)).unwrap(), scenes);
    }

    #[test]
    fn a_saved_look_keeps_its_image_until_it_is_removed() {
        let temp = tempfile::tempdir().unwrap();
        let dir = temp.path();
        let path = dir.join(scenes::FILE);
        let mut first = SyncProfile {
            enabled: true,
            mode: SyncMode::Image,
            image_id: 1,
            ..Default::default()
        };
        let mut second = SyncProfile {
            image_id: 2,
            ..first
        };
        let clip = single_frame();
        first.apply_in(dir, Some(&clip), None).unwrap();
        let mut scenes = Scenes::default();
        scenes.keep("Zdjęcie", first).unwrap();
        scenes.write(&path).unwrap();
        second.apply_in(dir, Some(&clip), None).unwrap();
        assert!(Clip::path(dir, 1).is_file());
        // Obraz na urządzeniach zostaje, choć żaden wygląd go nie używa.
        scenes.keep("Zdjęcie", second).unwrap();
        scenes.write(&path).unwrap();
        assert!(!Clip::path(dir, 1).exists());
        scenes.list.clear();
        scenes.write(&path).unwrap();
        assert!(Clip::path(dir, 2).is_file());
    }

    #[test]
    fn gif_frame_timing_loops_and_tracks_the_shared_speed() {
        let mut clip = Clip::default();
        clip.push(70, solid(1)).unwrap();
        clip.push(125, solid(2)).unwrap();
        let red = |time, speed| clip.frame(time, speed).unwrap().pixel(0, 0).0.0;
        assert_eq!(red(69, 0.4), 1);
        assert_eq!(red(70, 0.4), 2);
        assert_eq!(red(195, 0.4), 1);
        assert_eq!(red(13, 1.), 1);
        assert_eq!(red(20, 1.), 2);
    }

    #[test]
    fn spatial_image_uses_transparency_brightness_and_mirror() {
        let mut bytes = vec![0; PIXELS];
        bytes[..4].copy_from_slice(&[200, 30, 20, 255]);
        let frame = ImageFrame::from_rgba(bytes).unwrap();
        for reverse in [false, true] {
            let profile = SyncProfile {
                mode: SyncMode::Image,
                background: Rgb(0, 0, 100),
                brightness: 0.5,
                reverse,
                ..Default::default()
            };
            let sync = SyncFrame::new(profile, Layout::default(), vec![], 0)
                .with_image(Some(frame.clone()));
            let (left, right) = if reverse { (64., 0.) } else { (0., 64.) };
            assert_eq!(sync.at(Point { x: left, y: 0. }), Rgb(100, 15, 10));
            assert_eq!(sync.at(Point { x: right, y: 0. }), Rgb(0, 0, 50));
        }
    }

    #[test]
    fn malformed_cache_never_creates_a_short_or_zero_duration_frame() {
        for len in [0, 4, FRAME_BYTES - 1, FRAME_BYTES] {
            assert!(Clip::read(&vec![0; len][..]).is_err());
        }
        let mut bytes = vec![0; FRAME_BYTES];
        bytes[0] = 100;
        bytes[4] = 42;
        assert_eq!(
            Clip::read(&bytes[..])
                .unwrap()
                .frame(0, 0.4)
                .unwrap()
                .pixel(0, 0)
                .0,
            Rgb(42, 0, 0)
        );
    }
}
