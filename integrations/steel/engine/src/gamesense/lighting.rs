//! One GameSense scene for the local SteelSeries output and shared RGB.
//! Handler targets and arrival order determine the scene, without title rules.
use super::*;
use std::collections::{BTreeMap, HashSet};

impl GameSense {
    fn animated_game(&self, now: Instant) -> Option<&str> {
        let name = self.router.selected(now)?;
        let game = self.games.get(name)?;
        (game.animated && game.is_active(now) && self.router.accepts(name, Source::GameSense))
            .then_some(name)
    }

    pub(crate) fn has_animated_lighting(&self, now: Instant) -> bool {
        self.animated_game(now).is_some()
    }

    pub(crate) fn refresh_lighting(&mut self, now: Instant) {
        if let Some(name) = self.animated_game(now).map(str::to_owned)
            && let Some(game) = self.games.get_mut(&name)
        {
            // Refresh an existing stream only. No actions, heartbeats or new leases.
            let _ = game.publish(&mut self.router, &name, now);
        }
    }
}

impl Game {
    pub(super) fn publish(&mut self, router: &mut Router, name: &str, now: Instant) -> Result<()> {
        let Some(seen) = self.seen.filter(|_| self.is_active(now)) else {
            return Ok(());
        };
        let scene = self.scene(now);
        let animated = scene.animated;
        let frame = scene.shared();
        self.animated = animated;
        let input = Input {
            game: name.into(),
            source: Source::GameSense,
            stream: 0,
            payload: Payload::Snapshot {
                level: self.level(),
                frame,
            },
        };
        router.ingest(
            input,
            now,
            self.timeout
                .saturating_sub(now.saturating_duration_since(seen)),
        )
    }

    pub(super) fn scene(&self, now: Instant) -> Scene<'_> {
        let mut scene = Scene::default();
        let mut active: Vec<_> = self
            .events
            .values()
            .filter_map(|event| Some((event, event.since?)))
            .collect();
        active.sort_unstable_by_key(|(event, _)| event.sequence);
        if let Some((event, _)) = active.iter().rfind(|(event, _)| event.picture.is_some()) {
            scene.base = event.picture.as_ref();
            let excluded = event.frame["excluded-events"].as_array().or_else(|| {
                event
                    .handlers
                    .iter()
                    .find(|h| text(h, "mode") == Some("partial-bitmap"))?
                    .get("excluded-events")?
                    .as_array()
            });
            if let Some(excluded) = excluded {
                for name in excluded.iter().filter_map(Value::as_str) {
                    if let Some(event) = self.events.get(name) {
                        scene
                            .skipped
                            .extend(event.handlers.iter().flat_map(keys_of));
                    }
                }
            }
        }
        for (event, since) in active {
            for handler in &event.handlers {
                let mode = text(handler, "mode").unwrap_or("color");
                if matches!(mode, "color" | "count" | "percent" | "context-color") {
                    event.paint(
                        handler,
                        mode,
                        now.saturating_duration_since(since),
                        &mut scene,
                    );
                }
            }
        }
        scene
    }
}

#[derive(Default)]
pub(super) struct Scene<'a> {
    base: Option<&'a Frame>,
    skipped: HashSet<u8>,
    pub(super) lights: GameLights,
    pub(super) animated: bool,
    headset: Option<Rgb>,
    // A handler addresses a device with N zones. Zero is the generic device.
    fixed: BTreeMap<usize, Vec<Option<Rgb>>>,
}

impl Scene<'_> {
    pub(super) fn zone(&mut self, handler: &Value, color: Rgb) {
        let Some(zone) = text(handler, "zone") else {
            return;
        };
        match text(handler, "device-type").unwrap_or_default() {
            "mouse" => {
                let index = match zone {
                    "wheel" => 0,
                    "logo" | "base" => ZONES - 1,
                    _ => match number_of(zone) {
                        Some(n) if n <= ZONES => n - 1,
                        _ => return,
                    },
                };
                self.lights.zones[index] = Some(color);
            }
            "headset" if zone == "earcups" => self.headset = Some(color),
            device => {
                let count = match device {
                    "rgb-zoned-device" => 0,
                    "indicator" => 1,
                    _ => {
                        let Some(n @ 1..=103) = device
                            .strip_prefix("rgb-")
                            .and_then(|s| s.strip_suffix("-zone"))
                            .and_then(|s| s.parse().ok())
                        else {
                            return;
                        };
                        n
                    }
                };
                let Some(n) = number_of(zone).filter(|n| count == 0 || *n <= count) else {
                    return;
                };
                let strip = self.fixed.entry(count).or_default();
                strip.resize(strip.len().max(n).max(count), None);
                strip[n - 1] = Some(color);
            }
        }
    }

    pub(super) fn local(mut self) -> GameLights {
        if let Some(base) = self.base {
            for key in &KEYS {
                if !self.skipped.contains(&key.hid)
                    && let Some((x, y)) = game::gamesense_position(key.hid)
                {
                    self.lights
                        .keys
                        .entry(key.hid)
                        .or_insert_with(|| base.pixel(x, y));
                }
            }
        }
        for count in [ZONES, 0] {
            if let Some(strip) = self.fixed.get(&count) {
                for (zone, color) in self.lights.zones.iter_mut().zip(strip) {
                    *zone = zone.or(*color);
                }
            }
        }
        self.lights
    }

    fn keyboard(&self) -> Option<Frame> {
        if self.lights.keys.is_empty() && self.skipped.is_empty() {
            return self.base.cloned();
        }
        let mut pixels = vec![Rgb::default(); 132];
        if let Some(base) = self.base {
            for (i, dst) in pixels.iter_mut().enumerate() {
                *dst = base.pixel(i % 22, i / 22);
            }
        }
        for hid in &self.skipped {
            if let Some((x, y)) = game::gamesense_position(*hid) {
                pixels[y * 22 + x] = Rgb::default();
            }
        }
        let mut mapped = self.base.is_some();
        for (&hid, &color) in &self.lights.keys {
            if let Some((x, y)) = game::gamesense_position(hid) {
                pixels[y * 22 + x] = color;
                mapped = true;
            }
        }
        if !mapped {
            return None;
        }
        Frame::new(22, 6, pixels).ok()
    }

    /// Dedicated definitions take precedence over a generic rgb-zoned-device
    /// handler for the same zone. Keep the positions of unaddressed LEDs.
    fn strip(&self, count: usize) -> Option<[Rgb; 5]> {
        if self.fixed.is_empty() {
            return None;
        }
        let mut colors = [Rgb::default(); 5];
        let mut any = false;
        for (i, dst) in colors[..count].iter_mut().enumerate() {
            if let Some(color) = [count, 0]
                .into_iter()
                .find_map(|n| *self.fixed.get(&n)?.get(i)?)
            {
                *dst = color;
                any = true;
            }
        }
        any.then_some(colors)
    }

    fn shared(&self) -> Option<Frame> {
        let keyboard = self.keyboard();
        let mut zones = [
            if keyboard.is_none() {
                self.strip(5)
            } else {
                None
            },
            self.strip(2),
            self.strip(1),
            self.strip(2),
            self.strip(4),
        ];
        let mut mouse = self.lights.zones.iter().flatten().copied();
        if let Some(first) = mouse.next() {
            let strip = zones[1].get_or_insert([first; 5]);
            strip[0] = self.lights.zones[0].unwrap_or(strip[0]);
            strip[1] = self.lights.zones[ZONES - 1]
                .or_else(|| mouse.next_back())
                .unwrap_or(strip[1]);
        }
        if let Some(color) = self.headset {
            zones[3] = Some([color; 5]);
        }
        // Keep the full keyboard geometry when available. With only strip
        // handlers, give other device types the most detailed available strip.
        let frame = if let Some(frame) = keyboard {
            frame
        } else {
            let strip = self
                .fixed
                .values()
                .max_by_key(|s| s.len())
                .map(Vec::as_slice)
                .unwrap_or(&self.lights.zones);
            let mut colors: Vec<_> = strip.iter().flatten().copied().collect();
            if colors.is_empty() {
                colors.push(self.headset?);
            }
            // A 103-zone monitor still fits the shared frame budget after
            // sampling. Keep the two endpoints of a long strip.
            if colors.len() > 22 {
                colors = (0..22)
                    .map(|i| colors[i * (colors.len() - 1) / 21])
                    .collect();
            }
            Frame::new(colors.len(), 1, colors).ok()?
        };
        Some(frame.with_zones(zones))
    }
}

/// GameSense uses English words up to "one-hundred-three".
fn number_of(zone: &str) -> Option<usize> {
    const SMALL: [&str; 19] = [
        "one",
        "two",
        "three",
        "four",
        "five",
        "six",
        "seven",
        "eight",
        "nine",
        "ten",
        "eleven",
        "twelve",
        "thirteen",
        "fourteen",
        "fifteen",
        "sixteen",
        "seventeen",
        "eighteen",
        "nineteen",
    ];
    const TENS: [&str; 8] = [
        "twenty", "thirty", "forty", "fifty", "sixty", "seventy", "eighty", "ninety",
    ];
    if let Some(n) = SMALL.iter().position(|&s| s == zone) {
        return Some(n + 1);
    }
    let (base, suffix) = if let Some(s) = zone.strip_prefix("one-hundred") {
        (100, s)
    } else {
        let (i, s) = TENS
            .iter()
            .enumerate()
            .find_map(|(i, n)| Some((i, zone.strip_prefix(n)?)))?;
        ((i + 2) * 10, s)
    };
    if suffix.is_empty() {
        return Some(base);
    }
    let units = suffix.strip_prefix('-')?;
    let n = base + 1 + SMALL[..9].iter().position(|&s| s == units)?;
    (n <= 103).then_some(n)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn generic_and_device_specific_colors_share_a_strip_without_shifting_positions() {
        let mut scene = Scene::default();
        let mut zone =
            |device, name, color| scene.zone(&json!({"device-type": device, "zone":name}), color);
        let red = Rgb(255, 0, 0);
        let green = Rgb(0, 255, 0);
        let blue = Rgb(0, 0, 255);
        zone("rgb-2-zone", "two", green);
        zone("rgb-zoned-device", "one", red);
        zone("rgb-zoned-device", "two", blue);
        zone("rgb-5-zone", "five", green);
        zone("rgb-5-zone", "six", red);
        assert_eq!(&scene.strip(2).unwrap()[..2], &[red, green]);
        assert_eq!(
            scene.strip(5),
            Some([red, blue, Rgb::default(), Rgb::default(), green])
        );
        assert_eq!(number_of("one-hundred-three"), Some(103));
        assert_eq!(number_of("one-hundred-four"), None);
    }
}
