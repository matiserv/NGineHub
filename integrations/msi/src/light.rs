//! Światła myszy VERSA PRO WIRELESS i stacji MOUSE DOCK PRO. Polecenia nagrano
//! z Mystic Light. Opis: docs/protocols/msi-versa.md.

use std::{
    collections::HashMap,
    sync::{LazyLock, Mutex, MutexGuard, PoisonError},
    time::{Duration, Instant},
};

use ngine_core::{
    adapters::{HardwareSnapshot, UsbInstance},
    config::Rgb,
    device::{Battery, Connection, Error, Input, LightZone, Origin, Setting, Settings, Storage},
    layout::Element,
    lights::{Output, Shape, Spot},
    live::Frame,
    protocols::{
        effects::{Effect, Effects, Look, Names, Paint},
        reports::Port,
    },
    t,
};
use ngine_ui::DirectLights;

use crate::link::{self, Command};

mod memory;
#[cfg(test)]
mod tests;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Model {
    Mouse,
    Dock,
}

/// Efekt, tempo, jasność, kierunek, długość fali, barwy, zero i dwa kolory.
pub type Data = [u8; 13];

const STATIC: u8 = 0x01;
const WAVE: u8 = 0x05;
const OFF: u8 = 0xfe;
/// Pozostałe efekty używają jednego koloru.
const TWO_COLOURS: [u8; 4] = [0x02, 0x03, WAVE, 0x08];

const MEDIUM: u8 = 2;
const BRIGHTEST: u8 = 5;
const RIGHT: u8 = 1;
/// Panel nie ma takiej kontrolki, więc zostaje wartość domyślna MSI Center.
const WAVELENGTH: u8 = 2;
const OWN_COLOURS: u8 = 1;
const RAINBOW: u8 = 2;

const LINES: Names = &[
    (RIGHT, || t!("device.direction.right")),
    (2, || t!("device.direction.left")),
    (4, || t!("device.direction.down")),
    (5, || t!("device.direction.up")),
];
const TURNS: Names = &[
    (2, || t!("device.light.clockwise")),
    (1, || t!("device.light.counterclockwise")),
    (8, || t!("device.light.sweep")),
];

const EFFECTS: [Effect; 8] = [
    Effect::off(OFF, || t!("device.light.off")),
    Effect::still(STATIC, || t!("device.light.static")).painted(Paint::Chosen(1)),
    Effect::moving(0x02, || t!("device.light.breathing")).painted(Paint::ChosenOrOwn),
    Effect::moving(0x03, || t!("device.light.spectrum")).painted(Paint::ChosenOrOwn),
    Effect::moving(WAVE, || t!("device.light.waves"))
        .directed(LINES)
        .painted(Paint::ChosenOrOwn),
    Effect::moving(0x06, || t!("device.light.radar"))
        .directed(TURNS)
        .painted(Paint::ChosenOrOwn),
    Effect::moving(0x08, || t!("msi.effect.dance")).painted(Paint::ChosenOrOwn),
    // Stacja nie ma przycisków, więc nie zna tego efektu.
    Effect::moving(0x0c, || t!("device.light.press_on")).painted(Paint::ChosenOrOwn),
];

/// Kontrolki, które opisuje ten moduł. Usypianie świateł należy do myszy.
const CONTROLS: [Setting; 7] = [
    Setting::Effect,
    Setting::Brightness,
    Setting::Speed,
    Setting::Direction,
    Setting::RandomColour,
    Setting::Colour(1),
    Setting::Colour(2),
];

/// Domyślne barwy z MSI Center.
const COLOURS: [Rgb; 2] = [Rgb(0, 255, 255), Rgb(255, 0, 255)];

/// Strefy myszy i numery, którymi wybiera je polecenie `Zone`. Rolka i logo
/// świecą zawsze razem.
const ZONES: [(LightZone, u8, f32); 3] = [
    (LightZone::Left, 0x02, 0.1),
    (LightZone::Middle, 0x01, 0.5),
    (LightZone::Right, 0x04, 0.9),
];

pub fn is_control(setting: &Setting) -> bool {
    CONTROLS.contains(setting)
}

fn encode(look: &Look) -> Data {
    let Rgb(r, g, b) = look.colours[0];
    let is_pair = TWO_COLOURS.contains(&look.effect);
    let Rgb(r2, g2, b2) = if is_pair {
        look.colours[1]
    } else {
        Rgb(0, 0, 0)
    };
    // Obie wartości pochodzą z suwaków do 3 i do 5.
    let (speed, brightness) = (look.speed as u8, look.brightness as u8);
    let mode = if look.own_colours {
        RAINBOW
    } else {
        OWN_COLOURS
    };
    let direction = look.direction.max(RIGHT);
    [
        look.effect,
        speed,
        brightness,
        direction,
        WAVELENGTH,
        mode,
        0,
        r,
        g,
        b,
        r2,
        g2,
        b2,
    ]
}

/// Tak Mystic Light wysyła kolor na żywo.
fn steady(Rgb(r, g, b): Rgb) -> Data {
    [
        STATIC,
        MEDIUM,
        BRIGHTEST,
        RIGHT,
        WAVELENGTH,
        OWN_COLOURS,
        0,
        r,
        g,
        b,
        0,
        0,
        0,
    ]
}

/// Stały kolor strefy: przejście od tego koloru do niego samego.
fn steady_zone(Rgb(r, g, b): Rgb) -> Vec<u8> {
    let mut data = vec![STATIC, 0, 0, BRIGHTEST, RIGHT, 3, OWN_COLOURS];
    data.extend([0; 5]);
    data.extend([0, r, g, b, 100, r, g, b]);
    data
}

impl Model {
    fn find(pid: u16) -> Option<Self> {
        match pid {
            crate::mouse::PID => Some(Self::Mouse),
            link::DOCK => Some(Self::Dock),
            _ => None,
        }
    }

    pub fn shape(self) -> Shape {
        match self {
            Self::Mouse => Shape::zones(ZONES.map(|(zone, _, x)| Spot::new(x, 0.6).named(zone))),
            Self::Dock => Shape::line(Element::Strip, 1),
        }
    }

    fn element(self) -> Element {
        match self {
            Self::Mouse => Element::Mouse,
            Self::Dock => Element::Strip,
        }
    }

    fn effects(self) -> Effects {
        Effects {
            list: match self {
                Self::Mouse => &EFFECTS,
                Self::Dock => &EFFECTS[..EFFECTS.len() - 1],
            },
            brightness: 1..=u32::from(BRIGHTEST),
            speed: 1..=3,
        }
    }

    /// Mysz wpisuje w ramkę długość całego pola, a stacja zero.
    fn declared(self) -> u8 {
        match self {
            Self::Mouse => 0x20,
            Self::Dock => 0,
        }
    }

    fn shine(self, port: &mut dyn Port, data: &[u8]) -> Result<(), Error> {
        link::shine(port, Command::Light, self.declared(), data)
    }

    fn decode(self, data: &Data) -> Look {
        let &[
            effect,
            speed,
            brightness,
            direction,
            _,
            mode,
            _,
            r,
            g,
            b,
            r2,
            g2,
            b2,
        ] = data;
        let mut look = self.effects().usual(effect);
        look.speed = speed.into();
        look.brightness = brightness.into();
        look.direction = direction;
        look.own_colours = mode == RAINBOW;
        look.colours[..2].copy_from_slice(&[Rgb(r, g, b), Rgb(r2, g2, b2)]);
        look
    }

    /// Fabryczny wygląd obu urządzeń: tęczowa fala.
    fn usual(self) -> Data {
        let [Rgb(r, g, b), Rgb(r2, g2, b2)] = COLOURS;
        [
            WAVE, MEDIUM, 3, RIGHT, WAVELENGTH, RAINBOW, 0, r, g, b, r2, g2, b2,
        ]
    }

    /// Efekt z pamięci urządzenia i to, czego ono samo o nim nie mówi.
    fn stored(self, port: &mut dyn Port, id: &str) -> Result<(Data, &'static [Setting]), Error> {
        let ours = memory::load(id);
        if self == Self::Mouse {
            return Ok((ours.unwrap_or(self.usual()), &CONTROLS));
        }
        if let Some(taken) = all_taken().get(id) {
            return Ok((taken.own, taken.silent));
        }
        let reply = link::ask(port, Command::Light, &[])?;
        let told: Data = *reply.first_chunk().ok_or(Error::UnexpectedReply)?;
        Ok(match ours {
            Some(ours) if reported(ours) == told => (ours, &[]),
            _ => (guessed(told), &[Setting::Colour(1), Setting::Colour(2)]),
        })
    }

    pub fn describe(
        self,
        port: &mut dyn Port,
        id: &str,
        settings: Settings,
    ) -> Result<Settings, Error> {
        let (data, silent) = self.stored(port, id)?;
        let mut settings = self.controls(settings, &self.decode(&data));
        let silent = silent.iter().filter(|key| settings.value(**key).is_some());
        let silent: Vec<_> = silent.copied().collect();
        settings.not_reported.extend(silent);
        Ok(settings)
    }

    fn controls(self, settings: Settings, look: &Look) -> Settings {
        let settings = self.effects().describe(settings, look);
        if TWO_COLOURS.contains(&look.effect) && !look.own_colours {
            return settings.with(Setting::Colour(2), Input::Colour(look.colours[1]));
        }
        settings
    }

    fn look(self, settings: &Settings) -> Look {
        let mut look = self.effects().look(settings);
        for (number, (colour, usual)) in (1..).zip(look.colours.iter_mut().zip(COLOURS)) {
            *colour = settings.colour(Setting::Colour(number)).unwrap_or(usual);
        }
        look
    }

    /// Po zmianie efektu pokazuje jego kontrolki zamiast poprzednich.
    pub fn reshape(self, changed: Setting, mut draft: Settings) -> Settings {
        if !matches!(changed, Setting::Effect | Setting::RandomColour) {
            return draft;
        }
        let mut look = self.look(&draft);
        let directions = self
            .effects()
            .find(look.effect)
            .map_or(&[][..], |effect| effect.directions);
        if !directions.iter().any(|(code, _)| *code == look.direction) {
            look.direction = directions.first().map_or(0, |(code, _)| *code);
        }
        draft.retain(|setting| !is_control(&setting));
        self.controls(draft, &look)
    }

    /// Kolejność z Mystic Light: efekt, zapis do pamięci i jeszcze raz efekt.
    pub fn store(self, port: &mut dyn Port, id: &str, wanted: &Settings) -> Result<(), Error> {
        let data = encode(&self.look(wanted));
        self.shine(port, &data)?;
        link::shine(port, Command::StoreLight, 0, &[3])?;
        self.shine(port, &data)?;
        memory::store(id, &data);
        // Studio nie wie o zapisie, więc nieruchomy obraz sam by nie wrócił.
        let shown = all_taken().get_mut(id).map(|taken| {
            taken.own = data;
            taken.silent = &[];
            taken.shown.clone()
        });
        for (command, data) in shown.into_iter().flatten() {
            link::shine(port, command, self.declared(), &data)?;
        }
        Ok(())
    }
}

/// Tak stacja oddaje wysłany efekt: gubi zieloną składową obu kolorów,
/// a niebieską wpisuje na jej miejsce.
fn reported(data: Data) -> Data {
    let mut told = data;
    told[8] = data[9];
    told[11] = data[12];
    told[12] = 0;
    told
}

/// Najbliższy efekt, który pasuje do odpowiedzi stacji.
fn guessed(told: Data) -> Data {
    let mut data = told;
    data[12] = told[11];
    data
}

type Packet = (Command, Vec<u8>);

/// Cały obraz: jeden kolor wszędzie albo strefa po strefie.
fn packets(colours: &[Rgb]) -> Vec<Packet> {
    match colours {
        [first, rest @ ..] if rest.iter().all(|colour| colour == first) => {
            vec![(Command::Light, steady(*first).to_vec())]
        }
        _ => {
            let zones = colours.iter().enumerate();
            zones.flat_map(|(n, c)| zone_packets(n, *c)).collect()
        }
    }
}

fn zone_packets(index: usize, colour: Rgb) -> Vec<Packet> {
    let (_, code, _) = ZONES[index];
    vec![
        (Command::Zone, vec![code]),
        (Command::ZoneLight, steady_zone(colour)),
    ]
}

/// Największa różnica składowej.
fn distance(Rgb(r, g, b): Rgb, Rgb(r2, g2, b2): Rgb) -> u8 {
    r.abs_diff(r2).max(g.abs_diff(g2)).max(b.abs_diff(b2))
}

fn average(colours: &[Rgb]) -> Rgb {
    let count = colours.len().max(1);
    let mean = |part: fn(&Rgb) -> u8| {
        let sum: usize = colours.iter().map(|colour| usize::from(part(colour))).sum();
        ((sum + count / 2) / count) as u8
    };
    Rgb(mean(|c| c.0), mean(|c| c.1), mean(|c| c.2))
}

/// Urządzenie, którym świeci program. Wpis przeżywa zamknięcie uchwytu, więc
/// następny nie weźmie naszego koloru za efekt użytkownika.
struct Taken {
    /// Efekt do oddania.
    own: Data,
    silent: &'static [Setting],
    shown: Vec<Packet>,
}

fn all_taken() -> MutexGuard<'static, HashMap<String, Taken>> {
    static TAKEN: LazyLock<Mutex<HashMap<String, Taken>>> = LazyLock::new(Mutex::default);
    TAKEN.lock().unwrap_or_else(PoisonError::into_inner)
}

pub fn open(id: &str) -> Option<DirectLights> {
    let hardware = HardwareSnapshot::default();
    let usb = hardware.usb().iter().find(|usb| usb.id == id)?;
    let model = Model::find(usb.pid)?;
    Some(DirectLights {
        element: model.element(),
        shape: model.shape(),
        output: Box::new(Live {
            model,
            id: usb.id.clone(),
            port: Box::new(link::open(usb).ok()?),
            wanted: Vec::new(),
            seen: vec![None; model.shape().spots().len()],
            sent: None,
            silent: 0,
        }),
    })
}

/// Obudzone urządzenie mogło wrócić do swojego efektu, więc co jakiś czas
/// powtarzamy także nieruchomy obraz.
const REPEAT: Duration = Duration::from_secs(10);

/// Po takiej przerwie obraz uznajemy za nieruchomy i wysyłamy dokładnie.
const CALM: Duration = Duration::from_millis(250);
/// Strefy różniące się od średniej najwyżej o tyle w ruchu świecą razem.
/// Jedno polecenie zamiast sześciu daje 60 klatek na sekundę zamiast ośmiu.
const CLOSE: u8 = 12;
/// Tyle poleceń bez odpowiedzi, czyli około sekundy, to uśpiona mysz.
const SILENT: u32 = 60;

/// Co widać w strefie.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct Seen {
    colour: Rgb,
    /// Urządzenie to potwierdziło.
    is_sure: bool,
}

/// Radio myszy przyjmuje jedno polecenie na 15 ms, a strefa potrzebuje dwóch.
/// W ruchu klatka zmienia więc tylko najbardziej nieaktualną strefę i nie czeka
/// na potwierdzenie, a nieruchomy obraz dochodzi do końca po kolei.
struct Live {
    model: Model,
    id: String,
    port: Box<dyn Port>,
    /// Ostatnia klatka.
    wanted: Vec<Rgb>,
    /// `None`, gdy nie wiadomo, co świeci w strefie.
    seen: Vec<Option<Seen>>,
    sent: Option<Instant>,
    /// Polecenia z rzędu bez odpowiedzi.
    silent: u32,
}

impl Live {
    fn paint(&mut self, colours: &[Rgb]) -> Result<(), Error> {
        if !all_taken().contains_key(&self.id) {
            let (own, silent) = self.model.stored(&mut *self.port, &self.id)?;
            let shown = Vec::new();
            all_taken().insert(self.id.clone(), Taken { own, silent, shown });
        }
        if self.sent.is_none_or(|sent| sent.elapsed() >= REPEAT) {
            self.seen.fill(None);
        }
        let is_still = self.wanted == colours;
        self.wanted = colours.to_vec();
        if let Some(taken) = all_taken().get_mut(&self.id) {
            taken.shown = packets(colours);
        }
        // Stacja jest na kablu i potwierdza każdy kolor po 3 ms.
        let step = if is_still || self.model == Model::Dock {
            self.settle()
        } else {
            self.hurry()
        };
        if step.is_err() {
            self.seen.fill(None);
        }
        step?;
        self.sent = Some(Instant::now());
        Ok(())
    }

    /// Jak daleko strefie do klatki. Nieznana jest najdalej.
    fn distance(&self, index: usize) -> u8 {
        let seen = self.seen[index];
        seen.map_or(u8::MAX, |seen| distance(seen.colour, self.wanted[index]))
    }

    fn is_settled(&self, index: usize) -> bool {
        let colour = self.wanted[index];
        let is_sure = true;
        self.seen[index] == Some(Seen { colour, is_sure })
    }

    fn farthest(&self, zones: impl Iterator<Item = usize>) -> Option<usize> {
        zones.max_by_key(|index| self.distance(*index))
    }

    fn hurry(&mut self) -> Result<(), Error> {
        let colour = average(&self.wanted);
        let is_close = self.wanted.iter().all(|c| distance(*c, colour) <= CLOSE);
        // Nieznana strefa może jeszcze pokazywać efekt użytkownika.
        if is_close || self.seen.contains(&None) {
            self.stream(Command::Light, &steady(colour))?;
            let is_sure = false;
            self.seen.fill(Some(Seen { colour, is_sure }));
            return Ok(());
        }
        let Some(index) = self.farthest(0..self.wanted.len()) else {
            return Ok(());
        };
        if self.distance(index) == 0 {
            return Ok(());
        }
        let colour = self.wanted[index];
        for (command, data) in zone_packets(index, colour) {
            self.stream(command, &data)?;
        }
        let is_sure = false;
        self.seen[index] = Some(Seen { colour, is_sure });
        Ok(())
    }

    /// Jeden krok do dokładnego obrazu, z potwierdzeniem i powtórkami.
    fn settle(&mut self) -> Result<(), Error> {
        let zones = (0..self.wanted.len()).filter(|index| !self.is_settled(*index));
        let Some(index) = self.farthest(zones) else {
            return Ok(());
        };
        let colour = self.wanted[index];
        let is_whole = self.wanted.iter().all(|other| *other == colour);
        let fresh = if is_whole {
            packets(&self.wanted)
        } else {
            zone_packets(index, colour)
        };
        link::forget(&mut *self.port)?;
        for (command, data) in fresh {
            link::shine(&mut *self.port, command, self.model.declared(), &data)?;
        }
        self.silent = 0;
        let seen = Some(Seen {
            colour,
            is_sure: true,
        });
        if is_whole {
            self.seen.fill(seen);
        } else {
            self.seen[index] = seen;
        }
        Ok(())
    }

    fn stream(&mut self, command: Command, data: &[u8]) -> Result<(), Error> {
        if link::stream(&mut *self.port, command, self.model.declared(), data)? {
            self.silent = 0;
            return Ok(());
        }
        self.silent += 1;
        if self.silent < SILENT {
            return Ok(());
        }
        self.silent = 0;
        Err(Error::Asleep)
    }

    fn give_back(&mut self) -> Result<(), Error> {
        let own = all_taken().get(&self.id).map(|taken| taken.own);
        if let Some(own) = own {
            self.model.shine(&mut *self.port, &own)?;
            all_taken().remove(&self.id);
        }
        self.seen.fill(None);
        self.wanted.clear();
        self.sent = None;
        Ok(())
    }
}

impl Output for Live {
    fn send(&mut self, frame: &Frame) -> Result<(), Error> {
        if frame.zones.len() != self.model.shape().spots().len() {
            return Err(Error::UnexpectedReply);
        }
        let id = self.id.clone();
        link::in_turn(&id, || self.paint(&frame.zones))
    }

    fn refresh_at(&self) -> Option<Instant> {
        let zones = 0..self.wanted.len();
        let wait = if zones.clone().all(|index| self.is_settled(index)) {
            REPEAT
        } else if zones.clone().all(|index| self.distance(index) <= CLOSE) {
            CALM
        } else {
            Duration::ZERO
        };
        Some(self.sent? + wait)
    }

    fn release(&mut self) -> Result<(), Error> {
        let id = self.id.clone();
        link::in_turn(&id, || self.give_back())
    }

    /// Z tego samego radia korzysta też kursor.
    fn usual_pause(&self) -> Duration {
        match self.model {
            Model::Mouse => Duration::from_millis(33),
            Model::Dock => Duration::from_millis(25),
        }
    }
}

/// Stacja ładująca. Poza światłami nie ma ustawień.
pub struct Dock(pub UsbInstance);

fn read(port: &mut dyn Port, id: &str) -> Result<Settings, Error> {
    let settings = Settings::new(Storage::Device, Origin::Device);
    Model::Dock.describe(port, id, settings)
}

fn write(
    port: &mut dyn Port,
    id: &str,
    before: &Settings,
    after: &Settings,
) -> Result<Settings, Error> {
    let now = read(port, id)?;
    // Efekt zapisuje się w całości, więc liczy się każda obca zmiana.
    if !now.changed_from(before).is_empty() || !before.changed_from(&now).is_empty() {
        return Err(Error::ChangedMeanwhile);
    }
    if after.changed_from(before).is_empty() {
        return Ok(now);
    }
    Model::Dock.store(port, id, after)?;
    read(port, id)
        .map_err(|_| Error::NotConfirmed)?
        .confirm(before, after)
}

impl Connection for Dock {
    fn read(&self) -> Result<Settings, Error> {
        link::talk(&self.0, |port| read(port, &self.0.id))
    }

    fn battery(&self) -> Result<Option<Battery>, Error> {
        Ok(None)
    }

    fn write(&self, before: &Settings, after: &Settings) -> Result<Settings, Error> {
        link::talk(&self.0, |port| write(port, &self.0.id, before, after))
    }

    fn reshape(&self, changed: Setting, draft: Settings) -> Settings {
        Model::Dock.reshape(changed, draft)
    }
}
