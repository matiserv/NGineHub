// In-memory v3. Only executable stems are shared, never paths, player names or PIDs.
// Readers sample once per render layer. Atomic words avoid tearing when the
// writer replaces a bitmap while another process is reading it.
use super::{
    Diagnostics, Frame, MAX_TITLES, Rgb, Router, Sample, Source, Title, Trigger, View, executable,
};
use std::sync::atomic::Ordering::SeqCst;
use std::time::Instant;

const ORDER: [Source; 4] = [
    Source::Ngine,
    Source::GameSense,
    Source::Chroma,
    Source::Lightsync,
];
const STRIDE: usize = 3 + 24 * 9 / 2;
const EXTRA: usize = 6 + 4 * STRIDE;
const AUTHORITIES: usize = EXTRA + 3 * 3;
const SELECTED: usize = AUTHORITIES + 1;
const NAME_WORDS: usize = 16;
const LIST: usize = SELECTED + NAME_WORDS;
const METERS: usize = LIST + NAME_WORDS * MAX_TITLES;
const WORDS: usize = METERS + 4;

fn signal_slot(trigger: Trigger) -> usize {
    if trigger == Trigger::Any {
        3
    } else {
        EXTRA + (trigger as usize - 1) * 3
    }
}

fn write_name(words: &[AtomicU64], name: &str) {
    let safe = Title::from(name);
    let name = safe.as_str();
    for (i, dst) in words.iter().take(NAME_WORDS).enumerate() {
        let mut bytes = [0; 8];
        if let Some(part) = name.as_bytes().get(i * 8..name.len().min(i * 8 + 8)) {
            bytes[..part.len()].copy_from_slice(part);
        }
        dst.store(u64::from_le_bytes(bytes), SeqCst);
        if (i + 1) * 8 > name.len() {
            break;
        }
    }
}

fn read_name(words: &[AtomicU64]) -> Title {
    let mut bytes = [0u8; 128];
    for (word, dst) in words.iter().zip(bytes.as_chunks_mut::<8>().0) {
        dst.copy_from_slice(&word.load(SeqCst).to_le_bytes());
        if dst.contains(&0) {
            break;
        }
    }
    let n = bytes.iter().position(|&b| b == 0).unwrap_or(bytes.len());
    let name = std::str::from_utf8(&bytes[..n]).unwrap_or_default();
    Title::from(name)
}

fn decode_source(value: u8) -> Source {
    ORDER
        .into_iter()
        .find(|&s| s as u8 == value)
        .unwrap_or(Source::Auto)
}
// GameSense and LGS use at most 132 of 216 pixels. Store five independent strips
// in the unused tail of that lane. Existing v2 readers ignore the spare
// high byte of pixel zero and still see the original primary image.
const ZONE_START: usize = STRIDE - 5 * 3;

fn pack(pair: &[Rgb]) -> u64 {
    let rgb = |p: Rgb| u32::from_le_bytes([p.0, p.1, p.2, 0]) as u64;
    rgb(pair[0]) | (pair.get(1).copied().map_or(0, rgb) << 32)
}

fn unpack(cell: &AtomicU64) -> [Rgb; 2] {
    let b = cell.load(SeqCst).to_le_bytes();
    [Rgb(b[0], b[1], b[2]), Rgb(b[4], b[5], b[6])]
}

mod event_bus {
    include!("live_stats.rs");
}

// Keep the v3 renderer layout intact. The optional diagnostics mapping shares
// the same sequence lock. Older writers zero the flag on their next update.
const HAS_STATS: u64 = 1 << 16;
struct Live(Mapping, Option<event_bus::StatsView>);

impl Live {
    fn open(name: &str) -> Option<Self> {
        let channel = windows::core::HSTRING::from(name);
        let view = Mapping::sized(
            windows::core::PCWSTR(channel.as_ptr()),
            WORDS * size_of::<AtomicU64>(),
        )?;
        Some(Self(view, event_bus::StatsView::open(name)))
    }

    fn cells(&self) -> &[AtomicU64; WORDS] {
        // Live::open always maps WORDS aligned atomic words.
        unsafe { &*self.0.view.Value.cast::<[AtomicU64; WORDS]>() }
    }

    fn update(&self, router: &Router, failures: u8, now: Instant, tick: u64) {
        let w = self.cells();
        let start = w[0].load(SeqCst) | 1;
        w[0].store(start, SeqCst);
        w[1].store(tick + 4000, SeqCst);
        // The low byte stays compatible with existing v2 status readers.
        let primary = router.lighting(now).map_or(0, |(s, _)| s as u64);
        let mut flags = failures as u64 | (primary << 8);
        if let Some(view) = &self.1
            && let Some(stats) = router.event_stats(now)
        {
            view.write(stats, start.wrapping_add(1));
            flags |= HAS_STATS;
        }
        w[2].store(flags, SeqCst);
        let mut owners = 0u64;
        for trigger in Trigger::ALL {
            let at = signal_slot(trigger);
            let (origin, left, event, sources) = router.pulse(trigger, now).unwrap_or_default();
            w[at].store(origin as u64 | (sources as u64) << 8, SeqCst);
            w[at + 1].store(tick + left.as_millis() as u64, SeqCst);
            w[at + 2].store(event, SeqCst);
            owners |= (router.authority(trigger, now) as u64) << (trigger as usize * 8);
        }
        let selected = router.selected(now).map_or("", executable);
        write_name(&w[SELECTED..], selected);
        let mut titles = [""; MAX_TITLES];
        let mut count = 0;
        for title in router.titles(now) {
            if titles[..count].contains(&title) {
                continue;
            }
            titles[count] = title;
            write_name(&w[LIST + count * NAME_WORDS..], title);
            count += 1;
            if count == MAX_TITLES {
                break;
            }
        }
        w[AUTHORITIES].store(owners | ((count as u64) << 32), SeqCst);
        for (i, source) in ORDER.into_iter().enumerate() {
            let at = 6 + i * STRIDE;
            let Some((stream, remaining)) = router.reading(source, now) else {
                w[at].store(0, SeqCst);
                continue;
            };
            w[at].store(tick + remaining.as_millis() as u64, SeqCst);
            let meter = router.meter(source, now);
            w[at + 1].store(meter.map_or(0, |(v, _)| v.to_bits() as u64 + 1), SeqCst);
            w[METERS + i].store(
                meter.map_or(0, |(_, d)| tick + d.as_millis() as u64),
                SeqCst,
            );
            let Some(frame) = &stream.frame else {
                w[at + 2].store(0, SeqCst);
                continue;
            };
            w[at + 2].store((frame.width | frame.height << 8) as u64, SeqCst);
            let mut mask = 0u64;
            if matches!(source, Source::Lightsync | Source::GameSense)
                && frame.pixels.len() <= 132
                && let Some(zones) = &frame.zones
            {
                for (j, zone) in zones.iter().enumerate() {
                    if let Some(colors) = zone {
                        mask |= 1 << j;
                        let start = at + ZONE_START + j * 3;
                        for (dst, pair) in w[start..].iter().zip(colors.chunks(2)) {
                            dst.store(pack(pair), SeqCst);
                        }
                    }
                }
            }
            for (dst, pair) in w[at + 3..].iter().zip(frame.pixels.chunks(2)) {
                dst.store(pack(pair) | (mask << 24), SeqCst);
                mask = 0;
            }
        }
        w[0].store(start.wrapping_add(1), SeqCst);
    }

    fn diagnostics(&self, tick: u64) -> Diagnostics {
        let w = self.cells();
        for _ in 0..4 {
            let version = w[0].load(SeqCst);
            if version & 1 != 0 {
                continue;
            }
            if w[1].load(SeqCst) <= tick {
                break;
            }
            let flags = w[2].load(SeqCst);
            let authorities = w[AUTHORITIES].load(SeqCst);
            let mut d = Diagnostics {
                selected: read_name(&w[SELECTED..]).as_str().to_owned(),
                blocked: flags as u8,
                primary: decode_source((flags >> 8) as u8),
                owner: decode_source(authorities as u8),
                owners: std::array::from_fn(|i| decode_source((authorities >> (8 * i)) as u8)),
                ..Default::default()
            };
            if flags & HAS_STATS != 0
                && let Some(view) = &self.1
            {
                d.stats = view.read(version);
            }
            for i in 0..((authorities >> 32) as usize).min(MAX_TITLES) {
                let name = read_name(&w[LIST + i * NAME_WORDS..]);
                if !name.as_str().is_empty() {
                    d.games.push(name.as_str().to_owned());
                }
            }
            for (i, source) in ORDER.into_iter().enumerate() {
                let at = 6 + i * STRIDE;
                if w[at].load(SeqCst) <= tick {
                    continue;
                }
                d.active |= source.mask();
                if w[METERS + i].load(SeqCst) > tick {
                    d.levels |= source.mask();
                }
                if w[at + 2].load(SeqCst) != 0 {
                    d.pictures |= source.mask();
                }
            }
            if version == w[0].load(SeqCst) {
                return d;
            }
        }
        Diagnostics::default()
    }

    #[cfg(test)]
    fn read(&self, source: Source, view: View, tick: u64) -> Option<Sample> {
        self.filtered(source, view, Title::default(), Trigger::Any, tick)
    }

    fn filtered(
        &self,
        source: Source,
        view: View,
        title: Title,
        trigger: Trigger,
        tick: u64,
    ) -> Option<Sample> {
        let w = self.cells();
        for _ in 0..4 {
            let version = w[0].load(SeqCst);
            if version & 1 != 0 {
                std::hint::spin_loop();
                continue;
            }
            if w[1].load(SeqCst) <= tick {
                return None;
            }
            if !title.as_str().is_empty() && read_name(&w[SELECTED..]) != title {
                if w[0].load(SeqCst) == version {
                    return None;
                }
                continue;
            }
            let signal = signal_slot(if view == View::Action {
                trigger
            } else {
                Trigger::Any
            });
            let mut lanes = [0, 1, 2, 3];
            if source == Source::Auto && view == View::Lighting {
                let primary = (w[2].load(SeqCst) >> 8) as u8;
                if let Some(i) = ORDER.iter().position(|&s| s as u8 == primary) {
                    lanes.swap(0, i);
                }
            }
            let mut fallback = None;
            let found = lanes.into_iter().find_map(|i| {
                let candidate = ORDER[i];
                if source != Source::Auto && source != candidate {
                    return None;
                }
                let at = 6 + i * STRIDE;
                if w[at].load(SeqCst) <= tick {
                    return None;
                }
                let level = w[at + 1]
                    .load(SeqCst)
                    .checked_sub(1)
                    .map(|v| f32::from_bits(v as u32))
                    .filter(|v| w[METERS + i].load(SeqCst) > tick && (0.0..=1.0).contains(v));
                let origins = w[signal].load(SeqCst);
                let action = tick < w[signal + 1].load(SeqCst)
                    && if source == Source::Auto {
                        origins as u8 == candidate as u8
                    } else {
                        ((origins >> 8) as u8 & source.mask()) != 0
                    };
                let frame = match view {
                    View::Action if !action => return None,
                    View::Level | View::Low if level.is_none() => return None,
                    View::Lighting => {
                        let size = w[at + 2].load(SeqCst);
                        // Keep searching all picture lanes before offering a
                        // scalar. A black image is a real frame, not silence.
                        if size == 0
                            && source.allows_level_fallback()
                            && let Some(value) = level
                            && (fallback.is_none() || candidate == Source::Ngine)
                        {
                            fallback = Some(Sample {
                                source: candidate,
                                level: Some(value),
                                frame: None,
                                event_id: 0,
                                action: false,
                            });
                        }
                        let (x, y) = ((size & 255) as usize, (size >> 8) as usize);
                        if !(1..=24).contains(&x) || !(1..=9).contains(&y) {
                            return None;
                        }
                        let mut pixels = Vec::with_capacity(x * y);
                        for cell in &w[at + 3..at + 3 + (x * y).div_ceil(2)] {
                            let [a, b] = unpack(cell);
                            pixels.push(a);
                            if pixels.len() < x * y {
                                pixels.push(b);
                            }
                        }
                        let mut frame = Frame::new(x, y, pixels).ok()?;
                        if matches!(candidate, Source::Lightsync | Source::GameSense)
                            && x * y <= 132
                        {
                            let mask = (w[at + 3].load(SeqCst) >> 24) as u8;
                            if mask != 0 {
                                frame = frame.with_zones(std::array::from_fn(|j| {
                                    if mask & (1 << j) == 0 {
                                        return None;
                                    }
                                    let start = at + ZONE_START + j * 3;
                                    let mut colors = [Rgb::default(); 5];
                                    for (pair, src) in colors.chunks_mut(2).zip(&w[start..]) {
                                        pair.copy_from_slice(&unpack(src)[..pair.len()]);
                                    }
                                    Some(colors)
                                }));
                            }
                        }
                        Some(frame)
                    }
                    _ => None,
                };
                Some(Sample {
                    source: candidate,
                    level,
                    frame,
                    action,
                    event_id: if action {
                        w[signal + 2].load(SeqCst)
                    } else {
                        0
                    },
                })
            });
            if w[0].load(SeqCst) == version {
                return found.or(fallback);
            }
        }
        None
    }
}

thread_local! {
    #[cfg(not(test))]
    static LIVE: Option<Live> = Live::open("Local\\NGineHub.Game.Live.v3");
    #[cfg(test)]
    static LIVE: Option<Live> = {
        Live::open(&format!("Local\\NGineHub.test.renderer.{:x}", getrandom::u64().unwrap()))
    };
}

pub fn publish_live(router: &Router, failures: u8, now: Instant) {
    LIVE.with(|slot| {
        if let Some(view) = slot {
            view.update(router, failures, now, unsafe { GetTickCount64() });
        }
    })
}

pub fn diagnostics() -> Diagnostics {
    LIVE.with(|slot| {
        slot.as_ref()
            .map(|live| live.diagnostics(unsafe { GetTickCount64() }))
            .unwrap_or_default()
    })
}

pub fn sample(source: Source, view: View) -> Option<Sample> {
    filtered_sample(source, view, Title::default(), Trigger::Any)
}

pub fn filtered_sample(
    source: Source,
    view: View,
    title: Title,
    trigger: Trigger,
) -> Option<Sample> {
    LIVE.with(|slot| {
        slot.as_ref()?
            .filtered(source, view, title, trigger, unsafe { GetTickCount64() })
    })
}

pub fn blocked(source: Source) -> bool {
    LIVE.with(|slot| {
        slot.as_ref().is_some_and(|live| {
            let w = live.cells();
            w[1].load(SeqCst) > unsafe { GetTickCount64() }
                && w[2].load(SeqCst) as u8 & source.mask() == source.mask()
        })
    })
}

#[cfg(test)]
mod led_tests {
    include!("led_tests.rs");
}

#[test]
fn game_and_topic_filters_see_only_the_correct_session_and_keep_parallel_flashes() {
    use super::{Action, Input, Payload};
    use std::time::Duration;
    let name = format!("Local\\NGineHub.test.filters.{}", std::process::id());
    let bus = Live::open(&name).unwrap();
    let mut r = Router::default();
    let t = Instant::now();
    let id = "@123.4321/arena";
    for (game, source, stream, level, picture) in [
        (id, Source::Ngine, 1, None, true),
        (id, Source::Ngine, u64::MAX - 1, Some(0.), false),
        (id, Source::Chroma, 2, None, true),
        ("other", Source::GameSense, 3, Some(0.7), false),
    ] {
        let frame = picture.then(|| Frame::new(1, 1, vec![Rgb(0, 0, 128)]).unwrap());
        r.ingest(
            Input {
                game: game.into(),
                source,
                stream,
                payload: Payload::Update { level, frame },
            },
            t,
            Duration::from_secs(3),
        )
        .unwrap();
    }
    let actions = ["KILL", "assist"].map(|kind| Action {
        match_id: "m".into(),
        topic: kind.into(),
        id: 1,
    });
    r.actions(id, Source::Ngine, actions.to_vec(), t).unwrap();
    bus.update(&r, Source::Lightsync.mask(), t, 100);
    let d = bus.diagnostics(110);
    assert_eq!(d.selected, "arena");
    assert_eq!(d.games, ["arena", "other"]);
    assert_eq!(d.pictures, Source::Chroma.mask() | Source::Ngine.mask());
    assert_eq!(d.levels, Source::Ngine.mask());
    assert_eq!(d.blocked, Source::Lightsync.mask());
    assert_eq!(d.authority(Trigger::Kill), Source::Ngine);
    let read = |title: &str, trigger| {
        bus.filtered(Source::Auto, View::Action, Title::from(title), trigger, 110)
    };
    assert_eq!(read("arena", Trigger::Kill).unwrap().event_id, 1);
    assert_eq!(read("", Trigger::Assist).unwrap().event_id, 2);
    assert!(read("arena", Trigger::Death).is_none());
    assert!(read("other", Trigger::Kill).is_none());
    assert_eq!(
        bus.read(Source::Auto, View::Low, 110).unwrap().level,
        Some(0.)
    );
    r.foreground(Some("other.exe"), t);
    bus.update(&r, 0, t, 120);
    assert!(bus.read(Source::Auto, View::Action, 130).is_none());
    assert_eq!(bus.diagnostics(140).selected, "other");
    assert!(bus.diagnostics(5010).games.is_empty());
}

#[test]
fn live_projection_preserves_a_black_frame_zero_and_first_occurrence() {
    use super::{Action, Input, Payload};
    use std::time::Duration;
    let name = format!("Local\\NGineHub.test.live.{}", std::process::id());
    let sender = Live::open(&name).unwrap();
    let receiver = Live::open(&name).unwrap();
    let mut router = Router::default();
    let now = Instant::now();
    for (source, width, color) in [
        (Source::Chroma, 24, Rgb(255, 1, 7)),
        (Source::Ngine, 1, Rgb(0, 0, 0)),
    ] {
        let payload = Payload::Update {
            level: (source == Source::Ngine).then_some(0.0),
            frame: Some(Frame::new(width, 9, vec![color; width * 9]).unwrap()),
        };
        router
            .ingest(
                Input {
                    game: "arena".into(),
                    source,
                    stream: 0,
                    payload,
                },
                now,
                Duration::from_secs(3),
            )
            .unwrap();
    }
    let action = Action {
        topic: "kill".into(),
        id: 0,
        match_id: "first".into(),
    };
    router
        .actions("arena", Source::Ngine, vec![action], now)
        .unwrap();
    let repeated = Action {
        topic: "player.kill".into(),
        id: 0,
        match_id: "first".into(),
    };
    router
        .actions(
            "arena",
            Source::Chroma,
            vec![repeated],
            now + Duration::from_millis(10),
        )
        .unwrap();
    sender.update(
        &router,
        Source::Lightsync.mask(),
        now + Duration::from_millis(10),
        1010,
    );
    for source in [Source::Chroma, Source::Ngine] {
        assert_eq!(
            receiver.read(source, View::Action, 1349).unwrap().event_id,
            1
        );
        assert!(receiver.read(source, View::Action, 1350).is_none());
    }
    assert_eq!(
        receiver
            .read(Source::Auto, View::Level, 1011)
            .unwrap()
            .level,
        Some(0.)
    );
    let auto = receiver.read(Source::Auto, View::Lighting, 1011).unwrap();
    assert_eq!(auto.source, Source::Chroma);
    let black = receiver.read(Source::Ngine, View::Lighting, 1011).unwrap();
    assert_eq!(black.source, Source::Ngine);
    assert_eq!(black.frame.unwrap().pixel(0, 8), Rgb(0, 0, 0));
    let chroma = receiver.read(Source::Chroma, View::Lighting, 1011).unwrap();
    assert_eq!(chroma.frame.unwrap().pixel(23, 8), Rgb(255, 1, 7));
    assert_eq!(
        receiver
            .read(Source::Auto, View::Action, 1349)
            .unwrap()
            .event_id,
        1
    );
    assert!(receiver.read(Source::Auto, View::Action, 1350).is_none());
    assert!(receiver.read(Source::Auto, View::Level, 4000).is_none());
    assert!(receiver.read(Source::Auto, View::Lighting, 5000).is_none());
}
