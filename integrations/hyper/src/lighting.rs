//! Podświetlenie. Wspólne odczyty klawiatury, niezależne terminy raportów HID.

use std::sync::mpsc::{Receiver, RecvTimeoutError, Sender, channel};
use std::sync::{Arc, Mutex, Weak};
use std::thread;
use std::time::{Duration, Instant};

use hidapi::HidDevice;
use ngine_core::config::Rgb;
use ngine_core::desk::{RIPPLE_LIFETIME, wave};
use ngine_core::keys::Key;
use ngine_core::layout::{Element, Layout, LayoutCache};
use ngine_core::moment::{Input, Moment, Spark};
use windows::Win32::UI::Input::KeyboardAndMouse::{
    GetAsyncKeyState, GetLastInputInfo, LASTINPUTINFO,
};

use crate::devices::{Format, Kind, Lights, Paths};
use crate::hid;
use crate::protocol::Packet;

const RETRY: Duration = Duration::from_secs(2);
const SAMPLE: Duration = Duration::from_millis(16);

pub use ngine_core::lighting::{Color, Lighting, Mode};

/// Co świeci i na czym.
#[derive(Clone, Copy)]
pub struct Scene {
    pub kind: Kind,
    pub lighting: Lighting,
    pub lights: &'static Lights,
    pub paths: Paths,
    /// Uśpione urządzenie zostawiamy w spokoju.
    pub awake: bool,
    /// Wyciszony mikrofon gaśnie, tak jak robi to fabrycznie.
    pub dark: bool,
}

/// Świeci, dopóki ktoś trzyma zwrócony koniec kanału.
pub fn spawn(initial: Scene) -> Sender<Scene> {
    let (tx, rx) = channel();
    thread::spawn(move || run(initial, rx));
    tx
}

fn run(mut scene: Scene, rx: Receiver<Scene>) {
    let start = Instant::now();
    let mut input = None;
    let mut pulses = Vec::new();
    let mut frames = Frames::default();
    let mut device: Option<HidDevice> = None;
    loop {
        let wait = if scene.awake && scene.lighting.mode != Mode::Device {
            if device.is_none() {
                device = hid::open(scene.paths);
            }
            let shown = device.as_ref().and_then(|device| {
                let now = Instant::now();
                if scene.reactive() {
                    let desk = input.get_or_insert_with(shared_desk);
                    let mut keys = desk.lock().unwrap();
                    keys.sample(now, last_input, |key| {
                        key.vk != 0 && unsafe { GetAsyncKeyState(key.vk as i32) } < 0
                    });
                    pulses.clone_from(&keys.moment.presses);
                    // Jeden odczyt układu dla wszystkich urządzeń. Bez impulsów
                    // kolor spoczynkowy nie zależy od położenia diod.
                    if !pulses.is_empty() {
                        let layout = keys.layout.current();
                        if &frames.layout != layout {
                            frames.layout.clone_from(layout);
                            frames.next = Duration::ZERO;
                        }
                    }
                } else {
                    input = None;
                    pulses.clear();
                }
                // Renderowanie i zapis na USB nigdy nie blokują wspólnego zegara.
                let elapsed = now.duration_since(start);
                frames.update(&scene, elapsed, &pulses, |packet| {
                    hid::send(device, packet).is_ok()
                })
            });
            if shown.is_none() {
                device = None;
                input = None;
                frames = Frames::default();
            }
            Some(shown.unwrap_or(RETRY))
        } else {
            device = None;
            input = None;
            frames = Frames::default();
            None
        };
        let next = match wait {
            None => rx.recv().map_err(|_| RecvTimeoutError::Disconnected),
            Some(wait) => rx.recv_timeout(wait),
        };
        match next {
            Ok(new) => {
                if new.paths != scene.paths {
                    device = None;
                    frames = Frames::default();
                } else if new.lighting != scene.lighting || new.dark != scene.dark {
                    frames.next = Duration::ZERO;
                }
                scene = new;
            }
            Err(RecvTimeoutError::Timeout) => {}
            Err(RecvTimeoutError::Disconnected) => return,
        }
    }
}

impl Scene {
    fn animated(&self) -> bool {
        self.lighting.mode.animated()
            && !self.dark
            && self.lighting.brightness > 0.0
            && (!self.lights.color || self.lighting.color != [0; 3])
    }

    fn reactive(&self) -> bool {
        self.lighting.mode == Mode::Desk && self.animated()
    }

    /// Raporty D2 i D8 ustawiają kolor na stałe. Pozostałe kontrolery
    /// potrzebują odświeżania także przy nieruchomym obrazie.
    fn refresh(&self) -> Duration {
        match self.lights.format {
            Format::Radio { .. } | Format::WheelAndLogo => Duration::from_secs(5),
            _ => Duration::from_millis(50),
        }
    }
}

#[derive(Default)]
struct Frames {
    layout: Layout,
    packets: Vec<Packet>,
    next: Duration,
    refresh: Duration,
    moving: bool,
}

impl Frames {
    /// Zwraca czas do następnego odczytu lub None, gdy trzeba ponownie otworzyć HID.
    fn update(
        &mut self,
        scene: &Scene,
        now: Duration,
        events: &[Spark],
        mut send: impl FnMut(&Packet) -> bool,
    ) -> Option<Duration> {
        let moving = scene.animated() && (!scene.reactive() || !events.is_empty());
        // Po pierwszym naciśnięciu nie czekamy na podtrzymanie. Po ostatnim
        // impulsie rysujemy jeszcze raz, nawet jeśli kolejnym kolorem jest czerń.
        if self.next.is_zero() || self.moving != moving || (moving && now >= self.next) {
            let packets = render(scene, now.as_secs_f32(), events, &self.layout);
            if packets != self.packets {
                self.packets = packets;
                self.refresh = now;
            }
            self.moving = moving;
            self.next = now + scene.refresh().min(Duration::from_millis(100));
        }
        if now >= self.refresh {
            if !self.packets.iter().all(&mut send) {
                return None;
            }
            self.refresh = now + scene.refresh();
        }
        let mut wait = self.refresh - now;
        if moving {
            wait = wait.min(self.next - now);
        }
        if scene.reactive() {
            wait = wait.min(SAMPLE);
        }
        Some(wait)
    }
}

/// Ostatnie urządzenie wychodzące z trybu Biurko zwalnia również pamięć
/// naciśnięć. Nie ma osobnego wątku ani odczytów bez aktywnego odbiorcy.
fn shared_desk() -> Arc<Mutex<DeskInput>> {
    static DESK: Mutex<Weak<Mutex<DeskInput>>> = Mutex::new(Weak::new());
    let mut current = DESK.lock().unwrap();
    if let Some(input) = current.upgrade() {
        return input;
    }
    let input = Arc::new(Mutex::new(DeskInput::default()));
    *current = Arc::downgrade(&input);
    input
}

fn last_input() -> Option<u32> {
    let mut info = LASTINPUTINFO {
        cbSize: size_of::<LASTINPUTINFO>() as u32,
        dwTime: 0,
    };
    unsafe { GetLastInputInfo(&mut info) }
        .as_bool()
        .then_some(info.dwTime)
}

#[derive(Default)]
struct DeskInput {
    last: Option<Instant>,
    activity: Option<u32>,
    moment: Moment,
    layout: LayoutCache,
}

impl DeskInput {
    fn sample(
        &mut self,
        now: Instant,
        activity: impl FnOnce() -> Option<u32>,
        down: impl Fn(&Key) -> bool,
    ) {
        let elapsed = self.last.map(|last| now.saturating_duration_since(last));
        if elapsed.is_some_and(|dt| dt < SAMPLE) {
            return;
        }
        self.last = Some(now);
        // W spoczynku jedno pytanie do Windows zastępuje skan całej klawiatury.
        // Po błędzie odczytu zachowujemy zwykłe próbkowanie.
        let tick = activity();
        if tick.is_some() && self.activity == tick && self.moment.presses.is_empty() {
            return;
        }
        self.activity = tick;
        self.moment.step(
            elapsed.unwrap_or_default().as_secs_f32(),
            Input {
                down,
                click: false,
                spectrum: Vec::new(),
                cooling: 0.4,
            },
        );
        self.moment
            .presses
            .retain(|spark| spark.age < RIPPLE_LIFETIME);
    }
}

#[cfg(test)]
fn frame(scene: &Scene, t: f32) -> Vec<Packet> {
    render(scene, t, &[], &Layout::default())
}

fn render(scene: &Scene, t: f32, events: &[Spark], layout: &Layout) -> Vec<Packet> {
    let lights = scene.lights;
    let element = match scene.kind {
        Kind::Keyboard => Element::Keyboard,
        Kind::Mouse => Element::Mouse,
        Kind::Mousepad => Element::Mousepad,
        Kind::Microphone => Element::Microphone,
        Kind::Headset => Element::Headset,
    };
    let color = |led: &u8| {
        if scene.dark {
            return [0; 3];
        }
        let position = *led as f32 / 255.0;
        if scene.lighting.mode == Mode::Desk {
            let at = layout.strip(element, position);
            let [r, g, b] = if lights.color {
                scene.lighting.color
            } else {
                [255, 0, 0]
            };
            let Rgb(r, g, b) =
                wave(layout, at, events, Rgb(r, g, b)).scale(scene.lighting.brightness);
            return [r, g, b];
        }
        let phase = position * lights.wave;
        scene.lighting.at(t, phase, lights.color)
    };
    let colors: Vec<Color> = lights.leds.iter().map(color).collect();
    match lights.format {
        Format::Pages(pages) => paged(&colors, pages),
        Format::Universal { announced } => universal(&colors, announced),
        Format::Planes { bar } => {
            let bar: Vec<_> = bar.iter().map(|led| (led, color(&led[3]))).collect();
            planes(&colors, &bar)
        }
        Format::Interleaved => interleaved(&colors),
        Format::Zones => {
            let mut report = [0; 9];
            (report[0], report[1], report[8]) = (0x07, 0x0A, 0xA0);
            report[2..2 + colors.len() * 3].copy_from_slice(colors.as_flattened());
            vec![Packet::Feature(report.into())]
        }
        Format::Ring => ring(&colors),
        Format::Radio { zones } => zones
            .iter()
            .zip(&colors)
            .map(|(zone, [r, g, b])| {
                let report = [0, 0xD2, *zone, 0, 8, *r, *g, *b, *r, *g, *b, 100];
                Packet::Output(report.into())
            })
            .collect(),
        Format::WheelAndLogo => {
            let mut report = vec![0, 0xD8, 0, 0, 6];
            report.extend(colors.as_flattened());
            report.push(100);
            vec![Packet::Output(report)]
        }
    }
}

/// Zapowiedź, a potem strony po 16 diod. Bajt 0 to numer raportu (0),
/// właściwy pakiet ma 64 bajty.
fn paged(colors: &[Color], pages: u8) -> Vec<Packet> {
    let mut header = vec![0; 65];
    header[1] = 0x04;
    header[2] = 0xF2;
    header[9] = pages;
    let mut out = vec![Packet::Feature(header)];
    let mut leds = colors.iter();
    for _ in 0..pages {
        let mut page = vec![0; 65];
        for (slot, color) in page[1..]
            .as_chunks_mut::<4>()
            .0
            .iter_mut()
            .zip(leds.by_ref().take(16))
        {
            slot[0] = 0x81;
            slot[1..].copy_from_slice(color);
        }
        out.push(Packet::Feature(page));
    }
    out
}

/// Zapowiedź liczby pakietów, a potem kolory po 20 diod.
fn universal(colors: &[Color], announced: bool) -> Vec<Packet> {
    let packets = colors.chunks(20);
    let mut out = vec![];
    if announced {
        out.push(Packet::Output(vec![0x44, 0x01, packets.len() as u8]));
    }
    out.extend(packets.enumerate().map(|(index, colors)| {
        let mut packet = vec![0x44, 0x02, index as u8, 0];
        packet.extend(colors.as_flattened());
        Packet::Output(packet)
    }));
    out
}

/// Osobny raport na czerwień, zieleń i niebieski, a na końcu pasek, w którym
/// każda dioda ma swoje trzy miejsca.
fn planes(colors: &[Color], bar: &[(&[u8; 4], Color)]) -> Vec<Packet> {
    let report = |channel: u8, values: Vec<u8>| {
        let mut report = vec![0x07, 0x16, channel, 0xA0, 0, 0, 0, 0];
        report.extend(values);
        Packet::Feature(report)
    };
    let mut out: Vec<Packet> = (0..3)
        .map(|part| report(part as u8 + 1, colors.iter().map(|c| c[part]).collect()))
        .collect();
    if !bar.is_empty() {
        let mut values = vec![0; 144];
        for (places, color) in bar {
            for (place, value) in places.iter().zip(color) {
                values[*place as usize] = *value;
            }
        }
        out.push(report(4, values));
    }
    out
}

/// 16 diod: najpierw zieleń wszystkich, potem czerwień, potem niebieski.
fn interleaved(colors: &[Color]) -> Vec<Packet> {
    let mut data = vec![];
    for row in colors.chunks(16) {
        for part in [1, 0, 2] {
            data.extend((0..16).map(|led| row.get(led).map_or(0, |color| color[part])));
        }
    }
    data.resize(380, 0);
    data.chunks(60)
        .enumerate()
        .map(|(index, values)| {
            let mut report = vec![0, 0xA2, index as u8, 0, values.len() as u8];
            report.extend(values);
            Packet::Output(report)
        })
        .collect()
}

fn ring(colors: &[Color]) -> Vec<Packet> {
    let mut report = vec![0; 0x6F];
    (report[0], report[1], report[3]) = (0x07, 0x14, 0xA0);
    let (around, logo) = colors.split_at(32);
    for (led, color) in around.iter().enumerate() {
        for (part, value) in color.iter().enumerate() {
            report[8 + part * 32 + led] = *value;
        }
    }
    report[0x6C..].copy_from_slice(logo.as_flattened());
    vec![Packet::Feature(report)]
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::models::MODELS;
    use crate::protocol::named;
    use ngine_core::desk::WAVE_SPEED;

    fn scene(name: &str, mode: Mode) -> Scene {
        Scene {
            kind: named(name).kind,
            lighting: Lighting {
                mode,
                brightness: 0.5,
                speed: 0.5,
                color: [200, 100, 0],
            },
            lights: named(name).lights.as_ref().unwrap(),
            paths: &[],
            awake: true,
            dark: false,
        }
    }

    fn solid(name: &str) -> Vec<Vec<u8>> {
        sent(&scene(name, Mode::Solid), 0.0)
    }

    fn sent(scene: &Scene, t: f32) -> Vec<Vec<u8>> {
        let bytes = |packet| match packet {
            Packet::Output(bytes) | Packet::Feature(bytes) => bytes,
            other => panic!("{other:?}"),
        };
        frame(scene, t).into_iter().map(bytes).collect()
    }

    #[test]
    fn desk_samples_once_for_all_devices_and_skips_scans_when_idle() {
        let a = shared_desk();
        let b = shared_desk();
        assert!(Arc::ptr_eq(&a, &b));
        let now = Instant::now();
        let mut input = a.lock().unwrap();
        input.sample(now, || Some(1), |_| false);
        input.sample(now + SAMPLE, || Some(1), |_| panic!("idle scan"));
        input.sample(now + SAMPLE * 2, || Some(2), |key| key.hid == 26);
        assert_eq!(input.moment.presses.len(), 1);
        drop(input);
        b.lock().unwrap().sample(
            now + SAMPLE * 2,
            || panic!("duplicate poll"),
            |_| panic!("duplicate scan"),
        );
        drop((a, b));
        assert!(shared_desk().lock().unwrap().moment.presses.is_empty());
    }

    #[test]
    fn desk_stops_scanning_when_the_last_wave_has_passed() {
        let mut input = DeskInput::default();
        let now = Instant::now();
        input.sample(now, || Some(1), |key| key.hid == 26);
        assert_eq!(input.moment.presses.len(), 1);
        let end = now + Duration::from_secs_f32(RIPPLE_LIFETIME);
        input.sample(end, || Some(2), |_| false);
        assert!(input.moment.presses.is_empty());
        input.sample(end + SAMPLE, || Some(2), |_| panic!("idle scan"));
    }

    #[test]
    fn desk_mouse_follows_the_shared_wave_then_restores_its_idle_frame() {
        let scene = scene("Pulsefire Dart", Mode::Desk);
        let mut frames = Frames::default();
        let mut sent = Vec::new();
        let mut update = |ms, events: &[Spark]| {
            sent.clear();
            frames
                .update(&scene, Duration::from_millis(ms), events, |packet| {
                    sent.push(packet.clone());
                    true
                })
                .unwrap();
            sent.clone()
        };
        let resting = update(0, &[]);
        assert_eq!(resting.len(), 2);
        assert!(update(200, &[]).is_empty());
        let w = Spark {
            x: 3.0,
            y: 2.0,
            age: 0.0,
            seed: 1,
        };
        assert!(update(300, &[w]).is_empty());
        let hit = Spark {
            age: 23.0 / WAVE_SPEED,
            ..w
        };
        let lit = update(1121, &[hit]);
        assert_eq!(lit, render(&scene, 0.0, &[hit], &Layout::default()));
        assert_ne!(lit, resting);
        assert_eq!(update(1137, &[]), resting);
        assert!(update(6136, &[]).is_empty());
        assert_eq!(update(6137, &[]), resting);
    }

    #[test]
    fn desk_uses_the_moved_mouse_position_for_hid_colors() {
        let scene = scene("Pulsefire Dart", Mode::Desk);
        let mut layout = Layout::default();
        let early = Spark {
            x: 3.0,
            y: 2.0,
            age: 12.0 / WAVE_SPEED,
            seed: 1,
        };
        let resting = frame(&scene, 0.0);
        assert_eq!(render(&scene, 0.0, &[early], &layout), resting);
        layout.move_to(Element::Mouse, 34.0, 25.0);
        assert_ne!(render(&scene, 0.0, &[early], &layout), resting);
    }

    #[test]
    fn muted_desk_and_zero_brightness_stop_polling_and_send_black() {
        for mut scene in [
            scene("DuoCast", Mode::Desk),
            scene("Pulsefire Dart", Mode::Desk),
        ] {
            let mut frames = Frames::default();
            let element = if scene.kind == Kind::Microphone {
                Element::Microphone
            } else {
                Element::Mouse
            };
            let source = frames.layout.keyboard(3.0, 2.0);
            let target = frames
                .layout
                .strip(element, scene.lights.leds[0] as f32 / 255.0);
            let spark = Spark {
                x: 3.0,
                y: 2.0,
                age: (target.x - source.x).hypot(target.y - source.y) / WAVE_SPEED,
                seed: 1,
            };
            frames
                .update(&scene, Duration::ZERO, &[spark], |_| true)
                .unwrap();
            if scene.kind == Kind::Microphone {
                scene.dark = true;
            } else {
                scene.lighting.brightness = 0.0;
            }
            assert!(!scene.reactive());
            let mut sent = Vec::new();
            let wait = frames.update(&scene, SAMPLE, &[], |packet| {
                sent.push(packet.clone());
                true
            });
            assert_eq!(wait, Some(scene.refresh()));
            scene.dark = true;
            assert_eq!(sent, frame(&scene, 0.0));
        }
    }

    #[test]
    fn streaming_leds_keep_the_idle_color_and_report_send_failures() {
        let scene = scene("Alloy Origins", Mode::Desk);
        let mut frames = Frames::default();
        assert_eq!(
            frames.update(&scene, Duration::ZERO, &[], |_| true),
            Some(SAMPLE)
        );
        assert_eq!(
            frames.update(&scene, SAMPLE, &[], |_| panic!("early refresh")),
            Some(SAMPLE)
        );
        assert_eq!(frames.update(&scene, scene.refresh(), &[], |_| false), None);
    }

    #[test]
    fn red_only_microphone_ignores_the_color() {
        let reports = solid("QuadCast 2");
        assert_eq!(reports.len(), 2);
        assert_eq!(reports[0][..10], [0, 0x04, 0xF2, 0, 0, 0, 0, 0, 0, 0x01]);
        assert_eq!(reports[1][..10], [0, 0x81, 128, 0, 0, 0x81, 128, 0, 0, 0]);
    }

    #[test]
    fn color_microphones_show_the_color() {
        for name in ["QuadCast S", "DuoCast"] {
            assert_eq!(
                solid(name)[1][..10],
                [0, 0x81, 100, 50, 0, 0x81, 100, 50, 0, 0]
            );
        }
    }

    /// W QuadCast 2 pierwsza jest strefa dolna, w pozostałych górna.
    #[test]
    fn wave_runs_the_same_way_on_every_microphone() {
        let upper = |name: &str, zone: usize| {
            let t = 0.4;
            let scene = scene(name, Mode::Wave);
            let report = &sent(&scene, t)[1];
            let phase = 0.0;
            assert_eq!(
                report[2 + zone * 4],
                scene.lighting.at(t, phase, scene.lights.color)[0]
            );
        };
        upper("QuadCast 2", 1);
        upper("QuadCast S", 0);
        upper("DuoCast", 0);
    }

    #[test]
    fn universal_covers_every_led_once() {
        let packets = solid("QuadCast 2 S");
        assert_eq!(packets.len(), 7);
        assert_eq!(packets[0], [0x44, 0x01, 6]);
        assert_eq!(packets[1][..7], [0x44, 0x02, 0, 0, 100, 50, 0]);
        // W ostatnim pakiecie zostaje 8 diod.
        assert_eq!(packets[6][..3], [0x44, 0x02, 5]);
        assert_eq!(packets[6].len(), 4 + 8 * 3);
    }

    #[test]
    fn first_haste_2_wireless_gets_no_announcement() {
        let old = MODELS
            .iter()
            .find(|m| m.name == "Pulsefire Haste 2 Wireless" && m.firmware.contains(&0x1109))
            .unwrap();
        let scene = Scene {
            lights: old.lights.as_ref().unwrap(),
            ..scene("Pulsefire Haste 2", Mode::Solid)
        };
        assert_eq!(sent(&scene, 0.0), [[0x44, 0x02, 0, 0, 100, 50, 0]]);
        assert_eq!(solid("Pulsefire Haste 2").len(), 2);
    }

    #[test]
    fn keyboards_send_whole_pages() {
        let origins = solid("Alloy Origins");
        assert_eq!(origins.len(), 10);
        assert_eq!(origins[0][9], 9);
        assert_eq!(origins[9][61..], [0x81, 100, 50, 0]);
        assert_eq!(solid("Alloy Origins 60").len(), 6);

        let haste = solid("Pulsefire Haste");
        assert_eq!(haste[1][..6], [0, 0x81, 100, 50, 0, 0]);
        assert!(haste[2].iter().all(|byte| *byte == 0));
    }

    #[test]
    fn origins_core_interleaves_green_red_blue() {
        let packets = solid("Alloy Origins Core");
        assert_eq!(packets.len(), 7);
        assert_eq!(packets[0][..6], [0, 0xA2, 0, 0, 60, 50]);
        assert_eq!(packets[0][5 + 16], 100);
        assert_eq!(packets[0][5 + 32], 0);
        assert_eq!(packets[6][..5], [0, 0xA2, 6, 0, 20]);
        assert_eq!(packets[6].len(), 25);
    }

    #[test]
    fn older_keyboards_split_the_colors() {
        let elite = solid("Alloy Elite RGB");
        assert_eq!(elite.len(), 4);
        assert_eq!(elite[0][..9], [0x07, 0x16, 1, 0xA0, 0, 0, 0, 0, 100]);
        assert_eq!(elite[1][8], 50);
        // Pasek: pierwsza dioda ma czerwień pod 0, zieleń pod 33.
        assert_eq!((elite[3][2], elite[3][8], elite[3][8 + 33]), (4, 100, 50));
        assert_eq!(solid("Alloy FPS RGB").len(), 3);
    }

    #[test]
    fn older_mice() {
        assert_eq!(
            solid("Pulsefire Raid"),
            [[0x07, 0x0A, 100, 50, 0, 100, 50, 0, 0xA0]]
        );
        assert_eq!(
            solid("Pulsefire Core"),
            [[0x07, 0x0A, 100, 50, 0, 0, 0, 0, 0xA0]]
        );
        let surge = &solid("Pulsefire Surge")[0];
        assert_eq!(surge[..4], [0x07, 0x14, 0, 0xA0]);
        assert_eq!((surge[0x08], surge[0x28], surge[0x48]), (100, 50, 0));
        assert_eq!(surge[0x6C..], [100, 50, 0]);
        assert_eq!(
            solid("Pulsefire Dart")[1],
            [0, 0xD2, 0x10, 0, 8, 100, 50, 0, 100, 50, 0, 100]
        );
    }

    #[test]
    fn muted_or_disabled_lights_are_dark() {
        let muted = Scene {
            dark: true,
            ..scene("DuoCast", Mode::Solid)
        };
        for scene in [muted, scene("DuoCast", Mode::Off)] {
            assert_eq!(sent(&scene, 1.0)[1][..6], [0, 0x81, 0, 0, 0, 0x81]);
        }
    }

    #[test]
    fn animations_never_exceed_brightness() {
        for mode in [Mode::Breathe, Mode::Wave] {
            let lighting = scene("DuoCast", mode).lighting;
            for step in 0..200 {
                let color = lighting.at(step as f32 * 0.05, 0.5, true);
                assert!(color[0] <= 100 && color[1] <= 50, "{mode:?} {color:?}");
            }
        }
    }

    /// Klatka musi się zmieścić w raporcie: 64 bajty danych, a w starszych
    /// urządzeniach z raportem 7 aż 263.
    #[test]
    fn frames_fit_in_reports() {
        for model in MODELS.iter().filter(|m| m.lights.is_some()) {
            for report in solid(model.name) {
                let room = if report[0] == 7 { 264 } else { 65 };
                assert!(report.len() <= room, "{} {}", model.name, report.len());
            }
        }
    }
}
