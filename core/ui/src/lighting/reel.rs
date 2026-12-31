//! Ruchome miniatury efektów. Każdy piksel karty ma swój kolor, więc obraz
//! jest ostry na każdym ekranie. Liczą go osobne wątki, a okno tylko pokazuje
//! gotowe obrazy.
use crate::widgets::hex;
use gpui::{Bounds, Corners, RenderImage, fill, point, size};
use gpui::{div, prelude::*, px, rgb};
use image::{Rgba, RgbaImage};
use ngine_core::{
    config::{Axis, Effect, Rgb},
    desk::{Backdrop, Impulse, Point, script::Program},
    layout::{HEIGHT, WIDTH},
    noise::rnd,
};
use ngine_core::{
    desk::{self, SyncFrame, SyncMode, SyncProfile, catalogue},
    layout::Layout,
};
use std::time::{Duration, Instant};
use std::{
    cell::RefCell,
    rc::Rc,
    sync::{Arc, Mutex, OnceLock, Weak, mpsc},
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
    reply: Weak<mpsc::Sender<Done>>,
}

impl Order {
    fn render(self) {
        // Nie trzymaj galerii przy życiu w czasie rysowania. Inaczej
        // pracujący wątek podtrzymuje następne zlecenia po jej zamknięciu.
        if self.reply.strong_count() == 0 {
            return;
        }
        let picture = (self.draw)(self.seconds, self.size);
        if let Some(outbox) = self.reply.upgrade() {
            let image = RenderImage::new(vec![image::Frame::new(picture)]);
            let _ = outbox.send(Done {
                mode: self.mode,
                size: self.size,
                image: Arc::new(image),
            });
        }
    }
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
    reply: Option<Arc<mpsc::Sender<Done>>>,
    done: mpsc::Receiver<Done>,
}

/// Wszystkie otwarte galerie, także profile gier, dzielą tę samą pulę.
fn workers_queue() -> &'static mpsc::Sender<Order> {
    static QUEUE: OnceLock<mpsc::Sender<Order>> = OnceLock::new();
    QUEUE.get_or_init(|| {
        let (orders, inbox) = mpsc::channel::<Order>();
        let inbox = Arc::new(Mutex::new(inbox));
        for _ in 0..workers() {
            let inbox = inbox.clone();
            std::thread::spawn(move || {
                loop {
                    let next = inbox.lock().map(|inbox| inbox.recv());
                    let Ok(Ok(order)) = next else { return };
                    order.render();
                }
            });
        }
        orders
    })
}

impl Default for Reel {
    fn default() -> Self {
        let (reply, done) = mpsc::channel();
        Self(Rc::new(RefCell::new(Shelf {
            started: Instant::now(),
            shown: Vec::new(),
            reply: Some(Arc::new(reply)),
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
        let Some(reply) = &self.reply else { return };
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
        let _ = workers_queue().send(Order {
            reply: Arc::downgrade(reply),
            mode,
            seconds: self.started.elapsed().as_secs_f32(),
            size,
            draw: draw(),
        });
    }
}

impl Reel {
    pub(super) fn delay(&self, active: bool) -> Option<Duration> {
        let shelf = self.0.borrow();
        let recent = |tile: &Shown| tile.seen.elapsed() < Shelf::CALM;
        if shelf
            .shown
            .iter()
            .any(|tile| recent(tile) && tile.is_waiting)
        {
            return Some(Shelf::PACE);
        }
        shelf
            .shown
            .iter()
            .any(|tile| recent(tile) && tile.mode.animated())
            .then_some(if active { Shelf::PACE } else { Shelf::CALM })
    }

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
            Box::new(move |seconds, size| tile_pixels(mode, seconds, size))
        })
    }

    pub(super) fn script(&self, program: &Arc<Program>) -> gpui::Div {
        let program = program.clone();
        let mode = SyncMode::Script(program.script());
        self.show(mode, move || {
            Box::new(move |seconds, size| script_pixels(&program, seconds, size))
        })
    }

    /// Obrazy trzeba oddać karcie graficznej, gdy strona znika.
    pub(super) fn close(&self) -> Vec<Arc<RenderImage>> {
        let mut shelf = self.0.borrow_mut();
        shelf.reply = None;
        let mut old = shelf.collect();
        old.extend(shelf.shown.drain(..).filter_map(|known| known.image));
        old
    }
}

/// Klatka miniatury. Kolory są stałe, żeby efekty dało się porównać.
fn palette(mode: SyncMode) -> SyncProfile {
    SyncProfile {
        mode,
        brightness: 1.,
        color: Rgb(255, 91, 40),
        accent: Rgb(80, 148, 255),
        ..Default::default()
    }
}

/// Widmo i historia klawiszy mają rzeczywistą rozdzielczość klawiatury.
/// Rozkładamy kolory raz na siatce o kroku ćwierci klawisza.
fn local_picture(mode: SyncMode, seconds: f32, size: Size) -> RgbaImage {
    local_profile(&palette(mode), seconds, size)
}
fn local_profile(profile: &SyncProfile, seconds: f32, size: Size) -> RgbaImage {
    let mut colors = [[Rgb::default(); 92]; 6];
    if let Some(frame) = catalogue::local_sample(profile, seconds) {
        for key in ngine_core::keys::KEYS {
            let from = (key.x * 4. - key.width * 2.) as usize;
            let to = (key.x * 4. + key.width * 2.) as usize;
            if let Some(span) = colors
                .get_mut(key.row as usize)
                .and_then(|row| row.get_mut(from..to))
            {
                span.fill(frame.key(key.hid).unwrap_or_default());
            }
        }
    }
    draw(size, |point| {
        let x = ((point.x / WIDTH * 92.) as usize).min(91);
        let y = ((point.y / HEIGHT * 6.) as usize).min(5);
        colors[y][x]
    })
}

/// The gallery and paired clients consume the same BGRA pixels.
pub(crate) fn script_pixels(program: &Program, seconds: f32, size: Size) -> RgbaImage {
    let picture = script(program, seconds, size.0);
    draw(size, |at| picture.at(at))
}
pub(crate) fn tile_pixels(mode: SyncMode, seconds: f32, size: Size) -> RgbaImage {
    if catalogue::local_only(mode) {
        return local_picture(mode, seconds, size);
    }
    draw_sample(size, &sample(mode, seconds))
}
#[cfg(windows)]
pub(crate) fn profile_pixels(
    p: SyncProfile,
    seconds: f32,
    size: Size,
    clip: Option<&desk::media::Clip>,
    program: Option<&Program>,
) -> RgbaImage {
    if catalogue::local_only(p.mode) {
        return local_profile(&p, seconds, size);
    }
    let frame = catalogue::gallery_frame(p, seconds)
        .with_image(clip.and_then(|c| c.frame((seconds * 1000.) as u64, p.speed)))
        .with_script(program);
    draw(size, |at| frame.at(at))
}
pub(super) fn sample(mode: SyncMode, seconds: f32) -> SyncFrame {
    catalogue::gallery_frame(palette(mode), seconds)
}

/// Własny efekt z domyślnymi suwakami i naciśnięciem co chwilę.
pub(crate) fn script(program: &Program, seconds: f32, width: u32) -> desk::script::Picture {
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

fn coordinate(index: usize, pixels: u32, span: f32) -> f32 {
    ((index as f32 - 0.5) / pixels as f32).clamp(0., 1.) * span
}

fn between(a: Rgb, b: Rgb) -> Option<Rgb> {
    const NEAR: u8 = 10;
    let gap =
        a.0.abs_diff(b.0)
            .max(a.1.abs_diff(b.1))
            .max(a.2.abs_diff(b.2));
    (gap <= NEAR).then(|| a.mix(b, 0.5))
}

fn pixel(color: Rgb) -> Rgba<u8> {
    let Rgb(r, g, b) = FLOOR.mix(color, 0.96);
    // GPUI trzyma obrazy w kolejności BGRA.
    Rgba([b, g, r, 255])
}

/// W domyślnej próbce tych wzorów kolor zależy tylko od czasu i kolumny.
const SAME_ROWS: &[SyncMode] = &[
    SyncMode::Solid,
    SyncMode::Breathe,
    SyncMode::Wave,
    SyncMode::Rainbow,
    SyncMode::Sweep,
    SyncMode::Audio,
    SyncMode::Game,
    SyncMode::Effect(Effect::Gradient),
    SyncMode::Effect(Effect::Cycle),
    SyncMode::Effect(Effect::Heartbeat),
    SyncMode::Effect(Effect::Wave),
    SyncMode::Effect(Effect::Stripes),
    SyncMode::Effect(Effect::Comet),
    SyncMode::Effect(Effect::Storm),
    SyncMode::Effect(Effect::Reactive),
    SyncMode::Effect(Effect::Volume),
];

fn draw_sample((width, height): Size, frame: &SyncFrame) -> RgbaImage {
    let p = &frame.profile;
    if p.axis != Axis::Across
        || p.route.enabled
        || p.backdrop != Backdrop::Still
        || !SAME_ROWS.contains(&p.mode)
    {
        return draw((width, height), |at| frame.at(at));
    }

    let mut row: Vec<_> = (0..width as usize + 2)
        .map(|x| {
            frame.at(Point {
                x: coordinate(x, width, WIDTH),
                y: 0.,
            })
        })
        .collect();
    let write = |bytes: &mut [u8], colors: &[Rgb]| {
        for (out, &color) in bytes.as_chunks_mut::<4>().0.iter_mut().zip(colors) {
            out.copy_from_slice(&pixel(color).0);
        }
    };
    let mut image = RgbaImage::new(width + 2, height + 2);
    let (first, rest) = image.split_at_mut(row.len() * 4);
    let mut others = rest.chunks_exact_mut(first.len());
    // Przy parzystej wysokości ostatni zapasowy wiersz nie ma sąsiada
    // poniżej. Pełny algorytm bierze tam dokładną próbkę każdej kolumny.
    if height.is_multiple_of(2) {
        write(others.next_back().unwrap(), &row);
    }
    for x in (1..row.len() - 1).step_by(2) {
        row[x] = between(row[x - 1], row[x + 1]).unwrap_or(row[x]);
    }
    write(first, &row);
    for line in others {
        line.copy_from_slice(first);
    }
    image
}

/// Obraz z zapasem jednego piksela z każdej strony. Co drugi punkt liczymy
/// zawsze. Punkt między dwoma podobnymi jest ich średnią, a cała praca idzie
/// w krawędzie, na których widać ostrość.
fn draw((width, height): Size, at: impl Fn(Point) -> Rgb) -> RgbaImage {
    let (columns, rows) = (width as usize + 2, height as usize + 2);
    let exact = |x: usize, y: usize| {
        at(Point {
            x: coordinate(x, width, WIDTH),
            y: coordinate(y, height, HEIGHT),
        })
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
        pixel(colors[y as usize * columns + x as usize])
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use ngine_core::{layout::Element, lights::Spot};

    #[test]
    fn tile_pixels_match_the_leds_at_the_same_positions_for_every_shared_effect() {
        // Każdy parzysty punkt rastra jest dokładną próbką. Siatka o bokach
        // będących potęgami dwójki nie zmienia współrzędnych po normalizacji.
        let size = (64, 32);
        let part = Element::Mousepad;
        let mut layout = Layout::default();
        layout.set_size(part, WIDTH, HEIGHT);
        let pixels: Vec<_> = (2..=size.1)
            .step_by(2)
            .flat_map(|y| (2..=size.0).step_by(2).map(move |x| (x, y)))
            .collect();
        let spots: Vec<_> = pixels
            .iter()
            .map(|&(x, y)| {
                Spot::new(
                    (x as f32 - 0.5) / size.0 as f32,
                    (y as f32 - 0.5) / size.1 as f32,
                )
            })
            .collect();
        let game = catalogue::group(catalogue::GAME, catalogue::Target::Studio);
        for (mode, _) in catalogue::catalogue().into_iter().chain(game) {
            for seconds in [0., 0.375, 1.5, 4.25] {
                let mut frame = sample(mode, seconds);
                let tile = draw_sample(size, &frame);
                frame.layout = layout.clone();
                let mut leds = Vec::new();
                frame.sample_spots_into(part, None, &spots, &mut leds);
                assert_eq!(leds.len(), pixels.len());
                for (&(x, y), led) in pixels.iter().zip(leds) {
                    // Obraz GPUI uwzględnia kolor podkładu i kolejność BGRA.
                    let Rgb(r, g, b) = FLOOR.mix(led, 0.96);
                    assert_eq!(
                        tile.get_pixel(x, y).0,
                        [b, g, r, 255],
                        "{mode:?} at {seconds}s, pixel {x},{y}"
                    );
                }
            }
        }
    }

    #[test]
    fn local_key_history_and_spectrum_tiles_match_each_key() {
        for &(effect, _) in Effect::GROUPS.iter().flat_map(|(_, group)| *group) {
            let mode = SyncMode::Effect(effect);
            if !catalogue::local_only(mode) || matches!(effect, Effect::Device | Effect::Off) {
                continue;
            }
            for seconds in [0., 0.375, 1.5, 4.25] {
                let keys = catalogue::local_sample(&palette(mode), seconds).unwrap();
                let tile = local_picture(mode, seconds, (184, 24));
                for key in ngine_core::keys::KEYS {
                    // Co drugi piksel w osi X odpowiada ćwierci klawisza.
                    let x = (key.x * 4.).round() as u32 * 2;
                    let y = u32::from(key.row) * 4 + 2;
                    let color = keys.key(key.hid).unwrap();
                    assert_eq!(*tile.get_pixel(x, y), pixel(color), "{mode:?} {}", key.name);
                }
            }
        }
    }

    #[test]
    fn repeated_rows_match_every_pixel_including_the_spare_border() {
        for &mode in SAME_ROWS {
            for time in [0., 0.37, 4.2] {
                let frame = sample(mode, time);
                for size in [(1, 1), (12, 7), (31, 16), (192, 108)] {
                    let expected = draw(size, |at| frame.at(at));
                    let actual = draw_sample(size, &frame);
                    assert_eq!(actual, expected, "{mode:?} at {time}s, {size:?}");
                }
            }
        }
    }

    #[test]
    fn vertical_wave_and_moving_background_keep_their_rows() {
        let wave = palette(SyncMode::Wave);
        for profile in [
            SyncProfile {
                axis: Axis::Up,
                ..wave
            },
            SyncProfile {
                backdrop: Backdrop::Spectrum,
                ..wave
            },
            SyncProfile {
                route: desk::Route {
                    enabled: true,
                    ..wave.route
                },
                ..wave
            },
            palette(SyncMode::Effect(Effect::Fire)),
        ] {
            let frame = SyncFrame::from_impulses(profile, Layout::default(), vec![], 370);
            let size = (64, 32);
            assert_eq!(draw_sample(size, &frame), draw(size, |at| frame.at(at)));
        }
    }

    #[test]
    fn averaged_points_never_blur_an_edge() {
        let size = (192, 108);
        for (mode, name) in catalogue::catalogue() {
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
    fn only_a_visible_moving_or_pending_tile_needs_a_redraw() {
        let reel = Reel::default();
        assert_eq!(reel.delay(true), None);
        let now = Instant::now();
        reel.0.borrow_mut().shown.push(Shown {
            mode: SyncMode::Solid,
            size: (16, 9),
            image: None,
            ordered: now,
            seen: now,
            is_waiting: true,
        });
        assert_eq!(reel.delay(true), Some(Shelf::PACE));
        reel.0.borrow_mut().shown[0].is_waiting = false;
        assert_eq!(reel.delay(true), None);
        reel.0.borrow_mut().shown[0].mode = SyncMode::Rainbow;
        assert_eq!(reel.delay(true), Some(Shelf::PACE));
        assert_eq!(reel.delay(false), Some(Shelf::CALM));
        reel.0.borrow_mut().shown[0].seen = now.checked_sub(Shelf::CALM).unwrap();
        assert_eq!(reel.delay(true), None);
        reel.0.borrow_mut().shown[0].is_waiting = true;
        assert_eq!(reel.delay(true), None);
    }

    #[test]
    fn closing_a_gallery_cancels_queued_jobs_even_while_the_canvas_is_alive() {
        let reel = Reel::default();
        let canvas = reel.clone();
        let mode = SyncMode::Wave;
        let size = (64, 32);
        let queued = Order {
            mode,
            size,
            seconds: 0.,
            draw: Box::new(|_, _| panic!("stale thumbnail rendered")),
            reply: Arc::downgrade(reel.0.borrow().reply.as_ref().unwrap()),
        };
        assert!(reel.close().is_empty());
        queued.render();
        canvas.0.borrow_mut().order(mode, size, Shelf::PACE, || {
            panic!("a closed gallery scheduled a new thumbnail")
        });
        assert_eq!(canvas.delay(true), None);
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
