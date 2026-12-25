//! Myszy na elektronice Compx (Areson). Ustawienia leżą w pamięci EEPROM,
//! którą da się odczytać. Opis bajtów i źródła są w docs/protocols/compx.md.
//!
//! Te same numery USB mają myszy wielu marek, dlatego przed odczytem pamięci
//! mysz musi podać numery producenta i modelu zgodne z katalogiem.

use std::{
    collections::BTreeMap,
    sync::{Arc, Mutex},
    time::Duration,
};

use super::{
    effects::{self, Effect, Effects, Look, Paint},
    mouse,
    reports::{Place, Port},
};
use crate::{
    adapters::UsbInstance,
    config::Rgb,
    device::{
        Choice, Connection, Error, Input, MouseButton, Origin, Setting, Settings, Storage, Unit,
    },
    t,
};

/// Sposób przesyłania ramek. Sama ramka jest zawsze taka sama.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Transport {
    /// Polecenie to raport Feature `08`, a odpowiedź to Input `09` z innej kolekcji.
    Feature,
    /// Polecenie to raport Output `08`, a odpowiedź to Input `08` z tej samej kolekcji.
    Output,
}

impl Transport {
    const fn place(self) -> Place {
        let usages: &[(u16, Option<u16>)] = match self {
            Self::Feature => &[(0xff02, Some(0x02)), (0xff01, None)],
            Self::Output => &[(0xff02, None)],
        };
        Place {
            interface: Some(1),
            usages,
        }
    }

    const fn reply(self) -> u8 {
        match self {
            Self::Feature => 0x09,
            Self::Output => 0x08,
        }
    }

    fn send(self, port: &mut dyn Port, request: &[u8]) -> Result<(), Error> {
        match self {
            Self::Feature => port.send_feature(request),
            Self::Output => port.send_output(request),
        }
    }
}

/// Cechy jednego modelu. Podaje je katalog marki.
#[derive(Clone, Copy, Debug)]
pub struct Model {
    pub name: &'static str,
    /// Numery, którymi przedstawia się sama mysz: producent i jego modele.
    pub cid: u8,
    pub mids: &'static [u8],
    pub transport: Transport,
    pub highest_dpi: u32,
    /// Od 1 do 8 poziomów, bo tyle mieści pamięć.
    pub dpi_stages: u8,
    pub highest_rate: u32,
    /// Główne podświetlenie, inne niż dioda poziomu DPI.
    pub main_lighting: bool,
    /// Przyciski i ich miejsca w pamięci. Puste, gdy kolejność nie jest znana.
    pub buttons: &'static [(MouseButton, u8)],
}

/// Jeden egzemplarz myszy, podłączony kablem albo przez odbiornik.
pub struct CompxMouse {
    models: &'static [Model],
    usb: UsbInstance,
}

impl CompxMouse {
    /// Jeden odbiornik może obsługiwać kilka modeli. Właściwy wskazuje mysz,
    /// a gdy nie jest to żaden z podanych, niczego nie czytamy ani nie zapisujemy.
    /// Wszystkie podane modele muszą mieć ten sam `transport`.
    pub fn new(models: &'static [Model], vid: u16, pid: u16, instance: String) -> Self {
        let usb = UsbInstance {
            vid,
            pid,
            id: instance,
        };
        Self { models, usb }
    }

    fn talk<T>(&self, action: impl FnOnce(&mut Link) -> Result<T, Error>) -> Result<T, Error> {
        // Pytanie i odpowiedź tworzą parę, także przy dwóch otwartych panelach.
        static BUS: Mutex<()> = Mutex::new(());
        let _turn = BUS.lock().unwrap_or_else(|poisoned| poisoned.into_inner());
        let transport = self.models.first().ok_or(Error::Unavailable)?.transport;
        action(&mut Link {
            port: &mut transport.place().open(&self.usb)?,
            transport,
        })
    }
}

impl Connection for CompxMouse {
    fn read(&self) -> Result<Settings, Error> {
        self.talk(|link| read(self.models, link))
    }

    fn write(&self, before: &Settings, after: &Settings) -> Result<Settings, Error> {
        self.talk(|link| write(self.models, link, before, after))
    }

    fn reshape(&self, changed: Setting, draft: Settings) -> Settings {
        EFFECTS.reshape(changed, mouse::keep_active_stage(changed, draft))
    }
}

fn read(models: &[Model], link: &mut Link) -> Result<Settings, Error> {
    session(models, link, |model, link| {
        let memory = Memory::read(model, link)?;
        Ok(memory.describe(model, link.battery()?))
    })
}

fn write(
    models: &[Model],
    link: &mut Link,
    before: &Settings,
    after: &Settings,
) -> Result<Settings, Error> {
    session(models, link, |model, link| {
        // Zmieniamy świeżo odczytaną pamięć, więc nieznane bajty zostają.
        let old = Memory::read(model, link)?;
        let mut new = old.clone();
        new.apply(model, before, after)?;
        new.store_changes(&old, link)?;
        let saved = Memory::read(model, link)?;
        saved
            .describe(model, link.battery()?)
            .confirm(before, after)
    })
}

/// Pełna lista wysyłanych poleceń. Ta rodzina zna też parowanie, kasowanie
/// pamięci i aktualizację oprogramowania. Celowo ich tu nie ma.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Command {
    Identify = 0x01,
    /// Mysz słucha programu od wartości 1 do wartości 0.
    ProgramActive = 0x02,
    IsConnected = 0x03,
    Battery = 0x04,
    Write = 0x07,
    Read = 0x08,
}

impl Command {
    /// Odbiornik odpowiada sam, ale o pamięć musi zapytać mysz, która śpi.
    fn needs_awake_mouse(self) -> bool {
        matches!(self, Self::Read | Self::Write)
    }
}

const REQUEST: u8 = 0x08;
const FRAME: usize = 17;
/// Tyle bajtów pamięci mieści jedna ramka.
const DATA: usize = 10;
const DATA_START: usize = 6;
const REPLY_TIME: Duration = Duration::from_millis(250);
const RETRY_DELAY: Duration = Duration::from_millis(50);
const ATTEMPTS: usize = 4;
/// Razem około trzech sekund. Potem panel prosi o obudzenie myszy.
const WAKE_ATTEMPTS: usize = 10;
/// Tyle obcych raportów pomijamy, czekając na odpowiedź.
const STRAY_REPORTS: usize = 16;

fn checksum(bytes: &[u8]) -> u8 {
    bytes
        .iter()
        .fold(0x55, |sum: u8, byte| sum.wrapping_sub(*byte))
}

struct Link<'a> {
    port: &'a mut dyn Port,
    transport: Transport,
}

impl Link<'_> {
    fn ask(
        &mut self,
        command: Command,
        address: u16,
        length: u8,
        data: &[u8],
    ) -> Result<[u8; DATA], Error> {
        let mut request = [0; FRAME];
        request[..2].copy_from_slice(&[REQUEST, command as u8]);
        request[3..5].copy_from_slice(&address.to_be_bytes());
        request[5] = length;
        request[DATA_START..DATA_START + data.len()].copy_from_slice(data);
        request[FRAME - 1] = checksum(&request[..FRAME - 1]);

        let (attempts, mut failure) = if command.needs_awake_mouse() {
            (WAKE_ATTEMPTS, Error::Asleep)
        } else {
            (ATTEMPTS, Error::Unavailable)
        };
        for _ in 0..attempts {
            self.transport.send(self.port, &request)?;
            match self.reply(command, &request)? {
                Some(reply) if is_accepted(&reply) => {
                    return Ok(reply[DATA_START..DATA_START + DATA].try_into().unwrap());
                }
                Some(_) => failure = Error::UnexpectedReply,
                None => {}
            }
            self.port.pause(RETRY_DELAY);
        }
        Err(failure)
    }

    /// Pomija raporty, które nie odpowiadają na to pytanie.
    fn reply(&mut self, command: Command, request: &[u8]) -> Result<Option<Vec<u8>>, Error> {
        for _ in 0..STRAY_REPORTS {
            let Some(report) = self.port.input(self.transport.reply(), REPLY_TIME)? else {
                return Ok(None);
            };
            let ours = report.len() >= FRAME
                && report[..2] == [self.transport.reply(), command as u8]
                && (!command.needs_awake_mouse() || report[3..5] == request[3..5]);
            if ours {
                return Ok(Some(report));
            }
        }
        Ok(None)
    }

    fn read(&mut self, address: u16, length: usize) -> Result<Vec<u8>, Error> {
        let mut bytes = Vec::with_capacity(length);
        while bytes.len() < length {
            let part = (length - bytes.len()).min(DATA);
            let next = address + bytes.len() as u16;
            let data = self.ask(Command::Read, next, part as u8, &[])?;
            bytes.extend_from_slice(&data[..part]);
        }
        Ok(bytes)
    }

    /// Zapisuje jedno pole i od razu sprawdza je odczytem.
    fn write(&mut self, address: u16, field: &[u8]) -> Result<(), Error> {
        self.ask(Command::Write, address, field.len() as u8, field)?;
        if self.read(address, field.len())? == field {
            Ok(())
        } else {
            Err(Error::NotConfirmed)
        }
    }

    fn battery(&mut self) -> Result<Option<u8>, Error> {
        let level = self.ask(Command::Battery, 0, 0, &[])?[0];
        Ok((1..=100).contains(&level).then_some(level))
    }

    fn wait_for_mouse(&mut self) -> Result<(), Error> {
        for _ in 0..WAKE_ATTEMPTS {
            if self.ask(Command::IsConnected, 0, 0, &[])?[0] == 1 {
                return Ok(());
            }
            self.port.pause(REPLY_TIME);
        }
        Err(Error::Asleep)
    }

    fn find_model<'m>(&mut self, models: &'m [Model]) -> Result<&'m Model, Error> {
        /// Program producenta wysyła tu losowe liczby. Mysz ich nie sprawdza,
        /// więc powtarzamy te z przechwyconej rozmowy.
        const CHALLENGE: [u8; 8] = [0x16, 0x4d, 0x0b, 0x39, 0, 0, 0, 0];
        let reply = self.ask(Command::Identify, 0, CHALLENGE.len() as u8, &CHALLENGE)?;
        let [cid, mid] = [reply[4], reply[5]];
        models
            .iter()
            .find(|model| model.cid == cid && model.mids.contains(&mid))
            .ok_or(Error::OtherModel)
    }

    fn set_program_active(&mut self, active: bool) -> Result<(), Error> {
        self.ask(Command::ProgramActive, 0, 1, &[active.into()])
            .map(drop)
    }
}

fn is_accepted(reply: &[u8]) -> bool {
    reply[2] == 0 && checksum(&reply[..FRAME - 1]) == reply[FRAME - 1]
}

/// Najpierw sprawdza model, a po rozmowie zawsze zwalnia mysz, także po błędzie.
fn session<T>(
    models: &[Model],
    link: &mut Link,
    action: impl FnOnce(&Model, &mut Link) -> Result<T, Error>,
) -> Result<T, Error> {
    link.wait_for_mouse()?;
    let model = link.find_model(models)?;
    let result = link
        .set_program_active(true)
        .and_then(|()| action(model, link));
    let closed = link.set_program_active(false);
    let value = result?;
    closed.map(|()| value)
}

/// Adresy pól. Para to wartość i jej dopełnienie do 0x55, a rekord to trzy
/// bajty i suma kontrolna.
mod address {
    pub const RATE: usize = 0x00;
    pub const STAGE_COUNT: usize = 0x02;
    pub const ACTIVE_STAGE: usize = 0x04;
    pub const LIFT_OFF: usize = 0x0a;
    pub const DPI: usize = 0x0c;
    pub const DPI_COLOURS: usize = 0x2c;
    pub const BUTTONS: usize = 0x60;
    pub const LIGHTING: usize = 0xa0;
    pub const DEBOUNCE: usize = 0xa9;
    pub const SLEEP: usize = 0xad;
    pub const ANGLE_SNAPPING: usize = 0xaf;
    pub const END: usize = 0xb1;
    /// Klawisze wciskane przez przyciski, po 32 bajty na miejsce.
    pub const COMBINATIONS: u16 = 0x100;
    pub const COMBINATION_STEP: u16 = 0x20;
}

const PAIR: usize = 2;
const RECORD: usize = 4;
const LIGHTING: usize = 7;
const STAGES: usize = 8;
const BUTTONS: usize = 16;
const RATE_CODES: [(u32, u8); 4] = [(1000, 1), (500, 2), (250, 4), (125, 8)];
const DPI_STEP: u32 = 50;
const LONGEST_DEBOUNCE: u32 = 30;
/// Czas uśpienia mysz liczy w dziesiątkach sekund.
const SLEEP_STEP: u32 = 10;

const fn stage_address(stage: usize) -> usize {
    address::DPI + RECORD * stage
}

const fn stage_colour_address(stage: usize) -> usize {
    address::DPI_COLOURS + RECORD * stage
}

const fn button_address(slot: u8) -> usize {
    address::BUTTONS + RECORD * slot as usize
}

/// Wciśnięcie i zwolnienie jednego klawisza bez modyfikatorów.
type Combination = [u8; 8];

fn single_key(code: u8) -> Combination {
    const PRESS: u8 = 0x81;
    const RELEASE: u8 = 0x41;
    let mut bytes = [2, PRESS, code, 0, RELEASE, code, 0, 0];
    bytes[7] = checksum(&bytes[..7]);
    bytes
}

/// Ustawienia aktywnego profilu.
#[derive(Clone, Debug, PartialEq, Eq)]
struct Memory {
    main: Vec<u8>,
    /// Tylko dla przycisków, które wciskają klawisze.
    combinations: BTreeMap<u8, Combination>,
}

impl Memory {
    fn read(model: &Model, link: &mut Link) -> Result<Self, Error> {
        let mut memory = Self {
            main: link.read(0, address::END)?,
            combinations: BTreeMap::new(),
        };
        for &(_, slot) in model.buttons {
            if memory.main[button_address(slot)] == action::KEYBOARD {
                let bytes = link.read(combination_address(slot), size_of::<Combination>())?;
                memory.combinations.insert(slot, bytes.try_into().unwrap());
            }
        }
        Ok(memory)
    }

    /// `None`, gdy suma się nie zgadza. Takiego pola nie pokazujemy.
    fn pair(&self, at: usize) -> Option<u8> {
        let [value, check] = [self.main[at], self.main[at + 1]];
        (checksum(&[value]) == check).then_some(value)
    }

    fn set_pair(&mut self, at: usize, value: u32) {
        let value = value as u8;
        self.main[at..at + PAIR].copy_from_slice(&[value, checksum(&[value])]);
    }

    fn record(&self, at: usize) -> Option<[u8; 3]> {
        let bytes: [u8; 3] = self.main[at..at + 3].try_into().unwrap();
        (checksum(&bytes) == self.main[at + 3]).then_some(bytes)
    }

    fn set_record(&mut self, at: usize, bytes: [u8; 3]) {
        self.main[at..at + 3].copy_from_slice(&bytes);
        self.main[at + 3] = checksum(&bytes);
    }

    fn describe(&self, model: &Model, battery: Option<u8>) -> Settings {
        let level = |value: u8| {
            let count = model.dpi_stages.into();
            Input::range(value.into(), 1..=count, 1, Unit::Level)
        };
        let pairs = [
            (
                Setting::DpiStageCount,
                address::STAGE_COUNT,
                &level as &dyn Fn(u8) -> Input,
            ),
            (Setting::ActiveDpiStage, address::ACTIVE_STAGE, &|stage| {
                level(stage.saturating_add(1))
            }),
            (Setting::LiftOff, address::LIFT_OFF, &mouse::lift_off),
            (Setting::AngleSnapping, address::ANGLE_SNAPPING, &|on| {
                Input::Toggle(on != 0)
            }),
            (Setting::Debounce, address::DEBOUNCE, &|time| {
                Input::range(time.into(), 0..=LONGEST_DEBOUNCE, 1, Unit::Milliseconds)
            }),
            (Setting::SleepTime, address::SLEEP, &|time| {
                let longest = u32::from(u8::MAX) * SLEEP_STEP;
                let seconds = u32::from(time) * SLEEP_STEP;
                Input::range(
                    seconds,
                    SLEEP_STEP..=longest,
                    SLEEP_STEP,
                    Unit::SecondsOrOff,
                )
            }),
        ];
        let mut settings = Settings::new(Storage::Device, Origin::Device);
        settings.battery_percent = battery;
        for (setting, at, describe) in pairs {
            if let Some(value) = self.pair(at) {
                settings = settings.with(setting, describe(value));
            }
        }
        let rate = self.pair(address::RATE);
        if let Some(hertz) = rate.and_then(|code| mouse::rate_from_code(&RATE_CODES, code)) {
            let rate = mouse::polling_rate(hertz, model.highest_rate);
            settings = settings.with(Setting::PollingRate, rate);
        }
        settings = self.describe_stages(settings, model);
        settings = self.describe_buttons(settings, model);
        match self.look().filter(|_| model.main_lighting) {
            Some(look) => EFFECTS.describe(settings, &look),
            None => settings,
        }
    }

    fn describe_stages(&self, mut settings: Settings, model: &Model) -> Settings {
        for (stage, number) in (0..STAGES).zip(1..=model.dpi_stages) {
            if let Some(record) = self.record(stage_address(stage)) {
                let limits = DPI_STEP..=model.highest_dpi;
                let input = mouse::dpi(dpi_from_record(record), limits, DPI_STEP);
                settings = settings.with(Setting::DpiStage(number), input);
            }
            if let Some([red, green, blue]) = self.record(stage_colour_address(stage)) {
                let colour = Input::Colour(Rgb(red, green, blue));
                settings = settings.with(Setting::DpiStageColour(number), colour);
            }
        }
        settings
    }

    fn describe_buttons(&self, mut settings: Settings, model: &Model) -> Settings {
        let actions = action::list();
        for &(button, slot) in model.buttons {
            let Some(record) = self.record(button_address(slot)) else {
                continue;
            };
            let current = action::from_memory(record, self.combinations.get(&slot));
            // Bez lewego przycisku trudno cokolwiek cofnąć.
            if button == MouseButton::Left && current == action::LEFT_CLICK {
                continue;
            }
            let input = Input::choice(current, &actions);
            settings = settings.with(Setting::Button(button), input);
        }
        settings
    }

    fn apply(&mut self, model: &Model, before: &Settings, after: &Settings) -> Result<(), Error> {
        let changes = after.changed_from(before);
        for &setting in &changes {
            let number = after.number(setting).unwrap_or_default();
            match setting {
                Setting::DpiStageCount => self.set_pair(address::STAGE_COUNT, number),
                Setting::ActiveDpiStage => self.set_pair(address::ACTIVE_STAGE, number - 1),
                Setting::LiftOff => self.set_pair(address::LIFT_OFF, number),
                Setting::Debounce => self.set_pair(address::DEBOUNCE, number),
                Setting::SleepTime => self.set_pair(address::SLEEP, number / SLEEP_STEP),
                Setting::AngleSnapping => {
                    let on = after.is_on(setting) == Some(true);
                    self.set_pair(address::ANGLE_SNAPPING, on.into());
                }
                Setting::PollingRate => {
                    let code = mouse::rate_code(&RATE_CODES, number);
                    self.set_pair(address::RATE, code.ok_or(Error::UnexpectedReply)?.into());
                }
                Setting::DpiStage(stage) => {
                    let at = stage_address(usize::from(stage) - 1);
                    self.set_record(at, record_from_dpi(number));
                }
                Setting::DpiStageColour(stage) => {
                    let Rgb(red, green, blue) = after.colour(setting).unwrap_or_default();
                    let at = stage_colour_address(usize::from(stage) - 1);
                    self.set_record(at, [red, green, blue]);
                }
                Setting::Button(button) => self.assign(model, button, number)?,
                _ => {}
            }
        }
        if effects::is_changed(&changes) {
            self.set_look(&EFFECTS.look(after))?;
        }
        Ok(())
    }

    fn assign(&mut self, model: &Model, button: MouseButton, action: u32) -> Result<(), Error> {
        let mut places = model.buttons.iter();
        let place = places.find(|(other, _)| *other == button);
        let &(_, slot) = place.ok_or(Error::UnexpectedReply)?;
        let [kind, code, key, _] = action.to_be_bytes();
        self.set_record(button_address(slot), [kind, code, 0]);
        if kind == action::KEYBOARD {
            self.combinations.insert(slot, single_key(key));
        } else {
            self.combinations.remove(&slot);
        }
        Ok(())
    }

    fn lighting(&self) -> &[u8] {
        &self.main[address::LIGHTING..address::LIGHTING + LIGHTING]
    }

    fn look(&self) -> Option<Look> {
        let &[mode, red, green, blue, speed, brightness, check] = self.lighting() else {
            return None;
        };
        if checksum(&self.lighting()[..LIGHTING - 1]) != check {
            return None;
        }
        let levels = Levels::of(mode);
        let mut look = EFFECTS.usual(mode);
        look.brightness = nearest_level(levels.brightness, brightness);
        look.speed = nearest_level(levels.speed, speed);
        look.colours[0] = Rgb(red, green, blue);
        Some(look)
    }

    fn set_look(&mut self, look: &Look) -> Result<(), Error> {
        let effect = EFFECTS.find(look.effect).ok_or(Error::UnexpectedReply)?;
        let levels = Levels::of(look.effect);
        let mut bytes = self.lighting().to_vec();
        bytes[0] = effect.code;
        if let Paint::Chosen(_) = effect.paint {
            let Rgb(red, green, blue) = look.colours[0];
            bytes[1..4].copy_from_slice(&[red, green, blue]);
        }
        bytes[4] = if effect.speed {
            levels.speed[look.speed as usize - 1]
        } else {
            // Tak zapisuje program producenta, gdy efekt nie ma tempa.
            0xff
        };
        if effect.brightness {
            bytes[5] = levels.brightness[look.brightness as usize - 1];
        }
        bytes[6] = checksum(&bytes[..6]);
        self.main[address::LIGHTING..address::LIGHTING + LIGHTING].copy_from_slice(&bytes);
        Ok(())
    }

    fn store_changes(&self, old: &Self, link: &mut Link) -> Result<(), Error> {
        // Najpierw klawisz, potem przycisk, żeby nie wskazał starej treści.
        for (slot, bytes) in &self.combinations {
            if old.combinations.get(slot) != Some(bytes) {
                link.write(combination_address(*slot), bytes)?;
            }
        }
        for (at, length) in fields() {
            let field = at..at + length;
            if self.main[field.clone()] != old.main[field.clone()] {
                link.write(at as u16, &self.main[field])?;
            }
        }
        Ok(())
    }
}

/// Pola, które umiemy zmienić. Reszty pamięci zapis nigdy nie dotyka.
fn fields() -> impl Iterator<Item = (usize, usize)> {
    let pairs = [
        address::RATE,
        address::STAGE_COUNT,
        address::ACTIVE_STAGE,
        address::LIFT_OFF,
        address::DEBOUNCE,
        address::SLEEP,
        address::ANGLE_SNAPPING,
    ];
    let records = (0..STAGES)
        .flat_map(|stage| [stage_address(stage), stage_colour_address(stage)])
        .chain((0..BUTTONS as u8).map(button_address));
    pairs
        .into_iter()
        .map(|at| (at, PAIR))
        .chain(records.map(|at| (at, RECORD)))
        .chain([(address::LIGHTING, LIGHTING)])
}

fn combination_address(slot: u8) -> u16 {
    address::COMBINATIONS + address::COMBINATION_STEP * u16::from(slot)
}

/// Obie osie zapisujemy tak samo, a do opisu wystarcza pozioma.
fn dpi_from_record([horizontal, _, high]: [u8; 3]) -> u32 {
    const HIGH_BITS: u8 = 0x0c;
    const DOUBLED: u8 = 0x01;
    let steps = u32::from(horizontal) | u32::from(high & HIGH_BITS) << 6;
    let factor = if high & DOUBLED != 0 { 2 } else { 1 };
    (steps + 1) * DPI_STEP * factor
}

fn record_from_dpi(dpi: u32) -> [u8; 3] {
    let [.., high, low] = (dpi / DPI_STEP - 1).to_be_bytes();
    [low, low, high << 2 | high << 6]
}

/// Działanie przycisku jako rodzaj, kod i klawisz w kolejnych bajtach liczby.
mod action {
    use super::*;

    pub const KEYBOARD: u8 = 0x05;
    const MOUSE: u8 = 0x01;
    const DPI: u8 = 0x02;
    pub const LEFT_CLICK: u32 = pack(MOUSE, 0x01, 0);
    /// Skrót z modyfikatorem. Zostaje w pamięci, dopóki użytkownik go nie zmieni.
    const COMPLEX: u32 = pack(KEYBOARD, 0xff, 0);

    const fn pack(kind: u8, code: u8, key: u8) -> u32 {
        u32::from_be_bytes([kind, code, key, 0])
    }

    pub fn from_memory(record: [u8; 3], combination: Option<&Combination>) -> u32 {
        let [kind, code, parameter] = record;
        if kind != KEYBOARD {
            return u32::from_be_bytes([kind, code, 0, parameter]);
        }
        match combination {
            Some(bytes) if *bytes == single_key(bytes[2]) => pack(KEYBOARD, 0, bytes[2]),
            _ => COMPLEX,
        }
    }

    pub fn list() -> Arc<[Choice]> {
        let special = [
            (0, t!("device.key.disabled")),
            (LEFT_CLICK, t!("device.key.left_click")),
            (pack(MOUSE, 0x02, 0), t!("device.key.right_click")),
            (pack(MOUSE, 0x04, 0), t!("device.key.middle_click")),
            (pack(MOUSE, 0x08, 0), t!("device.mouse.back")),
            (pack(MOUSE, 0x10, 0), t!("device.mouse.forward")),
            (pack(DPI, 0x01, 0), t!("device.mouse.next_dpi")),
            (pack(DPI, 0x02, 0), t!("device.mouse.dpi_up")),
            (pack(DPI, 0x03, 0), t!("device.mouse.dpi_down")),
        ];
        let keys = mouse::keys().map(|(code, name)| (pack(KEYBOARD, 0, code), name));
        let all: Vec<_> = special.into_iter().chain(keys).collect();
        Choice::list(&all)
    }
}

const PRISM: u8 = 0;
const ONE_COLOUR: Paint = Paint::Chosen(1);

static EFFECTS: Effects = Effects {
    list: &[
        Effect::off(4, || t!("device.light.off")),
        Effect::still(2, || t!("device.light.static")).painted(ONE_COLOUR),
        Effect::moving(1, || t!("device.light.breathing")).painted(ONE_COLOUR),
        Effect::moving(PRISM, || t!("device.light.prism")),
        Effect::moving(3, || t!("device.light.neon")).painted(ONE_COLOUR),
        Effect::moving(5, || t!("device.light.tail")).painted(ONE_COLOUR),
        Effect::moving(7, || t!("device.light.breathing_colours")).painted(ONE_COLOUR),
    ],
    brightness: 1..=10,
    speed: 1..=10,
};

/// Bajty kolejnych stopni jasności i tempa.
struct Levels {
    brightness: &'static [u8; 10],
    speed: &'static [u8; 10],
}

impl Levels {
    fn of(effect: u8) -> Self {
        if effect == PRISM {
            Self {
                brightness: &[0x48, 0x5c, 0x70, 0x84, 0x98, 0xac, 0xc0, 0xd4, 0xe8, 0xfc],
                speed: &[10, 9, 8, 7, 6, 5, 4, 3, 2, 1],
            }
        } else {
            Self {
                brightness: &[0x2d, 0x32, 0x4b, 0x64, 0x7d, 0x96, 0xaf, 0xc8, 0xe1, 0xff],
                speed: &[0xff, 0xe6, 0xd2, 0xbe, 0xaa, 0x96, 0x82, 0x6e, 0x46, 0x28],
            }
        }
    }
}

fn nearest_level(table: &[u8; 10], byte: u8) -> u32 {
    let nearest = (1..)
        .zip(table)
        .min_by_key(|(_, known)| known.abs_diff(byte));
    nearest.map_or(1, |(level, _)| level)
}

#[cfg(test)]
mod tests;
