//! Decode the LGS LED SDK stream into a keyboard bitmap and device zones.
//! Each connection owns a decoder. The transport consumes the inclusive
//! length and command words before calling `packet`. No game actions are inferred.
//!
//! Protocol references: Logitech Gaming LED SDK (bitmap and KeyName values),
//! Aurora-RGB/Aurora, Modules/Logitech/Enums/LogitechPipeCommand.cs (wire IDs).
use super::{Frame, ZONE_COUNTS, Zones, identity::sdk_title};
use crate::config::Rgb;
use anyhow::{Context, Result, ensure};
use std::time::Instant;

mod effects;
use effects::Effects;

const WIDTH: usize = 21;
const HEIGHT: usize = 6;
const CELLS: usize = WIDTH * HEIGHT;
const MONO: u32 = 1;
const RGB: u32 = 2;
const PER_KEY: u32 = 4;
const ALL: u32 = MONO | RGB | PER_KEY;

pub(super) const INIT: u32 = 0x801;
const FILL: u32 = 0x802;
const TARGET: u32 = 0x803;
const SAVE: u32 = 0x804;
const RESTORE: u32 = 0x805;
const SCAN: u32 = 0x806;
const HID: u32 = 0x807;
const QUARTZ: u32 = 0x808;
const NAME: u32 = 0x809;
const BITMAP: u32 = 0x810;
const SAVE_KEY: u32 = 0x811;
const RESTORE_KEY: u32 = 0x812;
const EXCLUDE: u32 = 0x813;
const ZONE: u32 = 0x820;

// Each pair gives a KeyName and a USB keyboard usage at a bitmap position.
// The bitmap has physical gaps. It is not a packed list of keys.
#[rustfmt::skip]
const KEYS: [[(u16, u8); WIDTH]; HEIGHT] = [
    // Esc, F1–F12, Print Screen, Scroll Lock, Pause.
    [(1,41), (59,58), (60,59), (61,60), (62,61), (63,62), (64,63),
     (65,64), (66,65), (67,66), (68,67), (87,68), (88,69), (311,70),
     (70,71), (325,72), (0,0), (0,0), (0,0), (0,0), (0,0)],
    [(41,53), (2,30), (3,31), (4,32), (5,33), (6,34), (7,35),
     (8,36), (9,37), (10,38), (11,39), (12,45), (13,46), (14,42),
     (338,73), (327,74), (329,75), (69,83), (309,84), (55,85), (74,86)],
    [(15,43), (16,20), (17,26), (18,8), (19,21), (20,23), (21,28),
     (22,24), (23,12), (24,18), (25,19), (26,47), (27,48), (43,49),
     (339,76), (335,77), (337,78), (71,95), (72,96), (73,97), (78,87)],
    [(58,57), (30,4), (31,22), (32,7), (33,9), (34,10), (35,11),
     (36,13), (37,14), (38,15), (39,51), (40,52), (0,50), (28,40),
     (0,0), (0,0), (0,0), (75,92), (76,93), (77,94), (0,0)],
    [(42,225), (86,100), (44,29), (45,27), (46,6), (47,25), (48,5),
     (49,17), (50,16), (51,54), (52,55), (53,56), (0,0), (54,229),
     (0,0), (328,82), (0,0), (79,89), (80,90), (81,91), (284,88)],
    [(29,224), (347,227), (56,226), (0,0), (0,0), (57,44), (0,0),
     (0,0), (0,0), (0,0), (0,0), (312,230), (348,231), (349,101),
     (285,228), (331,80), (336,81), (333,79), (82,98), (83,99), (0,0)],
];

// Quartz virtual keys (HIToolbox Events.h) indexed by the same bitmap.
// The A key is zero, unlike the reserved zero in the other code spaces.
#[rustfmt::skip]
const QUARTZ_KEYS: [[u8; WIDTH]; HEIGHT] = [
    [53,122,120,99,118,96,97,98,100,101,109,103,111,105,107,113,255,255,255,255,255],
    [50,18,19,20,21,23,22,26,28,25,29,27,24,51,114,115,116,71,75,67,78],
    [48,12,13,14,15,17,16,32,34,31,35,33,30,42,117,119,121,89,91,92,69],
    [57,0,1,2,3,5,4,38,40,37,41,39,255,36,255,255,255,86,87,88,255],
    [56,10,6,7,8,9,11,45,46,43,47,44,255,60,255,126,255,83,84,85,76],
    [59,55,58,255,255,49,255,255,255,255,255,61,54,255,62,123,125,124,82,65,255],
];

// Also used by the renderer once per physical key per frame.
const HID_CELLS: [u8; 256] = {
    let mut lookup = [u8::MAX; 256];
    let mut i = 0;
    while i < CELLS {
        let hid = KEYS[i / WIDTH][i % WIDTH].1;
        if hid != 0 {
            lookup[hid as usize] = i as u8;
        }
        i += 1;
    }
    lookup
};

pub(crate) fn hid_position(hid: u8) -> Option<(usize, usize)> {
    let i = cell(HID, hid.into())?;
    Some((i % WIDTH, i / WIDTH))
}

fn cell(kind: u32, code: u32) -> Option<usize> {
    if kind == HID {
        let i = *HID_CELLS.get(code as usize)?;
        return (i != u8::MAX).then_some(i as usize);
    }
    if kind == QUARTZ {
        return QUARTZ_KEYS
            .as_flattened()
            .iter()
            .position(|&v| v != 255 && u32::from(v) == code);
    }
    let code = match (kind, code) {
        (_, 0) => return None,
        // DirectInput marks extended keys with bit 7, KeyName with bit 8.
        (SCAN, 0x80..=0xff) => (code & 0x7f) | 0x100,
        (SCAN, 0xe000..=0xe07f) => (code & 0x7f) | 0x100,
        _ => code,
    };
    KEYS.as_flattened()
        .iter()
        .position(|&(name, _)| u32::from(name) == code)
}

fn words<const N: usize>(body: &[u8]) -> Result<[u32; N]> {
    let (chunks, tail) = body.as_chunks::<4>();
    ensure!(
        tail.is_empty() && chunks.len() == N,
        "invalid LED packet size"
    );
    Ok(std::array::from_fn(|i| u32::from_le_bytes(chunks[i])))
}

fn color(r: u32, g: u32, b: u32) -> Result<Rgb> {
    ensure!(r.max(g).max(b) <= 100, "invalid LED percentage");
    let scale = |p: u32| ((p * 255 + 50) / 100) as u8;
    Ok(Rgb(scale(r), scale(g), scale(b)))
}

fn application(body: &[u8]) -> Result<Option<String>> {
    // The UTF-16 string may be followed by padding. Discard directory names.
    // The transport can identify the client even if no title was supplied.
    if body.is_empty() || body.starts_with(&[0, 0]) {
        return Ok(None);
    }
    let (units, _) = body.as_chunks::<2>();
    let end = units
        .iter()
        .position(|&w| w == [0, 0])
        .context("missing LED title terminator")?;
    let path = char::decode_utf16(units[..end].iter().copied().map(u16::from_le_bytes))
        .collect::<Result<String, _>>()?;
    let name = path.rsplit(['/', '\\']).next().unwrap_or_default();
    Ok(Some(sdk_title(name, 128).context("invalid LED title")?))
}

#[derive(Clone, Copy, Default)]
struct Scene {
    keys: Option<[Rgb; CELLS]>,
    key_base: Option<Rgb>,
    rgb: Option<Rgb>,
    mono: Option<Rgb>,
    zones: Zones,
}

impl Scene {
    fn frame(&self) -> Result<Frame> {
        // A per-key keyboard and a zonal keyboard share one logical output.
        // Keep all other surfaces, including RGB fills under key updates.
        let mut zones = self.zones.map(|z| z.or_else(|| self.rgb.map(|c| [c; 5])));
        let frame = if let Some(keys) = &self.keys {
            zones[0] = None;
            Frame::new(WIDTH, HEIGHT, keys.to_vec())?
        } else if let Some(keys) = self.key_base.filter(|_| self.zones[0].is_none()) {
            zones[0] = None;
            Frame::new(WIDTH, HEIGHT, vec![keys; CELLS])?
        } else if let Some((i, strip)) = self
            .zones
            .iter()
            .enumerate()
            .find_map(|(i, z)| z.as_ref().map(|colors| (i, colors)))
        {
            let count = ZONE_COUNTS[i];
            Frame::new(count, 1, strip[..count].to_vec())?
        } else {
            Frame::new(
                WIDTH,
                HEIGHT,
                vec![self.rgb.or(self.mono).unwrap_or_default(); CELLS],
            )?
        };
        Ok(frame.with_zones(zones))
    }

    fn keys(&mut self) -> &mut [Rgb; CELLS] {
        self.keys
            .get_or_insert_with(|| [self.key_base.unwrap_or_default(); CELLS])
    }

    fn key(&self, index: usize) -> Rgb {
        self.keys
            .as_ref()
            .map(|keys| keys[index])
            .or(self.key_base)
            .unwrap_or_default()
    }

    fn copy_from(&mut self, scene: &Self, target: u32) {
        if target & PER_KEY != 0 {
            self.keys = scene.keys;
            self.key_base = scene.key_base;
        }
        if target & RGB != 0 {
            self.zones = scene.zones;
            self.rgb = scene.rgb;
        }
        if target & MONO != 0 {
            self.mono = scene.mono;
        }
    }

    fn fill(&mut self, target: u32, color: Rgb) {
        if target & PER_KEY != 0 {
            self.keys = (target & RGB == 0).then_some([color; CELLS]);
            self.key_base = Some(color);
        }
        if target & RGB != 0 {
            self.rgb = Some(color);
            self.zones.fill(None);
        }
        if target & MONO != 0 {
            self.mono = Some(color);
        }
    }

    fn zone(&mut self, device: u32, index: u32, rgb: Rgb) -> bool {
        let slot = match device {
            0 => 0,  // keyboard
            3 => 1,  // mouse
            4 => 2,  // mouse mat
            8 => 3,  // headset
            14 => 4, // speaker
            _ => return false,
        };
        if index as usize >= ZONE_COUNTS[slot] {
            return false;
        }
        let colors = self.zones[slot].get_or_insert([self.rgb.unwrap_or_default(); 5]);
        colors[index as usize] = rgb;
        slot != 0 || self.keys.is_none()
    }
}

pub struct Decoder {
    title: Option<String>,
    target: u32,
    scene: Scene,
    saved: Scene,
    saved_targets: u32,
    saved_keys: [Option<Rgb>; CELLS],
    excluded: [bool; CELLS],
    effects: Effects,
}

impl Default for Decoder {
    fn default() -> Self {
        Self {
            title: None,
            target: ALL,
            scene: Scene::default(),
            saved: Scene::default(),
            saved_targets: 0,
            saved_keys: [None; CELLS],
            excluded: [false; CELLS],
            effects: Effects::default(),
        }
    }
}

impl Decoder {
    pub fn title(&self) -> Option<&str> {
        self.title.as_deref()
    }

    /// Returns a frame only for visible updates. Unsupported SDK operations
    /// and keys outside the standard keyboard do not interrupt the stream.
    pub fn packet(&mut self, command: u32, body: &[u8]) -> Result<Option<Frame>> {
        self.apply(command, body)?.then(|| self.frame()).transpose()
    }

    pub fn animating(&self) -> bool {
        self.effects.active()
    }

    /// The listener schedules this only while effects are active. Expiration
    /// publishes the underlying scene once before returning to idle.
    pub fn animate(&mut self, now: Instant) -> Option<Frame> {
        if !self.animating() {
            return None;
        }
        self.render(now).frame().ok()
    }

    fn render(&mut self, now: Instant) -> Scene {
        let mut scene = self.scene;
        self.effects.draw(&mut scene, now);
        scene
    }

    pub(super) fn frame(&mut self) -> Result<Frame> {
        if self.animating() {
            self.render(Instant::now()).frame()
        } else {
            self.scene.frame()
        }
    }

    /// Apply every packet, but let the pipe allocate one frame per burst.
    pub(super) fn apply(&mut self, command: u32, body: &[u8]) -> Result<bool> {
        ensure!(body.len() <= 5120, "oversized LED packet");
        if command == INIT {
            *self = Self {
                title: application(body)?,
                ..Self::default()
            };
            return Ok(false);
        }
        let per_key = self.target & PER_KEY != 0;
        match command {
            TARGET => {
                let [target] = words(body)?;
                ensure!(target & !ALL == 0, "invalid LED target");
                self.target = target;
                return Ok(false);
            }
            FILL => {
                let [r, g, b] = words(body)?;
                let rgb = color(r, g, b)?;
                if self.target == 0 {
                    return Ok(false);
                }
                self.scene.fill(self.target, rgb);
            }
            HID | SCAN | QUARTZ | NAME => {
                let [code, r, g, b] = words(body)?;
                let rgb = color(r, g, b)?;
                let Some(i) = cell(command, code).filter(|_| per_key) else {
                    return Ok(false);
                };
                self.scene.keys()[i] = rgb;
            }
            BITMAP => {
                ensure!(body.len() == CELLS * 4, "expected 504 BGRA bytes");
                if !per_key {
                    return Ok(false);
                }
                let mut visible = false;
                for (i, &[b, g, r, a]) in body.as_chunks::<4>().0.iter().enumerate() {
                    if a != 0 && !self.excluded[i] {
                        self.scene.keys()[i] = Rgb(r, g, b);
                        visible = true;
                    }
                }
                return Ok(visible);
            }
            EXCLUDE => {
                let (ids, tail) = body.as_chunks::<4>();
                ensure!(tail.is_empty(), "invalid LED exclusion list");
                for &id in ids {
                    if let Some(i) = cell(NAME, u32::from_le_bytes(id)) {
                        self.excluded[i] = true;
                    }
                }
                return Ok(false);
            }
            SAVE | RESTORE => {
                ensure!(body.is_empty(), "unexpected LED data");
                if command == SAVE {
                    let active = self.animating();
                    let current = self.render(Instant::now());
                    self.saved.copy_from(&current, self.target);
                    self.saved_targets |= self.target;
                    if per_key {
                        self.saved_keys.fill(None);
                    }
                    return Ok(active && !self.animating());
                }
                let restoring = self.saved_targets & self.target;
                self.scene.copy_from(&self.saved, restoring);
                return Ok(restoring != 0);
            }
            SAVE_KEY | RESTORE_KEY => {
                let [id] = words(body)?;
                let Some(i) = cell(NAME, id).filter(|_| per_key) else {
                    return Ok(false);
                };
                if command == SAVE_KEY {
                    let active = self.animating();
                    self.saved_keys[i] = Some(self.render(Instant::now()).key(i));
                    return Ok(active && !self.animating());
                }
                let Some(rgb) = self.saved_keys[i]
                    .or_else(|| (self.saved_targets & PER_KEY != 0).then(|| self.saved.key(i)))
                else {
                    return Ok(false);
                };
                self.scene.keys()[i] = rgb;
            }
            ZONE => {
                let [device, index, r, g, b] = words(body)?;
                let rgb = color(r, g, b)?;
                if self.target & RGB == 0 || !self.scene.zone(device, index, rgb) {
                    return Ok(false);
                }
            }
            _ => {
                return self
                    .effects
                    .apply(command, body, self.target, Instant::now());
            }
        }
        Ok(true)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn title(s: &str) -> Vec<u8> {
        s.encode_utf16()
            .chain([0])
            .flat_map(u16::to_le_bytes)
            .collect()
    }

    fn bytes(data: &[u32]) -> Vec<u8> {
        data.iter().copied().flat_map(u32::to_le_bytes).collect()
    }

    fn game() -> Decoder {
        let mut game = Decoder::default();
        let name = title(r"C:\Games\Wyścig.exe");
        assert!(game.packet(2049, &name).unwrap().is_none());
        assert_eq!(game.title(), Some("Wyścig.exe"));
        game
    }

    fn paint(d: &mut Decoder, op: u32, values: &[u32]) -> Frame {
        d.packet(op, &bytes(values)).unwrap().unwrap()
    }

    #[test]
    fn initialization_is_scoped_to_one_application() {
        let mut d = Decoder::default();
        assert_eq!(paint(&mut d, 2050, &[50, 0, 0]).pixel(0, 0), Rgb(128, 0, 0));
        for data in [vec![], title("")] {
            assert!(d.packet(2049, &data).unwrap().is_none());
            assert_eq!(d.title(), None);
        }
        for data in [
            vec![65, 0, 0],
            vec![0, 216, 0, 0],
            title("a\rb"),
            title(&"x".repeat(129)),
        ] {
            assert!(d.packet(2049, &data).is_err());
            assert_eq!(d.title(), None);
        }
        let mut d = game();
        paint(&mut d, 2050, &[100, 50, 0]);
        d.packet(2052, &[]).unwrap();
        d.packet(2051, &bytes(&[0])).unwrap();
        d.packet(2049, &title("other/賽車.exe")).unwrap();
        assert_eq!(d.title(), Some("賽車.exe"));
        assert!(d.packet(2053, &[]).unwrap().is_none());
        let frame = paint(&mut d, 2057, &[1, 0, 100, 0]);
        assert_eq!(frame.pixel(0, 0), Rgb(0, 255, 0));
        assert_eq!(frame.pixel(1, 0), Rgb::default());
    }

    #[test]
    fn localized_led_titles_keep_the_filename_and_validate_before_shortening() {
        let mut d = Decoder::default();
        let prefix = "星".repeat(123);
        let init = |suffix: &str| title(&format!("games/{prefix}{suffix}.exe"));
        d.packet(INIT, &init("A")).unwrap();
        let key = d.title().unwrap().to_owned();
        assert!(crate::game::valid_name(&key));
        assert!(!key.contains("games"));
        assert_eq!(
            paint(&mut d, FILL, &[0, 100, 0]).pixel(0, 0),
            Rgb(0, 255, 0)
        );
        d.packet(INIT, &init("B")).unwrap();
        assert_ne!(d.title().unwrap(), key);
        assert!(d.packet(INIT, &init("AB")).is_err());
        assert!(d.packet(INIT, &init("\n")).is_err());
    }

    #[test]
    fn keys_share_a_canvas_across_code_spaces() {
        let mut d = game();
        let frame = paint(&mut d, 2050, &[50, 100, 0]);
        assert_eq!(frame.pixel(20, 5), Rgb(128, 255, 0));
        // W addressed by USB HID, scan code, Quartz and KeyName.
        for (command, code, green) in [
            (2055, 26, 0),
            (2054, 17, 50),
            (2056, 13, 75),
            (2057, 17, 100),
        ] {
            let frame = paint(&mut d, command, &[code, 0, green, 0]);
            assert_eq!(frame.pixel(2, 2), color(0, green, 0).unwrap());
            assert_eq!(frame.led_key(26), Some(frame.pixel(2, 2)));
        }
        let frame = paint(&mut d, 2054, &[0x9d, 0, 0, 100]);
        assert_eq!(frame.pixel(14, 5), Rgb(0, 0, 255));
        assert_eq!(frame.pixel(0, 5), Rgb(128, 255, 0));
        assert!(
            d.packet(2055, &bytes(&[u32::MAX, 1, 2, 3]))
                .unwrap()
                .is_none()
        );
        let frame = paint(&mut d, 2056, &[0, 0, 0, 100]);
        assert_eq!(frame.led_key(4), Some(Rgb(0, 0, 255)));
        assert_eq!(cell(SCAN, 0xe01d), cell(HID, 228));
        assert_eq!(cell(QUARTZ, 0xff), None);
        assert_eq!(cell(NAME, 0), None);
        assert_eq!(cell(HID, 0), None);
        assert_eq!(cell(HID, 50), Some(75));
        for (i, &(_, hid)) in KEYS.as_flattened().iter().enumerate() {
            if hid != 0 {
                assert_eq!(hid_position(hid), Some((i % WIDTH, i / WIDTH)));
            }
        }
    }

    #[test]
    fn bitmap_has_byte_channels_alpha_and_excluded_keys() {
        let mut d = game();
        paint(&mut d, 2050, &[100, 0, 0]);
        d.packet(2067, &bytes(&[1, 17])).unwrap();
        let mut data = [0; 504];
        assert!(d.packet(2064, &data).unwrap().is_none());
        for i in [0, 1, 44, 125] {
            data[i * 4..i * 4 + 4].copy_from_slice(&[42, 205, 18, 255]);
        }
        let frame = d.packet(2064, &data).unwrap().unwrap();
        assert_eq!(frame.pixel(0, 0), Rgb(255, 0, 0));
        assert_eq!(frame.pixel(2, 2), Rgb(255, 0, 0));
        assert_eq!(frame.pixel(2, 0), Rgb(255, 0, 0));
        assert_eq!(frame.pixel(1, 0), Rgb(18, 205, 42));
        assert_eq!(frame.pixel(20, 5), Rgb(18, 205, 42));
    }

    #[test]
    fn global_and_single_key_snapshots() {
        let mut d = game();
        let initial = paint(&mut d, 2050, &[0, 0, 100]);
        assert!(d.packet(2052, &[]).unwrap().is_none());
        paint(&mut d, 2057, &[30, 0, 100, 0]);
        d.packet(2065, &bytes(&[30])).unwrap();
        paint(&mut d, 2050, &[100, 0, 0]);
        let frame = paint(&mut d, 2066, &[30]);
        assert_eq!(frame.pixel(1, 3), Rgb(0, 255, 0));
        assert_eq!(frame.pixel(2, 3), Rgb(255, 0, 0));
        assert_eq!(paint(&mut d, 2053, &[]), initial);
    }

    #[test]
    fn zones_and_targets_keep_the_detailed_surface_visible() {
        let mut d = game();
        d.packet(2051, &bytes(&[2])).unwrap();
        assert!(d.packet(2057, &bytes(&[1, 1, 2, 3])).unwrap().is_none());
        let mouse = paint(&mut d, 2080, &[3, 1, 0, 0, 100]);
        assert_eq!(mouse.pixel(1, 0), Rgb(0, 0, 255));
        let keyboard = paint(&mut d, 2080, &[0, 4, 0, 100, 0]);
        assert_eq!(keyboard.pixel(4, 0), Rgb(0, 255, 0));
        let both = paint(&mut d, 2080, &[3, 0, 100, 0, 0]);
        assert_eq!(both.zone_color(1, 0.), Some(Rgb(255, 0, 0)));
        assert_eq!(both.zone_color(1, 1.), Some(Rgb(0, 0, 255)));
        assert_eq!(both.zone_color(0, 1.), Some(Rgb(0, 255, 0)));
        d.packet(2051, &bytes(&[7])).unwrap();
        let keys = paint(&mut d, 2057, &[1, 1, 2, 3]);
        assert_eq!(keys.zone_color(0, 1.), None);
        assert_eq!(keys.zone_color(1, 1.), Some(Rgb(0, 0, 255)));
        assert!(d.packet(2080, &bytes(&[0, 2, 1, 2, 3])).unwrap().is_none());
        for (device, slot, last) in [(3, 1, 1), (4, 2, 0), (8, 3, 1), (14, 4, 3)] {
            let frame = paint(&mut d, ZONE, &[device, last, 0, 100, 0]);
            assert_eq!(frame.zone_color(slot, 1.), Some(Rgb(0, 255, 0)));
            assert_eq!(frame.pixel(0, 0), color(1, 2, 3).unwrap());
            assert!(
                !d.apply(ZONE, &bytes(&[device, last + 1, 100, 0, 0]))
                    .unwrap()
            );
        }
        let saved = d.frame().unwrap();
        d.packet(SAVE, &[]).unwrap();
        paint(&mut d, FILL, &[0, 0, 0]);
        assert_eq!(paint(&mut d, RESTORE, &[]), saved);
    }

    #[test]
    fn save_restore_and_fill_respect_independent_target_masks() {
        let mut d = game();
        paint(&mut d, FILL, &[100, 0, 0]);
        paint(&mut d, NAME, &[17, 0, 100, 0]);
        d.apply(TARGET, &bytes(&[RGB])).unwrap();
        d.apply(SAVE, &[]).unwrap();
        let combined = paint(&mut d, FILL, &[0, 0, 100]);
        assert_eq!(combined.zone_color(1, 0.), Some(Rgb(0, 0, 255)));
        assert_eq!(combined.led_key(26), Some(Rgb(0, 255, 0)));
        d.apply(TARGET, &bytes(&[PER_KEY])).unwrap();
        assert!(!d.apply(RESTORE, &[]).unwrap());
        d.apply(SAVE, &[]).unwrap();
        let keys = paint(&mut d, FILL, &[100, 100, 100]);
        assert_eq!(keys.zone_color(1, 0.), Some(Rgb(0, 0, 255)));
        let restored = paint(&mut d, RESTORE, &[]);
        assert_eq!(restored, combined);
        d.apply(TARGET, &bytes(&[RGB])).unwrap();
        let red = paint(&mut d, RESTORE, &[]);
        assert_eq!(red.zone_color(1, 0.), Some(Rgb(255, 0, 0)));
        assert_eq!(red.led_key(26), Some(Rgb(0, 255, 0)));
        d.apply(TARGET, &bytes(&[MONO])).unwrap();
        assert_eq!(paint(&mut d, FILL, &[0, 0, 0]), red);
        d.apply(TARGET, &bytes(&[0])).unwrap();
        assert!(!d.apply(FILL, &bytes(&[0, 0, 0])).unwrap());
        assert!(!d.apply(RESTORE, &[]).unwrap());
        assert_eq!(d.frame().unwrap(), red);
    }

    #[test]
    fn invalid_packets_do_not_damage_state() {
        let mut d = game();
        paint(&mut d, 2050, &[100, 0, 0]);
        for (cmd, body) in [
            (INIT, vec![0; 5121]),
            (FILL, bytes(&[0, 101, 0])),
            (HID, bytes(&[4, 0, 0, u32::MAX])),
            (SCAN, vec![0; 15]),
            (QUARTZ, vec![]),
            (TARGET, bytes(&[8])),
            (BITMAP, vec![0; 503]),
            (BITMAP, vec![0; 505]),
            (SAVE, vec![0]),
            (RESTORE_KEY, vec![]),
            (EXCLUDE, vec![1, 0, 0, 0, 2]),
        ] {
            assert!(d.packet(cmd, &body).is_err());
        }
        assert_eq!(d.title(), Some("Wyścig.exe"));
        let frame = paint(&mut d, 2057, &[17, 100, 100, 0]);
        assert_eq!(frame.pixel(0, 0), Rgb(255, 0, 0));
        let frame = d.packet(2064, &[255; 504]).unwrap().unwrap();
        assert_eq!(frame.pixel(0, 0), Rgb(255, 255, 255));
    }
}
