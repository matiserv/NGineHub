//! Myszy Pulsar na układzie Sonix i ich odbiorniki. Polecenie to rejestr
//! w 64-bajtowym raporcie Feature bez numeru, a odpowiedź czeka pod tym samym
//! raportem. Opis bajtów i źródła są w docs/protocols/pulsar-sonix.md.

use std::{sync::Arc, time::Duration};

use ngine_core::{
    config::Rgb,
    device::{
        Battery, Choice, Error, Identity, Input, MouseButton, Profiles, Setting, Settings, Unit,
    },
    protocols::{
        mouse,
        reports::{Place, Port},
    },
    t,
};

use super::{Family, sheet};

/// Zapis wysokości odcięcia. Zależy od myszy, a nie od odbiornika.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum LiftOff {
    /// Numer pozycji, powtórzony w dwóch bajtach.
    Index,
    /// Dziesiąte części milimetra i wartości, które podaje producent.
    Tenths(&'static [(u32, &'static str)]),
    /// Tego pola nikt w tym modelu nie odczytał.
    Unknown,
}

#[derive(Debug)]
pub struct Body {
    /// Numer USB myszy na kablu. Podaje go też wspólny odbiornik.
    pub pid: u16,
    pub name: &'static str,
    pub dpi: (u32, u32),
    pub dpi_step: u32,
    pub longest_debounce: u32,
    pub lift_off: LiftOff,
    /// Przyciski i ich numery. Puste, gdy nikt ich nie sprawdził.
    pub buttons: &'static [(MouseButton, u8)],
    /// Mysz bezprzewodowa ma baterię i zasypia.
    pub wireless: bool,
}

impl Body {
    fn identity(&self) -> Identity {
        Identity::Own(format!("{:04x}", self.pid))
    }
}

#[derive(Clone, Copy, Debug)]
pub enum Link {
    Cable(&'static Body),
    /// Odbiornik, który obsługuje jeden model.
    Receiver(&'static Body),
    /// Odbiornik całej serii. Mysz za nim trzeba rozpoznać.
    SharedReceiver(&'static [Body]),
}

pub struct Sonix {
    pub link: Link,
    pub highest_rate: u32,
}

type Opcode = [u8; 3];
/// Raport bez zera, które HID stawia przed raportem bez numeru.
type Frame = [u8; 64];

/// Pytania bez odpowiednika, który by coś zapisywał.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Question {
    Firmware,
    /// Numery USB myszy, z którą połączony jest odbiornik.
    PairedMouse,
    ProfileList,
    Battery,
    Charging,
}

/// Pola, które program umie zmienić. Rodzina ma też przywracanie ustawień,
/// które kasuje więcej niż jeden profil. Celowo go tu nie ma.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Field {
    ActiveProfile,
    Rate,
    Debounce,
    Snapping,
    RippleControl,
    MotionSync,
    Sleep,
    LiftOff,
    Stages,
    StageColour,
    Button,
}

const READ: u8 = 0x80;

impl Question {
    const fn opcode(self) -> Opcode {
        match self {
            Self::Firmware => [0x01, 0x07 | READ, 0x04],
            Self::PairedMouse => [0x01, 0x04 | READ, 0x04],
            Self::ProfileList => [0x02, 0x02 | READ, 0x10],
            Self::Battery => [0x08, 0x01 | READ, 0x01],
            Self::Charging => [0x08, 0x03 | READ, 0x01],
        }
    }
}

impl Field {
    const fn write(self) -> Opcode {
        match self {
            Self::ActiveProfile => [0x02, 0x06, 0x01],
            Self::Rate => [0x01, 0x09, 0x02],
            Self::Debounce => [0x04, 0x03, 0x03],
            Self::Snapping => [0x07, 0x04, 0x02],
            Self::RippleControl => [0x07, 0x03, 0x02],
            Self::MotionSync => [0x07, 0x05, 0x02],
            Self::Sleep => [0x08, 0x05, 0x03],
            Self::LiftOff => [0x07, 0x02, 0x03],
            Self::Stages => [0x05, 0x04, 0x21],
            Self::StageColour => [0x05, 0x05, 0x05],
            Self::Button => [0x04, 0x01, 0x06],
        }
    }

    const fn read(self) -> Opcode {
        let [category, register, part] = self.write();
        let part = match self {
            Self::Stages => 0x15,
            _ => part,
        };
        [category, register | READ, part]
    }
}

const REPORT: usize = 65;
const PROFILE: usize = 6;
const DATA: usize = 7;
const CHECKSUM: usize = 62;

mod status {
    pub const DONE: u8 = 0x01;
    /// Mysz wzięła polecenie i jeszcze nad nim pracuje.
    pub const PENDING: u8 = 0x02;
    pub const REFUSED: u8 = 0x03;
    /// Odbiornik nie ma łączności z myszą i już nie odpowie na to pytanie.
    pub const NO_LINK: u8 = 0x05;
}

/// Razem półtorej sekundy. Najwolniejsza zmierzona odpowiedź trwała 0,34 s.
const POLL: Duration = Duration::from_millis(15);
const POLLS: usize = 100;
/// Po tylu odczytach z cudzą odpowiedzią polecenie na pewno przepadło.
const LOST_AFTER: usize = 8;
/// Podłączana mysz gubi pytania przez pierwszą sekundę.
const SENDS: usize = 8;
/// Bez przerwy po zapisie odbiornik odpowiada osiem razy wolniej.
const WRITE_GAP: Duration = Duration::from_millis(30);
/// Odbiornik Feinmanna potwierdza zapis, zanim dotrze on do myszy.
const SLOW_WRITE_GAP: Duration = Duration::from_millis(300);
const PROFILE_GAP: Duration = Duration::from_millis(500);

const RATES: [(u32, u8); 7] = [
    (125, 0x01),
    (250, 0x02),
    (500, 0x04),
    (1000, 0x08),
    (2000, 0x10),
    (4000, 0x20),
    (8000, 0x40),
];
const STAGES: usize = 6;
const STAGE: usize = 5;
const SLEEP_STEP: u32 = 30;
const LONGEST_SLEEP: u32 = 900;
const PULSAR: u16 = 0x3710;

fn request([category, register, part]: Opcode, profile: u8, data: &[u8]) -> Frame {
    let mut frame = [0; size_of::<Frame>()];
    frame[1..4].copy_from_slice(&[category, register, part]);
    frame[PROFILE] = profile;
    frame[DATA..DATA + data.len()].copy_from_slice(data);
    let sum: u16 = frame[..CHECKSUM].iter().map(|byte| u16::from(*byte)).sum();
    frame[CHECKSUM..].copy_from_slice(&sum.to_le_bytes());
    frame
}

/// Trzeciego bajtu polecenia nie porównujemy, bo tabela poziomów odpowiada
/// innym. Kolory i przyciski odróżnia dopiero numer w danych.
fn answers(reply: &Frame, request: &Frame) -> bool {
    let numbered = [Field::Button, Field::StageColour]
        .iter()
        .any(|field| field.write()[..2] == [request[1], request[2] & !READ]);
    reply[1..3] == request[1..3]
        && (request[PROFILE] == 0 || reply[PROFILE] == request[PROFILE])
        && (!numbered || reply[DATA] == request[DATA])
}

fn word(frame: &Frame, at: usize) -> u16 {
    u16::from_le_bytes([frame[at], frame[at + 1]])
}

struct Session<'a> {
    port: &'a mut dyn Port,
    link: Link,
}

impl Session<'_> {
    fn is_cable(&self) -> bool {
        matches!(self.link, Link::Cable(_))
    }

    fn send(&mut self, frame: &Frame) -> Result<(), Error> {
        let mut report = [0; REPORT];
        report[1..].copy_from_slice(frame);
        self.port.send_feature(&report)
    }

    fn poll(&mut self) -> Result<Frame, Error> {
        self.port.pause(POLL);
        let report = self.port.feature(0, REPORT)?;
        let Some((&0, body)) = report.split_first() else {
            return Err(Error::UnexpectedReply);
        };
        let frame: Frame = body.try_into().map_err(|_| Error::UnexpectedReply)?;
        let sum: u16 = frame[..CHECKSUM]
            .iter()
            .map(|value| u16::from(*value))
            .sum();
        if word(&frame, CHECKSUM) != sum {
            return Err(Error::UnexpectedReply);
        }
        Ok(frame)
    }

    /// `None`, gdy mysz odmówiła, bo nie zna tego polecenia.
    ///
    /// Zgubione polecenie wysyłamy ponownie bajt w bajt. Każdy zapis podaje
    /// całą wartość, więc powtórka niczego nie zmienia.
    fn exchange(&mut self, request: &Frame) -> Result<Option<Frame>, Error> {
        let is_write = request[2] & READ == 0;
        self.send(request)?;
        let (mut sends, mut foreign) = (1, 0);
        for _ in 0..POLLS {
            let reply = self.poll()?;
            if answers(&reply, request) {
                match reply[0] {
                    status::DONE => return Ok(Some(reply)),
                    status::REFUSED => return Ok(None),
                    status::NO_LINK => return Err(Error::Asleep),
                    status::PENDING => {
                        foreign = 0;
                        continue;
                    }
                    _ => {}
                }
            }
            foreign += 1;
            if foreign < LOST_AFTER {
                continue;
            }
            // Na kablu potwierdzenie zapisu nie zawsze powtarza polecenie.
            // Wynik i tak sprawdza odczyt.
            if is_write && self.is_cable() && reply[0] == status::DONE {
                return Ok(Some(reply));
            }
            if sends == SENDS {
                break;
            }
            self.send(request)?;
            sends += 1;
            foreign = 0;
        }
        Err(Error::Asleep)
    }

    fn ask(&mut self, question: Question) -> Result<Option<Frame>, Error> {
        self.exchange(&request(question.opcode(), 0, &[]))
    }

    /// Na kablu mysz nie śpi, więc cisza oznacza tam nieznane pole.
    fn read(&mut self, field: Field, profile: u8, data: &[u8]) -> Result<Option<Frame>, Error> {
        match self.exchange(&request(field.read(), profile, data)) {
            Err(Error::Asleep) if self.is_cable() => Ok(None),
            reply => reply,
        }
    }

    fn write(&mut self, field: Field, profile: u8, data: &[u8]) -> Result<(), Error> {
        self.exchange(&request(field.write(), profile, data))?
            .ok_or(Error::NotConfirmed)?;
        self.port.pause(match self.link {
            Link::Receiver(_) => SLOW_WRITE_GAP,
            _ => WRITE_GAP,
        });
        Ok(())
    }

    /// Odbiornik 8K podaje numer myszy pod nagłówkiem poprzedniego pytania.
    /// Dlatego przed nim zawsze pytamy o wersję, o którą nie pytamy nigdzie
    /// indziej, i żadna późniejsza odpowiedź nie da się z tą pomylić.
    fn paired_mouse(&mut self) -> Result<u16, Error> {
        self.ask(Question::Firmware)?;
        let request = request(Question::PairedMouse.opcode(), 0, &[]);
        self.send(&request)?;
        for _ in 0..POLLS {
            let reply = self.poll()?;
            match reply[0] {
                status::DONE if word(&reply, PROFILE) == PULSAR => {
                    return Ok(word(&reply, PROFILE + 2));
                }
                status::NO_LINK if answers(&reply, &request) => break,
                _ => {}
            }
        }
        Err(Error::Asleep)
    }

    /// `None` oznacza mysz, której nie ma w katalogu.
    fn body(&mut self) -> Result<Option<&'static Body>, Error> {
        match self.link {
            Link::Cable(body) | Link::Receiver(body) => Ok(Some(body)),
            Link::SharedReceiver(bodies) => {
                let pid = self.paired_mouse()?;
                Ok(bodies.iter().find(|body| body.pid == pid))
            }
        }
    }

    fn battery(&mut self) -> Result<Option<Battery>, Error> {
        if let Link::Cable(Body {
            wireless: false, ..
        }) = self.link
        {
            return Ok(None);
        }
        let reply = self.ask(Question::Battery)?.ok_or(Error::UnexpectedReply)?;
        let percent = reply[PROFILE];
        // Zero od odbiornika to wyłączona mysz, a FF to brak pomiaru.
        if percent > 100 || (percent == 0 && !self.is_cable()) {
            return Err(Error::Asleep);
        }
        let charging = self.ask(Question::Charging)?;
        let charging = charging.map(|reply| reply[PROFILE] != 0);
        Ok(Some(Battery { percent, charging }))
    }

    fn active_profile(&mut self) -> Result<u8, Error> {
        let request = request(Field::ActiveProfile.read(), 0, &[]);
        let reply = self.exchange(&request)?.ok_or(Error::UnexpectedReply)?;
        match reply[PROFILE] {
            0 => Err(Error::UnexpectedReply),
            profile => Ok(profile),
        }
    }

    /// Mysz wymienia swoje profile. Przełącznik pokazujemy tylko dla numerów
    /// kolejnych od 1, bo tak numeruje je panel.
    fn profiles(&mut self, active: u8) -> Result<Option<Profiles>, Error> {
        let Some(reply) = self.ask(Question::ProfileList)? else {
            return Ok(None);
        };
        let count = reply[PROFILE];
        let listed = reply[DATA..CHECKSUM].iter().take(count.into()).copied();
        let consecutive = listed.eq(1..=count);
        Ok((consecutive && active <= count).then_some(Profiles { active, count }))
    }

    fn stages(&mut self, profile: u8, body: &Body) -> Result<Option<Stages>, Error> {
        let reply = self.read(Field::Stages, profile, &[])?;
        let Some(reply) = reply else {
            return Ok(None);
        };
        let stages = Stages::read(&reply).ok_or(Error::UnexpectedReply)?;
        let valid = body.dpi.0..=body.dpi.1;
        if stages
            .dpi
            .iter()
            .flatten()
            .any(|axis| !valid.contains(&u32::from(*axis)))
        {
            return Err(Error::UnexpectedReply);
        }
        Ok(Some(stages))
    }
}

/// Czułość pozioma i pionowa kolejnych poziomów i numer włączonego.
#[derive(Clone, Debug, PartialEq, Eq)]
struct Stages {
    active: u8,
    dpi: Vec<[u16; 2]>,
}

impl Stages {
    fn read(reply: &Frame) -> Option<Self> {
        let [active, count] = [reply[DATA], reply[DATA + 1]];
        if !(1..=STAGES as u8).contains(&count) || !(1..=count).contains(&active) {
            return None;
        }
        let (records, _) = reply[DATA + 2..].as_chunks::<STAGE>();
        let records = (1..).zip(records).take(count.into());
        let dpi = records.map(|(number, &[place, a, b, c, d])| {
            (place == number).then(|| [[a, b], [c, d]].map(u16::from_le_bytes))
        });
        let dpi = dpi.collect::<Option<_>>()?;
        Some(Self { active, dpi })
    }

    fn data(&self) -> Vec<u8> {
        let records = (1..).zip(&self.dpi).flat_map(|(number, axes)| {
            let [[a, b], [c, d]] = axes.map(u16::to_le_bytes);
            [number, a, b, c, d]
        });
        [self.active, self.dpi.len() as u8]
            .into_iter()
            .chain(records)
            .collect()
    }

    fn describe(&self, body: &Body, mut settings: Settings) -> Settings {
        let count = self.dpi.len() as u32;
        settings = settings.with(
            Setting::ActiveDpiStage,
            Input::range(self.active.into(), 1..=count, 1, Unit::Level),
        );
        let (lowest, highest) = body.dpi;
        let input = |dpi: u16| mouse::dpi(dpi.into(), lowest..=highest, body.dpi_step);
        for (number, &[x, y]) in (1..).zip(&self.dpi) {
            settings = settings.with(Setting::DpiStage(number), input(x));
            settings = settings.with(Setting::DpiStageVertical(number), input(y));
            if x == y {
                settings.linked_axes.push(number);
            }
        }
        settings
    }

    /// Zmienia tylko to, co wybrał użytkownik. Poziom przełącza też przycisk
    /// myszy, więc reszta tabeli zostaje taka, jaką mysz ma teraz.
    fn change(&mut self, before: &Settings, after: &Settings) -> Result<(), Error> {
        for setting in after.changed_from(before) {
            let number = after.number(setting).unwrap_or_default() as u16;
            match setting {
                Setting::ActiveDpiStage => {
                    self.axes(number as u8)?;
                    self.active = number as u8;
                }
                Setting::DpiStage(place) | Setting::DpiStageVertical(place) => {
                    let vertical = matches!(setting, Setting::DpiStageVertical(_));
                    let axis = &mut self.axes(place)?[usize::from(vertical)];
                    if before.number(setting) != Some(u32::from(*axis)) {
                        return Err(Error::ChangedMeanwhile);
                    }
                    *axis = number;
                }
                _ => {}
            }
        }
        Ok(())
    }

    /// Poziom, którego mysz już nie ma, usunął inny program.
    fn axes(&mut self, place: u8) -> Result<&mut [u16; 2], Error> {
        let index = usize::from(place).checked_sub(1);
        let axes = index.and_then(|index| self.dpi.get_mut(index));
        axes.ok_or(Error::ChangedMeanwhile)
    }
}

impl LiftOff {
    const TENTHS: u8 = 0x02;
    /// Odróżnia wartości spoza listy od tych, które program umie zapisać.
    const FOREIGN: u32 = 1 << 16;

    fn input(self, [mode, value]: [u8; 2]) -> Option<Input> {
        let (selected, heights) = match self {
            Self::Unknown => return None,
            Self::Index => (mode.into(), &[(0, "1 mm"), (1, "2 mm")][..]),
            Self::Tenths(heights) if mode == Self::TENTHS => (value.into(), heights),
            // Starszy zapis innego programu. Zostaje, dopóki nikt go nie zmieni.
            Self::Tenths(heights) => (Self::FOREIGN | u32::from(mode) << 8, heights),
        };
        Some(Input::choice(selected, &Choice::list(heights)))
    }

    fn data(self, selected: u32) -> [u8; 2] {
        match self {
            Self::Tenths(_) => [Self::TENTHS, selected as u8],
            Self::Index | Self::Unknown => [selected as u8; 2],
        }
    }
}

/// Działanie przycisku: rodzaj i dwa parametry w kolejnych bajtach liczby.
mod action {
    use super::*;

    const MOUSE: u8 = 0x01;
    const KEYBOARD: u8 = 0x02;
    const WHEEL: u8 = 0x03;
    const PROFILE: u8 = 0x08;
    const DPI: u8 = 0x09;
    const MEDIA: u8 = 0x0d;
    pub const LEFT_CLICK: u32 = pack([MOUSE, 0x01, 0]);

    pub const fn pack([kind, first, second]: [u8; 3]) -> u32 {
        u32::from_be_bytes([0, kind, first, second])
    }

    pub fn list() -> Arc<[Choice]> {
        let special = [
            (0, t!("device.key.disabled")),
            (LEFT_CLICK, t!("device.key.left_click")),
            (pack([MOUSE, 0x02, 0]), t!("device.key.right_click")),
            (pack([MOUSE, 0x03, 0]), t!("device.key.middle_click")),
            (pack([MOUSE, 0x04, 0]), t!("device.mouse.back")),
            (pack([MOUSE, 0x05, 0]), t!("device.mouse.forward")),
            (pack([WHEEL, 0x01, 0]), t!("device.mouse.wheel_up")),
            (pack([WHEEL, 0xff, 0]), t!("device.mouse.wheel_down")),
            (pack([DPI, 0x03, 0]), t!("device.mouse.next_dpi")),
            (pack([DPI, 0x01, 0]), t!("device.mouse.dpi_up")),
            (pack([DPI, 0x02, 0]), t!("device.mouse.dpi_down")),
            (pack([PROFILE, 0x03, 0]), t!("device.mouse.next_profile")),
            (pack([MEDIA, 0xcd, 0]), t!("device.key.play")),
            (pack([MEDIA, 0xb5, 0]), t!("device.key.next")),
            (pack([MEDIA, 0xb6, 0]), t!("device.key.previous")),
            (pack([MEDIA, 0xe2, 0]), t!("device.key.mute")),
            (pack([MEDIA, 0xe9, 0]), t!("device.key.volume_up")),
            (pack([MEDIA, 0xea, 0]), t!("device.key.volume_down")),
        ];
        // Pierwszy parametr klawisza to modyfikatory.
        let keys = mouse::keys().map(|(code, name)| (pack([KEYBOARD, 0, code]), name));
        let all: Vec<_> = special.into_iter().chain(keys).collect();
        Choice::list(&all)
    }
}

/// Prosty przełącznik: pole i jego ustawienie.
const TOGGLES: [(Field, Setting); 3] = [
    (Field::Snapping, Setting::AngleSnapping),
    (Field::RippleControl, Setting::RippleControl),
    (Field::MotionSync, Setting::MotionSync),
];

/// Pytanie o czas uśpienia i przyciski mysz przyjmuje tylko z tymi bajtami.
const SLEEP_MARK: [u8; 1] = [0x01];
const BUTTON_MARK: u8 = 0xff;

impl Sonix {
    fn describe(
        &self,
        session: &mut Session,
        body: &Body,
        profile: u8,
        mut settings: Settings,
    ) -> Result<Settings, Error> {
        if let Some(stages) = session.stages(profile, body)? {
            for number in 1..=stages.dpi.len() as u8 {
                if let Some(reply) = session.read(Field::StageColour, profile, &[number])? {
                    let colour = Rgb(reply[DATA + 1], reply[DATA + 2], reply[DATA + 3]);
                    let input = Input::Colour(colour);
                    settings = settings.with(Setting::DpiStageColour(number), input);
                }
            }
            settings = stages.describe(body, settings);
        }
        if body.lift_off != LiftOff::Unknown
            && let Some(reply) = session.read(Field::LiftOff, profile, &[])?
            && let Some(input) = body.lift_off.input([reply[DATA], reply[DATA + 1]])
        {
            settings = settings.with(Setting::LiftOff, input);
        }
        for (field, setting) in TOGGLES {
            if let Some(reply) = session.read(field, 0, &[])? {
                settings = settings.with(setting, Input::Toggle(reply[DATA] != 0));
            }
        }
        let rate = session.read(Field::Rate, 0, &[])?;
        if let Some(hertz) = rate.and_then(|reply| mouse::rate_from_code(&RATES, reply[DATA])) {
            let input = mouse::polling_rate(hertz, self.highest_rate);
            settings = settings.with(Setting::PollingRate, input);
        }
        if let Some(reply) = session.read(Field::Debounce, 0, &[])? {
            let limits = 0..=body.longest_debounce;
            let input = Input::range(reply[DATA].into(), limits, 1, Unit::Milliseconds);
            settings = settings.with(Setting::Debounce, input);
        }
        if body.wireless
            && let Some(reply) = session.read(Field::Sleep, 0, &SLEEP_MARK)?
        {
            let seconds = word(&reply, DATA).into();
            let limits = SLEEP_STEP..=LONGEST_SLEEP;
            let input = Input::range(seconds, limits, SLEEP_STEP, Unit::SecondsOrOff);
            settings = settings.with(Setting::SleepTime, input);
        }
        let actions = action::list();
        for &(button, number) in body.buttons {
            let Some(reply) = session.read(Field::Button, profile, &[number, BUTTON_MARK])? else {
                continue;
            };
            let current = action::pack([reply[DATA + 1], reply[DATA + 2], reply[DATA + 3]]);
            // Bez lewego przycisku trudno cokolwiek cofnąć.
            if button == MouseButton::Left && current == action::LEFT_CLICK {
                continue;
            }
            settings = settings.with(Setting::Button(button), Input::choice(current, &actions));
        }
        Ok(settings)
    }

    fn session<'a>(&self, port: &'a mut dyn Port) -> Session<'a> {
        let link = self.link;
        Session { port, link }
    }

    fn is_shared(&self) -> bool {
        matches!(self.link, Link::SharedReceiver(_))
    }
}

impl Family for Sonix {
    fn place(&self) -> Place {
        Place {
            // Drugi interfejs ma taki sam opis, ale odrzuca polecenia.
            interface: Some(3),
            usages: &[(0xffff, None)],
        }
    }

    fn read(&self, port: &mut dyn Port) -> Result<Settings, Error> {
        let mut session = self.session(port);
        let body = session.body()?;
        let mut settings = sheet(session.battery()?);
        // Nieznana mysz za wspólnym odbiornikiem podaje samą baterię.
        let Some(body) = body else {
            return Ok(settings);
        };
        if self.is_shared() {
            settings.own_name = Some(body.name);
            settings.identity = body.identity();
        }
        let profile = session.active_profile()?;
        settings.profiles = session.profiles(profile)?;
        settings.physical_profile = Some(profile.into());
        self.describe(&mut session, body, profile, settings)
    }

    fn battery(&self, port: &mut dyn Port) -> Result<Option<Battery>, Error> {
        self.session(port).battery()
    }

    fn write(&self, port: &mut dyn Port, before: &Settings, after: &Settings) -> Result<(), Error> {
        let mut session = self.session(port);
        let body = session.body()?.ok_or(Error::OtherModel)?;
        if self.is_shared() && before.identity != body.identity() {
            return Err(Error::OtherModel);
        }
        let profile = session.active_profile()?;
        if before.physical_profile != Some(profile.into()) {
            return Err(Error::ChangedMeanwhile);
        }
        let changed = after.changed_from(before);
        let is_stage = |setting: &Setting| {
            matches!(
                setting,
                Setting::ActiveDpiStage | Setting::DpiStage(_) | Setting::DpiStageVertical(_)
            )
        };
        // Poziomy mysz przyjmuje tylko razem, w jednej tabeli. Czytamy ją przed
        // pierwszym zapisem, żeby odmowa nie zostawiła połowy zmian.
        let stages = if changed.iter().any(is_stage) {
            let mut stages = session
                .stages(profile, body)?
                .ok_or(Error::UnexpectedReply)?;
            stages.change(before, after)?;
            Some(stages)
        } else {
            None
        };
        for setting in changed {
            let number = after.number(setting).unwrap_or_default();
            let on = [u8::from(after.is_on(setting) == Some(true))];
            let toggle = TOGGLES.iter().find(|(_, other)| *other == setting);
            if let Some(&(field, _)) = toggle {
                session.write(field, 0, &on)?;
                continue;
            }
            match setting {
                Setting::DpiStageColour(stage) => {
                    let Rgb(red, green, blue) = after.colour(setting).unwrap_or_default();
                    session.write(Field::StageColour, profile, &[stage, red, green, blue])?;
                }
                Setting::LiftOff => {
                    session.write(Field::LiftOff, profile, &body.lift_off.data(number))?;
                }
                Setting::PollingRate => {
                    let code = mouse::rate_code(&RATES, number).ok_or(Error::UnexpectedReply)?;
                    session.write(Field::Rate, 0, &[code])?;
                }
                Setting::Debounce => session.write(Field::Debounce, 0, &[number as u8])?,
                Setting::SleepTime => {
                    session.write(Field::Sleep, 0, &(number as u16).to_le_bytes())?;
                }
                Setting::Button(button) => {
                    let mut places = body.buttons.iter();
                    let place = places.find(|(other, _)| *other == button);
                    let &(_, place) = place.ok_or(Error::UnexpectedReply)?;
                    let [_, kind, first, second] = number.to_be_bytes();
                    session.write(Field::Button, profile, &[place, kind, first, second])?;
                }
                _ => {}
            }
        }
        if let Some(stages) = stages {
            session.write(Field::Stages, profile, &stages.data())?;
        }
        Ok(())
    }

    fn select_profile(
        &self,
        port: &mut dyn Port,
        shown: &Settings,
        number: u8,
    ) -> Result<(), Error> {
        let mut session = self.session(port);
        let body = session.body()?.ok_or(Error::OtherModel)?;
        if self.is_shared() && shown.identity != body.identity() {
            return Err(Error::OtherModel);
        }
        let active = session.active_profile()?;
        if shown.profiles.is_none_or(|p| p.active != active) {
            return Err(Error::ChangedMeanwhile);
        }
        let known = session
            .profiles(active)?
            .is_some_and(|profiles| (1..=profiles.count).contains(&number));
        if !known {
            return Err(Error::EmptyProfile);
        }
        session.write(Field::ActiveProfile, number, &[])?;
        // Odczyt zaraz po zmianie podaje jeszcze ustawienia starego profilu.
        session.port.pause(PROFILE_GAP);
        match session.active_profile()? == number {
            true => Ok(()),
            false => Err(Error::NotConfirmed),
        }
    }
}

#[cfg(test)]
#[path = "sonix/tests.rs"]
mod tests;
