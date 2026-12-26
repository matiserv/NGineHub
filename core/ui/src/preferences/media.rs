//! Wczytujemy zawartość tylko po wyborze pliku. Z profilu odtwarzamy małą
//! kopię, nigdy zewnętrzną ścieżkę ani adres sieciowy.
use super::*;
use gpui::PathPromptOptions;
use image::{AnimationDecoder, ImageDecoder, ImageFormat, ImageReader, codecs::gif::GifDecoder};
use ngine_core::desk::media::{self as source, Clip, ImageFrame};
use std::io::{BufReader, Seek};
use std::path::Path;

fn resize(image: &image::RgbaImage) -> anyhow::Result<ImageFrame> {
    let output = image::imageops::resize(
        image,
        source::WIDTH as u32,
        source::HEIGHT as u32,
        image::imageops::FilterType::Triangle,
    );
    Ok(ImageFrame::from_rgba(output.into_raw())?)
}

fn decode(path: &Path) -> anyhow::Result<Clip> {
    let file = std::fs::File::open(path)?;
    let info = file.metadata()?;
    anyhow::ensure!(info.is_file() && info.len() <= 32 * 1024 * 1024);
    let mut buffer = BufReader::new(file);
    let reader = ImageReader::new(&mut buffer).with_guessed_format()?;
    let format = reader.format();
    let (width, height) = reader.into_dimensions()?;
    let pixels = u64::from(width) * u64::from(height);
    anyhow::ensure!((1..=16_777_216).contains(&pixels));
    let mut limits = image::Limits::default();
    limits.max_image_width = Some(8192);
    limits.max_image_height = Some(8192);
    limits.max_alloc = Some(128 * 1024 * 1024);
    buffer.rewind()?;
    let mut clip = Clip::default();
    match format {
        Some(ImageFormat::Gif) => {
            let mut gif = GifDecoder::new(buffer)?;
            gif.set_limits(limits)?;
            for frame in gif.into_frames() {
                anyhow::ensure!(clip.len() < source::MAX_FRAMES);
                anyhow::ensure!(pixels * (clip.len() + 1) as u64 <= 160_000_000);
                let frame = frame?;
                let delay = Duration::from(frame.delay()).as_millis().clamp(20, 600_000);
                clip.push(delay as u32, resize(frame.buffer())?)?;
            }
        }
        Some(format @ (ImageFormat::Png | ImageFormat::Jpeg | ImageFormat::Bmp)) => {
            let mut reader = ImageReader::with_format(buffer, format);
            reader.limits(limits);
            clip.push(1000, resize(&reader.decode()?.into_rgba8())?)?;
        }
        _ => anyhow::bail!("image format"),
    }
    anyhow::ensure!(!clip.is_empty());
    Ok(clip)
}

#[derive(Default)]
pub(super) struct Media {
    id: u64,
    clip: Clip,
    loading: bool,
    failed: bool,
}

impl Media {
    pub fn animated(&self) -> bool {
        self.clip.len() > 1
    }

    pub fn frame(&self, seconds: f32, profile: SyncProfile) -> Option<ImageFrame> {
        (profile.image_id == self.id && !profile.screen)
            .then(|| self.clip.frame((seconds * 1000.) as u64, profile.speed))
            .flatten()
    }

    pub fn source_clip(
        &self,
        next: &SyncProfile,
        script: Option<&str>,
    ) -> Result<Option<&Clip>, &'static str> {
        if next.enabled && matches!(next.mode, SyncMode::Script(_)) && script.is_none() {
            return Err(t!("scripts.missing"));
        }
        let clip = if next.enabled && next.mode == SyncMode::Image && !next.screen {
            if self.loading || self.failed || self.clip.is_empty() || self.id != next.image_id {
                return Err(t!("hub.image.choose"));
            }
            Some(&self.clip)
        } else {
            None
        };
        Ok(clip)
    }

    pub(super) fn ready_clip(&self, next: &SyncProfile) -> Option<&Clip> {
        (next.mode == SyncMode::Image
            && !next.screen
            && next.image_id == self.id
            && !self.clip.is_empty())
        .then_some(&self.clip)
    }
}

impl Settings {
    pub(super) fn restore_image(&mut self, cx: &mut Context<Self>) {
        let master = self.master();
        let id = master.image_id;
        if id == self.media.id
            || self.media.loading
            || master.screen
            || master.mode != SyncMode::Image
        {
            return;
        }
        self.media = Media {
            id,
            ..Default::default()
        };
        if id == 0 {
            return;
        }
        self.media.loading = true;
        cx.spawn(async move |view, cx| {
            let loaded = cx.background_spawn(async move { Clip::load(id) }).await;
            let _ = view.update(cx, |view, cx| {
                if view.media.id != id {
                    return;
                }
                view.media.loading = false;
                view.media.failed = loaded.is_err();
                view.media.clip = loaded.unwrap_or_default();
                cx.notify();
            });
        })
        .detach();
    }

    fn import_image(&mut self, cx: &mut Context<Self>) {
        if self.media.loading {
            return;
        }
        if !ngine_platform::CAPABILITIES.screen_capture {
            self.draft.screen = false;
        }
        self.media.loading = true;
        let answer = cx.prompt_for_paths(PathPromptOptions {
            files: true,
            directories: false,
            multiple: false,
            prompt: None,
        });
        let previous = self.draft.image_id;
        let session = self.library.session;
        cx.spawn(async move |view, cx| {
            let result = if let Ok(Ok(Some(paths))) = answer.await
                && let Some(path) = paths.into_iter().next()
            {
                Some(cx.background_spawn(async move { decode(&path) }).await)
            } else {
                None
            };
            let _ = view.update(cx, |view, cx| {
                if session != view.library.session {
                    return;
                }
                view.media.loading = false;
                if view.draft.mode == SyncMode::Image
                    && !view.draft.screen
                    && previous == view.draft.image_id
                    && let Some(result) = result
                {
                    if let Ok(clip) = result {
                        let id = std::time::SystemTime::now()
                            .duration_since(std::time::UNIX_EPOCH)
                            .unwrap_or_default()
                            .as_nanos() as u64;
                        view.media = Media {
                            clip,
                            id,
                            ..Default::default()
                        };
                        view.draft.image_id = id;
                        view.started = Instant::now();
                        view.notice = None;
                    } else {
                        view.media = Media {
                            failed: true,
                            ..Default::default()
                        };
                        view.draft.image_id = 0;
                    }
                }
                cx.notify();
            });
        })
        .detach();
    }

    pub(super) fn image_controls(&self, cx: &mut Context<Self>) -> gpui::Div {
        let mut view = column()
            .gap_2()
            .when(ngine_platform::CAPABILITIES.screen_capture, |v| {
                v.child(labeled(
                    t!("hub.image.source"),
                    tiles(
                        "image-source",
                        self.draft.screen,
                        &[
                            (false, t!("hub.image.file")),
                            (true, t!("hub.image.screen")),
                        ],
                        cx,
                        |view, screen, _| {
                            view.draft.screen = screen;
                            view.notice = None;
                        },
                    ),
                ))
            });
        if self.draft.screen && ngine_platform::CAPABILITIES.screen_capture {
            return view.child(hint(t!("hub.image.privacy")));
        }
        view = view.child(
            row()
                .gap_3()
                .child(button_with(
                    "image-pick",
                    Icon::Folder,
                    t!("hub.image.choose"),
                    !self.media.loading,
                    cx,
                    Self::import_image,
                ))
                .child(hint(if self.media.loading {
                    "…".into()
                } else if self.media.clip.is_empty() {
                    "PNG · JPG · BMP · GIF".to_owned()
                } else {
                    t!("hub.image.frames", self.media.clip.len())
                })),
        );
        view.when(self.media.failed, |v| {
            v.child(warning(t!("hub.image.error")))
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use image::{Rgba, RgbaImage};

    #[test]
    fn png_scales_to_the_map_and_preserves_transparency() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("test.png");
        RgbaImage::from_pixel(2, 1, Rgba([22u8, 42, 90, 120]))
            .save(&path)
            .unwrap();
        let clip = decode(&path).unwrap();
        assert_eq!(clip.len(), 1);
        assert_eq!(
            clip.frame(0, 0.4).unwrap().pixel(63, 35),
            (ngine_core::config::Rgb(22, 42, 90), 120)
        );
        std::fs::write(&path, b"bad input").unwrap();
        assert!(decode(&path).is_err());
    }

    #[test]
    fn gif_delays_come_from_the_file_not_the_extension() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("frames.dat");
        let file = std::fs::File::create(&path).unwrap();
        let mut encoder = image::codecs::gif::GifEncoder::new(file);
        for red in [50, 255] {
            let image = RgbaImage::from_pixel(4, 4, Rgba([red, 0, 0, 255]));
            encoder
                .encode_frame(image::Frame::from_parts(
                    image,
                    0,
                    0,
                    image::Delay::from_numer_denom_ms(120, 1),
                ))
                .unwrap();
        }
        drop(encoder);
        let clip = decode(&path).unwrap();
        assert_eq!(clip.len(), 2);
        assert_eq!(clip.frame(119, 0.4).unwrap().pixel(0, 0).0.0, 50);
        assert_eq!(clip.frame(120, 0.4).unwrap().pixel(0, 0).0.0, 255);
    }
}
