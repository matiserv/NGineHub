//! Jedno urządzenie i to, co na nim świeci. Tak samo dla OpenRGB i dla marek,
//! z którymi program rozmawia sam.
use super::{Job, Status, Targets, allowed, frame_delay, sample_spots};
use ngine_core::{
    desk::{SyncClock, SyncFrame},
    device::Error,
    keys::KEYS,
    layout::{Element, Layout},
    lights::{Look, LooksCache, Output, Renderer, Shape, channels},
    live::{Frame, Publisher},
};
use std::time::{Duration, Instant};

/// Tak często sprawdzamy zapisany wygląd i zgłoszenia z okna.
pub(super) const IDLE: Duration = Duration::from_millis(250);

/// Przerwy po błędach. Odłączone lub zajęte urządzenie nie dostaje żądań przy
/// każdej klatce.
#[derive(Default)]
pub(super) struct Retry {
    failures: usize,
    next: Option<Instant>,
}

impl Retry {
    const PAUSES: [Duration; 3] = [
        Duration::from_secs(5),
        Duration::from_secs(30),
        Duration::from_secs(120),
    ];

    pub fn due(&self, now: Instant) -> bool {
        self.next.is_none_or(|at| at <= now)
    }

    pub fn failed(&mut self, now: Instant, error: Error) {
        // Uśpiona mysz budzi się w każdej chwili i to nie jest awaria.
        let index = if error == Error::Asleep {
            0
        } else {
            self.failures += 1;
            (self.failures - 1).min(Self::PAUSES.len() - 1)
        };
        self.next = Some(now + Self::PAUSES[index]);
    }
}

/// Skąd pochodzi obraz. Mapa wspólnego RGB zasłania własny wygląd urządzenia.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Source {
    Desk,
    Own,
    /// Urządzenie świeci samo.
    Device,
}

fn source(on_desk: bool, look: &Look) -> Source {
    if on_desk {
        Source::Desk
    } else if look.is_ours() {
        Source::Own
    } else {
        Source::Device
    }
}

pub(super) struct Lamp {
    pub key: String,
    pub part: Element,
    pub instance: Option<String>,
    pub shape: Shape,
    pub outputs: crate::rgb_outputs::Map,
    pub output: Box<dyn Output>,
    /// Brak, gdy podgląd należy do innego kontrolera tej samej sztuki.
    publisher: Option<Publisher>,
    shown: Option<Frame>,
    order: channels::Mapping,
    /// Urządzenie mogło dostać naszą klatkę, więc trzeba je będzie oddać.
    touched: bool,
    retry: Retry,
    /// Ktoś inny wybrał efekt przy tym wyglądzie i tej wersji zgłoszenia.
    /// Dopóki się nie zmienią, światła należą do niego.
    yielded: Option<(u64, Look)>,
}

impl Lamp {
    pub fn new(
        key: String,
        part: Element,
        instance: Option<String>,
        shape: Shape,
        output: Box<dyn Output>,
        published: bool,
    ) -> Self {
        Self {
            publisher: published.then(|| Publisher::new(&key)),
            outputs: Default::default(),
            key,
            part,
            instance,
            shape,
            output,
            shown: None,
            order: channels::Mapping::default(),
            touched: false,
            retry: Retry::default(),
            yielded: None,
        }
    }

    /// Zostały po poprzednim uchwycie, który nie zdążył oddać świateł.
    pub fn owing(mut self, touched: bool) -> Self {
        self.touched = touched;
        self
    }

    pub fn is_owed(&self) -> bool {
        self.touched
    }

    /// Po zmianie listy urządzeń wybór użytkownika nadal obowiązuje.
    pub fn yielding(mut self, yielded: Option<(u64, Look)>) -> Self {
        self.yielded = yielded;
        self
    }

    pub fn into_yielded(self) -> Option<(String, (u64, Look))> {
        let Self { key, yielded, .. } = self;
        Some((key, yielded?))
    }

    fn on_desk(&self, targets: &Targets, layout: &Layout) -> bool {
        let id = self.instance.as_deref();
        targets.includes(self.part, id) && layout.includes(self.part, id)
    }

    fn publish(&mut self, frame: &Frame) {
        if let Some(publisher) = &mut self.publisher {
            publisher.publish(frame);
        }
    }

    /// Wysyła klatkę albo oddaje światła. Ta sama klatka idzie tylko raz.
    fn show(
        &mut self,
        frame: Option<Frame>,
        now: Instant,
        order: channels::Mapping,
    ) -> Result<(), Error> {
        let unchanged = match &frame {
            Some(frame) => order == self.order && self.shown.as_ref() == Some(frame),
            None => !self.touched && self.shown.is_none(),
        };
        if unchanged || !self.retry.due(now) {
            return Ok(());
        }
        let result = match &frame {
            Some(frame) => {
                // Błąd może przyjść już po przejęciu świateł.
                self.touched = true;
                // Jedno miejsce dla urządzeń Direct, OpenRGB i sieci.
                self.output.send(
                    &order.for_ports(
                        frame,
                        self.outputs
                            .ports
                            .iter()
                            .map(|p| (p.id.as_str(), p.start, p.count)),
                    ),
                )
            }
            None => self.output.release(),
        };
        match result {
            Ok(()) => {
                self.retry = Retry::default();
                self.touched = frame.is_some();
                self.publish(frame.as_ref().unwrap_or(&Frame::default()));
                self.shown = frame;
                self.order = order;
                Ok(())
            }
            Err(error) => {
                if error == Error::ChangedMeanwhile {
                    self.touched = false;
                } else {
                    self.retry.failed(now, error);
                }
                // Nie wiadomo, co teraz świeci, więc podgląd liczy panel.
                self.shown = None;
                self.publish(&Frame::default());
                Err(error)
            }
        }
    }

    /// Ostatnia rozmowa z urządzeniem, bez względu na wcześniejsze błędy.
    pub fn release(&mut self) {
        if std::mem::take(&mut self.touched) {
            let _ = self.output.release();
        }
        self.shown = None;
        self.publish(&Frame::default());
    }

    /// Po uśpieniu komputera urządzenie mogło stracić kolory.
    fn resend(&mut self) {
        self.shown = None;
    }
}

/// Klatka mapy biurka dla jednego urządzenia.
fn from_desk(frame: &SyncFrame, lamp: &Lamp) -> Frame {
    match &lamp.shape {
        Shape::Keys { full } => {
            let frame = frame.for_device(lamp.part, lamp.instance.as_deref());
            let keys = KEYS
                .iter()
                .filter(|key| *full || !key.is_numpad())
                .map(|key| {
                    (
                        key.hid,
                        frame.at(frame.layout.keyboard(key.x, key.row as f32)),
                    )
                })
                .collect();
            Frame {
                keys,
                zones: Vec::new(),
            }
        }
        Shape::Zones(spots) | Shape::Board { spots, .. } => Frame {
            keys: Vec::new(),
            zones: sample_spots(frame, lamp.part, lamp.instance.as_deref(), spots),
        },
    }
}

pub(super) struct Painted {
    pub pause: Duration,
    /// Choć jedno urządzenie jest teraz częścią wspólnego RGB.
    pub on_desk: bool,
    /// Pierwszy błąd w tej klatce. Pozostałe urządzenia i tak dostały swoją.
    pub error: Option<Error>,
}

/// Zegar i zapisane wyglądy jednego wątku.
pub(super) struct Painter {
    clock: SyncClock,
    renderer: Renderer,
    channels: channels::Settings,
    look: Box<dyn FnMut(&str) -> Look>,
    revision: u64,
    last: Instant,
}

impl Default for Painter {
    fn default() -> Self {
        let mut looks = LooksCache::default();
        Self::with(move |key| looks.get(key))
    }
}

impl Painter {
    pub fn with(look: impl FnMut(&str) -> Look + 'static) -> Self {
        Self {
            clock: SyncClock::default(),
            renderer: Renderer::default(),
            channels: channels::Settings::default(),
            look: Box::new(look),
            revision: 0,
            last: Instant::now(),
        }
    }

    pub fn look(&mut self, key: &str) -> Look {
        (self.look)(key)
    }

    pub fn paint(&mut self, lamps: &mut [Lamp], job: &Job) -> Painted {
        self.channels = channels::current();
        let looks: Vec<_> = lamps.iter().map(|lamp| self.look(&lamp.key)).collect();
        let now = Instant::now();
        if now - self.last > Duration::from_secs(20) {
            lamps.iter_mut().for_each(Lamp::resend);
        }
        self.last = now;
        if self.revision != job.revision {
            // Po zapisie mapy nie czekamy na wygaśnięcie starej kopii układu.
            self.clock = SyncClock::default();
            self.revision = job.revision;
        }
        let covered = |lamp: &Lamp, layout: &Layout| lamp.on_desk(&job.targets, layout);
        let desk = job.targets.any().then(|| {
            self.clock
                .frame_if(|layout| lamps.iter().any(|lamp| covered(lamp, layout)))
        });
        self.paint_from(lamps, &looks, job, desk.flatten().as_ref(), now)
    }

    fn paint_from(
        &mut self,
        lamps: &mut [Lamp],
        looks: &[Look],
        job: &Job,
        desk: Option<&SyncFrame>,
        now: Instant,
    ) -> Painted {
        let sources: Vec<_> = lamps
            .iter()
            .zip(looks)
            .map(|(lamp, look)| {
                let on_desk = desk.is_some_and(|frame| {
                    allowed(lamp.part, frame.profile.pc)
                        && lamp.on_desk(&job.targets, &frame.layout)
                });
                source(on_desk, look)
            })
            .collect();
        let own = looks
            .iter()
            .zip(&sources)
            .filter(|(_, source)| **source == Source::Own)
            .map(|(look, _)| &look.lighting);
        self.renderer.step(own.clone());
        let on_desk = sources.contains(&Source::Desk);
        let mut pause = Renderer::delay(own).min(IDLE);
        if on_desk && let Some(frame) = desk {
            pause = pause.min(frame_delay(frame));
        }
        let mut error = None;
        let outputs = ngine_core::lights::outputs::current();
        for ((lamp, look), source) in lamps.iter_mut().zip(looks).zip(sources) {
            let mut frame = match (source, desk) {
                (Source::Desk, Some(frame)) => Some(from_desk(frame, lamp)),
                (Source::Own, _) => self.renderer.paint(lamp.part, &lamp.shape, look),
                _ => None,
            };
            if let Some(frame) = &mut frame {
                lamp.outputs.mask(&outputs, &lamp.key, &mut frame.zones);
                pause = pause.max(lamp.output.pause());
            }
            let same = |(revision, seen): &(u64, Look)| *revision == job.revision && seen == look;
            if lamp.yielded.as_ref().is_some_and(same) {
                continue;
            }
            lamp.yielded = None;
            match lamp.show(frame, now, self.channels.mapping(lamp.part, &lamp.key)) {
                Err(Error::ChangedMeanwhile) => lamp.yielded = Some((job.revision, look.clone())),
                Err(why) => {
                    error.get_or_insert(why);
                }
                Ok(()) => {}
            }
        }
        Painted {
            pause,
            on_desk,
            error,
        }
    }
}

impl Painted {
    pub fn status(&self) -> Status {
        match (self.error, self.on_desk) {
            (Some(_), _) => Status::Failed,
            (None, true) => Status::Active,
            (None, false) => Status::Missing,
        }
    }
}

#[cfg(test)]
pub(super) mod tests {
    use super::super::Parts;
    use super::*;
    use ngine_core::{
        config::{Effect, Lighting, Rgb},
        desk::{SyncMode, SyncProfile},
    };
    use std::sync::{Arc, Mutex};

    #[derive(Clone, Debug, PartialEq)]
    pub enum Call {
        Sent(Frame),
        Released,
    }

    /// Udawane urządzenie, które zapisuje polecenia.
    #[derive(Clone, Default)]
    pub struct Fake {
        pub calls: Arc<Mutex<Vec<Call>>>,
        pub broken: Arc<Mutex<Option<Error>>>,
    }

    impl Fake {
        fn answer(&self) -> Result<(), Error> {
            self.broken.lock().unwrap().map_or(Ok(()), Err)
        }
    }

    impl Output for Fake {
        fn send(&mut self, frame: &Frame) -> Result<(), Error> {
            self.answer()?;
            self.calls.lock().unwrap().push(Call::Sent(frame.clone()));
            Ok(())
        }

        fn release(&mut self) -> Result<(), Error> {
            self.answer()?;
            self.calls.lock().unwrap().push(Call::Released);
            Ok(())
        }

        fn pause(&self) -> Duration {
            Duration::from_millis(90)
        }
    }

    pub fn look(effect: Effect, color: Rgb) -> Look {
        Look {
            lighting: Lighting {
                effect,
                color,
                ..Default::default()
            },
            ..Default::default()
        }
    }

    fn lamp(id: &str, output: &Fake) -> Lamp {
        Lamp::new(
            format!("test/{}/{id}", std::process::id()),
            Element::Mouse,
            Some(id.into()),
            Shape::line(Element::Mouse, 2),
            Box::new(output.clone()),
            true,
        )
    }

    fn job(ids: &[&str]) -> Job {
        Job {
            status: Status::Starting,
            targets: Targets {
                parts: Parts::default(),
                usb: ids
                    .iter()
                    .map(|id| (Element::Mouse, (*id).to_owned()))
                    .collect(),
            },
            revision: 0,
        }
    }

    fn desk(color: Rgb) -> SyncFrame {
        let mut layout = Layout::default();
        layout.assign(Element::Mouse, "a", "A");
        layout.assign(Element::Mouse, "b", "B");
        let profile = SyncProfile {
            enabled: true,
            mode: SyncMode::Solid,
            brightness: 1.,
            color,
            ..Default::default()
        };
        SyncFrame::new(profile, layout, vec![], 0)
    }

    #[test]
    fn group_effect_drives_raw_keys_and_refreshes_when_the_base_is_dark() {
        let base = SyncProfile {
            enabled: true,
            mode: SyncMode::Solid,
            brightness: 0.,
            ..Default::default()
        };
        let mut library = ngine_core::desk::studio::Library::new(base, Layout::default());
        let keys = library.add_group("Keys").unwrap();
        let mouse = library.add_group("Mouse").unwrap();
        assert!(library.toggle_group(keys) && library.toggle_group(mouse));
        assert!(library.toggle_member(keys, Element::Keyboard.into()));
        assert!(library.toggle_member(mouse, Element::Mouse.into()));
        let effect = SyncProfile {
            color: Rgb(7, 42, 233),
            brightness: 1.,
            ..base
        };
        library.active_mut().effects.insert(keys, effect);
        let board = Lamp::new(
            "test/keys".into(),
            Element::Keyboard,
            Some("keyboard".into()),
            Shape::Keys { full: false },
            Box::new(Fake::default()),
            false,
        );
        let frame = SyncFrame::new(base, library.effective_layout(), vec![], 0);
        assert_eq!(from_desk(&frame, &board).key(4), Some(effect.color));
        assert_eq!(frame_delay(&frame), Duration::from_millis(500));
        library.active_mut().effects.insert(
            mouse,
            SyncProfile {
                mode: SyncMode::Wave,
                ..effect
            },
        );
        let frame = SyncFrame::new(base, library.effective_layout(), vec![], 0);
        assert_eq!(from_desk(&frame, &board).key(4), Some(effect.color));
        assert_eq!(frame_delay(&frame), Duration::from_millis(60));
    }

    #[test]
    fn channel_change_resends_static_color_once_and_keeps_logical_preview() {
        let output = Fake::default();
        let mut lamp = lamp("order", &output);
        let frame = Frame {
            keys: vec![],
            zones: vec![Rgb(1, 2, 3); 2],
        };
        for order in [
            channels::Order::Rgb,
            channels::Order::Brg,
            channels::Order::Brg,
        ] {
            lamp.show(Some(frame.clone()), Instant::now(), order.into())
                .unwrap();
        }
        assert_eq!(ngine_core::live::latest(&lamp.key), Some(frame.clone()));
        assert_eq!(
            *output.calls.lock().unwrap(),
            [
                Call::Sent(frame),
                Call::Sent(Frame {
                    keys: vec![],
                    zones: vec![Rgb(3, 1, 2); 2]
                }),
            ]
        );
    }

    #[test]
    fn disabled_channels_stay_black_in_local_and_shared_frames_without_renumbering() {
        let output = Fake::default();
        let mut item = lamp("a", &output);
        item.shape = Shape::line(Element::Mouse, 5);
        item.outputs = crate::rgb_outputs::Map::native(&item.shape);
        item.outputs.logo = Some(4);
        let mut lamps = [item];
        let mut painter = Painter::default();
        let mut own = look(Effect::Solid, Rgb(233, 5, 7));
        own.zones.insert(0, Rgb(20, 30, 40));
        let looks = [own];
        let frame = desk(Rgb(0, 200, 0));
        painter.paint_from(&mut lamps, &looks, &job(&[]), None, Instant::now());
        painter.paint_from(
            &mut lamps,
            &looks,
            &job(&["a"]),
            Some(&frame),
            Instant::now(),
        );
        let mut library = ngine_core::desk::studio::Library::new(frame.profile, frame.layout);
        let group = library.add_group("Desk").unwrap();
        let first = library
            .active()
            .layout
            .slots(Element::Mouse)
            .next()
            .unwrap();
        assert!(library.toggle_member(group, first));
        assert!(library.toggle_group(group));
        let blue = Rgb(0, 0, 230);
        library.active_mut().effects.insert(
            group,
            SyncProfile {
                color: blue,
                ..frame.profile
            },
        );
        let grouped = SyncFrame::new(frame.profile, library.effective_layout(), vec![], 0);
        painter.paint_from(
            &mut lamps,
            &looks,
            &job(&["a"]),
            Some(&grouped),
            Instant::now(),
        );
        let sent = |c| {
            Call::Sent(Frame {
                keys: vec![],
                zones: vec![Rgb(0, 0, 0), Rgb(0, 0, 0), Rgb(0, 0, 0), Rgb(0, 0, 0), c],
            })
        };
        assert_eq!(
            *output.calls.lock().unwrap(),
            [sent(Rgb(233, 5, 7)), sent(Rgb(0, 200, 0)), sent(blue)]
        );
        assert_eq!(looks[0].zones[&0], Rgb(20, 30, 40));
    }

    #[test]
    fn shared_rgb_covers_the_own_look_and_the_rest_stays_with_the_device() {
        let own = look(Effect::Solid, Rgb(1, 2, 3));
        assert_eq!(source(true, &own), Source::Desk);
        assert_eq!(source(true, &Look::default()), Source::Desk);
        assert_eq!(source(false, &own), Source::Own);
        assert_eq!(source(false, &Look::default()), Source::Device);
    }

    #[test]
    fn each_device_gets_its_own_source_and_an_unchanged_frame_goes_once() {
        let (a, b) = (Fake::default(), Fake::default());
        let mut lamps = [lamp("a", &a), lamp("b", &b)];
        let looks = [
            look(Effect::Solid, Rgb(1, 2, 3)),
            look(Effect::Solid, Rgb(4, 5, 6)),
        ];
        let frame = desk(Rgb(200, 0, 0));
        let mut painter = Painter::default();
        let now = Instant::now();
        for _ in 0..3 {
            let painted = painter.paint_from(&mut lamps, &looks, &job(&["a"]), Some(&frame), now);
            assert!(painted.on_desk && painted.error.is_none());
            assert_eq!(painted.pause, Duration::from_millis(250));
        }
        let sent = |color| {
            Call::Sent(Frame {
                keys: vec![],
                zones: vec![color; 2],
            })
        };
        assert_eq!(*a.calls.lock().unwrap(), [sent(Rgb(200, 0, 0))]);
        assert_eq!(*b.calls.lock().unwrap(), [sent(Rgb(4, 5, 6))]);
        // Wyłączenie wspólnego RGB wraca do własnego wyglądu bez oddawania.
        painter.paint_from(&mut lamps, &looks, &job(&[]), None, now);
        assert_eq!(a.calls.lock().unwrap()[1], sent(Rgb(1, 2, 3)));
        assert_eq!(b.calls.lock().unwrap().len(), 1);
    }

    #[test]
    fn the_preview_sees_the_sent_frame_and_the_device_gets_its_lights_back_once() {
        let fake = Fake::default();
        let mut lamps = [lamp("preview", &fake)];
        let key = lamps[0].key.clone();
        let mut painter = Painter::default();
        let now = Instant::now();
        let ours = [look(Effect::Solid, Rgb(7, 8, 9))];
        painter.paint_from(&mut lamps, &ours, &job(&[]), None, now);
        assert_eq!(
            ngine_core::live::latest(&key).unwrap().zones,
            [Rgb(7, 8, 9); 2]
        );
        for _ in 0..2 {
            painter.paint_from(&mut lamps, &[Look::default()], &job(&[]), None, now);
        }
        assert_eq!(ngine_core::live::latest(&key), None);
        assert_eq!(fake.calls.lock().unwrap()[1..], [Call::Released]);
        // Nietknięte urządzenie nie dostaje nawet polecenia oddania świateł.
        lamps[0].release();
        assert_eq!(fake.calls.lock().unwrap().len(), 2);
    }

    #[test]
    fn a_broken_device_waits_and_does_not_stop_its_neighbour() {
        let (a, b) = (Fake::default(), Fake::default());
        *a.broken.lock().unwrap() = Some(Error::Unavailable);
        let mut lamps = [lamp("a", &a), lamp("b", &b)];
        let looks = [
            look(Effect::Solid, Rgb(1, 1, 1)),
            look(Effect::Solid, Rgb(2, 2, 2)),
        ];
        let mut painter = Painter::default();
        let now = Instant::now();
        let first = painter.paint_from(&mut lamps, &looks, &job(&[]), None, now);
        assert_eq!(first.error, Some(Error::Unavailable));
        assert_eq!(b.calls.lock().unwrap().len(), 1);
        *a.broken.lock().unwrap() = None;
        let soon = painter.paint_from(&mut lamps, &looks, &job(&[]), None, now);
        assert!(soon.error.is_none() && a.calls.lock().unwrap().is_empty());
        let later = now + Retry::PAUSES[0];
        painter.paint_from(&mut lamps, &looks, &job(&[]), None, later);
        assert_eq!(a.calls.lock().unwrap().len(), 1);
    }

    #[test]
    fn a_first_frame_that_failed_still_has_to_be_taken_back() {
        let fake = Fake::default();
        let mut lamps = [lamp("owed", &fake)];
        let mut painter = Painter::default();
        let now = Instant::now();
        let ours = [look(Effect::Solid, Rgb(1, 1, 1))];
        *fake.broken.lock().unwrap() = Some(Error::Unavailable);
        painter.paint_from(&mut lamps, &ours, &job(&[]), None, now);
        *fake.broken.lock().unwrap() = None;
        let later = now + Retry::PAUSES[0];
        painter.paint_from(&mut lamps, &[Look::default()], &job(&[]), None, later);
        assert_eq!(*fake.calls.lock().unwrap(), [Call::Released]);
        assert!(!lamps[0].is_owed());
    }

    #[test]
    fn a_choice_made_elsewhere_stays_until_the_look_or_the_map_changes() {
        let fake = Fake::default();
        let mut lamps = [lamp("yielded", &fake)];
        let mut painter = Painter::default();
        let mut now = Instant::now();
        let first = [look(Effect::Solid, Rgb(1, 1, 1))];
        let sent = || fake.calls.lock().unwrap().len();
        *fake.broken.lock().unwrap() = Some(Error::ChangedMeanwhile);
        let painted = painter.paint_from(&mut lamps, &first, &job(&[]), None, now);
        assert!(painted.error.is_none() && !lamps[0].is_owed());
        *fake.broken.lock().unwrap() = None;
        now += Retry::PAUSES[2];
        painter.paint_from(&mut lamps, &first, &job(&[]), None, now);
        assert_eq!(sent(), 0);

        // Przebudowa listy urządzeń też nie odbiera wyboru.
        let [old] = lamps;
        let (_, yielded) = old.into_yielded().unwrap();
        let mut lamps = [lamp("yielded", &fake).yielding(Some(yielded.clone()))];
        painter.paint_from(&mut lamps, &first, &job(&[]), None, now);
        assert_eq!(sent(), 0);
        let second = [look(Effect::Solid, Rgb(2, 2, 2))];
        painter.paint_from(&mut lamps, &second, &job(&[]), None, now);
        assert_eq!(sent(), 1);

        let mut lamps = [lamp("yielded", &fake).yielding(Some(yielded))];
        let mut newer = job(&[]);
        newer.revision += 1;
        painter.paint_from(&mut lamps, &first, &newer, None, now);
        assert_eq!(sent(), 2);
    }

    #[test]
    fn sleeping_devices_are_asked_often_and_broken_ones_less_and_less() {
        let now = Instant::now();
        let mut retry = Retry::default();
        for _ in 0..4 {
            retry.failed(now, Error::Asleep);
            assert!(retry.due(now + Retry::PAUSES[0]));
        }
        for pause in [0, 1, 2, 2] {
            retry.failed(now, Error::Unavailable);
            assert!(!retry.due(now));
            assert_eq!(retry.next, Some(now + Retry::PAUSES[pause]));
        }
    }

    #[test]
    fn a_per_key_device_gets_the_desk_as_key_codes() {
        let fake = Fake::default();
        let mut keyboard = lamp("board", &fake);
        keyboard.part = Element::Keyboard;
        keyboard.shape = Shape::Keys { full: false };
        let frame = from_desk(&desk(Rgb(0, 9, 0)), &keyboard);
        assert!(frame.zones.is_empty());
        assert!(frame.keys.iter().all(|(hid, _)| !(83..=99).contains(hid)));
        assert_eq!(frame.key(4), Some(Rgb(0, 9, 0)));
    }
}
