//! Przy 120 klatkach na sekundę obraz powstaje w pamięci poprzedniej klatki.
use super::*;
use ngine_core::{keys::Key, lights::Spot, moment::Input};
use std::{
    alloc::{GlobalAlloc, Layout as Block, System},
    cell::Cell,
    sync::atomic::{AtomicUsize, Ordering::Relaxed},
};

/// Liczy tylko własny wątek, więc testy obok nie przeszkadzają.
struct Counting;

thread_local!(static CALLS: Cell<u64> = const { Cell::new(0) });

#[global_allocator]
static MEMORY: Counting = Counting;

// SAFETY: wszystko wykonuje systemowy przydział, tu tylko liczymy wywołania.
unsafe impl GlobalAlloc for Counting {
    unsafe fn alloc(&self, block: Block) -> *mut u8 {
        CALLS.set(CALLS.get() + 1);
        unsafe { System.alloc(block) }
    }

    unsafe fn dealloc(&self, at: *mut u8, block: Block) {
        unsafe { System.dealloc(at, block) }
    }

    unsafe fn realloc(&self, at: *mut u8, block: Block, size: usize) -> *mut u8 {
        CALLS.set(CALLS.get() + 1);
        unsafe { System.realloc(at, block, size) }
    }
}

fn count<T>(work: impl FnOnce() -> T) -> (u64, T) {
    let before = CALLS.get();
    let result = work();
    (CALLS.get() - before, result)
}

/// Urządzenie, które klatki tylko liczy.
struct Counter(Arc<AtomicUsize>);

impl Output for Counter {
    fn send(&mut self, _: &Frame) -> Result<(), Error> {
        self.0.fetch_add(1, Relaxed);
        Ok(())
    }

    fn release(&mut self) -> Result<(), Error> {
        Ok(())
    }

    fn pause(&self) -> Duration {
        Duration::ZERO
    }
}

fn lamps(sent: &Arc<AtomicUsize>) -> Vec<Lamp> {
    let shapes = [
        Shape::Keys { full: true },
        Shape::line(Element::Mouse, 144),
        Shape::zones((0..40).map(|n| Spot::new(n as f32 / 39., (n % 7) as f32 / 6.))),
    ];
    let lamps = shapes.into_iter().zip(["a", "b", "c"]);
    lamps
        .map(|(shape, id)| {
            let mut lamp = lamp(id, &Fake::default());
            lamp.key = format!("memory/{id}");
            lamp.outputs = crate::rgb_outputs::Map::native(&shape);
            lamp.output = Box::new(Counter(sent.clone()));
            lamp.shape = shape;
            lamp
        })
        .collect()
}

/// Wspólne RGB, w którym biorą udział wszystkie trzy.
fn everywhere(mode: SyncMode) -> SyncFrame {
    let SyncFrame {
        profile,
        mut layout,
        ..
    } = desk(Rgb(9, 200, 9));
    layout.assign(Element::Mouse, "c", "C");
    SyncFrame::new(SyncProfile { mode, ..profile }, layout, vec![], 0)
}

/// Pytania o oddanie i o zapis ustawień przydzielają pamięć na nazwę
/// urządzenia. Z obrazem nie mają nic wspólnego.
fn guards(lamps: &[Lamp], sent: bool) -> u64 {
    let ask = |lamp: &Lamp| {
        std::hint::black_box(lent::is_leaving(lamp.gate()));
        if sent {
            drop(frame_turn(lamp.gate(), Duration::ZERO));
        }
    };
    count(|| lamps.iter().for_each(ask)).0
}

fn silence() -> Input<impl Fn(&Key) -> bool> {
    Input {
        down: |_: &Key| false,
        click: false,
        spectrum: Vec::new(),
        cooling: 0.,
    }
}

#[test]
fn an_animation_reuses_the_memory_of_the_previous_frame() {
    let sent = Arc::new(AtomicUsize::new(0));
    let mut lamps = lamps(&sent);
    let mut shared = everywhere(SyncMode::Rainbow);
    let (profile, layout) = (shared.profile, shared.layout.clone());
    let mut looks = vec![look(Effect::Wave, Rgb(200, 9, 9)); 3];
    looks[0].keys.insert(4, Rgb(1, 2, 3));
    looks[1].zones.insert(5, Rgb(1, 2, 3));
    let mut painter = Painter::with(|_| Look::default());
    painter.channels.global = channels::Order::Grb;
    let mut now = Instant::now();
    // Pusty spis zapisów przydzielałby węzeł co klatkę, zależnie od testów obok.
    let _other = frame_turn("memory/other", Duration::ZERO);
    // Najpierw wspólne RGB, potem własny wygląd.
    for job in [job(&["a", "b", "c"]), job(&[])] {
        let mut busy = 0;
        for turn in 0..400 {
            (painter.last, painter.checked) = (now, now);
            let before = sent.load(Relaxed);
            let expected = guards(&lamps, true);
            // Własny wygląd liczy prawdziwy czas, a tu mijają mikrosekundy.
            painter.renderer.moment.step(0.1, silence());
            shared.renew(profile, layout.clone(), [], turn * 50);
            let (calls, painted) =
                count(|| painter.paint_from(&mut lamps, &looks, &job, Some(&shared), now));
            assert!(painted.error.is_none());
            assert_eq!(sent.load(Relaxed), before + 3, "{turn}");
            // Przez pierwsze klatki rosną bufory i pomiary spóźnień.
            busy += u32::from(turn >= 300 && calls != expected);
            // Dłużej niż najwolniejszy rytm, więc każda klatka idzie do wszystkich.
            now += Duration::from_millis(100);
        }
        // Wybrane ustawienia czytamy ponownie co 250 ms, a nie co klatkę.
        assert!(busy <= 10, "{busy}");
    }
}

#[test]
fn a_still_picture_costs_nothing_until_something_changes() {
    let sent = Arc::new(AtomicUsize::new(0));
    let mut lamps = lamps(&sent);
    let shared = everywhere(SyncMode::Solid);
    let looks = vec![Look::default(); 3];
    let mut stage = Stage::new();
    let job = job(&["a", "b", "c"]);
    for turn in 0..5 {
        let expected = guards(&lamps, false);
        let (calls, _) = count(|| stage.paint(&mut lamps, &looks, &job, Some(&shared)));
        assert!(turn < 2 || calls == expected, "{turn} {calls} {expected}");
    }
    assert_eq!(sent.load(Relaxed), 3);
    // Pobudka, po której nic nie jest nowe, nie zagląda nawet do zapisu.
    stage.painter.fresh = false;
    let (calls, painted) = count(|| stage.painter.paint(&mut lamps, &job));
    assert_eq!((calls, painted.on_desk), (0, true));
}
