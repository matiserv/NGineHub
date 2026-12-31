//! Pomiar renderowania, mapowania kanałów, publikacji i odczytu podglądu.
//! Nie obejmuje transportu ani odbioru przez urządzenie. „Tęcza osobno”
//! wywołuje bieżący algorytm punkt po punkcie. Porównanie wersji wymaga
//! uruchomienia obu binariów. Wszystkie przypadki liczą stałą serię klatek.
//! Stałe ziarna i chwile, bez urządzeń, dźwięku, ekranu i zapisu na dysk.
//!
//! `cargo run --release -p ngine-core --example rgb_bench > przed.txt`
//! `cargo run --release -p ngine-core --example rgb_bench -- przed.txt`
use ngine_core::{
    config::{Effect, Lighting, Palette, Rgb, Tint},
    desk::{
        Ambient, Backdrop, Impact, Impulse, Point, SyncFrame, SyncMode, SyncProfile,
        media::{HEIGHT, ImageFrame, WIDTH},
        script::{EXAMPLES, Program},
        studio::Library,
    },
    keys::{KEYS, Key},
    layout::{Element, Layout, Slot},
    lights::{
        Board, Look, Renderer, Shape, Spot,
        channels::{Mapping, Order},
    },
    live::{self, Frame, Publisher, Reader},
    moment::Input,
    noise::rnd,
};
use std::{
    alloc::{GlobalAlloc, Layout as Block, System},
    collections::HashMap,
    hint::black_box,
    sync::atomic::{AtomicU64, Ordering::Relaxed},
    time::Instant,
};

struct Counting;

static CALLS: AtomicU64 = AtomicU64::new(0);
static BYTES: AtomicU64 = AtomicU64::new(0);

fn count(size: usize) {
    CALLS.fetch_add(1, Relaxed);
    BYTES.fetch_add(size as u64, Relaxed);
}

// SAFETY: wszystko wykonuje systemowy przydział, tu tylko liczymy wywołania.
unsafe impl GlobalAlloc for Counting {
    unsafe fn alloc(&self, block: Block) -> *mut u8 {
        count(block.size());
        unsafe { System.alloc(block) }
    }

    unsafe fn dealloc(&self, at: *mut u8, block: Block) {
        unsafe { System.dealloc(at, block) }
    }

    unsafe fn realloc(&self, at: *mut u8, block: Block, size: usize) -> *mut u8 {
        count(size);
        unsafe { System.realloc(at, block, size) }
    }
}

#[global_allocator]
static MEMORY: Counting = Counting;

const SIZES: [usize; 5] = [20, 144, 500, 1000, 4096];
/// Przypadki idą na zmianę, więc chwilowe obciążenie komputera rozkłada się
/// na wszystkie, a nie na jeden.
const ROUNDS: usize = 4;
const WARM_UP: u64 = 64;
/// Stała liczba próbek na rundę. Co najmniej 1024 klatki na rozkład.
fn samples(lights: usize) -> usize {
    (1_048_576 / lights).clamp(256, 5000)
}
/// Krok symulacji 8 ms (125 Hz), niezależny od tempa sprzętu.
const STEP: u64 = 8;
const START: u64 = 20_000_000;
const DEVICES: [&str; 4] = [
    r"usb#vid_1532&pid_0203#6&1a2b3c4d&0&1",
    r"usb#vid_046d&pid_c08b#6&1a2b3c4d&0&2",
    r"usb#vid_1b1c&pid_1b3e#6&1a2b3c4d&0&3",
    r"usb#vid_1038&pid_1612#6&1a2b3c4d&0&4",
];
const PARTS: [Element; 4] = [
    Element::Keyboard,
    Element::Mouse,
    Element::Headset,
    Element::Monitor,
];

/// Maluje klatkę o podanym numerze.
type Paint = Box<dyn FnMut(u64)>;

struct Case {
    name: &'static str,
    lights: usize,
    paint: Paint,
    turn: u64,
    times: Vec<u32>,
    allocations: u64,
    bytes: u64,
}

impl Case {
    fn new(name: &'static str, lights: usize, paint: Paint) -> Self {
        Self {
            name,
            lights,
            paint,
            turn: 0,
            times: Vec::with_capacity(ROUNDS * samples(lights)),
            allocations: 0,
            bytes: 0,
        }
    }

    fn step(&mut self) {
        (self.paint)(self.turn);
        self.turn += 1;
    }

    fn round(&mut self) {
        for _ in 0..WARM_UP {
            self.step();
        }
        let (calls, bytes) = (CALLS.load(Relaxed), BYTES.load(Relaxed));
        for _ in 0..samples(self.lights) {
            let before = Instant::now();
            self.step();
            self.times.push(before.elapsed().as_nanos() as u32);
        }
        self.allocations += CALLS.load(Relaxed) - calls;
        self.bytes += BYTES.load(Relaxed) - bytes;
    }

    fn result(&mut self) -> Row {
        self.times.sort_unstable();
        let count = self.times.len();
        let at = |percent: usize| f64::from(self.times[(count * percent).div_ceil(100) - 1]);
        // Zegar ma ziarno 100 ns, a średnia bez najgorszych 5% już nie.
        let calm = &self.times[..(count * 95 / 100).max(1)];
        let sum: u64 = calm.iter().map(|&t| u64::from(t)).sum();
        Row([
            sum as f64 / calm.len() as f64,
            at(50),
            at(95),
            at(99),
            at(100),
            self.allocations as f64 / count as f64,
            self.bytes as f64 / count as f64,
        ])
    }
}

/// Średnia bez najwolniejszych 5%, p50, p95, p99 i maksimum w ns, potem przydziały i bajty na klatkę.
#[derive(Clone, Copy)]
struct Row([f64; 7]);

fn profile(mode: SyncMode) -> SyncProfile {
    SyncProfile {
        enabled: true,
        mode,
        brightness: 0.8,
        ..Default::default()
    }
}

fn layout() -> Layout {
    let mut layout = Layout::default();
    for (part, id) in PARTS.into_iter().zip(DEVICES) {
        layout.assign(part, id, "Bench");
    }
    layout
}

/// Diody rozrzucone po całym urządzeniu, zawsze tak samo.
fn spots(count: usize) -> Vec<Spot> {
    (0..count as u32)
        .map(|n| Spot::new(rnd(n, 1), rnd(n, 2)))
        .collect()
}

fn impulses(count: u32, turn: u64) -> impl Iterator<Item = Impulse> {
    (0..count).map(move |n| Impulse {
        origin: Point {
            x: rnd(n, 3) * 64.,
            y: rnd(n, 4) * 36.,
        },
        age: (rnd(n, 5) * 2.8 + turn as f32 * 0.008) % 2.8,
    })
}

fn image() -> ImageFrame {
    let bytes = (0..WIDTH * HEIGHT).flat_map(|n| {
        let n = n as u32;
        [0, 1, 2]
            .map(|c| (rnd(n, c) * 255.) as u8)
            .into_iter()
            .chain([200])
    });
    ImageFrame::from_rgba(bytes.collect()).unwrap()
}

/// Próbnik wyszukuje urządzenie raz, a bufor zostaje na następną klatkę.
fn sample(frame: &SyncFrame, part: Element, id: &str, spots: &[Spot], out: &mut Vec<Rgb>) {
    let light = frame.sampler(part, Some(id));
    out.clear();
    out.extend(spots.iter().map(|spot| light.point(spot.x, spot.y)));
    black_box(out);
}

/// Wspólne RGB na jednym urządzeniu, tak jak liczy je zegar z `recycle`.
fn shared(
    profile: SyncProfile,
    presses: u32,
    lights: usize,
    finish: impl Fn(SyncFrame) -> SyncFrame + 'static,
) -> Paint {
    let (layout, spots) = (layout(), spots(lights));
    let mut spare = Some(SyncFrame::new(profile, layout.clone(), vec![], 0));
    let mut out = Vec::new();
    Box::new(move |turn| {
        let mut frame = spare.take().unwrap();
        let time = START + turn * STEP;
        frame.renew(profile, layout.clone(), impulses(presses, turn), time);
        let frame = finish(frame);
        sample(&frame, PARTS[3], DEVICES[3], &spots, &mut out);
        spare = Some(frame);
    })
}

/// Dla porównania: nowa klatka i osobne pytanie o każdą diodę.
fn one_by_one(profile: SyncProfile, lights: usize) -> Paint {
    let (layout, spots) = (layout(), spots(lights));
    Box::new(move |turn| {
        let time = START + turn * STEP;
        let frame = SyncFrame::from_impulses(profile, layout.clone(), vec![], time);
        let color = |spot: &Spot| frame.instance_point(PARTS[3], Some(DEVICES[3]), spot.x, spot.y);
        black_box(spots.iter().map(color).collect::<Vec<_>>());
    })
}

/// Cztery grupy, każda z własnym efektem, animowanym tłem i urządzeniem.
fn layers(lights: usize) -> Paint {
    let base = profile(SyncMode::Solid);
    let mut library = Library::new(base, layout());
    let modes = [
        SyncMode::Desk,
        SyncMode::Ambient(Ambient::Silk),
        SyncMode::Rainbow,
        SyncMode::Impact(Impact::Prism),
    ];
    for (part, mode) in PARTS.into_iter().zip(modes) {
        let group = library.add_group(part.label()).unwrap();
        let slot: Slot = library.active().layout.slots(part).next().unwrap();
        assert!(library.toggle_member(group, slot) && library.toggle_group(group));
        let effect = SyncProfile {
            backdrop: Backdrop::Tide,
            background: Rgb(0, 20, 60),
            ..profile(mode)
        };
        library.active_mut().effects.insert(group, effect);
    }
    let (layout, spots) = (library.effective_layout(), spots(lights / 4));
    let mut frame = SyncFrame::new(base, layout.clone(), vec![], 0);
    let mut out = Vec::new();
    Box::new(move |turn| {
        let time = START + turn * STEP;
        frame.renew(base, layout.clone(), impulses(8, turn), time);
        for (part, id) in PARTS.into_iter().zip(DEVICES) {
            sample(&frame, part, id, &spots, &mut out);
        }
    })
}

fn look(effect: Effect) -> Look {
    Look {
        lighting: Lighting {
            effect,
            palette: Palette::Sunset,
            ..Default::default()
        },
        ..Default::default()
    }
}

fn board(lights: usize) -> Shape {
    Shape::board(Board::FULL, spots(lights))
}

/// Własny wygląd klawiatury. Stały krok bez rzeczywistych wejść.
fn own(effect: Effect, shape: Shape) -> Paint {
    let look = look(effect);
    let (mut renderer, mut frame) = (Renderer::default(), Frame::default());
    Box::new(move |_| {
        renderer.moment.step(
            STEP as f32 * 0.001,
            Input {
                down: |_: &Key| false,
                click: false,
                spectrum: Vec::new(),
                cooling: look.lighting.speed,
            },
        );
        renderer.paint_into(Element::Keyboard, &shape, &look, &mut frame);
        black_box(&frame);
    })
}

/// To samo z udawanym pisaniem. Prawdziwy stan klawiszy nie jest czytany.
fn typed(effect: Effect, shape: Shape) -> Paint {
    let look = look(effect);
    let (mut renderer, mut frame) = (Renderer::default(), Frame::default());
    Box::new(move |turn| {
        let held = (turn / 30) as usize * 7 % KEYS.len();
        let input = Input {
            down: |key: &Key| turn % 30 < 8 && key.hid == KEYS[held].hid,
            click: false,
            spectrum: Vec::new(),
            cooling: 0.4,
        };
        renderer.moment.step(STEP as f32 * 0.001, input);
        renderer.paint_into(Element::Keyboard, &shape, &look, &mut frame);
        black_box(&frame);
    })
}

/// Klatka po policzeniu: kolejność kanałów i pamięć wspólna z podglądem.
fn publish(lights: usize) -> Paint {
    let key = format!("bench/rgb/{}/{lights}", std::process::id());
    let mut publisher = Publisher::try_new(&key).expect("preview mapping");
    let mut frame = Frame {
        zones: vec![Rgb::default(); lights],
        ..Default::default()
    };
    assert!(publisher.publish(&frame));
    assert_eq!(ngine_core::live::latest(&key).as_ref(), Some(&frame));
    let (order, mut wire) = (Mapping::from(Order::Grb), Frame::default());
    Box::new(move |turn| {
        frame.zones.fill(Rgb(turn as u8, 1, 2));
        black_box(order.for_ports_in(&frame, std::iter::empty(), &mut wire));
        assert!(publisher.publish(&frame));
    })
}

/// Ten sam raport myszy, odczyt jednorazowy i przez otwartą kartę urządzenia.
fn mouse_preview(lights: usize, cached: bool) -> Paint {
    let key = format!("bench/mouse/{}/{lights}/{cached}", std::process::id());
    let mut publisher = Publisher::try_new(&key).expect("preview mapping");
    let sample = Frame {
        zones: vec![Rgb(1, 2, 3); lights],
        ..Default::default()
    };
    assert!(publisher.publish(&sample));
    let mut reader = Reader::new(&key);
    let mut frame = Frame::default();
    assert!(reader.read_into(&mut frame));
    assert_eq!(frame, sample);
    Box::new(move |_| {
        black_box(&publisher);
        if cached {
            assert!(reader.read_into(&mut frame));
            black_box(&frame);
        } else {
            black_box(live::latest(&key).unwrap());
        }
    })
}

fn cases(lights: usize) -> Vec<Case> {
    let plain = |mode| shared(profile(mode), 0, lights, |frame| frame);
    let program = Program::parse(EXAMPLES[0].1).unwrap();
    let script = SyncProfile {
        knobs: program.defaults(),
        ..profile(SyncMode::Script(program.script()))
    };
    let image = image();
    let mut route = SyncProfile {
        tint: Tint::Gradient,
        backdrop: Backdrop::NorthernLights,
        background: Rgb(0, 20, 60),
        ..profile(SyncMode::Desk)
    };
    route.route.enabled = true;
    [
        ("jednolity", plain(SyncMode::Solid)),
        ("gradient", plain(SyncMode::Effect(Effect::Gradient))),
        ("tęcza", plain(SyncMode::Rainbow)),
        ("fala", plain(SyncMode::Wave)),
        ("plazma", plain(SyncMode::Effect(Effect::Plasma))),
        ("zorza", plain(SyncMode::Effect(Effect::Aurora))),
        ("lawa", plain(SyncMode::Effect(Effect::Lava))),
        (
            "biurko 12 impulsów",
            shared(profile(SyncMode::Desk), 12, lights, |frame| frame),
        ),
        (
            "trasa 12 impulsów",
            shared(route, 12, lights, |frame| frame),
        ),
        ("dźwięk płatki", plain(SyncMode::Ambient(Ambient::Petals))),
        ("jedwab", plain(SyncMode::Ambient(Ambient::Silk))),
        (
            "obraz",
            shared(profile(SyncMode::Image), 0, lights, move |frame| {
                frame.with_image(Some(image.clone()))
            }),
        ),
        (
            "skrypt zorza",
            shared(script, 0, lights, move |frame| {
                frame.with_script(Some(&program))
            }),
        ),
        ("cztery grupy", layers(lights)),
        ("własny plazma", own(Effect::Plasma, board(lights))),
        ("własny kręgi", typed(Effect::Ripple, board(lights))),
        ("kanały i podgląd", publish(lights)),
        (
            "tęcza osobno",
            one_by_one(profile(SyncMode::Rainbow), lights),
        ),
    ]
    .into_iter()
    .map(|(name, paint)| Case::new(name, lights, paint))
    .collect()
}

/// Wiersze `wynik` z poprzedniego uruchomienia.
fn earlier() -> HashMap<String, f64> {
    let Some(path) = std::env::args().nth(1) else {
        return HashMap::new();
    };
    let text = std::fs::read_to_string(path).expect("plik z poprzednim wynikiem");
    text.lines()
        .filter_map(|line| line.strip_prefix("wynik;"))
        .filter_map(|line| {
            let mut fields = line.splitn(4, ';');
            let key = format!("{};{}", fields.next()?, fields.next()?);
            Some((key, fields.next()?.parse().ok()?))
        })
        .collect()
}

fn main() {
    let earlier = earlier();
    let mut all: Vec<_> = SIZES.into_iter().flat_map(cases).collect();
    for lights in [2, 3, 10] {
        for (name, cached) in [("mysz odczyt", false), ("mysz otwarta karta", true)] {
            all.push(Case::new(name, lights, mouse_preview(lights, cached)));
        }
    }
    for (name, full) in [("klawisze TKL", false), ("klawisze pełne", true)] {
        let paint = own(Effect::Plasma, Shape::Keys { full });
        let lights = KEYS.iter().filter(|key| full || !key.is_numpad()).count();
        all.push(Case::new(name, lights, paint));
    }
    for _ in 0..ROUNDS {
        all.iter_mut().for_each(Case::round);
    }
    println!(
        "{:<20}{:>6}{:>10}{:>10}{:>10}{:>10}{:>10}{:>9}{:>10}{:>9}{:>9}",
        "czasy w µs",
        "diody",
        "śr. 95%",
        "p50",
        "p95",
        "p99",
        "maks.",
        "ns/dioda",
        "przydz.",
        "bajty",
        "zmiana"
    );
    let rows: Vec<_> = all.iter_mut().map(|case| case.result()).collect();
    for (case, Row([mean, p50, p95, p99, max, calls, bytes])) in all.iter().zip(&rows) {
        let old = earlier.get(&format!("{};{}", case.name, case.lights));
        println!(
            "{:<20}{:>6}{:>10.2}{:>10.1}{:>10.1}{:>10.1}{:>10.1}{:>9.1}{calls:>10.2}{bytes:>9.0}{:>9}",
            case.name,
            case.lights,
            mean / 1000.,
            p50 / 1000.,
            p95 / 1000.,
            p99 / 1000.,
            max / 1000.,
            mean / case.lights as f64,
            old.map_or_else(String::new, |old| format!("×{:.2}", mean / old)),
        );
    }
    println!(
        "Średnia, ns/dioda i zmiana pomijają najwolniejsze 5%. Percentyle obejmują całą serię."
    );
    println!(
        "Krok 8 ms (125 Hz). Kanały i podgląd obejmują mapowanie i zapis w pamięci, bez sterownika."
    );
    println!("\nwynik;przypadek;diody;średnia_95_ns;p50_ns;p95_ns;p99_ns;maks_ns;przydziały;bajty");
    for (case, Row(values)) in all.iter().zip(rows) {
        let values = values.map(|v| format!("{v:.2}")).join(";");
        println!("wynik;{};{};{values}", case.name, case.lights);
    }
}

#[test]
fn one_slow_frame_only_affects_the_maximum() {
    let mut case = Case::new("test", 100, Box::new(|_| {}));
    case.times = vec![42; 100];
    case.times[1] = 1000;
    assert_eq!(case.result().0, [42., 42., 42., 42., 1000., 0., 0.]);
    case.times.clear();
    case.round();
    assert_eq!(case.turn, WARM_UP + samples(100) as u64);
    assert_eq!(case.times.len(), samples(100));
}
