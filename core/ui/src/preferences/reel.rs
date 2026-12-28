//! Ruchome miniatury efektów. Każdy piksel karty ma swój kolor, więc obraz
//! jest ostry na każdym ekranie. Liczą go osobne wątki, a okno tylko pokazuje
//! gotowe obrazy.
use super::*;
use gpui::{Bounds, Corners, RenderImage, fill, point, size};
use image::{Rgba, RgbaImage};
use ngine_core::{
    config::Rgb,
    desk::{Impulse, Point, script::Program},
    layout::{HEIGHT, WIDTH},
    noise::rnd,
};
use std::{
    cell::RefCell,
    rc::Rc,
    sync::{Arc, Mutex, mpsc},
};

/// Kolor pustej mapy, na której świeci efekt.
const FLOOR: Rgb = Rgb(16, 18, 22);
/// Najszersza miniatura w pikselach. Większą powiększa karta graficzna.
const WIDEST: f32 = 400.;

type Size = (u32, u32);
type Draw = Box<dyn Fn(f32, Size) -> RgbaImage + Send>;

struct Order {
    mode: SyncMode,
    seconds: f32,
    size: Size,
    draw: Draw,
}

struct Done {
    mode: SyncMode,
    size: Size,
    image: Arc<RenderImage>,
}

struct Shown {
    mode: SyncMode,
    size: Size,
    image: Option<Arc<RenderImage>>,
    ordered: Instant,
    seen: Instant,
    is_waiting: bool,
}

/// Kafelek poza ekranem niczego nie liczy. Widoczny zamawia następną klatkę
/// dopiero po odebraniu poprzedniej, więc wolny procesor gubi klatki, zamiast
/// zbierać zaległości.
#[derive(Clone)]
pub(super) struct Reel(Rc<RefCell<Shelf>>);

struct Shelf {
    /// Wspólny zegar, niezależny od tempa wybranego efektu.
    started: Instant,
    shown: Vec<Shown>,
    orders: mpsc::Sender<Order>,
    done: mpsc::Receiver<Done>,
}

impl Default for Reel {
    fn default() -> Self {
        let (orders, inbox) = mpsc::channel::<Order>();
        let (outbox, done) = mpsc::channel();
        let inbox = Arc::new(Mutex::new(inbox));
        for _ in 0..workers() {
            let (inbox, outbox) = (inbox.clone(), outbox.clone());
            std::thread::spawn(move || {
                loop {
                    let next = inbox.lock().map(|inbox| inbox.recv());
                    let Ok(Ok(order)) = next else { return };
                    let picture = (order.draw)(order.seconds, order.size);
                    let image = RenderImage::new(vec![image::Frame::new(picture)]);
                    let done = Done {
                        mode: order.mode,
                        size: order.size,
                        image: Arc::new(image),
                    };
                    if outbox.send(done).is_err() {
                        return;
                    }
                }
            });
        }
        Self(Rc::new(RefCell::new(Shelf {
            started: Instant::now(),
            shown: Vec::new(),
            orders,
            done,
        })))
    }
}

/// Galeria nie zajmuje więcej niż ćwierci procesora.
fn workers() -> usize {
    let all = std::thread::available_parallelism().map_or(4, usize::from);
    (all / 4).clamp(1, 3)
}

impl Shelf {
    const PACE: Duration = Duration::from_millis(66);
    /// Okno obok gry nie potrzebuje pełnego tempa.
    const CALM: Duration = Duration::from_millis(250);
    /// Po takim czasie poza ekranem obraz oddaje pamięć.
    const FORGET: Duration = Duration::from_secs(20);

    /// Odbiera gotowe obrazy. Zwraca te, których nikt już nie pokazuje.
    fn collect(&mut self) -> Vec<Arc<RenderImage>> {
        let mut old = Vec::new();
        while let Ok(done) = self.done.try_recv() {
            let known = self.shown.iter_mut().find(|known| known.mode == done.mode);
            if let Some(known) = known {
                known.is_waiting = false;
                known.size = done.size;
                old.extend(known.image.replace(done.image));
            }
        }
        self.shown.retain_mut(|known| {
            let is_used = known.is_waiting || known.seen.elapsed() < Self::FORGET;
            if !is_used {
                old.extend(known.image.take());
            }
            is_used
        });
        old
    }

    fn order(&mut self, mode: SyncMode, size: Size, pace: Duration, draw: impl FnOnce() -> Draw) {
        let now = Instant::now();
        let count = self.shown.len() as u32;
        let known = match self.shown.iter().position(|known| known.mode == mode) {
            Some(index) => &mut self.shown[index],
            None => {
                self.shown.push(Shown {
                    mode,
                    size: (0, 0),
                    image: None,
                    ordered: now,
                    seen: now,
                    is_waiting: false,
                });
                self.shown.last_mut().unwrap()
            }
        };
        known.seen = now;
        let is_stale =
            known.size != size || mode.animated() && now.duration_since(known.ordered) >= pace;
        if known.is_waiting || !is_stale {
            return;
        }
        // Pierwsza przerwa ma inną długość dla każdego kafelka, więc praca
        // rozkłada się równo w czasie.
        let head_start = if known.image.is_none() {
            pace.mul_f32(rnd(count, 11))
        } else {
            Duration::ZERO
        };
        known.ordered = now.checked_sub(head_start).unwrap_or(now);
        known.is_waiting = true;
        let _ = self.orders.send(Order {
            mode,
            seconds: self.started.elapsed().as_secs_f32(),
            size,
            draw: draw(),
        });
    }
}

impl Reel {
    fn show(&self, mode: SyncMode, draw: impl FnOnce() -> Draw + 'static) -> gpui::Div {
        let shelf = self.0.clone();
        let canvas = gpui::canvas(
            |_, _, _| (),
            move |bounds, _, window, _| {
                if !window.content_mask().bounds.intersects(&bounds) {
                    return;
                }
                let mut shelf = shelf.borrow_mut();
                for old in shelf.collect() {
                    let _ = window.drop_image(old);
                }
                // Obraz ma tyle pikseli, ile pole na ekranie, i leży dokładnie
                // na nich, bo każde przesunięcie by go rozmyło.
                let dpi = window.scale_factor();
                let whole = |v: gpui::Pixels| (v / px(1.) * dpi).round();
                let (width, height) = (
                    whole(bounds.size.width).max(1.),
                    whole(bounds.size.height).max(1.),
                );
                let detail = (WIDEST / width).min(1.);
                let pixels = |v: f32| ((v * detail).round() as u32).max(1);
                let pace = if window.is_window_active() {
                    Shelf::PACE
                } else {
                    Shelf::CALM
                };
                shelf.order(mode, (pixels(width), pixels(height)), pace, draw);
                let place = Bounds::new(
                    point(
                        px(whole(bounds.origin.x) / dpi),
                        px(whole(bounds.origin.y) / dpi),
                    ),
                    size(px(width / dpi), px(height / dpi)),
                );
                let corners = Corners::all(px(5.));
                let known = shelf.shown.iter().find(|known| known.mode == mode);
                let Some((image, (w, h))) =
                    known.and_then(|known| Some((known.image.clone()?, known.size)))
                else {
                    window.paint_quad(fill(place, rgb(hex(FLOOR))).corner_radii(corners));
                    return;
                };
                // Skrajne piksele mieszają się z sąsiednim obrazem w pamięci
                // karty, więc obraz ma o jeden więcej z każdej strony.
                let spare = point(place.size.width / w as f32, place.size.height / h as f32);
                let whole =
                    Bounds::from_corners(place.origin - spare, place.bottom_right() + spare);
                let _ = window.paint_image(place, whole, corners, image, 0, false);
            },
        );
        div().size_full().child(canvas.size_full())
    }

    pub(super) fn effect(&self, mode: SyncMode) -> gpui::Div {
        self.show(mode, move || {
            Box::new(move |seconds, size| {
                let frame = sample(mode, seconds);
                draw(size, |at| frame.at(at))
            })
        })
    }

    pub(super) fn script(&self, program: &Arc<Program>) -> gpui::Div {
        let program = program.clone();
        let mode = SyncMode::Script(program.script());
        self.show(mode, move || {
            Box::new(move |seconds, size| {
                let picture = script(&program, seconds, size.0);
                draw(size, |at| picture.at(at))
            })
        })
    }

    /// Obrazy trzeba oddać karcie graficznej, gdy strona znika.
    pub(super) fn close(&self) -> Vec<Arc<RenderImage>> {
        let shown = std::mem::take(&mut self.0.borrow_mut().shown);
        shown.into_iter().filter_map(|known| known.image).collect()
    }
}

/// Klatka miniatury. Kolory są stałe, żeby efekty dało się porównać.
pub(super) fn sample(mode: SyncMode, seconds: f32) -> SyncFrame {
    let profile = SyncProfile {
        mode,
        brightness: 1.,
        color: Rgb(255, 91, 40),
        accent: Rgb(80, 148, 255),
        ..Default::default()
    };
    let mut events = Vec::new();
    if mode.reactive() {
        // Dwa naciśnięcia w różnych miejscach, zawsze w tej samej kolejności.
        const PAUSE: f32 = 1.3;
        for shift in [0., PAUSE] {
            let turn = (seconds + shift) / (2. * PAUSE);
            let n = turn as u32 * 2 + u32::from(shift > 0.);
            events.push(Impulse {
                origin: Point {
                    x: WIDTH * (0.2 + 0.6 * rnd(n, 1)),
                    y: HEIGHT * (0.25 + 0.5 * rnd(n, 2)),
                },
                age: turn.fract() * 2. * PAUSE,
            });
        }
    }
    let frame =
        SyncFrame::from_impulses(profile, Layout::default(), events, (seconds * 1000.) as u64);
    if mode == SyncMode::Game {
        frame.with_game_level(Some(0.5 + 0.45 * (seconds * 1.3).sin()))
    } else {
        frame
    }
}

/// Własny efekt z domyślnymi suwakami i naciśnięciem co chwilę.
pub(super) fn script(program: &Program, seconds: f32, width: u32) -> desk::script::Picture {
    let profile = SyncProfile {
        mode: SyncMode::Script(program.script()),
        knobs: program.defaults(),
        brightness: 1.,
        accent: Rgb(80, 148, 255),
        ..Default::default()
    };
    let press = Impulse {
        origin: Point {
            x: WIDTH * 0.4,
            y: HEIGHT * 0.5,
        },
        age: seconds % 2.4,
    };
    let millis = (seconds * 1000.) as u64;
    let frame = SyncFrame::from_impulses(profile, Layout::default(), vec![press], millis);
    program.picture(frame, width as usize)
}

/// Obraz z zapasem jednego piksela z każdej strony. Co drugi punkt liczymy
/// zawsze. Punkt między dwoma podobnymi jest ich średnią, a cała praca idzie
/// w krawędzie, na których widać ostrość.
fn draw((width, height): Size, at: impl Fn(Point) -> Rgb) -> RgbaImage {
    const NEAR: u8 = 10;
    let (columns, rows) = (width as usize + 2, height as usize + 2);
    let exact = |x: usize, y: usize| {
        at(Point {
            x: ((x as f32 - 0.5) / width as f32).clamp(0., 1.) * WIDTH,
            y: ((y as f32 - 0.5) / height as f32).clamp(0., 1.) * HEIGHT,
        })
    };
    let between = |a: Rgb, b: Rgb| {
        let gap =
            a.0.abs_diff(b.0)
                .max(a.1.abs_diff(b.1))
                .max(a.2.abs_diff(b.2));
        (gap <= NEAR).then(|| a.mix(b, 0.5))
    };
    let mut colors = vec![Rgb::default(); columns * rows];
    for y in (0..rows).step_by(2) {
        let row = &mut colors[y * columns..][..columns];
        for x in (0..columns).step_by(2) {
            row[x] = exact(x, y);
        }
        for x in (1..columns).step_by(2) {
            let next = row.get(x + 1).and_then(|next| between(row[x - 1], *next));
            row[x] = next.unwrap_or_else(|| exact(x, y));
        }
    }
    for y in (1..rows).step_by(2) {
        for x in 0..columns {
            let above = colors[(y - 1) * columns + x];
            let below = colors.get((y + 1) * columns + x);
            let next = below.and_then(|below| between(above, *below));
            colors[y * columns + x] = next.unwrap_or_else(|| exact(x, y));
        }
    }
    RgbaImage::from_fn(columns as u32, rows as u32, |x, y| {
        let Rgb(r, g, b) = FLOOR.mix(colors[y as usize * columns + x as usize], 0.96);
        // GPUI trzyma obrazy w kolejności BGRA.
        Rgba([b, g, r, 255])
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn averaged_points_never_blur_an_edge() {
        let size = (192, 108);
        for (mode, name) in gallery::catalogue() {
            let frame = sample(mode, 4.2);
            let count = std::cell::Cell::new(0);
            let quick = draw(size, |at| {
                count.set(count.get() + 1);
                frame.at(at)
            });
            let mut wrong = 0;
            for (x, y, pixel) in quick.enumerate_pixels() {
                let at = Point {
                    x: ((x as f32 - 0.5) / 192.).clamp(0., 1.) * WIDTH,
                    y: ((y as f32 - 0.5) / 108.).clamp(0., 1.) * HEIGHT,
                };
                let Rgb(r, g, b) = FLOOR.mix(frame.at(at), 0.96);
                let gap = [b, g, r].into_iter().zip(pixel.0);
                wrong += usize::from(gap.map(|(a, b)| a.abs_diff(b)).max() > Some(14));
            }
            let all = 194 * 110;
            assert!(wrong * 200 < all, "{name}: {wrong}");
            assert!(count.get() <= all, "{name}: {}", count.get());
        }
    }

    #[test]
    fn a_picture_has_one_spare_pixel_on_each_side() {
        let picture = draw((7, 4), |at| Rgb((at.x * 3.) as u8, (at.y * 7.) as u8, 0));
        assert_eq!(picture.dimensions(), (9, 6));
        // Piksel zapasowy powtarza skraj mapy.
        assert_eq!(picture.get_pixel(0, 0)[2], FLOOR.mix(Rgb(0, 0, 0), 0.96).0);
    }

    #[test]
    fn a_tile_waits_for_its_picture_and_forgets_an_old_one() {
        let reel = Reel::default();
        let mode = SyncMode::Rainbow;
        let mut shelf = reel.0.borrow_mut();
        let size = (32, 18);
        let picture = || Box::new(|_, size| draw(size, |_| Rgb(9, 9, 9))) as Draw;
        shelf.order(mode, size, Shelf::PACE, picture);
        assert!(shelf.shown[0].is_waiting);
        // Drugie zamówienie przed odebraniem obrazu nie powstaje.
        shelf.order(mode, size, Duration::ZERO, || panic!("zaległość"));
        let end = Instant::now() + Duration::from_secs(10);
        while shelf.shown[0].is_waiting && Instant::now() < end {
            assert!(shelf.collect().is_empty());
            std::thread::sleep(Duration::from_millis(2));
        }
        assert_eq!(shelf.shown[0].size, size);
        assert!(shelf.shown[0].image.is_some());
        shelf.shown[0].seen = Instant::now().checked_sub(Shelf::FORGET).unwrap();
        assert_eq!(shelf.collect().len(), 1);
        assert!(shelf.shown.is_empty());
    }
}
