//! Jedna lokalna kopia przyciętego obrazu na ekran. Bez ścieżki źródłowej,
//! EXIF ani ponownego otwierania pliku przy każdym starcie.

use super::{RgbImage, SIZE};
use crate::protocols::link::lock;
use image::{ImageFormat, ImageReader, Limits, imageops::FilterType};
use std::{
    collections::BTreeMap,
    fs::{self, File},
    io::{self, Cursor, Read, Write},
    path::{Path, PathBuf},
    sync::{Arc, LazyLock, Mutex},
};

const MAX_FILE: u64 = 16 * 1024 * 1024;
const PIXELS: usize = (SIZE * SIZE * 3) as usize;

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
#[repr(u8)]
pub(crate) enum Content {
    Rgb,
    Clock,
    Photo,
}

#[derive(Clone)]
pub(crate) struct Settings {
    pub content: Content,
    pub brightness: u8,
    pub rotation: u8,
    pub photo: Option<Arc<RgbImage>>,
    pub revision: usize,
}

impl Default for Settings {
    fn default() -> Self {
        Self {
            content: Content::Rgb,
            brightness: 100,
            rotation: 0,
            photo: None,
            revision: 0,
        }
    }
}

static CACHE: LazyLock<Mutex<BTreeMap<String, Settings>>> = LazyLock::new(Mutex::default);

fn path(instance: &str) -> io::Result<PathBuf> {
    if instance.len() != 32 || !instance.bytes().all(|c| c.is_ascii_hexdigit()) {
        return Err(io::ErrorKind::InvalidInput.into());
    }
    Ok(ngine_platform::data_dir()?
        .join("link-lcd")
        .join(format!("{instance}.rgb")))
}

fn load(path: &Path) -> Option<Settings> {
    let mut bytes = Vec::new();
    File::open(path)
        .ok()?
        .take((PIXELS + 9) as u64)
        .read_to_end(&mut bytes)
        .ok()?;
    let [
        b'L',
        b'C',
        b'D',
        1,
        mode,
        brightness @ 1..=100,
        rotation @ 0..=3,
        picture,
        pixels @ ..,
    ] = bytes.as_slice()
    else {
        return None;
    };
    let photo = match (picture, pixels.len()) {
        (0, 0) => None,
        (1, PIXELS) => Some(Arc::new(RgbImage::from_raw(SIZE, SIZE, pixels.to_vec())?)),
        _ => return None,
    };
    let content = match mode {
        0 => Content::Rgb,
        1 => Content::Clock,
        2 if photo.is_some() => Content::Photo,
        _ => return None,
    };
    Some(Settings {
        content,
        brightness: *brightness,
        rotation: *rotation,
        photo,
        revision: 0,
    })
}

impl Settings {
    pub fn get(instance: &str) -> Self {
        let mut settings = lock(&CACHE);
        settings
            .entry(instance.into())
            .or_insert_with(|| {
                path(instance)
                    .ok()
                    .and_then(|path| load(&path))
                    .unwrap_or_default()
            })
            .clone()
    }

    fn store(&self, path: &Path) -> io::Result<()> {
        let folder = path.parent().ok_or(io::ErrorKind::InvalidInput)?;
        fs::create_dir_all(folder)?;
        let mut file = tempfile::NamedTempFile::new_in(folder)?;
        file.write_all(b"LCD\x01")?;
        file.write_all(&[
            self.content as u8,
            self.brightness,
            self.rotation,
            u8::from(self.photo.is_some()),
        ])?;
        if let Some(photo) = &self.photo {
            file.write_all(photo.as_raw())?;
        }
        file.as_file().sync_all()?;
        file.persist(path)?;
        Ok(())
    }

    pub fn save(mut self, instance: &str) -> io::Result<()> {
        self.store(&path(instance)?)?;
        self.revision = self.revision.wrapping_add(1);
        lock(&CACHE).insert(instance.to_owned(), self);
        ngine_core::lights::watch::changed();
        Ok(())
    }

    pub fn import(path: &Path) -> Option<Arc<RgbImage>> {
        let mut bytes = Vec::new();
        let file = File::open(path).ok()?;
        if !file.metadata().ok()?.is_file() {
            return None;
        }
        file.take(MAX_FILE + 1).read_to_end(&mut bytes).ok()?;
        if bytes.len() as u64 > MAX_FILE {
            return None;
        }
        let mut reader = ImageReader::new(Cursor::new(bytes))
            .with_guessed_format()
            .ok()?;
        if !matches!(
            reader.format(),
            Some(ImageFormat::Jpeg | ImageFormat::Png | ImageFormat::Bmp | ImageFormat::Gif)
        ) {
            return None;
        }
        let mut limits = Limits::default();
        limits.max_image_width = Some(4096);
        limits.max_image_height = Some(4096);
        limits.max_alloc = Some(128 * 1024 * 1024);
        reader.limits(limits);
        let source = reader.decode().ok()?;
        // Najpierw kadrowanie. Skalowanie całej bardzo cienkiej panoramy
        // do wysokości ekranu mogłoby wymagać kilku gigabajtów.
        let side = source.width().min(source.height());
        if side == 0 {
            return None;
        }
        let square = source.crop_imm(
            (source.width() - side) / 2,
            (source.height() - side) / 2,
            side,
            side,
        );
        Some(Arc::new(
            square
                .resize_exact(SIZE, SIZE, FilterType::Triangle)
                .into_rgb8(),
        ))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn image_is_local_bounded_and_can_be_removed() {
        let dir = tempfile::tempdir().unwrap();
        let photo = dir.path().join("photo.png");
        let output = dir.path().join("display.rgb");
        let image = RgbImage::from_fn(160, 80, |x, y| image::Rgb([x as u8, y as u8, 39]));
        image.save(&photo).unwrap();
        let settings = Settings {
            content: Content::Photo,
            photo: Some(Settings::import(&photo).unwrap()),
            brightness: 50,
            rotation: 3,
            revision: 9,
        };
        settings.store(&output).unwrap();
        let loaded = load(&output).unwrap();
        assert_eq!(loaded.content, Content::Photo);
        assert_eq!((loaded.rotation, loaded.brightness), (3, 50));
        assert_eq!(loaded.photo, settings.photo);
        let cropped = loaded.photo.unwrap();
        assert_eq!(cropped.dimensions(), (480, 480));
        assert_eq!(cropped.get_pixel(0, 0).0, [40, 0, 39]);
        Settings::default().store(&output).unwrap();
        assert!(load(&output).unwrap().photo.is_none());
        assert_eq!(output.metadata().unwrap().len(), 8);
        fs::write(&output, b"LCD\x01\x02\x64\x01\x01").unwrap();
        assert!(load(&output).is_none());
        assert!(Settings::import(&output).is_none());
        assert!(path("../another").is_err());
        RgbImage::new(1, 4097).save(&photo).unwrap();
        assert!(Settings::import(&photo).is_none());
    }
}
