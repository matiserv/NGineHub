//! Jedno urządzenie i to, co na nim świeci. Tak samo dla OpenRGB i dla marek,
//! z którymi program rozmawia sam.
use super::{Job, Status, Targets, allowed};
use ngine_core::{
    asleep::Asleep,
    desk::{SyncClock, SyncFrame, SyncProfile},
    device::{Error, frame_turn},
    hid::lent,
    keys::KEYS,
    layout::{Element, Layout},
    lights::{
        self, Look, LooksCache, Output, Renderer, Shape, channels,
        rates::{self, Rate},
        watch,
    },
    live::{Frame, Publisher},
    pacing::Pace,
    trace,
};
use std::{
    collections::HashMap,
    time::{Duration, Instant},
};

/// Tak często sprawdzamy zapis tuż po zmianie.
pub(super) const IDLE: Duration = Duration::from_millis(250);
/// Kopie profilu i mapy w `SyncClock` żyją do sekundy, więc po każdej zmianie
/// zaglądamy jeszcze przez chwilę.
const SETTLE: Duration = Duration::from_millis(1250);
/// Potem nieruchomy obraz czeka na dzwonek. Tak rzadko zaglądamy mimo to, na
/// wypadek przegapionej zmiany.
const REST: Duration = Duration::from_secs(10);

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

    /// Następna próba albo `rest`, zależnie od tego, co będzie wcześniej.
    pub fn until(&self, rest: Instant) -> Instant {
        self.next.map_or(rest, |at| at.min(rest))
    }

    /// Urządzenie nagrywa teraz inny program. To nie awaria, więc wracamy szybko.
    pub fn stand_by(&mut self, now: Instant) {
        self.next = Some(now + Duration::from_secs(1));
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

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Shown {
    Sent,
    /// Urządzenie już to pokazuje.
    Same,
    /// Trwa zapis ustawień tego egzemplarza.
    Held,
}

/// Wyłącznie dla wyjść asynchronicznych. Porównujemy zapisany profil tego
/// urządzenia, bez czasu, klatki animacji i zmian innych lamp.
#[derive(Default)]
struct Selection {
    own: Option<Look>,
    desk: Option<SyncProfile>,
}

impl Selection {
    // Zgoda na podzespoły PC zmienia skład mapy, nie efekt lampy.
    fn effect(mut profile: SyncProfile) -> SyncProfile {
        profile.pc = false;
        profile
    }

    fn changed(&mut self, own: Option<&Look>, desk: Option<SyncProfile>) -> bool {
        if self.own.as_ref() == own && self.desk == desk {
            return false;
        }
        self.own = own.cloned();
        self.desk = desk;
        true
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
    /// Bufory następnej klatki i jej kanałów w kolejności urządzenia. Pierwszy
    /// zamienia się miejscami z `shown`, więc animacja nie przydziela pamięci.
    spare: Frame,
    wire: Frame,
    order: channels::Mapping,
    /// Urządzenie mogło dostać naszą klatkę, więc trzeba je będzie oddać.
    touched: bool,
    retry: Retry,
    /// Ktoś inny wybrał efekt przy tym wyglądzie i tej wersji zgłoszenia.
    /// Dopóki się nie zmienią, światła należą do niego.
    yielded: Option<(u64, Look)>,
    selection: Option<Box<Selection>>,
    pace: Pace,
    /// Coś mogło się zmienić od ostatniej klatki.
    stale: bool,
    /// Obraz zmienia się sam.
    moving: bool,
    source: Source,
    /// Termin minął, zanim zaczęła się bieżąca klatka.
    due: bool,
}

impl Lamp {
    pub fn new(
        key: String,
        part: Element,
        instance: Option<String>,
        shape: Shape,
        mut output: Box<dyn Output>,
        published: bool,
    ) -> Self {
        Self {
            selection: output.track_queue(&key).then(Box::default),
            publisher: published.then(|| Publisher::new(&key)),
            outputs: Default::default(),
            pace: Pace::new(&key),
            key,
            part,
            instance,
            shape,
            output,
            shown: None,
            spare: Frame::default(),
            wire: Frame::default(),
            order: channels::Mapping::default(),
            touched: false,
            retry: Retry::default(),
            yielded: None,
            stale: true,
            moving: false,
            source: Source::Device,
            due: false,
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

    /// Oddane wyjście nadal jest na mapie. Nie potrzebuje obrazu dopóki
    /// jego efekt się nie zmieni. Przy zmianie pobierz już pierwszą klatkę.
    fn needs_global(&self, layout: &Layout, profile: SyncProfile, revision: u64) -> bool {
        if !layout.uses_global(self.part, self.instance.as_deref()) {
            return false;
        }
        let Some((seen, _)) = self.yielded else {
            return true;
        };
        match &self.selection {
            Some(selection) => selection.desk != Some(Selection::effect(profile)),
            None => revision != seen,
        }
    }

    fn needs_own(&self, look: &Look, revision: u64) -> bool {
        if self.source != Source::Own {
            return false;
        }
        let Some((seen, old)) = &self.yielded else {
            return true;
        };
        match &self.selection {
            Some(selection) => selection.own.as_ref() != Some(look),
            None => *seen != revision || old != look,
        }
    }

    fn is_due(&self, now: Instant) -> bool {
        (self.stale || self.moving) && self.pace.is_due(now) && self.retry.due(now)
    }

    /// Kiedy trzeba tu wrócić. Nieruchomy obraz nie ma terminu.
    fn next(&self, now: Instant) -> Option<Instant> {
        let next = self.pace.next().max(self.retry.next);
        if self.stale || self.moving {
            return Some(next.unwrap_or(now));
        }
        if self.touched && self.yielded.is_none() {
            return self.output.refresh_at().map(|t| t.max(next.unwrap_or(now)));
        }
        None
    }

    fn tune(&mut self, rate: Rate) {
        let shortest = self.output.pause();
        let interval = rate.interval(shortest, self.output.usual_pause());
        self.pace.tune(interval, shortest);
    }

    /// Egzemplarz w tej samej postaci co na stronie urządzenia. Części komputera
    /// mają go tylko w kluczu.
    fn gate(&self) -> &str {
        let parts = self.key.split_once('/');
        parts.map_or(&self.key, |(_, instance)| instance)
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
    ) -> Result<Shown, Error> {
        if let Err(error) = self.output.status() {
            if error == Error::ChangedMeanwhile {
                self.touched = false;
            } else {
                self.retry.failed(now, error);
            }
            self.shown = None;
            self.publish(&Frame::default());
            return Err(error);
        }
        let unchanged = match &frame {
            Some(frame) => order == self.order && self.shown.as_ref() == Some(frame),
            None => !self.touched && self.shown.is_none(),
        };
        if unchanged && (frame.is_none() || !self.output.refresh()) {
            self.spare = frame.unwrap_or_default();
            return Ok(Shown::Same);
        }
        let Some(turn) = frame_turn(self.gate(), Duration::ZERO) else {
            self.spare = frame.unwrap_or_default();
            return Ok(Shown::Held);
        };
        let result = match &frame {
            Some(frame) => {
                // Błąd może przyjść już po przejęciu świateł.
                self.touched = true;
                // Jedno miejsce dla urządzeń Direct, OpenRGB i sieci.
                let ports = self.outputs.ports.iter();
                let ports = ports.map(|p| (p.id.as_str(), p.start, p.count));
                let wire = order.for_ports_in(frame, ports, &mut self.wire);
                let start = Instant::now();
                let sent = {
                    let _frame = trace::streaming();
                    self.output.send(wire)
                };
                if sent.is_ok() {
                    if self.selection.is_some() {
                        self.pace.posted(start);
                    } else {
                        self.pace.sent(start, Instant::now());
                    }
                }
                self.pace.dropped(self.output.dropped());
                sent
            }
            None => self.output.release(),
        };
        turn.settle(self.output.settles());
        match result {
            Ok(()) => {
                self.retry = Retry::default();
                self.touched = frame.is_some();
                self.publish(frame.as_ref().unwrap_or(&Frame::default()));
                self.spare = std::mem::replace(&mut self.shown, frame).unwrap_or_default();
                self.order = order;
                Ok(Shown::Sent)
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
        // Hub czeka na zakończenie pracy do półtorej sekundy. Nie wolno
        // przerywać zapisu nawet przy zamykaniu programu.
        const PATIENCE: Duration = Duration::from_secs(1);
        if self.touched
            && let Some(turn) = frame_turn(self.gate(), PATIENCE)
        {
            self.touched = self.output.release().is_err();
            turn.settle(self.output.settles());
        }
        self.shown = None;
        self.publish(&Frame::default());
    }

    /// Urządzenie idzie na czas nagrania do innego programu. Swoje światła
    /// odzyskuje raz, a potem nic już do niego nie wysyłamy.
    pub fn stand_by(&mut self, now: Instant) {
        if self.touched
            && !lent::is_lent(self.gate())
            && let Some(turn) = frame_turn(self.gate(), Duration::ZERO)
        {
            self.touched = self.output.release().is_err();
            turn.settle(self.output.settles());
        }
        self.shown = None;
        self.publish(&Frame::default());
        self.stale = true;
        self.retry.stand_by(now);
    }

    /// Po uśpieniu komputera urządzenie mogło stracić kolory.
    fn resend(&mut self) {
        self.shown = None;
        self.pace.restart();
    }
}

/// Czy wspólne RGB porusza obraz tego urządzenia. Ruch w innej grupie go nie
/// dotyczy.
fn is_desk_moving(frame: &SyncFrame, lamp: &Lamp) -> bool {
    let own = frame.for_device(lamp.part, lamp.instance.as_deref());
    own.profile.brightness > 0. && own.profile.animated()
}

/// Klatka mapy biurka dla jednego urządzenia, w miejscu poprzedniej.
fn desk_into(desk: &SyncFrame, lamp: &Lamp, frame: &mut Frame) {
    let instance = lamp.instance.as_deref();
    let Frame { keys, zones } = frame;
    keys.clear();
    zones.clear();
    match &lamp.shape {
        Shape::Keys { full } => {
            let light = desk.sampler(lamp.part, instance);
            let own = KEYS.iter().filter(|key| *full || !key.is_numpad());
            keys.extend(own.map(|key| (key.hid, light.key(key.x, key.row.into()))));
        }
        Shape::Zones(spots) | Shape::Board { spots, .. } => {
            desk.sample_spots_into(lamp.part, instance, spots, zones);
        }
    }
}

pub(super) struct Painted {
    /// Do tego czasu nie ma nic do zrobienia, o ile nic się nie zmieni.
    pub until: Instant,
    /// Choć jedno urządzenie jest teraz częścią wspólnego RGB.
    pub on_desk: bool,
    /// Pierwszy błąd w tej klatce. Pozostałe urządzenia i tak dostały swoją.
    pub error: Option<Error>,
}

/// Podmienia wygląd urządzenia o podanym kluczu, jeśli zapisany jest inny.
type Refresh = Box<dyn FnMut(&str, &mut Look)>;

/// Zegar i zapisane wyglądy jednego wątku.
pub(super) struct Painter {
    clock: SyncClock,
    renderer: Renderer,
    channels: channels::Settings,
    refresh: Refresh,
    /// Wyglądy kolejnych urządzeń z poprzedniej klatki. Kopiujemy je dopiero
    /// po zmianie.
    looks: Vec<Look>,
    /// Ostatnia odpowiedź `is_ours`.
    asked: Look,
    revision: u64,
    /// Wersja zapisanych ustawień z `watch`.
    settings: u64,
    last: Instant,
    asleep: Asleep,
    /// Do tego czasu kopie zapisu mogą być jeszcze stare.
    settled: Instant,
    checked: Instant,
    fresh: bool,
    slept: bool,
    faults: Faults,
}

/// Ostatni błąd każdego urządzenia. Ponowne próby niczego nowego nie mówią,
/// a otwarta od nowa lampa nie pamięta poprzedniej.
#[derive(Default)]
struct Faults(HashMap<String, Error>);

impl Faults {
    fn is_new(&mut self, key: &str, error: Error) -> bool {
        // Uśpiona mysz to nie awaria.
        error != Error::Asleep && self.0.insert(key.to_owned(), error) != Some(error)
    }

    fn note(&mut self, key: &str, part: Element, error: Error) {
        if self.is_new(key, error) {
            // Klucz wskazuje egzemplarz, więc do dziennika nie trafia.
            trace::error("rgb", format_args!("{part:?}: {error:?}"));
        }
    }
}

impl Default for Painter {
    fn default() -> Self {
        let mut looks = LooksCache::default();
        Self::new(Box::new(move |key, look| {
            let saved = looks.current().get(key);
            if saved != Some(look) {
                *look = saved.cloned().unwrap_or_default();
            }
        }))
    }
}

impl Painter {
    #[cfg(test)]
    pub fn with(mut read: impl FnMut(&str) -> Look + 'static) -> Self {
        Self::new(Box::new(move |key, look| *look = read(key)))
    }

    fn new(refresh: Refresh) -> Self {
        let now = Instant::now();
        Self {
            clock: SyncClock::default(),
            renderer: Renderer::default(),
            channels: channels::Settings::default(),
            refresh,
            looks: Vec::new(),
            asked: Look::default(),
            revision: 0,
            settings: watch::revision(),
            last: now,
            asleep: Asleep::new(now),
            settled: now + SETTLE,
            checked: now,
            fresh: true,
            slept: false,
            faults: Faults::default(),
        }
    }

    /// Początek każdego obrotu pętli. Rozpoznaje, czy od poprzedniego coś mogło
    /// się zmienić.
    pub fn wake(&mut self, job: &Job) -> Instant {
        self.wake_at(Instant::now(), job.revision, watch::revision())
    }

    fn wake_at(&mut self, now: Instant, revision: u64, settings: u64) -> Instant {
        if self.revision != revision || self.settings != settings {
            self.settled = now + SETTLE;
        }
        if self.revision != revision {
            // Po zapisie mapy nie czekamy na wygaśnięcie starej kopii układu.
            self.clock = SyncClock::default();
        }
        (self.revision, self.settings) = (revision, settings);
        self.slept = self.asleep.passed(now);
        self.last = now;
        self.fresh = self.slept || now < self.settled || now - self.checked >= REST;
        if self.fresh {
            self.checked = now;
        }
        now
    }

    /// Kiedy zajrzeć, gdy nic się nie rusza i nikt nie zadzwoni.
    pub fn rest(&self) -> Instant {
        if self.last < self.settled {
            self.last + IDLE
        } else {
            self.checked + REST
        }
    }

    pub fn idle(&mut self) {
        self.clock.stop();
        self.renderer.step(std::iter::empty());
        self.looks.clear();
    }

    pub fn fault(&mut self, key: &str, part: Element, error: Error) {
        self.faults.note(key, part, error);
    }

    /// Czy zapisany wygląd każe programowi przejąć światła.
    pub fn is_ours(&mut self, key: &str) -> bool {
        (self.refresh)(key, &mut self.asked);
        self.asked.is_ours()
    }

    /// Klatka dla urządzeń, którym minął termin. Wcześniej wywołaj `wake`.
    pub fn paint(&mut self, lamps: &mut [Lamp], job: &Job) -> Painted {
        let now = Instant::now();
        if lamps.is_empty() {
            self.idle();
            return self.painted(lamps, now, None);
        }
        if self.slept {
            lamps.iter_mut().for_each(Lamp::resend);
        }
        for lamp in lamps.iter_mut() {
            lamp.stale |= self.fresh
                || (lamp.touched
                    && (lamp.output.refresh()
                        || lamp.output.refresh_at().is_some_and(|t| t <= now)));
        }
        if !lamps.iter().any(|lamp| lamp.is_due(now)) {
            return self.painted(lamps, now, None);
        }
        self.channels = channels::current();
        let mut looks = std::mem::take(&mut self.looks);
        looks.resize_with(lamps.len(), Look::default);
        for (lamp, look) in lamps.iter().zip(&mut looks) {
            (self.refresh)(&lamp.key, look);
        }
        let desk = if job.targets.any() {
            self.clock.frame_when(|layout, profile| {
                lamps
                    .iter()
                    .filter(|lamp| {
                        allowed(lamp.part, profile.pc) && lamp.on_desk(&job.targets, layout)
                    })
                    .map(|lamp| lamp.needs_global(layout, *profile, job.revision))
                    .max()
            })
        } else {
            self.clock.stop();
            None
        };
        let painted = self.paint_from(lamps, &looks, job, desk.as_ref(), now);
        self.looks = looks;
        if let Some(desk) = desk {
            self.clock.recycle(desk);
        }
        painted
    }

    fn paint_from(
        &mut self,
        lamps: &mut [Lamp],
        looks: &[Look],
        job: &Job,
        desk: Option<&SyncFrame>,
        now: Instant,
    ) -> Painted {
        for (lamp, look) in lamps.iter_mut().zip(looks) {
            let on_desk = desk.is_some_and(|frame| {
                allowed(lamp.part, frame.profile.pc) && lamp.on_desk(&job.targets, &frame.layout)
            });
            lamp.source = source(on_desk, look);
            lamp.due = lamp.is_due(now);
        }
        let own = lamps.iter().zip(looks);
        let own = own.filter(|(lamp, look)| lamp.needs_own(look, job.revision));
        self.renderer.step(own.map(|(_, look)| &look.lighting));
        let mut error = None;
        let mut handed_over = false;
        let outputs = lights::outputs::current();
        let rates = rates::current();
        for (lamp, look) in lamps.iter_mut().zip(looks).filter(|(lamp, _)| lamp.due) {
            (lamp.stale, lamp.moving) = (false, false);
            if lent::is_leaving(lamp.gate()) {
                lamp.stand_by(now);
                continue;
            }
            if let Some(selection) = &mut lamp.selection {
                let profile = desk.filter(|_| lamp.source == Source::Desk).map(|frame| {
                    Selection::effect(
                        frame
                            .for_device(lamp.part, lamp.instance.as_deref())
                            .profile,
                    )
                });
                let own = (lamp.source == Source::Own).then_some(look);
                if selection.changed(own, profile) {
                    if lamp.source != Source::Device {
                        lamp.output.selected();
                    }
                    // Nawet identyczny kolor może być początkiem nowego efektu.
                    lamp.shown = None;
                } else if lamp.yielded.is_some() {
                    continue;
                }
            } else if lamp
                .yielded
                .as_ref()
                .is_some_and(|(revision, seen)| *revision == job.revision && seen == look)
            {
                continue;
            }
            lamp.yielded = None;
            lamp.tune(rates.rate(&lamp.key));
            let mut frame = std::mem::take(&mut lamp.spare);
            let is_lit = match (lamp.source, desk) {
                (Source::Desk, Some(desk)) => {
                    lamp.moving = is_desk_moving(desk, lamp);
                    desk_into(desk, lamp, &mut frame);
                    true
                }
                (Source::Own, _) => {
                    lamp.moving = lights::is_moving(&look.lighting);
                    let shape = &lamp.shape;
                    self.renderer.paint_into_for(
                        lamp.part,
                        lamp.instance.as_deref(),
                        shape,
                        look,
                        &mut frame,
                    )
                }
                _ => false,
            };
            let probe = lights::argb::testing(&lamp.key);
            let probing = probe.as_ref().is_some_and(|id| {
                lamp.outputs
                    .ports
                    .iter()
                    .any(|p| &p.id == id && p.count > 0)
            });
            if probing {
                lamp.moving = true;
                if !is_lit {
                    frame = Frame::default();
                    frame
                        .zones
                        .resize(lamp.shape.spots().len(), ngine_core::config::Rgb(0, 0, 0));
                }
            }
            let is_lit = is_lit || probing;
            if is_lit {
                lamp.outputs
                    .paint(&lamp.key, probe.as_deref(), &mut frame.zones);
                lamp.outputs.mask(&outputs, &lamp.key, &mut frame.zones);
            }
            let frame = is_lit.then_some(frame);
            match lamp.show(frame, now, self.channels.mapping(lamp.part, &lamp.key)) {
                Ok(Shown::Sent) => {
                    self.faults.0.remove(&lamp.key);
                }
                Ok(Shown::Same) => {}
                // Po zapisie pójdzie najnowszy obraz.
                Ok(Shown::Held) => lamp.stale = true,
                Err(Error::ChangedMeanwhile) => {
                    handed_over = true;
                    lamp.yielded = Some((job.revision, look.clone()));
                    lamp.moving = false;
                }
                Err(why) => {
                    lamp.stale = true;
                    self.faults.note(&lamp.key, lamp.part, why);
                    error.get_or_insert(why);
                }
            }
        }
        if handed_over {
            // Ostatni klient zwalnia źródło przed długim oczekiwaniem na zmianę.
            if !lamps
                .iter()
                .any(|lamp| lamp.source == Source::Desk && lamp.yielded.is_none())
            {
                self.clock.stop();
            }
            if !lamps
                .iter()
                .any(|lamp| lamp.source == Source::Own && lamp.yielded.is_none())
            {
                self.renderer.step(std::iter::empty());
            }
        }
        // Kontrolery jednej marki dzielą wątek i połączenie, więc każdy czeka
        // też na pozostałe.
        let end = Instant::now().max(now);
        for lamp in lamps.iter_mut().filter(|lamp| lamp.due) {
            lamp.pace.finish(now, end, lamp.moving);
        }
        self.painted(lamps, end, error)
    }

    fn painted(&self, lamps: &[Lamp], now: Instant, error: Option<Error>) -> Painted {
        let next = lamps.iter().filter_map(|lamp| lamp.next(now)).min();
        Painted {
            until: next.map_or(self.rest(), |at| at.min(self.rest())),
            on_desk: lamps
                .iter()
                .any(|lamp| lamp.source == Source::Desk && lamp.yielded.is_none()),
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

    mod memory;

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

    fn from_desk(desk: &SyncFrame, lamp: &Lamp) -> Frame {
        let mut frame = Frame::default();
        desk_into(desk, lamp, &mut frame);
        frame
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
                instances: ids
                    .iter()
                    .map(|id| (Element::Mouse, (*id).to_owned()))
                    .collect(),
                ..Default::default()
            },
            revision: 0,
        }
    }

    #[test]
    fn empty_roster_drops_the_local_desk_input_before_early_return() {
        let mut painter = Painter::with(|_| Look::default());
        painter.renderer.moment.desk = Some(Vec::new());
        painter.looks.push(Look::default());
        let result = painter.paint(&mut [], &job(&[]));
        assert!(painter.renderer.moment.desk.is_none());
        assert!(painter.looks.is_empty());
        assert!(!result.on_desk);
    }

    /// Malarz z udawanym czasem. Każde malowanie następuje po zmianie zapisu
    /// i sekundę po poprzednim, więc żaden termin go nie wstrzymuje.
    struct Stage {
        painter: Painter,
        now: Instant,
    }

    impl Stage {
        fn new() -> Self {
            Self {
                painter: Painter::default(),
                now: Instant::now(),
            }
        }

        fn paint(
            &mut self,
            lamps: &mut [Lamp],
            looks: &[Look],
            job: &Job,
            desk: Option<&SyncFrame>,
        ) -> Painted {
            self.now += Duration::from_secs(1);
            for lamp in lamps.iter_mut() {
                lamp.stale = true;
            }
            self.painter.paint_from(lamps, looks, job, desk, self.now)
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
        assert!(!is_desk_moving(&frame, &board));
        library.active_mut().effects.insert(
            mouse,
            SyncProfile {
                mode: SyncMode::Wave,
                ..effect
            },
        );
        let frame = SyncFrame::new(base, library.effective_layout(), vec![], 0);
        assert_eq!(from_desk(&frame, &board).key(4), Some(effect.color));
        // Ruch w grupie myszy nie każe liczyć nieruchomej klawiatury.
        assert!(frame.animated() && !is_desk_moving(&frame, &board));
        assert!(is_desk_moving(&frame, &lamp("a", &Fake::default())));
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
        let mut stage = Stage::new();
        let mut own = look(Effect::Solid, Rgb(233, 5, 7));
        own.zones.insert(0, Rgb(20, 30, 40));
        let looks = [own];
        let frame = desk(Rgb(0, 200, 0));
        stage.paint(&mut lamps, &looks, &job(&[]), None);
        stage.paint(&mut lamps, &looks, &job(&["a"]), Some(&frame));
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
        stage.paint(&mut lamps, &looks, &job(&["a"]), Some(&grouped));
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
        let mut stage = Stage::new();
        for _ in 0..3 {
            let painted = stage.paint(&mut lamps, &looks, &job(&["a"]), Some(&frame));
            assert!(painted.on_desk && painted.error.is_none());
            // Nieruchomy obraz nie ma następnego terminu.
            assert_eq!(painted.until, stage.painter.rest());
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
        stage.paint(&mut lamps, &looks, &job(&[]), None);
        assert_eq!(a.calls.lock().unwrap()[1], sent(Rgb(1, 2, 3)));
        assert_eq!(b.calls.lock().unwrap().len(), 1);
    }

    #[test]
    fn sdk_boards_keep_the_wire_order_and_use_their_own_position() {
        use ngine_core::lights::{Board, Spot};
        let part = Element::Keyboard;
        let mut layout = Layout::default();
        layout.assign_exact(part, "a", "Board #1");
        layout.assign_exact(part, "b", "Board #2");
        let second = layout.slots(part).nth(1).unwrap();
        layout.move_to(second, 49., 8.);
        let profile = SyncProfile {
            enabled: true,
            mode: SyncMode::Rainbow,
            ..Default::default()
        };
        let frame = SyncFrame::new(profile, layout, vec![], 250);
        let spots = (0..104).map(|i| Spot::new((i % 22) as f32 / 21., (i / 22) as f32 / 4.));
        let board = Lamp::new(
            "test/gk500".into(),
            part,
            Some("b".into()),
            Shape::board(Board::FULL, spots),
            Box::new(Fake::default()),
            true,
        );
        let sent = from_desk(&frame, &board);
        assert!(sent.keys.is_empty());
        assert_eq!(sent.zones.len(), 104);
        for (color, spot) in sent.zones.iter().zip(board.shape.spots()) {
            assert_eq!(
                *color,
                frame.instance_point(part, Some("b"), spot.x, spot.y)
            );
        }
    }

    #[test]
    fn a_game_group_only_drives_the_assigned_twin_and_then_returns_to_its_local_look() {
        let (a, b) = (Fake::default(), Fake::default());
        let ids = ["sdk-game-a", "sdk-game-b"];
        let mut lamps = [lamp(ids[0], &a), lamp(ids[1], &b)];
        let mut layout = Layout::default();
        for id in ids {
            layout.assign(Element::Mouse, id, "Twin");
        }
        let first = layout.slots(Element::Mouse).next().unwrap();
        let live = Rgb(0, 204, 14);
        let base = SyncProfile {
            enabled: true,
            mode: SyncMode::Solid,
            brightness: 1.,
            ..Default::default()
        };
        let mut library = ngine_core::desk::studio::Library::new(base, layout);
        let group = library.add_group("Game").unwrap();
        assert!(library.toggle_member(group, first) && library.toggle_group(group));
        library.active_mut().effects.insert(
            group,
            SyncProfile {
                mode: SyncMode::Game,
                accent: live,
                ..base
            },
        );
        let scene =
            SyncFrame::new(base, library.effective_layout(), vec![], 0).with_game_level(Some(1.));
        let local = Rgb(30, 20, 10);
        let looks = [look(Effect::Solid, local), Look::default()];
        let mut stage = Stage::new();
        stage.paint(&mut lamps, &looks, &job(&ids), Some(&scene));
        stage.paint(&mut lamps, &looks, &job(&[]), None);
        let sent = |color| {
            Call::Sent(Frame {
                keys: vec![],
                zones: vec![color; 2],
            })
        };
        assert_eq!(*a.calls.lock().unwrap(), [sent(live), sent(local)]);
        assert!(b.calls.lock().unwrap().is_empty());
    }

    #[test]
    fn the_preview_sees_the_sent_frame_and_the_device_gets_its_lights_back_once() {
        let fake = Fake::default();
        let mut lamps = [lamp("preview", &fake)];
        let key = lamps[0].key.clone();
        let mut stage = Stage::new();
        let ours = [look(Effect::Solid, Rgb(7, 8, 9))];
        stage.paint(&mut lamps, &ours, &job(&[]), None);
        assert_eq!(
            ngine_core::live::latest(&key).unwrap().zones,
            [Rgb(7, 8, 9); 2]
        );
        for _ in 0..2 {
            stage.paint(&mut lamps, &[Look::default()], &job(&[]), None);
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
        let mut stage = Stage::new();
        let first = stage.paint(&mut lamps, &looks, &job(&[]), None);
        assert_eq!(first.error, Some(Error::Unavailable));
        assert_eq!(b.calls.lock().unwrap().len(), 1);
        *a.broken.lock().unwrap() = None;
        let soon = stage.paint(&mut lamps, &looks, &job(&[]), None);
        assert!(soon.error.is_none() && a.calls.lock().unwrap().is_empty());
        stage.now += Retry::PAUSES[0];
        stage.paint(&mut lamps, &looks, &job(&[]), None);
        assert_eq!(a.calls.lock().unwrap().len(), 1);
    }

    #[test]
    fn a_first_frame_that_failed_still_has_to_be_taken_back() {
        let fake = Fake::default();
        let mut lamps = [lamp("owed", &fake)];
        let mut stage = Stage::new();
        let ours = [look(Effect::Solid, Rgb(1, 1, 1))];
        *fake.broken.lock().unwrap() = Some(Error::Unavailable);
        stage.paint(&mut lamps, &ours, &job(&[]), None);
        *fake.broken.lock().unwrap() = None;
        stage.now += Retry::PAUSES[0];
        stage.paint(&mut lamps, &[Look::default()], &job(&[]), None);
        assert_eq!(*fake.calls.lock().unwrap(), [Call::Released]);
        assert!(!lamps[0].is_owed());
    }

    #[test]
    fn static_output_checks_its_worker_and_only_its_own_selection_resumes_it() {
        struct Queue(Fake);
        impl Output for Queue {
            fn send(&mut self, frame: &Frame) -> Result<(), Error> {
                self.0.send(frame)
            }
            fn track_queue(&mut self, _: &str) -> bool {
                true
            }
            fn selected(&mut self) {
                *self.0.broken.lock().unwrap() = None;
            }
            fn status(&self) -> Result<(), Error> {
                self.0.answer()
            }
        }
        let f = Fake::default();
        let mut lamps = [Lamp::new(
            "test/async".into(),
            Element::Mouse,
            Some("a".into()),
            Shape::line(Element::Mouse, 2),
            Box::new(Queue(f.clone())),
            false,
        )];
        let mut stage = Stage::new();
        let mut job = job(&[]);
        let first = [look(Effect::Solid, Rgb(1, 1, 1))];
        stage.paint(&mut lamps, &first, &job, None);
        *f.broken.lock().unwrap() = Some(Error::ChangedMeanwhile);
        stage.paint(&mut lamps, &first, &job, None);
        job.revision += 1;
        stage.paint(&mut lamps, &first, &job, None);
        assert_eq!(f.calls.lock().unwrap().len(), 1);
        let second = [look(Effect::Solid, Rgb(1, 2, 3))];
        assert!(!lamps[0].needs_own(&first[0], job.revision));
        assert!(lamps[0].needs_own(&second[0], job.revision));
        stage.paint(&mut lamps, &second, &job, None);
        assert_eq!(f.calls.lock().unwrap().len(), 2);
        job.targets.instances = [(Element::Mouse, "a".into())].into();
        let mut frame = desk(Rgb(4, 5, 6));
        stage.paint(&mut lamps, &second, &job, Some(&frame));
        assert_eq!(f.calls.lock().unwrap().len(), 3);
        *f.broken.lock().unwrap() = Some(Error::ChangedMeanwhile);
        stage.paint(&mut lamps, &second, &job, Some(&frame));
        frame.profile.pc = !frame.profile.pc;
        job.revision += 1;
        assert!(!lamps[0].needs_global(&frame.layout, frame.profile, job.revision));
        let changed = SyncProfile {
            mode: SyncMode::Image,
            ..frame.profile
        };
        assert!(lamps[0].needs_global(&frame.layout, changed, job.revision));
        stage.paint(&mut lamps, &second, &job, Some(&frame));
        assert_eq!(f.calls.lock().unwrap().len(), 3);
        stage.paint(&mut lamps, &second, &job, None);
        assert_eq!(f.calls.lock().unwrap().len(), 4);
        *f.broken.lock().unwrap() = Some(Error::Unavailable);
        assert_eq!(
            stage.paint(&mut lamps, &second, &job, None).error,
            Some(Error::Unavailable)
        );
    }

    #[test]
    fn a_choice_made_elsewhere_stays_until_the_look_or_the_map_changes() {
        let fake = Fake::default();
        let mut lamps = [lamp("yielded", &fake)];
        let mut stage = Stage::new();
        let first = [look(Effect::Solid, Rgb(1, 1, 1))];
        let sent = || fake.calls.lock().unwrap().len();
        *fake.broken.lock().unwrap() = Some(Error::ChangedMeanwhile);
        let painted = stage.paint(&mut lamps, &first, &job(&[]), None);
        assert!(painted.error.is_none() && !lamps[0].is_owed());
        *fake.broken.lock().unwrap() = None;
        stage.now += Retry::PAUSES[2];
        stage.paint(&mut lamps, &first, &job(&[]), None);
        assert_eq!(sent(), 0);

        // Przebudowa listy urządzeń też nie odbiera wyboru.
        let [old] = lamps;
        let (_, yielded) = old.into_yielded().unwrap();
        let mut lamps = [lamp("yielded", &fake).yielding(Some(yielded.clone()))];
        stage.paint(&mut lamps, &first, &job(&[]), None);
        assert_eq!(sent(), 0);
        let second = [look(Effect::Solid, Rgb(2, 2, 2))];
        stage.paint(&mut lamps, &second, &job(&[]), None);
        assert_eq!(sent(), 1);

        let mut lamps = [lamp("yielded", &fake).yielding(Some(yielded))];
        let mut newer = job(&[]);
        newer.revision += 1;
        stage.paint(&mut lamps, &first, &newer, None);
        assert_eq!(sent(), 2);
    }

    #[test]
    fn each_device_keeps_its_own_rhythm_and_a_still_one_waits_for_a_change() {
        /// Szybki pasek obok myszy, która znosi klatkę co 90 ms.
        struct Fast(Fake);
        impl Output for Fast {
            fn send(&mut self, frame: &Frame) -> Result<(), Error> {
                self.0.send(frame)
            }
            fn pause(&self) -> Duration {
                Duration::from_millis(10)
            }
            fn usual_pause(&self) -> Duration {
                self.pause()
            }
        }
        let (slow, fast, still) = (Fake::default(), Fake::default(), Fake::default());
        let mut lamps = [lamp("a", &slow), lamp("b", &fast), lamp("still", &still)];
        lamps[1].output = Box::new(Fast(fast.clone()));
        let looks = [
            Look::default(),
            Look::default(),
            look(Effect::Solid, Rgb(1, 2, 3)),
        ];
        let SyncFrame {
            profile, layout, ..
        } = desk(Rgb(9, 9, 9));
        let profile = SyncProfile {
            mode: SyncMode::Rainbow,
            ..profile
        };
        let mut painter = Painter::default();
        let start = Instant::now();
        let mut now = start;
        for _ in 0..300 {
            let passed = (now - start).as_millis() as u64;
            if passed > 900 {
                break;
            }
            let frame = SyncFrame::new(profile, layout.clone(), vec![], passed);
            let painted =
                painter.paint_from(&mut lamps, &looks, &job(&["a", "b"]), Some(&frame), now);
            painter.last = now;
            now = painted.until.max(now);
        }
        let sent = |fake: &Fake| fake.calls.lock().unwrap().len();
        // Klatki o 0, 90, ... 900 ms i co 10 ms.
        assert_eq!((sent(&slow), sent(&fast), sent(&still)), (11, 91, 1));
        assert!(!lamps[2].stale && lamps[2].next(now).is_none());
    }

    /// Nagrywanie rozmowy programu producenta z urządzeniem.
    #[test]
    fn a_lent_device_gets_its_lights_back_once_and_ours_return_without_a_penalty() {
        // Oddanie widzi cały komputer, także te same testy w innym procesie.
        let key: &str = Box::leak(format!("{:032x}", std::process::id()).into());
        let fake = Fake::default();
        let mut lamps = [lamp("lent", &fake)];
        lamps[0].key = format!("mouse/{key}");
        let ours = [look(Effect::Solid, Rgb(7, 0, 0))];
        let mut stage = Stage::new();
        stage.paint(&mut lamps, &ours, &job(&[]), None);
        assert_eq!(fake.calls.lock().unwrap().len(), 1);

        let lending = std::thread::spawn(move || lent::lend(key).unwrap());
        while !lent::is_leaving(key) {
            std::thread::yield_now();
        }
        lamps[0].stale = true;
        let painted = stage.paint(&mut lamps, &ours, &job(&[]), None);
        assert!(painted.error.is_none());
        assert_eq!(fake.calls.lock().unwrap().last(), Some(&Call::Released));
        let lent = lending.join().unwrap();
        for _ in 0..5 {
            stage.now += Duration::from_secs(1);
            let painted = stage.paint(&mut lamps, &ours, &job(&[]), None);
            assert!(painted.error.is_none() && !lamps[0].is_owed());
        }
        assert_eq!(fake.calls.lock().unwrap().len(), 2);

        drop(lent);
        stage.now += Duration::from_secs(1);
        stage.paint(&mut lamps, &ours, &job(&[]), None);
        assert_eq!(fake.calls.lock().unwrap().len(), 3);
        assert_eq!(lamps[0].retry.failures, 0);
    }

    #[test]
    fn frames_wait_for_the_end_of_a_settings_save_and_the_newest_one_follows() {
        let fake = Fake::default();
        let mut lamps = [lamp("gate-save", &fake)];
        let mut stage = Stage::new();
        let saving = ngine_core::device::exclusive(lamps[0].gate()).unwrap();
        for red in 1..=3 {
            let ours = [look(Effect::Solid, Rgb(red, 0, 0))];
            let painted = stage.paint(&mut lamps, &ours, &job(&[]), None);
            assert!(painted.error.is_none() && lamps[0].stale);
            assert_eq!(
                painted.until.min(stage.now + Duration::from_millis(90)),
                painted.until
            );
        }
        assert!(fake.calls.lock().unwrap().is_empty());
        drop(saving);
        stage.paint(
            &mut lamps,
            &[look(Effect::Solid, Rgb(4, 0, 0))],
            &job(&[]),
            None,
        );
        let zones = vec![Rgb(4, 0, 0); 2];
        let newest = Call::Sent(Frame {
            keys: vec![],
            zones,
        });
        assert_eq!(*fake.calls.lock().unwrap(), [newest]);
        assert!(!lamps[0].stale);
    }

    #[test]
    fn a_change_is_checked_for_a_while_and_then_the_thread_rests() {
        let mut painter = Painter::with(|_| Look::default());
        let settings = painter.settings;
        let start = painter.last + Duration::from_secs(60);
        painter.last = start;
        painter.asleep = Asleep::new(start);
        let wake = |painter: &mut Painter, at, job| {
            painter.wake_at(at, job, settings);
            (painter.fresh, painter.rest() - at)
        };
        assert_eq!(wake(&mut painter, start, 0), (true, REST));
        // Klatka sąsiada nie każe liczyć nieruchomego obrazu od nowa.
        let frame = start + Duration::from_millis(40);
        assert!(!wake(&mut painter, frame, 0).0);
        let changed = start + Duration::from_secs(5);
        assert_eq!(wake(&mut painter, changed, 1), (true, IDLE));
        assert_eq!(wake(&mut painter, changed + IDLE, 1), (true, IDLE));
        let settled = changed + SETTLE;
        assert!(!wake(&mut painter, settled, 1).0);
        assert!(painter.rest() > settled + Duration::from_secs(8));
        painter.wake_at(settled + Duration::from_secs(40), 1, settings);
        assert!(painter.slept && painter.fresh);
    }

    #[test]
    fn an_error_is_recorded_once_until_the_device_works_again() {
        let mut faults = Faults::default();
        assert!(faults.is_new("a", Error::Unavailable));
        assert!(!faults.is_new("a", Error::Unavailable));
        assert!(faults.is_new("b", Error::Unavailable));
        assert!(faults.is_new("a", Error::NotPaired));
        assert!(!faults.is_new("c", Error::Asleep));
        faults.0.remove("a");
        assert!(faults.is_new("a", Error::NotPaired));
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
