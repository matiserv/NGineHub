//! Podświetlenie. Efekty liczy rdzeń, tu są kolejność źródeł koloru,
//! raporty HID i ich tempo.

use std::sync::Arc;
use std::sync::mpsc::{Receiver, RecvTimeoutError, Sender, TryRecvError, channel};
use std::thread;
use std::time::{Duration, Instant};

use ngine_core::config::Rgb;
use ngine_core::desk::{SyncClock, SyncFrame, SyncProfile};
use ngine_core::effects;
use ngine_core::hid::HidDevice;
use ngine_core::layout::Element;
use ngine_core::lights::{Look, Renderer, Shape, Spot, channels, key};
use ngine_core::live::{Frame, Publisher};

use crate::devices::{Format, Kind, Lights};
use crate::hid;
use crate::protocol::Packet;

const RETRY: Duration = Duration::from_secs(2);
/// Tak często sprawdzamy klawisze, żeby nie zgubić krótkiego naciśnięcia.
const SAMPLE: Duration = Duration::from_millis(16);
/// Tyle czekamy na lokalną scenę po ukryciu urządzenia na mapie.
const HIDDEN: Duration = Duration::from_millis(250);

type Color = [u8; 3];

pub fn element(kind: Kind) -> Element {
    ngine_ui::DeviceKind::from(kind).art()
}

/// Klucz wyglądu i podglądu na żywo jednej sztuki.
pub fn look_key(kind: Kind, instance: &str) -> String {
    key(element(kind), instance)
}

impl Lights {
    pub fn spots(&self) -> impl Iterator<Item = &'static Spot> + use<> {
        self.leds.iter().flatten()
    }

    pub fn shape(&self) -> Shape {
        let spots = self.spots().copied();
        match self.board {
            Some(size) => Shape::board(size, spots),
            None => Shape::zones(spots),
        }
    }

    /// Raporty D2 i D8 ustawiają kolor na stałe. Pozostałe kontrolery
    /// potrzebują odświeżania także przy nieruchomym obrazie.
    fn refresh(&self) -> Duration {
        match self.format {
            Format::Radio { .. } | Format::WheelAndLogo => Duration::from_secs(5),
            _ => Duration::from_millis(50),
        }
    }

    /// Najkrótsza przerwa między klatkami ruchomego efektu. Sprzęt na radiu
    /// dostaje je rzadziej, żeby nie zajmować łącza dźwięku.
    fn pace(&self) -> Duration {
        Duration::from_millis(match self.format {
            Format::Radio { .. } | Format::WheelAndLogo => 100,
            _ => 33,
        })
    }

    /// Kolory wszystkich miejsc raportu. Miejsce bez znanej diody powtarza
    /// sąsiednią, bo w innym układzie klawiszy może tam być klawisz.
    fn slots(&self, colors: &[Rgb]) -> Vec<Color> {
        let mut colors = colors.iter().map(|&Rgb(r, g, b)| [r, g, b]);
        let mut last = colors.clone().next().unwrap_or_default();
        self.leds
            .iter()
            .map(|led| {
                if led.is_some() {
                    last = colors.next().unwrap_or(last);
                }
                last
            })
            .collect()
    }

    fn packets(&self, colors: &[Rgb]) -> Vec<Packet> {
        let colors = self.slots(colors);
        match self.format {
            Format::Pages(pages) => paged(&colors, pages),
            Format::Universal { announced } => universal(&colors, announced),
            Format::Origins2 { pages } => origins_2(&colors, pages),
            Format::Dock => {
                let mut packets = universal(&colors, false);
                packets.push(Packet::Output(vec![0x44, 0x01, packets.len() as u8]));
                packets
            }
            Format::Planes { bar } => {
                let (keys, strip) = colors.split_at(colors.len() - bar.len());
                planes(keys, bar, strip)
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
}

/// Co świeci i na czym.
#[derive(Clone)]
pub struct Scene {
    pub kind: Kind,
    /// Wygląd zapisany w panelu.
    pub look: Look,
    /// Wspólne RGB z huba zasłania własny wygląd urządzenia.
    pub shared: Option<SyncProfile>,
    /// Tempo tej sztuki wynika z efektu grupy. Zegar dostaje profil bazowy,
    /// aby móc niezależnie obliczyć wszystkie warstwy układu.
    pub group: Option<SyncProfile>,
    pub lights: &'static Lights,
    /// Uśpione urządzenie zostawiamy w spokoju.
    pub awake: bool,
    /// Wyciszony mikrofon gaśnie, tak jak robi to fabrycznie.
    pub dark: bool,
}

impl Scene {
    pub fn active(&self) -> bool {
        self.shared.is_some() || self.look.is_ours()
    }

    fn moving(&self) -> bool {
        if self.dark {
            return false;
        }
        if let Some(profile) = self.group.as_ref().or(self.shared.as_ref()) {
            return profile.animated() && profile.brightness > 0.0;
        }
        let light = &self.look.lighting;
        effects::animated(light) && light.brightness > 0.0
    }

    fn reactive(&self) -> bool {
        let reactive = match self.group.as_ref().or(self.shared.as_ref()) {
            Some(profile) => profile.mode.reactive(),
            None => self.look.lighting.profile().mode.reactive(),
        };
        reactive && self.moving()
    }
}

/// Wątek świateł jednej sztuki. Bez własnego wyglądu i wspólnego RGB śpi
/// z zamkniętym uchwytem. Kończy go puszczenie zwróconego końca kanału.
pub fn spawn(target: hid::Target, initial: Scene) -> Sender<Scene> {
    let (tx, rx) = channel();
    thread::spawn(move || run(target, initial, rx));
    tx
}

fn run(target: hid::Target, mut scene: Scene, rx: Receiver<Scene>) {
    let start = Instant::now();
    let output_key = look_key(scene.kind, &target.instance);
    let mut live = Publisher::new(&output_key);
    let mut painter = Painter::new(&scene, target.instance.clone());
    let mut stream = Stream::default();
    let mut device: Option<HidDevice> = None;
    while target.alive() {
        let Some(latest) = latest_scene(scene, &rx) else {
            return;
        };
        scene = latest;
        let wanted = scene.awake && scene.active();
        let allowed = wanted && !ngine_core::openrgb::external_active();
        if allowed && device.is_none() {
            device = target.open_lights();
        }
        let opened = device.as_ref().filter(|_| allowed);
        let began = Instant::now();
        let shown = opened.and_then(|device| {
            let Some(mut colors) = painter.colors(&scene) else {
                return Some(HIDDEN);
            };
            ngine_core::lights::outputs::current().mask_native(&output_key, &mut colors);
            stream.order = channels::current().mapping(painter.element, &output_key);
            // Liczenie kolorów nie zajmuje urządzenia, blokuje je dopiero zapis.
            let _exclusive = target.exclusive();
            let _frame = ngine_core::trace::streaming();
            stream.show(&scene, start.elapsed(), &colors, |packet| {
                target.alive()
                    && !ngine_core::openrgb::external_active()
                    && hid::send(device, packet).is_ok()
            })
        });
        if shown.is_none() {
            device = None;
            painter.rest();
            stream = Stream::default();
        }
        live.publish(&stream.sent);
        let next = if wanted {
            rx.recv_timeout(shown.map_or(RETRY, |wait| rest(wait, began.elapsed())))
        } else {
            rx.recv().map_err(|_| RecvTimeoutError::Disconnected)
        };
        match next {
            Ok(new) => scene = new,
            Err(RecvTimeoutError::Timeout) => {}
            Err(RecvTimeoutError::Disconnected) => return,
        }
    }
}

/// Przerwa liczy się od początku klatki. Po długim zapisie mikrofon i tak ma
/// chwilę ciszy na własne raporty.
fn rest(wait: Duration, spent: Duration) -> Duration {
    let wait = wait.min(Duration::from_secs(1));
    wait.saturating_sub(spent).max(wait.min(spent / 3))
}

/// Zmiany suwaków mogą nadejść szybciej niż raporty HID, więc liczy się
/// tylko ostatnia. Zaległych klatek nie wysyłamy.
fn latest_scene(mut scene: Scene, rx: &Receiver<Scene>) -> Option<Scene> {
    loop {
        match rx.try_recv() {
            Ok(newer) => scene = newer,
            Err(TryRecvError::Empty) => return Some(scene),
            Err(TryRecvError::Disconnected) => return None,
        }
    }
}

/// Wybiera źródło koloru: wyciszenie, wspólne RGB, a na końcu własny wygląd.
struct Painter {
    element: Element,
    instance: Arc<str>,
    shape: Shape,
    renderer: Renderer,
    clock: Option<SyncClock>,
}

impl Painter {
    fn new(scene: &Scene, instance: Arc<str>) -> Self {
        Self {
            element: element(scene.kind),
            instance,
            shape: scene.lights.shape(),
            renderer: Renderer::default(),
            clock: None,
        }
    }

    /// Zwalnia nasłuch klawiatury i dźwięku.
    fn rest(&mut self) {
        self.renderer = Renderer::default();
        self.clock = None;
    }

    /// `None`, gdy nie ma czego wysłać.
    fn colors(&mut self, scene: &Scene) -> Option<Vec<Rgb>> {
        let shared = scene.shared.filter(|_| !scene.dark);
        let own = (shared.is_none() && !scene.dark).then_some(&scene.look);
        self.renderer
            .step(own.into_iter().map(|look| &look.lighting));
        if shared.is_none() {
            self.clock = None;
        }
        let colors = if let Some(profile) = shared {
            let frame = self.clock.get_or_insert_default().frame_for_device(
                profile,
                self.element,
                Some(&self.instance),
            )?;
            let colors = self.shared(&frame, scene.lights);
            self.clock.get_or_insert_default().recycle(frame);
            colors?
        } else if let Some(look) = own {
            self.renderer
                .paint_for(self.element, Some(&self.instance), &self.shape, look)?
                .zones
        } else {
            scene.lights.spots().map(|_| Rgb::default()).collect()
        };
        Some(if scene.lights.color {
            colors
        } else {
            colors.into_iter().map(red).collect()
        })
    }

    /// Zegar może zauważyć ukrycie urządzenia na mapie tuż przed panelem.
    /// Do otrzymania lokalnej sceny wstrzymujemy raporty USB.
    fn shared(&self, frame: &SyncFrame, lights: &Lights) -> Option<Vec<Rgb>> {
        let id = Some(&*self.instance);
        let visible = frame.layout.includes(self.element, id);
        visible.then(|| {
            let light = frame.sampler(self.element, id);
            let color = |spot: &Spot| light.point(spot.x, spot.y);
            lights.spots().map(color).collect()
        })
    }
}

/// QuadCast 2 ma tylko czerwone diody. Pokazujemy natężenie każdego koloru,
/// także gdy fala jest na przykład całkiem niebieska.
fn red(Rgb(r, g, b): Rgb) -> Rgb {
    Rgb(r.max(g).max(b), 0, 0)
}

/// To, co urządzenie już dostało, i kiedy trzeba mu to przypomnieć.
#[derive(Default)]
struct Stream {
    packets: Vec<Packet>,
    sent: Frame,
    order: channels::Mapping,
    /// Najwcześniejsza pora na zmienioną klatkę.
    next: Duration,
    refresh: Duration,
}

impl Stream {
    /// Zwraca czas do następnej klatki lub None, gdy trzeba ponownie otworzyć HID.
    fn show(
        &mut self,
        scene: &Scene,
        now: Duration,
        colors: &[Rgb],
        mut send: impl FnMut(&Packet) -> bool,
    ) -> Option<Duration> {
        let refresh = scene.lights.refresh();
        let pace = refresh.min(scene.lights.pace());
        // Mikrofony z pojedynczym czerwonym kanałem nie mają kolejności RGB.
        let wire = if scene.lights.color {
            self.order.zones(colors)
        } else {
            std::borrow::Cow::Borrowed(colors)
        };
        let packets = scene.lights.packets(&wire);
        let due = now >= self.refresh;
        let mut waiting = packets != self.packets;
        if due || (waiting && now >= self.next) {
            // D2 adresuje każdą strefę osobno. Pozostałe formaty składają
            // się z całych stron, które zawsze muszą dotrzeć razem.
            let per_zone = !due && matches!(scene.lights.format, Format::Radio { .. });
            let mut skipped = false;
            for (index, packet) in packets.iter().enumerate() {
                if per_zone && self.packets.get(index) == Some(packet) {
                    skipped = true;
                } else if !send(packet) {
                    return None;
                }
            }
            // Pominięta strefa nadal czeka na swoje podtrzymanie.
            if !skipped {
                self.refresh = now + refresh;
            }
            self.next = now + pace;
            self.packets = packets;
            self.sent.zones = colors.to_vec();
            waiting = false;
        }
        let mut wait = self.refresh.saturating_sub(now);
        if waiting || scene.moving() {
            let next = self.next.saturating_sub(now);
            wait = wait.min(if next.is_zero() { pace } else { next });
        }
        if scene.reactive() {
            wait = wait.min(SAMPLE);
        }
        Some(wait)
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
fn planes(keys: &[Color], bar: &[[u8; 3]], strip: &[Color]) -> Vec<Packet> {
    let report = |channel: u8, values: Vec<u8>| {
        let mut report = vec![0x07, 0x16, channel, 0xA0, 0, 0, 0, 0];
        report.extend(values);
        Packet::Feature(report)
    };
    let mut out: Vec<Packet> = (0..3)
        .map(|part| report(part as u8 + 1, keys.iter().map(|c| c[part]).collect()))
        .collect();
    if !bar.is_empty() {
        let mut values = vec![0; 144];
        for (places, color) in bar.iter().zip(strip) {
            for (place, value) in places.iter().zip(color) {
                values[usize::from(*place)] = *value;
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
    use ngine_core::config::{Effect, Lighting};
    use ngine_core::desk::{Impulse, SyncMode, WAVE_SPEED};
    use ngine_core::layout::Layout;

    fn scene(name: &str, effect: Effect) -> Scene {
        let model = named(name);
        Scene {
            kind: model.kind,
            look: Look {
                lighting: Lighting {
                    effect,
                    brightness: 0.5,
                    speed: 0.5,
                    color: Rgb(200, 100, 0),
                    ..Default::default()
                },
                ..Default::default()
            },
            shared: None,
            group: None,
            lights: model.lights.as_ref().unwrap(),
            awake: true,
            dark: false,
        }
    }

    fn solid_blue() -> SyncProfile {
        SyncProfile {
            enabled: true,
            mode: SyncMode::Solid,
            color: Rgb(0, 0, 200),
            brightness: 0.7,
            ..Default::default()
        }
    }

    fn colors(scene: &Scene) -> Vec<Rgb> {
        Painter::new(scene, "a".into()).colors(scene).unwrap()
    }

    fn sent(scene: &Scene) -> Vec<Vec<u8>> {
        let bytes = |packet| match packet {
            Packet::Output(bytes) | Packet::Feature(bytes) => bytes,
            other => panic!("{other:?}"),
        };
        let packets = scene.lights.packets(&colors(scene));
        packets.into_iter().map(bytes).collect()
    }

    fn solid(name: &str) -> Vec<Vec<u8>> {
        sent(&scene(name, Effect::Solid))
    }

    #[test]
    fn release_discards_queued_colors_instead_of_replaying_them() {
        let (tx, rx) = channel();
        let mut light = scene("DuoCast", Effect::Solid);
        tx.send(light.clone()).unwrap();
        light.look.lighting.effect = Effect::Wave;
        tx.send(light.clone()).unwrap();
        let latest = latest_scene(light.clone(), &rx).unwrap();
        assert_eq!(latest.look.lighting.effect, Effect::Wave);
        tx.send(light.clone()).unwrap();
        drop(tx);
        assert!(latest_scene(light, &rx).is_none());
    }

    #[test]
    fn mute_beats_shared_rgb_and_shared_rgb_beats_the_own_look() {
        let mut mic = scene("DuoCast", Effect::Solid);
        assert_eq!(colors(&mic), [Rgb(100, 50, 0); 2]);
        mic.shared = Some(solid_blue());
        let painter = Painter::new(&mic, "a".into());
        let mut layout = Layout::default();
        layout.set_visible(Element::Microphone, true);
        let frame = SyncFrame::new(solid_blue(), layout, vec![], 0);
        assert_eq!(
            painter.shared(&frame, mic.lights),
            Some(vec![Rgb(0, 0, 140); 2])
        );
        mic.dark = true;
        assert_eq!(colors(&mic), [Rgb::default(); 2]);
        assert!(!mic.moving());
        mic.shared = None;
        mic.dark = false;
        mic.look = Look::default();
        assert!(!mic.active());
        mic.shared = Some(solid_blue());
        assert!(mic.active());
    }

    #[test]
    fn a_device_hidden_on_the_map_receives_nothing() {
        let mouse = scene("Pulsefire Haste 2", Effect::Solid);
        let painter = Painter::new(&mouse, "a".into());
        let mut layout = Layout::default();
        layout.set_visible(Element::Mouse, false);
        let frame = SyncFrame::new(solid_blue(), layout, vec![], 0);
        assert_eq!(painter.shared(&frame, mouse.lights), None);
    }

    #[test]
    fn red_only_microphones_show_the_level_of_every_color() {
        let mut mic = scene("QuadCast 2", Effect::Solid);
        assert_eq!(colors(&mic), [Rgb(100, 0, 0); 2]);
        mic.look.lighting.color = Rgb(0, 0, 200);
        assert_eq!(colors(&mic), [Rgb(100, 0, 0); 2]);
        assert_eq!(red(Rgb(20, 140, 3)), Rgb(140, 0, 0));
        let reports = sent(&mic);
        assert_eq!(reports.len(), 2);
        assert_eq!(reports[0][..10], [0, 0x04, 0xF2, 0, 0, 0, 0, 0, 0, 0x01]);
        assert_eq!(reports[1][..10], [0, 0x81, 100, 0, 0, 0x81, 100, 0, 0, 0]);
        mic.dark = true;
        assert_eq!(sent(&mic)[1][..9], [0, 0x81, 0, 0, 0, 0x81, 0, 0, 0]);
    }

    #[test]
    fn painted_zones_keep_the_report_order_of_the_microphone() {
        let mut mic = scene("QuadCast 2", Effect::Solid);
        mic.look.zones.insert(0, Rgb(50, 0, 0));
        // W QuadCast 2 pierwsza jest strefa dolna.
        assert_eq!(sent(&mic)[1][..9], [0, 0x81, 25, 0, 0, 0x81, 100, 0, 0]);
    }

    #[test]
    fn output_order_only_changes_the_usb_report() {
        let light = scene("Pulsefire Haste 2", Effect::Solid);
        let mut stream = Stream {
            order: channels::Order::Gbr.into(),
            ..Default::default()
        };
        let mut sent = Vec::new();
        let original = [Rgb(1, 2, 3)];
        stream
            .show(&light, Duration::ZERO, &original, |packet| {
                sent.push(packet.clone());
                true
            })
            .unwrap();
        assert_eq!(sent, light.lights.packets(&[Rgb(2, 3, 1)]));
        assert_eq!(stream.sent.zones, original);
    }

    #[test]
    fn the_preview_gets_only_frames_that_were_sent() {
        let light = scene("Pulsefire Haste 2", Effect::Solid);
        let pace = light.lights.refresh().min(light.lights.pace());
        let mut stream = Stream::default();
        let (first, second) = ([Rgb(1, 0, 0)], [Rgb(2, 0, 0)]);
        let failed = stream.show(&light, Duration::ZERO, &first, |_| false);
        assert!(failed.is_none() && stream.sent.is_empty());
        stream.show(&light, Duration::ZERO, &first, |_| true);
        assert_eq!(stream.sent.zones, first);
        // Za wcześnie na następny raport, więc zmiana czeka na swoją kolej.
        let wait = stream.show(&light, SAMPLE, &second, |_| panic!("za wcześnie"));
        assert_eq!(wait, Some(pace - SAMPLE));
        assert_eq!(stream.sent.zones, first);
        stream.show(&light, pace, &second, |_| true);
        assert_eq!(stream.sent.zones, second);
    }

    #[test]
    fn radio_updates_changed_zone_only_then_refreshes_both() {
        let light = scene("Pulsefire Dart", Effect::Solid);
        let mut stream = Stream::default();
        let before = [Rgb(9, 9, 9), Rgb(1, 1, 1)];
        let after = [Rgb(5, 5, 5), Rgb(1, 1, 1)];
        let mut show = |at, colors: &[Rgb]| {
            let mut sent = vec![];
            let wait = stream.show(&light, at, colors, |packet| {
                sent.push(packet.clone());
                true
            });
            (sent, wait.unwrap())
        };
        let refresh = light.lights.refresh();
        assert_eq!(show(Duration::ZERO, &before).0.len(), 2);
        let expected = light.lights.packets(&after);
        let pace = light.lights.pace();
        let (sent, wait) = show(pace, &after);
        assert_eq!(sent, expected[..1]);
        assert_eq!(wait, refresh - pace);
        assert!(show(pace * 2, &after).0.is_empty());
        assert_eq!(show(refresh, &after).0, expected);
    }

    #[test]
    fn still_controllers_are_refreshed_and_failures_reopen_the_device() {
        let light = scene("Alloy Origins", Effect::Solid);
        let shown = colors(&light);
        let refresh = light.lights.refresh();
        let mut stream = Stream::default();
        let wait = stream.show(&light, Duration::ZERO, &shown, |_| true);
        assert_eq!(wait, Some(refresh));
        let wait = stream.show(&light, SAMPLE, &shown, |_| panic!("early refresh"));
        assert_eq!(wait, Some(refresh - SAMPLE));
        assert_eq!(stream.show(&light, refresh, &shown, |_| false), None);
    }

    #[test]
    fn group_effect_sets_the_wake_interval_even_with_a_dark_base() {
        let mut light = scene("Pulsefire Dart", Effect::Device);
        light.shared = Some(SyncProfile {
            brightness: 0.,
            ..solid_blue()
        });
        let effect = SyncProfile {
            mode: SyncMode::Desk,
            ..solid_blue()
        };
        light.group = Some(effect);
        let mut stream = Stream::default();
        let colors = [Rgb(1, 2, 3); 2];
        assert_eq!(
            stream.show(&light, Duration::ZERO, &colors, |_| true),
            Some(SAMPLE)
        );
        light.shared = Some(effect);
        light.group = Some(solid_blue());
        assert_eq!(
            stream.show(&light, SAMPLE, &colors, |_| true),
            Some(light.lights.refresh() - SAMPLE)
        );
    }

    #[test]
    fn keys_are_sampled_often_only_while_the_light_can_react() {
        let mut light = scene("Pulsefire Dart", Effect::Desk);
        let mut stream = Stream::default();
        let mut wait = |light: &Scene, at| {
            let shown = [Rgb(1, 2, 3); 2];
            stream.show(light, at, &shown, |_| true).unwrap()
        };
        assert_eq!(wait(&light, Duration::ZERO), SAMPLE);
        light.look.lighting.brightness = 0.0;
        assert_eq!(wait(&light, SAMPLE), light.lights.refresh() - SAMPLE);
        light.look.lighting = scene("Pulsefire Dart", Effect::Wave).look.lighting;
        let pace = light.lights.pace();
        assert_eq!(wait(&light, pace * 3), pace);
        light.shared = Some(SyncProfile {
            mode: SyncMode::Desk,
            ..solid_blue()
        });
        assert_eq!(wait(&light, pace * 4), SAMPLE);
    }

    #[test]
    fn wired_devices_move_faster_and_slow_writes_leave_room() {
        let pace = |name| scene(name, Effect::Wave).lights.pace();
        assert_eq!(pace("Alloy Origins"), Duration::from_millis(33));
        assert_eq!(pace("Pulsefire Dart"), Duration::from_millis(100));
        let ms = Duration::from_millis;
        assert_eq!(rest(ms(33), ms(3)), ms(30));
        assert_eq!(rest(ms(33), ms(60)), ms(20));
        assert_eq!(rest(ms(33), ms(900)), ms(33));
        assert_eq!(rest(Duration::from_secs(9), ms(0)), ms(1000));
    }

    #[test]
    fn every_effect_fills_every_light_of_every_model() {
        for model in MODELS.iter().filter(|m| m.lights.is_some()) {
            for effect in [Effect::Rainbow, Effect::Fire, Effect::Reactive, Effect::Off] {
                let scene = scene(model.name, effect);
                assert_eq!(colors(&scene).len(), scene.lights.spots().count());
            }
        }
    }

    #[test]
    fn shared_desk_wave_reaches_the_microphone_from_the_mouse() {
        let mic = scene("DuoCast", Effect::Device);
        let mut layout = Layout::default();
        layout.set_visible(Element::Microphone, true);
        let origin = layout.point(Element::Mouse, 0.5, 0.5);
        let at = layout.point(Element::Microphone, 0.5, 0.25);
        let hit = Impulse {
            origin,
            age: (at.x - origin.x).hypot(at.y - origin.y) / WAVE_SPEED,
        };
        let profile = SyncProfile {
            enabled: true,
            mode: SyncMode::Desk,
            color: Rgb(200, 100, 0),
            brightness: 0.5,
            ..Default::default()
        };
        let painter = Painter::new(&mic, "a".into());
        let top = |events| {
            let frame = SyncFrame::from_impulses(profile, layout.clone(), events, 0);
            painter.shared(&frame, mic.lights).unwrap()[0]
        };
        assert_eq!(top(vec![hit]), Rgb(100, 50, 0));
        assert_ne!(top(vec![]), Rgb(100, 50, 0));
    }

    #[test]
    fn shared_wave_uses_each_mouse_position_for_ring_and_strip() {
        let mut layout = Layout::default();
        layout.assign(Element::Mouse, "one", "Mysz #1");
        layout.assign(Element::Mouse, "two", "Mysz #2");
        let second = layout.slots(Element::Mouse).nth(1).unwrap();
        layout.move_to(second, 58., 25.);
        let profile = SyncProfile {
            mode: SyncMode::Wave,
            ..solid_blue()
        };
        let frame = SyncFrame::new(profile, layout, vec![], 0);
        for name in ["Pulsefire Surge", "Pulsefire Haste 2"] {
            let mouse = scene(name, Effect::Device);
            let colors = |id: &str| Painter::new(&mouse, id.into()).shared(&frame, mouse.lights);
            assert_ne!(colors("one").unwrap(), colors("two").unwrap(), "{name}");
            assert_eq!(colors("unknown"), None);
        }
    }

    #[test]
    fn slots_without_a_led_repeat_their_neighbour() {
        let lights = named("Alloy Origins 60").lights.as_ref().unwrap();
        let count = lights.spots().count();
        let colors: Vec<_> = (0..count).map(|n| Rgb(n as u8, 0, 0)).collect();
        let slots = lights.slots(&colors);
        assert_eq!(slots.len(), 80);
        assert_eq!((slots[0], slots[1], slots[2]), ([0; 3], [0; 3], [1, 0, 0]));
        assert_eq!(slots[14], slots[13]);
        assert_eq!(slots[79], [count as u8 - 1, 0, 0]);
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
    fn color_microphones_show_the_color() {
        for name in ["QuadCast S", "DuoCast"] {
            assert_eq!(
                solid(name)[1][..10],
                [0, 0x81, 100, 50, 0, 0x81, 100, 50, 0, 0]
            );
        }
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
            ..scene("Pulsefire Haste 2", Effect::Solid)
        };
        assert_eq!(sent(&scene), [[0x44, 0x02, 0, 0, 100, 50, 0]]);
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
