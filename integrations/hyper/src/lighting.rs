//! Podświetlenie. Wspólne impulsy z biurka, niezależne terminy raportów HID.

use std::sync::Arc;
use std::sync::mpsc::{Receiver, RecvTimeoutError, Sender, TryRecvError, channel};
use std::thread;
use std::time::{Duration, Instant};

use ngine_core::config::{Rgb, Tint};
use ngine_core::desk::{
    DeskInput, Impulse, Point, RIPPLE_LIFETIME, SyncClock, SyncFrame, SyncProfile, ripple,
};
use ngine_core::hid::HidDevice;
use ngine_core::layout::{Element, Layout, LayoutCache};

use crate::devices::{Format, Kind, Lights};
use crate::hid;
use crate::protocol::Packet;

const RETRY: Duration = Duration::from_secs(2);
const SAMPLE: Duration = Duration::from_millis(16);

pub use ngine_core::lighting::{Color, Lighting, Mode};

/// Lokalna paleta i opcjonalny podział diod na dwie grupy jasności.
/// Oryginalna paleta zachowuje osobny kolor każdej włączonej strefy.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Zones {
    pub enabled: bool,
    pub tint: Tint,
    pub second: Color,
    pub levels: [u8; 2],
}

impl Default for Zones {
    fn default() -> Self {
        Self {
            enabled: false,
            tint: Tint::Original,
            second: [0, 140, 255],
            levels: [100; 2],
        }
    }
}

impl Zones {
    /// Jedna nieruchoma dioda może pokazać mieszankę, ale nie dwie połówki.
    pub fn for_mode(mut self, mode: Mode, single: bool) -> Self {
        if single && mode == Mode::Solid && self.tint == Tint::Dual {
            self.tint = Tint::Gradient;
        }
        self
    }

    /// Położenie pozostaje ciągłe w obu strefach, także na granicy gradientu.
    pub fn apply(self, mut light: Lighting, position: f32, phase: f32) -> Lighting {
        let zone = usize::from(position >= 0.5);
        if self.tint == Tint::Original {
            if self.enabled && zone == 1 {
                light.color = self.second;
            }
        } else {
            let phase = match light.mode {
                Mode::Solid => Tint::fixed_phase(position),
                // Kolejne szczyty oddechu pokazują na zmianę oba kolory.
                Mode::Breathe => (phase * 0.5 + 0.25).fract(),
                _ => phase.fract(),
            };
            let [r, g, b] = self.second;
            let (primary, _) = light.palette(true);
            let (Rgb(r, g, b), _) = self.tint.colors(primary, Rgb(r, g, b), position, phase);
            light.color = [r, g, b];
        }
        if self.enabled {
            light.brightness *= self.levels[zone] as f32 / 100.;
        }
        light
    }
}

impl Lights {
    pub fn split(&self) -> bool {
        self.leds.iter().any(|&p| p < 128) && self.leds.iter().any(|&p| p >= 128)
    }
}

/// Co świeci i na czym.
#[derive(Clone, Copy)]
pub struct Scene {
    pub kind: Kind,
    pub lighting: Lighting,
    pub zones: Zones,
    /// Nakładka z huba nie nadpisuje lokalnego profilu urządzenia.
    pub shared: Option<SyncProfile>,
    pub lights: &'static Lights,
    /// Uśpione urządzenie zostawiamy w spokoju.
    pub awake: bool,
    /// Wyciszony mikrofon gaśnie, tak jak robi to fabrycznie.
    pub dark: bool,
}

/// Świeci, dopóki ktoś trzyma zwrócony koniec kanału.
pub fn spawn(target: hid::Target, initial: Scene) -> Sender<Scene> {
    let (tx, rx) = channel();
    thread::spawn(move || run(target, initial, rx));
    tx
}

fn run(target: hid::Target, mut scene: Scene, rx: Receiver<Scene>) {
    let start = Instant::now();
    let mut input: Option<DeskInput> = None;
    let mut layout = LayoutCache::default();
    let mut clock: Option<SyncClock> = None;
    let reset = || Frames {
        instance: Some(target.instance.clone()),
        ..Default::default()
    };
    let mut frames = reset();
    let mut device: Option<HidDevice> = None;
    let mut pending = scene;
    while target.alive() {
        let Some(new) = latest_scene(pending, &rx) else {
            return;
        };
        frames.change_scene(&scene, &new);
        scene = new;
        let wait = if scene.awake && scene.active() {
            if device.is_none() {
                device = target.open_lights();
            }
            let shown = device.as_ref().and_then(|device| {
                let now = Instant::now();
                let pulses = if scene.shared.is_none() && scene.reactive() {
                    let current = layout.current();
                    if &frames.layout != current {
                        frames.layout.clone_from(current);
                        frames.next = Duration::ZERO;
                    }
                    let mut events = input.get_or_insert_default().sample(current);
                    events.retain(|event| event.age < RIPPLE_LIFETIME);
                    events
                } else {
                    input = None;
                    Vec::new()
                };
                if let Some(profile) = scene.shared.filter(|_| !scene.dark) {
                    let clock = clock.get_or_insert_default();
                    let frame = clock.frame_for(profile);
                    let element = ngine_ui::DeviceKind::from(scene.kind).art();
                    // Zegar może zauważyć ukrycie myszy tuż przed panelem.
                    // Do otrzymania lokalnej sceny wstrzymujemy raporty USB.
                    if !frames.accept_frame(frame, element) {
                        return Some(Duration::from_millis(250));
                    }
                } else {
                    clock = None;
                    frames.shared = None;
                }
                // Renderowanie i zapis na USB nigdy nie blokują wspólnego zegara.
                let elapsed = now.duration_since(start);
                let _exclusive = target.exclusive();
                frames.update(&scene, elapsed, &pulses, |packet| {
                    target.alive() && hid::send(device, packet).is_ok()
                })
            });
            if shown.is_none() {
                device = None;
                input = None;
                clock = None;
                frames = reset();
            }
            Some(shown.unwrap_or(RETRY))
        } else {
            device = None;
            input = None;
            clock = None;
            frames = reset();
            None
        };
        let next = match wait {
            None => rx.recv().map_err(|_| RecvTimeoutError::Disconnected),
            Some(wait) => rx.recv_timeout(wait),
        };
        match next {
            Ok(new) => pending = new,
            Err(RecvTimeoutError::Timeout) => pending = scene,
            Err(RecvTimeoutError::Disconnected) => return,
        }
    }
}

/// Zmiany suwaków mogą nadejść szybciej niż raporty HID. Po przejściu
/// na tryb urządzenia nadawca znika – zaległych klatek już nie wysyłamy.
fn latest_scene(mut pending: Scene, rx: &Receiver<Scene>) -> Option<Scene> {
    loop {
        match rx.try_recv() {
            Ok(scene) => pending = scene,
            Err(TryRecvError::Empty) => return Some(pending),
            Err(TryRecvError::Disconnected) => return None,
        }
    }
}

impl Scene {
    pub fn active(&self) -> bool {
        self.shared.is_some() || self.lighting.mode != Mode::Device
    }

    fn animated(&self) -> bool {
        if let Some(profile) = self.shared {
            return !self.dark && profile.animated() && profile.brightness > 0.0;
        }
        let light = self.lighting;
        if !light.mode.animated() || self.dark || light.brightness <= 0. {
            return false;
        }
        let visible = |zone: usize| !self.zones.enabled || self.zones.levels[zone] > 0;
        if !self.lights.color {
            return visible(0) || visible(1);
        }
        let primary = light.color != light.background;
        let secondary = self.zones.second != light.background;
        if self.zones.tint != Tint::Original {
            (visible(0) || visible(1)) && (primary || secondary)
        } else {
            (visible(0) && primary) || (self.zones.enabled && visible(1) && secondary)
        }
    }

    fn reactive(&self) -> bool {
        let desk = self
            .shared
            .map_or(self.lighting.mode == Mode::Desk, |p| p.mode.reactive());
        desk && self.animated()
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
    instance: Option<Arc<str>>,
    layout: Layout,
    shared: Option<SyncFrame>,
    packets: Vec<Packet>,
    next: Duration,
    refresh: Duration,
    moving: bool,
}

impl Frames {
    fn accept_frame(&mut self, frame: SyncFrame, element: Element) -> bool {
        if !frame.layout.includes(element, self.instance.as_deref()) {
            return false;
        }
        // Gradient nie ma własnego zegara animacji. Zmiana geometrii jest
        // dla niego takim samym powodem przeliczenia kolorów jak zmiana profilu.
        if !frame.profile.animated()
            && self
                .shared
                .as_ref()
                .is_some_and(|old| old.layout != frame.layout)
        {
            self.next = Duration::ZERO;
        }
        self.shared = Some(frame);
        true
    }

    fn change_scene(&mut self, old: &Scene, new: &Scene) {
        if old.shared != new.shared
            || old.lighting != new.lighting
            || old.zones != new.zones
            || old.dark != new.dark
        {
            self.next = Duration::ZERO;
            self.shared = None;
        }
    }

    /// Zwraca czas do następnego odczytu lub None, gdy trzeba ponownie otworzyć HID.
    fn update(
        &mut self,
        scene: &Scene,
        now: Duration,
        events: &[Impulse],
        mut send: impl FnMut(&Packet) -> bool,
    ) -> Option<Duration> {
        let events = self
            .shared
            .as_ref()
            .map_or(events, |frame| frame.events.as_slice());
        let backdrop = scene
            .shared
            .is_some_and(|p| p.backdrop.animated() && p.background_brightness > 0.);
        let moving = scene.animated() && (backdrop || !scene.reactive() || !events.is_empty());
        // Po pierwszym naciśnięciu nie czekamy na podtrzymanie. Po ostatnim
        // impulsie rysujemy jeszcze raz, nawet jeśli kolejnym kolorem jest czerń.
        if self.next.is_zero() || self.moving != moving || (moving && now >= self.next) {
            let packets = render_with_sync(
                scene,
                now.as_secs_f32(),
                events,
                &self.layout,
                self.shared.as_ref(),
                self.instance.as_deref(),
            );
            if packets != self.packets {
                // D2 adresuje każdą strefę osobno. Pozostałe formaty składają
                // się z całych stron, które zawsze muszą dotrzeć razem.
                let per_zone = matches!(scene.lights.format, Format::Radio { .. })
                    && now < self.refresh
                    && packets.len() == self.packets.len();
                if per_zone {
                    let mut all_changed = true;
                    for (packet, old) in packets.iter().zip(&self.packets) {
                        if packet == old {
                            all_changed = false;
                        } else if !send(packet) {
                            return None;
                        }
                    }
                    if all_changed {
                        self.refresh = now + scene.refresh();
                    }
                } else {
                    self.refresh = now;
                }
                self.packets = packets;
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

#[cfg(test)]
fn frame(scene: &Scene, t: f32) -> Vec<Packet> {
    render(scene, t, &[], &Layout::default())
}

#[cfg(test)]
fn render(scene: &Scene, t: f32, events: &[Impulse], layout: &Layout) -> Vec<Packet> {
    render_with_sync(scene, t, events, layout, None, None)
}

fn render_with_sync(
    scene: &Scene,
    t: f32,
    events: &[Impulse],
    layout: &Layout,
    shared: Option<&SyncFrame>,
    instance: Option<&str>,
) -> Vec<Packet> {
    let lights = scene.lights;
    let element = ngine_ui::DeviceKind::from(scene.kind).art();
    let single = lights.leds.len() == 1;
    let zones = scene.zones.for_mode(scene.lighting.mode, single);
    let cycles = if scene.lighting.mode == Mode::Desk && events.is_empty() {
        0.
    } else {
        t / scene.lighting.period()
    };
    let color = |index: usize, led: &u8| {
        if scene.dark {
            return [0; 3];
        }
        let position = *led as f32 / 255.0;
        if let Some(frame) = shared {
            let at = led_point(&frame.layout, element, instance, lights, index, position);
            let Rgb(r, g, b) = frame.at(at);
            // QuadCast 2 ma tylko czerwone diody. Pokazujemy intensywność
            // każdego koloru, także gdy fala jest np. całkiem niebieska.
            return if lights.color {
                [r, g, b]
            } else {
                [r.max(g).max(b), 0, 0]
            };
        }
        // Pozycja z mapy uwzględnia odwróconą kolejność stref QuadCast 2
        // oraz kolejne kolumny prowadzone wężykiem w QuadCast 2 S.
        let local = zones.apply(scene.lighting, if single { 0.5 } else { position }, cycles);
        if local.mode == Mode::Desk {
            let at = led_point(layout, element, instance, lights, index, position);
            let (effect, background) = local.palette(lights.color);
            let Rgb(r, g, b) = ripple(at, events, effect, background).scale(local.brightness);
            return [r, g, b];
        }
        let phase = position * lights.wave;
        local.at(t, phase, lights.color)
    };
    let colors: Vec<Color> = lights
        .leds
        .iter()
        .enumerate()
        .map(|(i, led)| color(i, led))
        .collect();
    match lights.format {
        Format::Pages(pages) => paged(&colors, pages),
        Format::Universal { announced } => universal(&colors, announced),
        Format::Origins2 { pages } => origins_2(&colors, pages),
        Format::Dock => {
            let mut packets = universal(&colors, false);
            packets.push(Packet::Output(vec![0x44, 0x01, packets.len() as u8]));
            packets
        }
        Format::Planes { bar } => {
            let bar: Vec<_> = bar.iter().map(|led| (led, color(0, &led[3]))).collect();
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

/// Przybliżone położenie fizyczne dla układów, w których jedna składowa
/// nie wystarcza do rozróżnienia diod. Nie zmieniamy kolejności raportów.
fn led_point(
    layout: &Layout,
    element: Element,
    instance: Option<&str>,
    lights: &Lights,
    index: usize,
    position: f32,
) -> Point {
    match (element, lights.format) {
        (Element::Mouse, Format::Ring) if index < 32 => {
            // Pulsefire Surge ma 32 diody na obwodzie i osobne logo.
            let angle = std::f32::consts::TAU * position;
            layout.instance_point(
                element,
                instance,
                0.5 + 0.5 * angle.sin(),
                0.5 - 0.5 * angle.cos(),
            )
        }
        (Element::Microphone, Format::Universal { .. }) if lights.leds.len() == 108 => {
            // QuadCast 2 S ma 12 kolumn po 9 diod. Pozycja z mapy zawiera
            // już naprzemienny kierunek prowadzenia kolejnych kolumn.
            let column = index / 9;
            layout.instance_point(element, instance, (column as f32 + 0.5) / 12.0, position)
        }
        _ => layout.instance_strip(element, instance, position),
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

/// Nowsze klawiatury spodziewają się stałej zapowiedzi `44 01 04`.
fn origins_2(colors: &[Color], pages: u8) -> Vec<Packet> {
    let mut colors = colors.to_vec();
    colors.resize(usize::from(pages) * 20, [0; 3]);
    let mut packets = universal(&colors, false);
    packets.insert(0, Packet::Output(vec![0x44, 0x01, 0x04]));
    packets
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
    use ngine_core::desk::SyncMode;
    use ngine_core::desk::WAVE_SPEED;

    fn scene(name: &str, mode: Mode) -> Scene {
        Scene {
            kind: named(name).kind,
            zones: Zones::default(),
            shared: None,
            lighting: Lighting {
                mode,
                brightness: 0.5,
                speed: 0.5,
                color: [200, 100, 0],
                background: [0; 3],
            },
            lights: named(name).lights.as_ref().unwrap(),
            awake: true,
            dark: false,
        }
    }

    fn solid(name: &str) -> Vec<Vec<u8>> {
        sent(&scene(name, Mode::Solid), 0.0)
    }

    #[test]
    fn release_discards_queued_colors_instead_of_replaying_them() {
        let (tx, rx) = channel();
        let mut light = scene("DuoCast", Mode::Solid);
        tx.send(light).unwrap();
        light.lighting.mode = Mode::Wave;
        tx.send(light).unwrap();
        assert_eq!(latest_scene(light, &rx).unwrap().lighting.mode, Mode::Wave);
        tx.send(light).unwrap();
        drop(tx);
        assert!(latest_scene(light, &rx).is_none());
    }

    #[test]
    fn new_formats_frame_their_pages_as_documented() {
        let starts = |name| -> Vec<Vec<u8>> {
            let packets = solid(name);
            packets.iter().map(|packet| packet[..3].to_vec()).collect()
        };
        assert_eq!(starts("Eve 1800"), [[0x44, 1, 4], [0x44, 2, 0]]);
        assert_eq!(
            starts("Origins 2 65"),
            [
                [0x44, 1, 4],
                [0x44, 2, 0],
                [0x44, 2, 1],
                [0x44, 2, 2],
                [0x44, 2, 3]
            ]
        );
        assert_eq!(
            starts("Cloud Alpha 2 Wireless"),
            [[0x44, 2, 0], [0x44, 2, 1], [0x44, 1, 2]]
        );
    }

    #[test]
    fn shared_solid_returns_to_local_color_before_radio_refresh() {
        let local = scene("Pulsefire Dart", Mode::Solid);
        let profile = SyncProfile {
            enabled: true,
            mode: SyncMode::Solid,
            color: Rgb(0, 0, 255),
            brightness: 1.0,
            ..Default::default()
        };
        let global = Scene {
            shared: Some(profile),
            ..local
        };
        let mut frames = Frames {
            shared: Some(SyncFrame::new(profile, Layout::default(), vec![], 0)),
            ..Default::default()
        };
        frames
            .update(&global, Duration::ZERO, &[], |_| true)
            .unwrap();
        assert_ne!(frames.packets, frame(&local, 0.0));
        frames.change_scene(&global, &local);
        let mut sent = vec![];
        frames
            .update(&local, SAMPLE, &[], |packet| {
                sent.push(packet.clone());
                true
            })
            .unwrap();
        assert_eq!(sent, frame(&local, 0.0));
    }

    #[test]
    fn radio_updates_changed_zone_only_then_refreshes_both() {
        let local = scene("Pulsefire Dart", Mode::Solid);
        let expected = frame(&local, 0.0);
        let mut frames = Frames::default();
        frames
            .update(&local, Duration::ZERO, &[], |_| true)
            .unwrap();
        frames.packets[0] = expected[1].clone();
        frames.next = Duration::ZERO;
        let mut sent = vec![];
        for now in [SAMPLE, local.refresh()] {
            frames
                .update(&local, now, &[], |packet| {
                    sent.push(packet.clone());
                    true
                })
                .unwrap();
        }
        assert_eq!(sent[0], expected[0]);
        assert_eq!(sent[1..], expected);
    }

    #[test]
    fn shared_2d_distinguishes_ring_sides_and_microphone_columns() {
        let layout = Layout::default();
        for (name, element, a, b) in [
            ("Pulsefire Surge", Element::Mouse, 8, 24),
            ("QuadCast 2 S", Element::Microphone, 0, 18),
        ] {
            let lights = scene(name, Mode::Device).lights;
            let at = |i: usize| {
                led_point(
                    &layout,
                    element,
                    None,
                    lights,
                    i,
                    lights.leds[i] as f32 / 255.0,
                )
            };
            assert_ne!(at(a).x, at(b).x);
        }
    }

    fn sent(scene: &Scene, t: f32) -> Vec<Vec<u8>> {
        let bytes = |packet| match packet {
            Packet::Output(bytes) | Packet::Feature(bytes) => bytes,
            other => panic!("{other:?}"),
        };
        frame(scene, t).into_iter().map(bytes).collect()
    }

    #[test]
    fn mouse_click_reaches_duocast_without_keyboard_in_local_and_shared_desk() {
        let scene = scene("DuoCast", Mode::Desk);
        let mut layout = Layout::default();
        layout.set_visible(Element::Keyboard, false);
        layout.set_visible(Element::Microphone, true);
        let origin = DeskInput::first_mouse(&layout).unwrap();
        let target = layout.strip(Element::Microphone, scene.lights.leds[0] as f32 / 255.);
        let start = Impulse { origin, age: 0. };
        let arrival = Impulse {
            origin,
            age: (target.x - origin.x).hypot(target.y - origin.y) / WAVE_SPEED,
        };
        let idle = render(&scene, 0., &[], &layout);
        assert_eq!(render(&scene, 0., &[start], &layout), idle);
        let hit = render(&scene, 0., &[arrival], &layout);
        let Packet::Feature(page) = &hit[1] else {
            panic!()
        };
        assert_eq!(page[2..5], [100, 50, 0]);
        let profile = SyncProfile {
            enabled: true,
            mode: SyncMode::Desk,
            color: Rgb(200, 100, 0),
            brightness: 0.5,
            ..Default::default()
        };
        let shared = SyncFrame::from_impulses(profile, layout.clone(), vec![arrival], 0);
        assert_eq!(
            render_with_sync(&scene, 0., &[], &layout, Some(&shared), None),
            hit
        );
    }

    #[test]
    fn desk_and_breathing_use_local_background_even_with_black_foreground() {
        for mode in [Mode::Desk, Mode::Breathe, Mode::Wave] {
            let mut scene = scene("Pulsefire Raid", mode);
            scene.lighting.color = [0; 3];
            scene.lighting.background = [50, 80, 120];
            assert!(scene.animated());
            let preview = scene.lighting.preview(0.0, true);
            let first = &sent(&scene, 0.)[0][2..5];
            assert_eq!(first, [25, 40, 60]);
            assert_eq!(first, [preview.0, preview.1, preview.2]);
            scene.dark = true;
            assert_eq!(&sent(&scene, 0.)[0][2..5], [0; 3]);
        }
    }

    #[test]
    fn desk_mouse_follows_the_shared_wave_then_restores_its_idle_frame() {
        let scene = scene("Pulsefire Dart", Mode::Desk);
        let mut frames = Frames::default();
        let mut sent = Vec::new();
        let mut update = |ms, events: &[Impulse]| {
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
        let layout = Layout::default();
        let key = layout.keyboard(3.0, 2.0);
        let w = Impulse {
            origin: key,
            age: 0.,
        };
        assert!(update(300, &[w]).is_empty());
        let led = layout.strip(Element::Mouse, scene.lights.leds[0] as f32 / 255.0);
        let hit = Impulse {
            age: (led.x - key.x).hypot(led.y - key.y) / WAVE_SPEED,
            ..w
        };
        let arrival = 300 + (hit.age * 1000.0).round() as u64;
        let lit = update(arrival, &[hit]);
        assert_eq!(lit, render(&scene, 0.0, &[hit], &layout));
        assert_ne!(lit, resting);
        assert_eq!(update(arrival + 16, &[]), resting);
        assert!(update(arrival + 5015, &[]).is_empty());
        assert_eq!(update(arrival + 5016, &[]), resting);
    }

    #[test]
    fn desk_uses_the_moved_mouse_position_for_hid_colors() {
        let scene = scene("Pulsefire Dart", Mode::Desk);
        let mut layout = Layout::default();
        let key = layout.keyboard(3.0, 2.0);
        let early = Impulse {
            origin: key,
            age: 12.0 / WAVE_SPEED,
        };
        let resting = frame(&scene, 0.0);
        assert_eq!(render(&scene, 0.0, &[early], &layout), resting);
        layout.move_to(Element::Mouse, key.x + 12.0, key.y);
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
            let spark = Impulse {
                origin: source,
                age: (target.x - source.x).hypot(target.y - source.y) / WAVE_SPEED,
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
    fn quadcast_two_keeps_red_only_and_maps_the_upper_zone_to_the_second_slot() {
        let mut mic = scene("QuadCast 2", Mode::Solid);
        assert!(mic.lights.split());
        mic.zones = Zones {
            enabled: true,
            second: [0, 0, 255],
            levels: [25, 75],
            ..Default::default()
        };
        let packets = sent(&mic, 0.);
        assert_eq!(packets[1][..9], [0, 0x81, 96, 0, 0, 0x81, 32, 0, 0]);
        mic.dark = true;
        assert_eq!(sent(&mic, 0.)[1][..9], [0, 0x81, 0, 0, 0, 0x81, 0, 0, 0]);
    }

    #[test]
    fn rgb_zones_follow_alternating_columns_and_respect_the_main_brightness() {
        let mut mic = scene("QuadCast 2 S", Mode::Solid);
        mic.zones = Zones {
            enabled: true,
            second: [0, 0, 200],
            levels: [100, 50],
            ..Default::default()
        };
        let packets = sent(&mic, 0.);
        let colors: Vec<_> = packets[1..]
            .iter()
            .flat_map(|p| p[4..].as_chunks::<3>().0.iter().copied())
            .collect();
        assert_eq!(colors.len(), 108);
        for column in 0..12 {
            let start = column * 9;
            let top = if column % 2 == 0 { start + 8 } else { start };
            let bottom = if column % 2 == 0 { start } else { start + 8 };
            assert_eq!(colors[top], [100, 50, 0]);
            assert_eq!(colors[bottom], [0, 0, 50]);
        }
    }

    #[test]
    fn gradient_runs_across_the_whole_microphone_before_zone_dimming() {
        let mut mic = scene("QuadCast 2 S", Mode::Solid);
        mic.zones = Zones {
            enabled: true,
            tint: Tint::Gradient,
            second: [0, 0, 200],
            levels: [100, 25],
        };
        let packets = sent(&mic, 0.);
        let colors: Vec<_> = packets[1..]
            .iter()
            .flat_map(|p| p[4..].as_chunks::<3>().0.iter().copied())
            .collect();
        assert_eq!(colors[8], [100, 50, 0]);
        assert_eq!(colors[4], [50, 25, 50]);
        assert_eq!(colors[0], [0, 0, 25]);
        assert_eq!(colors[0], colors[17]);
        assert!(!mic.animated());
    }

    #[test]
    fn solid_dual_splits_a_strip_and_mixes_on_a_single_led() {
        let mut mic = scene("DuoCast", Mode::Solid);
        mic.zones.tint = Tint::Dual;
        mic.zones.second = [0, 0, 200];
        assert_eq!(
            sent(&mic, 0.)[1][..9],
            [0, 0x81, 100, 50, 0, 0x81, 0, 0, 100]
        );
        let mut mouse = scene("Pulsefire Haste 2", Mode::Solid);
        mouse.zones = mic.zones;
        assert_eq!(sent(&mouse, 0.)[1][4..7], [50, 25, 50]);
        assert_eq!(sent(&mouse, 0.), sent(&mouse, 30.));
    }

    #[test]
    fn dual_alternates_breaths_without_changing_the_background() {
        let mut mic = scene("DuoCast", Mode::Breathe);
        mic.zones.tint = Tint::Dual;
        mic.zones.second = [0, 0, 200];
        mic.lighting.background = [0, 120, 0];
        let period = mic.lighting.period();
        assert_eq!(sent(&mic, 0.)[1][2..5], [0, 60, 0]);
        assert_eq!(sent(&mic, period * 0.5)[1][2..5], [0, 0, 100]);
        assert_eq!(sent(&mic, period * 1.5)[1][2..5], [100, 50, 0]);
        mic.lighting.color = mic.lighting.background;
        assert!(mic.animated());
        mic.zones.second = mic.lighting.background;
        assert!(!mic.animated());
    }

    #[test]
    fn dual_tints_local_wave_and_desk_even_when_the_primary_is_black() {
        let mut mic = scene("DuoCast", Mode::Wave);
        mic.zones.tint = Tint::Dual;
        mic.lighting.color = [0; 3];
        mic.zones.second = [0, 0, 200];
        let peak = mic.lighting.period() * 0.5;
        assert_eq!(sent(&mic, peak)[1][2..5], [0, 0, 100]);
        mic.lighting.mode = Mode::Desk;
        assert!(mic.reactive());
        let layout = Layout::default();
        let hit = Impulse {
            origin: layout.strip(Element::Microphone, 0.),
            age: 0.,
        };
        let packets = render(&mic, peak, &[hit], &layout);
        let Packet::Feature(page) = &packets[1] else {
            panic!()
        };
        assert_eq!(page[2..5], [0, 0, 100]);
        assert_eq!(sent(&mic, peak)[1][2..5], [0; 3]);
    }

    #[test]
    fn zone_animation_survives_a_black_first_zone_and_sync_temporarily_overrides_both() {
        let mut mic = scene("DuoCast", Mode::Breathe);
        mic.lighting.color = [0; 3];
        mic.zones = Zones {
            enabled: true,
            second: [0, 0, 200],
            levels: [0, 100],
            ..Default::default()
        };
        assert!(mic.animated());
        let local = frame(&mic, 1.7);
        assert_eq!(sent(&mic, 1.7)[1][..9], [0, 0x81, 0, 0, 0, 0x81, 0, 0, 100]);
        let profile = SyncProfile {
            mode: SyncMode::Solid,
            enabled: true,
            brightness: 1.,
            color: Rgb(0, 123, 0),
            ..Default::default()
        };
        let mut layout = Layout::default();
        layout.set_visible(Element::Microphone, true);
        let shared = SyncFrame::new(profile, layout.clone(), vec![], 0);
        let synced = render_with_sync(&mic, 1.7, &[], &layout, Some(&shared), None);
        let Packet::Feature(page) = &synced[1] else {
            panic!()
        };
        assert_eq!(page[..9], [0, 0x81, 0, 123, 0, 0x81, 0, 123, 0]);
        assert_eq!(local, frame(&mic, 1.7));
        mic.zones.levels = [0; 2];
        assert!(!mic.animated());
    }

    #[test]
    fn red_only_microphone_ignores_the_color() {
        let reports = solid("QuadCast 2");
        assert_eq!(reports.len(), 2);
        assert_eq!(reports[0][..10], [0, 0x04, 0xF2, 0, 0, 0, 0, 0, 0, 0x01]);
        assert_eq!(reports[1][..10], [0, 0x81, 128, 0, 0, 0x81, 128, 0, 0, 0]);
    }

    #[test]
    fn shared_blue_drives_red_quadcast_at_global_brightness_and_respects_mute() {
        let mut scene = scene("QuadCast 2", Mode::Solid);
        scene.lighting.brightness = 0.01;
        let profile = SyncProfile {
            enabled: true,
            mode: SyncMode::Solid,
            color: Rgb(0, 0, 200),
            brightness: 0.7,
            ..Default::default()
        };
        scene.shared = Some(profile);
        let mut frames = Frames {
            shared: Some(SyncFrame::new(profile, Layout::default(), vec![], 0)),
            ..Default::default()
        };
        frames
            .update(&scene, Duration::ZERO, &[], |_| true)
            .unwrap();
        let Packet::Feature(page) = &frames.packets[1] else {
            panic!()
        };
        assert_eq!(page[..9], [0, 0x81, 140, 0, 0, 0x81, 140, 0, 0]);
        scene.dark = true;
        frames.next = Duration::ZERO;
        frames.update(&scene, SAMPLE, &[], |_| true).unwrap();
        assert_eq!(frames.packets, frame(&scene, 0.0));
    }

    #[test]
    fn a_moved_static_gradient_is_resampled_and_hidden_devices_ignore_the_frame() {
        let profile = SyncProfile {
            mode: SyncMode::Effect(ngine_core::config::Effect::Gradient),
            enabled: true,
            ..Default::default()
        };
        let mut frames = Frames::default();
        let mut layout = Layout::default();
        let frame = |layout: &Layout| SyncFrame::new(profile, layout.clone(), vec![], 0);
        assert!(frames.accept_frame(frame(&layout), Element::Mouse));
        frames.next = SAMPLE;
        layout.move_to(Element::Mouse, 14., 18.);
        assert!(frames.accept_frame(frame(&layout), Element::Mouse));
        assert_eq!(frames.next, Duration::ZERO);
        layout.set_visible(Element::Mouse, false);
        assert!(!frames.accept_frame(frame(&layout), Element::Mouse));
    }

    #[test]
    fn shared_wave_uses_each_mouse_position_for_ring_and_strip() {
        let mut layout = Layout::default();
        layout.assign(Element::Mouse, "one", "Mysz #1");
        layout.assign(Element::Mouse, "two", "Mysz #2");
        let second = layout.slots(Element::Mouse).nth(1).unwrap();
        layout.move_to(second, 58., 25.);
        let profile = SyncProfile {
            enabled: true,
            mode: SyncMode::Wave,
            brightness: 1.0,
            ..Default::default()
        };
        let frame = SyncFrame::new(profile, layout.clone(), vec![], 0);
        for name in ["Pulsefire Surge", "Pulsefire Haste 2"] {
            let scene = scene(name, Mode::Device);
            let packets = |id| render_with_sync(&scene, 0., &[], &layout, Some(&frame), Some(id));
            assert_ne!(packets("one"), packets("two"), "{name}");
            assert_eq!(packets("unknown"), packets("one"));
        }
    }

    #[test]
    fn reactive_effect_keeps_animating_its_background_between_clicks() {
        let profile = SyncProfile {
            enabled: true,
            mode: SyncMode::Desk,
            backdrop: ngine_core::desk::Backdrop::Spectrum,
            ..Default::default()
        };
        let mut scene = scene("Pulsefire Dart", Mode::Device);
        scene.shared = Some(profile);
        let mut frames = Frames::default();
        let mut update = |ms| {
            frames.shared = Some(SyncFrame::new(profile, Layout::default(), vec![], ms));
            frames
                .update(&scene, Duration::from_millis(ms), &[], |_| true)
                .unwrap();
            frames.packets.clone()
        };
        assert_ne!(update(0), update(1000));
    }

    #[test]
    fn shared_desk_animates_even_with_local_device_mode() {
        let mut scene = scene("Pulsefire Dart", Mode::Device);
        let profile = SyncProfile {
            enabled: true,
            mode: SyncMode::Desk,
            brightness: 1.0,
            ..Default::default()
        };
        scene.shared = Some(profile);
        let layout = Layout::default();
        let from = layout.keyboard(3.0, 2.0);
        let to = layout.strip(Element::Mouse, scene.lights.leds[0] as f32 / 255.0);
        let hit = Impulse {
            origin: from,
            age: (to.x - from.x).hypot(to.y - from.y) / WAVE_SPEED,
        };
        let mut frames = Frames::default();
        let mut update = |ms, events| {
            frames.shared = Some(SyncFrame::from_impulses(
                profile,
                layout.clone(),
                events,
                ms,
            ));
            frames
                .update(&scene, Duration::from_millis(ms), &[], |_| true)
                .unwrap();
            frames.packets.clone()
        };
        let idle = update(0, vec![]);
        let lit = update(1000, vec![hit]);
        assert_ne!(idle, lit);
        assert_eq!(idle, update(2000, vec![]));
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
