//! CJK fonts can contain more than sixty thousand glyphs. Keep just the
//! original file in memory and extract outlines only for visible characters.
use super::Bitmap;
use resvg::tiny_skia::{FillRule, Paint, PathBuilder, Pixmap, Transform};
use std::sync::OnceLock;
use ttf_parser::{Face, OutlineBuilder};

pub(super) fn contains(c: char) -> bool {
    matches!(c as u32, 0x1100..=0x11ff | 0x2e80..=0x9fff | 0xac00..=0xd7af | 0xf900..=0xfaff | 0xff01..=0xffef | 0x20000..=0x323af)
}

#[cfg(windows)]
fn read(korean: bool) -> Option<Vec<u8>> {
    let dir = std::path::PathBuf::from(std::env::var_os("WINDIR")?).join("Fonts");
    let names = if korean {
        ["malgun.ttf", "gulim.ttc", "batang.ttc"]
    } else {
        ["YuGothM.ttc", "msyh.ttc", "msjh.ttc"]
    };
    names
        .into_iter()
        .find_map(|file| std::fs::read(dir.join(file)).ok())
}

#[cfg(not(windows))]
fn read(_: bool) -> Option<Vec<u8>> {
    [
        "/usr/share/fonts/opentype/noto/NotoSansCJK-Regular.ttc",
        "/usr/share/fonts/noto-cjk/NotoSansCJK-Regular.ttc",
        "/usr/share/fonts/google-noto-sans-cjk-fonts/NotoSansCJK-Regular.ttc",
        "/usr/share/fonts/truetype/wqy/wqy-zenhei.ttc",
        "/usr/share/fonts/truetype/droid/DroidSansFallbackFull.ttf",
    ]
    .into_iter()
    .find_map(|file| std::fs::read(file).ok())
}

pub(super) fn face(c: char) -> Option<&'static Face<'static>> {
    static CJK: OnceLock<Option<Face<'static>>> = OnceLock::new();
    static KOREAN: OnceLock<Option<Face<'static>>> = OnceLock::new();
    static CJK_FILE: OnceLock<Option<Vec<u8>>> = OnceLock::new();
    static KOREAN_FILE: OnceLock<Option<Vec<u8>>> = OnceLock::new();
    let korean = cfg!(windows) && matches!(c as u32, 0x1100..=0x11ff | 0xac00..=0xd7af);
    let (face, bytes) = if korean {
        (&KOREAN, &KOREAN_FILE)
    } else {
        (&CJK, &CJK_FILE)
    };
    face.get_or_init(|| Face::parse(bytes.get_or_init(|| read(korean)).as_deref()?, 0).ok())
        .as_ref()
}

#[derive(Default)]
struct Outline(PathBuilder);

impl OutlineBuilder for Outline {
    fn move_to(&mut self, x: f32, y: f32) {
        self.0.move_to(x, y);
    }
    fn line_to(&mut self, x: f32, y: f32) {
        self.0.line_to(x, y);
    }
    fn quad_to(&mut self, x1: f32, y1: f32, x: f32, y: f32) {
        self.0.quad_to(x1, y1, x, y);
    }
    fn curve_to(&mut self, x1: f32, y1: f32, x2: f32, y2: f32, x: f32, y: f32) {
        self.0.cubic_to(x1, y1, x2, y2, x, y);
    }
    fn close(&mut self) {
        self.0.close();
    }
}

pub(super) fn glyph(face: &Face<'_>, c: char, side: u32) -> Option<Bitmap> {
    let mut outline = Outline::default();
    let bounds = face.outline_glyph(face.glyph_index(c)?, &mut outline)?;
    let path = outline.0.finish()?;
    let scale = (side as f32 - 1.) / f32::from(face.units_per_em());
    let center = |a: i16, b: i16| (f32::from(a) + f32::from(b)) * scale * 0.5;
    let x = side as f32 * 0.5 - center(bounds.x_min, bounds.x_max);
    let y = side as f32 * 0.5 + center(bounds.y_min, bounds.y_max);
    let mut pixels = Pixmap::new(side, side)?;
    pixels.fill_path(
        &path,
        &Paint::default(),
        FillRule::Winding,
        Transform::from_row(scale, 0., 0., -scale, x, y),
        None,
    );
    let mut out = Bitmap::new(side as usize, side as usize);
    for (n, pixel) in pixels.pixels().iter().enumerate() {
        if pixel.alpha() >= 95 {
            out.set(n % side as usize, n / side as usize, true);
        }
    }
    (out.lit() != 0).then_some(out)
}
