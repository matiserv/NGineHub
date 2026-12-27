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
        Battery, Choice, Connection, Error, Identity, Input, MouseButton, Origin, Setting,
        Settings, Storage, Unit,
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
    /// Pulsar X2 na układzie Areson używa Output `08` i Input `09`.
    Areson,
}

impl Transport {
    const fn place(self) -> Place {
        let usages: &[(u16, Option<u16>)] = match self {
            Self::Feature => &[(0xff02, Some(0x02)), (0xff01, None)],
            Self::Areson => &[(0xff02, None), (0xff01, None)],
            Self::Output => &[(0xff02, None)],
        };
        Place {
            interface: Some(1),
            usages,
        }
    }

    const fn reply(self) -> u8 {
        match self {
            Self::Feature | Self::Areson => 0x09,
            Self::Output => 0x08,
        }
    }

    fn send(self, port: &mut dyn Port, request: &[u8]) -> Result<(), Error> {
        match self {
            Self::Feature => port.send_feature(request),
            Self::Output | Self::Areson => port.send_output(request),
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

/// Zapis czułości w rekordzie poziomu.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum DpiCode {
    /// Kroki po 50 DPI.
    Fifty,
    /// Kroki po 10 DPI do 10 000, a powyżej po 50 z osobnym znacznikiem.
    Ten,
    /// Kroki po 1 DPI w osobnej tabeli. Zwykłe rekordy poziomów czujnik pomija.
    One,
    /// 3955 stores values above 42,000 CPI with one doubling per axis.
    Scaled,
    /// PAW3950 doubles the normal 50 CPI unit above 30,000.
    Paw3950,
    /// PAW3395SE has a sparse sensor register and a second 100 CPI band.
    Se,
    /// OM76 has three ranges, the upper two use one-based counts.
    Om76,
}

/// Czym układ pamięci różni się między rodzinami myszy. Podaje go marka,
/// a zwykły opisuje `Layout::USUAL`.
#[derive(Clone, Copy)]
pub struct Layout {
    /// Czy przed rozmową mysz ma podać CID i MID. Pominąć wolno to tylko przy
    /// numerze USB, którego producent nie dzieli z innymi markami. Taka mysz
    /// nie dostaje też poleceń, których jej opis nie wymienia.
    pub greeting: bool,
    /// Only send ProgramActive when the model uses that session command.
    pub program_active: bool,
    /// Read CID/MID directly using command 10 instead of the legacy greeting.
    pub direct_id: bool,
    /// Receiver identification without the extra wake query (command 3).
    pub identify_only: bool,
    /// Optional discrete limits for sensors whose firmware clamps the input.
    pub debounce_choices: &'static [(u32, &'static str)],
    pub sleep_choices: &'static [(u32, &'static str)],
    /// Czy nazwę myszy za wspólnym odbiornikiem pokazać w panelu.
    pub names_model: bool,
    /// Czy najwyższe odpytywanie podaje odpowiedź myszy, a nie `Model`.
    pub rate_from_link: bool,
    pub dpi: DpiCode,
    /// Wartości odcięcia i ich nazwy.
    pub lift_offs: &'static [(u32, &'static str)],
    /// Adresy, pod które trafia ten sam czas uśpienia. Czytamy pierwszy.
    pub sleep: &'static [usize],
    pub longest_sleep: u8,
    pub longest_debounce: u8,
    /// Przełączniki tej rodziny i ich adresy.
    pub toggles: &'static [(Setting, usize)],
    /// Ile bajtów pamięci przenosi jedna ramka, najwyżej 10.
    pub chunk: usize,
    /// Których ustawień tej rodziny nikt nie potwierdził albo mysz je pomija.
    pub hides: fn(Setting) -> bool,
    /// Modele, które za tym samym odbiornikiem zapisują pamięć inaczej.
    /// `None` oznacza ten układ.
    pub other: fn(&Model) -> Option<&'static Self>,
}

/// Przełączniki potwierdzone w myszach, których czujnik je ma.
pub const SENSOR_TOGGLES: &[(Setting, usize)] = &[
    (Setting::AngleSnapping, address::ANGLE_SNAPPING),
    (Setting::MotionSync, address::MOTION_SYNC),
    (Setting::RippleControl, address::RIPPLE_CONTROL),
];

impl Layout {
    pub const USUAL: Self = Self {
        greeting: true,
        program_active: true,
        direct_id: false,
        identify_only: false,
        debounce_choices: &[],
        sleep_choices: &[],
        names_model: false,
        rate_from_link: false,
        dpi: DpiCode::Fifty,
        lift_offs: &[(1, "1 mm"), (2, "2 mm")],
        sleep: &[address::SLEEP],
        longest_sleep: u8::MAX,
        longest_debounce: 30,
        toggles: &[(Setting::AngleSnapping, address::ANGLE_SNAPPING)],
        chunk: DATA,
        hides: |_| false,
        other: |_| None,
    };

    /// Tyle pamięci trzeba odczytać, żeby mieć wszystkie opisane pola.
    fn end(&self) -> usize {
        let sleep = self.sleep.iter().copied();
        let toggles = self.toggles.iter().map(|(_, at)| *at);
        let pairs = sleep.chain(toggles).map(|at| at + PAIR);
        pairs.fold(address::END, usize::max)
    }
}

/// Jeden egzemplarz myszy, podłączony kablem albo przez odbiornik.
pub struct CompxMouse {
    family: Family,
    usb: UsbInstance,
}

#[derive(Clone, Copy)]
struct Family {
    models: &'static [Model],
    layout: Layout,
}

/// Mysz, o której wiadomo tylko, jak zapytać ją o baterię.
pub struct CompxBattery {
    transport: Transport,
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
        let layout = Layout::USUAL;
        let family = Family { models, layout };
        Self { family, usb }
    }

    pub fn with_layout(mut self, layout: Layout) -> Self {
        self.family.layout = layout;
        self
    }

    fn talk<T>(&self, action: impl FnOnce(&mut Link) -> Result<T, Error>) -> Result<T, Error> {
        let model = self.family.models.first().ok_or(Error::Unavailable)?;
        let place = model.transport.place();
        talk(model.transport, place, &self.usb, action)
    }
}

impl CompxBattery {
    pub fn new(transport: Transport, usb: UsbInstance) -> Self {
        Self { transport, usb }
    }
}

fn talk<T>(
    transport: Transport,
    place: Place,
    usb: &UsbInstance,
    action: impl FnOnce(&mut Link) -> Result<T, Error>,
) -> Result<T, Error> {
    // Pytanie i odpowiedź tworzą parę, także przy dwóch otwartych panelach.
    static BUS: Mutex<()> = Mutex::new(());
    let _turn = BUS.lock().unwrap_or_else(|poisoned| poisoned.into_inner());
    action(&mut Link {
        port: &mut place.open(usb)?,
        transport,
        chunk: DATA,
    })
}

impl Connection for CompxMouse {
    fn read(&self) -> Result<Settings, Error> {
        self.talk(|link| read(self.family, link))
    }

    fn battery(&self) -> Result<Option<Battery>, Error> {
        self.talk(|link| {
            if self.family.layout.greeting {
                link.model(self.family.models, self.family.layout)?;
            }
            link.battery()
        })
    }

    fn write(&self, before: &Settings, after: &Settings) -> Result<Settings, Error> {
        self.talk(|link| write(self.family, link, before, after))
    }

    fn reshape(&self, changed: Setting, draft: Settings) -> Settings {
        let mut draft = draft;
        if let Setting::DpiStage(_) = changed
            && let Some(dpi) = draft.number(changed)
        {
            let layout = self.family.layout;
            let encoding = self
                .family
                .models
                .iter()
                .find(|m| draft.own_name == Some(m.name))
                .and_then(layout.other)
                .map_or(layout.dpi, |l| l.dpi);
            let step = encoding.step(dpi);
            if !dpi.is_multiple_of(step) {
                draft.set(
                    changed,
                    crate::device::Value::Number(dpi.div_ceil(step) * step),
                );
            }
        }
        EFFECTS.reshape(changed, mouse::keep_active_stage(changed, draft))
    }
}

impl Connection for CompxBattery {
    fn read(&self) -> Result<Settings, Error> {
        // Numer interfejsu znamy tylko w myszach z opisaną pamięcią. Kolekcję
        // i tak wskazuje raport, a dwie pasujące przerywają rozmowę.
        let place = Place {
            interface: None,
            ..self.transport.place()
        };
        talk(self.transport, place, &self.usb, only_battery)
    }

    fn write(&self, _: &Settings, _: &Settings) -> Result<Settings, Error> {
        Err(Error::Unavailable)
    }
}

fn only_battery(link: &mut Link) -> Result<Settings, Error> {
    // Odbiornik uśpionej myszy milczy albo podaje zero.
    let battery = match link.battery() {
        Err(Error::Unavailable) | Ok(None) => return Err(Error::Asleep),
        other => other?,
    };
    let settings = Settings::new(Storage::Device, Origin::Device);
    Ok(with_battery(settings, battery))
}

fn with_battery(mut settings: Settings, battery: Option<Battery>) -> Settings {
    settings.battery_percent = battery.map(|battery| battery.percent);
    settings.charging = battery.and_then(|battery| battery.charging);
    settings
}

fn read(family: Family, link: &mut Link) -> Result<Settings, Error> {
    session(family, link, |found, link| {
        let settings = Memory::read(found, link)?.describe(found);
        Ok(with_battery(settings, link.battery()?))
    })
}

fn write(
    family: Family,
    link: &mut Link,
    before: &Settings,
    after: &Settings,
) -> Result<Settings, Error> {
    session(family, link, |found, link| {
        // Za wspólnym odbiornikiem mogła się w międzyczasie pojawić inna mysz.
        if before.identity != found.identity() {
            return Err(Error::ChangedMeanwhile);
        }
        // Zmieniamy świeżo odczytaną pamięć, więc nieznane bajty zostają.
        let old = Memory::read(found, link)?;
        let mut new = old.clone();
        new.apply(found, before, after)?;
        new.store_changes(found.layout, &old, link)?;
        let saved = Memory::read(found, link)?.describe(found);
        with_battery(saved, link.battery()?).confirm(before, after)
    })
}

/// Pełna lista wysyłanych poleceń. Ta rodzina zna też parowanie, kasowanie
/// pamięci i aktualizację oprogramowania. Celowo ich tu nie ma.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Command {
    Identify = 0x01,
    CidMid = 0x10,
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
/// Odbiornik gubi ramki, które przychodzą jedna po drugiej.
const SEND_GAP: Duration = Duration::from_millis(8);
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
    chunk: usize,
}

/// Mysz, która się przedstawiła.
#[derive(Clone, Copy)]
struct Found<'m> {
    model: &'m Model,
    layout: &'m Layout,
    highest_rate: u32,
    /// CID i MID z odpowiedzi. `None`, gdy tej rodziny o nie nie pytamy.
    number: Option<[u8; 2]>,
}

impl Found<'_> {
    /// Nazwa nie wystarcza, bo dwie myszy o różnej pamięci bywają tak samo nazwane.
    fn identity(&self) -> Identity {
        match self.number {
            Some([cid, mid]) => Identity::Own(format!("{cid:02x}:{mid:02x}")),
            None => Identity::Usb,
        }
    }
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
            self.port.pause(SEND_GAP);
            self.transport.send(self.port, &request)?;
            match self.reply(command, &request)? {
                Some(reply) if is_accepted(&reply) => {
                    if command == Command::CidMid && reply[5] < 2 {
                        return Err(Error::UnexpectedReply);
                    }
                    if command == Command::Battery && reply[5] < 1 && reply[6] == 0 {
                        return Err(Error::UnexpectedReply);
                    }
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
            let part = (length - bytes.len()).min(self.chunk);
            let next = address + bytes.len() as u16;
            let data = self.ask(Command::Read, next, part as u8, &[])?;
            bytes.extend_from_slice(&data[..part]);
        }
        Ok(bytes)
    }

    /// Zapisuje jedno pole i od razu sprawdza je odczytem.
    fn write(&mut self, address: u16, field: &[u8]) -> Result<(), Error> {
        for (part, at) in field
            .chunks(self.chunk)
            .zip((address..).step_by(self.chunk))
        {
            self.ask(Command::Write, at, part.len() as u8, part)?;
        }
        if self.read(address, field.len())? == field {
            Ok(())
        } else {
            Err(Error::NotConfirmed)
        }
    }

    fn battery(&mut self) -> Result<Option<Battery>, Error> {
        let [percent, power, ..] = self.ask(Command::Battery, 0, 0, &[])?;
        let charging = Some(power != 0);
        Ok((0..=100)
            .contains(&percent)
            .then_some(Battery { percent, charging }))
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

    fn model<'m>(
        &mut self,
        models: &'m [Model],
        layout: Layout,
    ) -> Result<(&'m Model, [u8; 2], u32), Error> {
        if layout.identify_only {
            return self.find_model(models);
        }
        if !layout.direct_id {
            self.wait_for_mouse()?;
            return self.find_model(models);
        }
        let [cid, mid, ..] = self.ask(Command::CidMid, 0, 0, &[])?;
        let model = models
            .iter()
            .find(|m| m.cid == cid && m.mids.contains(&mid))
            .ok_or(Error::OtherModel)?;
        Ok((model, [cid, mid], model.highest_rate))
    }

    /// Podaje też CID i MID myszy oraz najwyższe odpytywanie, na jakie pozwala
    /// to połączenie.
    fn find_model<'m>(&mut self, models: &'m [Model]) -> Result<(&'m Model, [u8; 2], u32), Error> {
        /// Program producenta wysyła tu losowe liczby. Mysz ich nie sprawdza,
        /// więc powtarzamy te z przechwyconej rozmowy.
        const CHALLENGE: [u8; 8] = [0x16, 0x4d, 0x0b, 0x39, 0, 0, 0, 0];
        let reply = self.ask(Command::Identify, 0, CHALLENGE.len() as u8, &CHALLENGE)?;
        let [cid, mid, connection] = [reply[4], reply[5], reply[6]];
        let highest_rate = match connection {
            1 => 4000,
            3 | 5 => 8000,
            4 => 2000,
            _ => 1000,
        };
        models
            .iter()
            .find(|model| model.cid == cid && model.mids.contains(&mid))
            .map(|model| (model, [cid, mid], highest_rate))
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
    family: Family,
    link: &mut Link,
    action: impl FnOnce(Found, &mut Link) -> Result<T, Error>,
) -> Result<T, Error> {
    let Family { models, layout } = family;
    link.chunk = layout.chunk;
    let found = |model, number, highest_rate| Found {
        model,
        layout: (layout.other)(model).unwrap_or(&layout),
        highest_rate,
        number,
    };
    if !layout.greeting {
        let model = models.first().ok_or(Error::Unavailable)?;
        return action(found(model, None, model.highest_rate), link);
    }
    let (model, number, link_rate) = link.model(models, layout)?;
    // Odczyty i zapisy X2 korzystają wprost z pamięci aktywnego profilu.
    // Nie wysyłamy niepotwierdzonego dla Areson polecenia ProgramActive.
    if link.transport == Transport::Areson {
        return action(found(model, Some(number), model.highest_rate), link);
    }
    let highest_rate = if layout.rate_from_link {
        link_rate
    } else {
        model.highest_rate
    };
    if !layout.program_active {
        return action(found(model, Some(number), highest_rate), link);
    }
    let result = link
        .set_program_active(true)
        .and_then(|()| action(found(model, Some(number), highest_rate), link));
    let closed = link.set_program_active(false);
    let value = result?;
    closed.map(|()| value)
}

/// Adresy pól. Para to wartość i jej dopełnienie do 0x55, a rekord to trzy
/// bajty i suma kontrolna.
pub mod address {
    pub const RATE: usize = 0x00;
    pub const STAGE_COUNT: usize = 0x02;
    pub const ACTIVE_STAGE: usize = 0x04;
    pub const LIFT_OFF: usize = 0x0a;
    pub const DPI: usize = 0x0c;
    pub const DPI_COLOURS: usize = 0x2c;
    pub const BUTTONS: usize = 0x60;
    pub const LIGHTING: usize = 0xa0;
    pub const DEBOUNCE: usize = 0xa9;
    pub const MOTION_SYNC: usize = 0xab;
    pub const SLEEP: usize = 0xad;
    pub const ANGLE_SNAPPING: usize = 0xaf;
    pub const END: usize = 0xb1;
    pub const RIPPLE_CONTROL: usize = 0xb1;
    pub const OTHER_SLEEP: usize = 0xb7;
    /// Klawisze wciskane przez przyciski, po 32 bajty na miejsce.
    pub const COMBINATIONS: u16 = 0x100;
    pub const COMBINATION_STEP: u16 = 0x20;
    /// Poziomy zapisane jako `DpiCode::One`.
    pub const FINE_DPI: u16 = 0x1b00;
}

const PAIR: usize = 2;
const RECORD: usize = 4;
/// Rekord poziomu w tabeli `DpiCode::One`.
const FINE_RECORD: usize = 6;
const LIGHTING: usize = 7;
const STAGES: usize = 8;
const BUTTONS: usize = 16;
const RATE_CODES: [(u32, u8); 7] = [
    (1000, 0x01),
    (500, 0x02),
    (250, 0x04),
    (125, 0x08),
    (2000, 0x10),
    (4000, 0x20),
    (8000, 0x40),
];
const DPI_STEP: u32 = 50;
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
    /// Tabela `DpiCode::One`, a w innych myszach nic.
    fine_stages: Vec<[u8; FINE_RECORD]>,
    /// Tylko dla przycisków, które wciskają klawisze.
    combinations: BTreeMap<u8, Combination>,
}

impl Memory {
    fn read(Found { model, layout, .. }: Found, link: &mut Link) -> Result<Self, Error> {
        let mut memory = Self {
            main: link.read(0, layout.end())?,
            fine_stages: Vec::new(),
            combinations: BTreeMap::new(),
        };
        if matches!(layout.dpi, DpiCode::One | DpiCode::Scaled) {
            let length = FINE_RECORD * usize::from(model.dpi_stages);
            let table = link.read(address::FINE_DPI, length)?;
            memory.fine_stages = table.as_chunks().0.to_vec();
        }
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

    /// Obie osie zapisujemy tak samo, a do opisu wystarcza pozioma.
    fn stage(&self, code: DpiCode, stage: usize) -> Option<u32> {
        if !matches!(code, DpiCode::One | DpiCode::Scaled) {
            let record = self.record(stage_address(stage))?;
            if code == DpiCode::Om76 {
                let dpi = code.read(record);
                // Reject mixed axes, reserved flags and noncanonical bands.
                return ((10..=45000).contains(&dpi) && code.write(dpi) == record).then_some(dpi);
            }
            if code == DpiCode::Se {
                let [x, y, mode] = record;
                if x != y || !matches!(mode, 0 | 0x22) {
                    return None;
                }
                let units = DpiCode::se_codes().position(|v| v == x)? as u32 + 1;
                return match mode {
                    0 if units >= 4 => Some(units * 50),
                    0x22 if (101..=180).contains(&units) => Some(units * 100),
                    _ => None,
                };
            }
            return Some(code.read(record));
        }
        let [low, high, _, _, flags, check] = *self.fine_stages.get(stage)?;
        let bytes = &self.fine_stages[stage][..FINE_RECORD - 1];
        let dpi = u32::from(u16::from_le_bytes([low, high])) + 1;
        if checksum(bytes) != check {
            return None;
        }
        match (code, flags) {
            (DpiCode::Scaled, 0x11) if dpi > 21_000 => Some(dpi * 2),
            (_, 0) => Some(dpi),
            _ => None,
        }
    }

    fn set_stage(&mut self, code: DpiCode, stage: usize, dpi: u32) -> Result<(), Error> {
        if !matches!(code, DpiCode::One | DpiCode::Scaled) {
            let record = if code == DpiCode::Se {
                let (step, flags) = if dpi > 10000 { (100, 0x22) } else { (50, 0) };
                if !(200..=18000).contains(&dpi) || !dpi.is_multiple_of(step) {
                    return Err(Error::UnexpectedReply);
                }
                let n = DpiCode::se_codes()
                    .nth((dpi / step - 1) as usize)
                    .ok_or(Error::UnexpectedReply)?;
                [n, n, flags]
            } else {
                if (code == DpiCode::Om76 && !(10..=45000).contains(&dpi))
                    || !dpi.is_multiple_of(code.step(dpi))
                {
                    return Err(Error::UnexpectedReply);
                }
                code.write(dpi)
            };
            self.set_record(stage_address(stage), record);
            return Ok(());
        }
        let place = self.fine_stages.get_mut(stage);
        let place = place.ok_or(Error::UnexpectedReply)?;
        let (dpi, marker) = if code == DpiCode::Scaled && dpi > 42_000 {
            if !dpi.is_multiple_of(2) {
                return Err(Error::UnexpectedReply);
            }
            (dpi / 2, 0x11)
        } else {
            (dpi, 0)
        };
        let steps = dpi.checked_sub(1).and_then(|steps| steps.try_into().ok());
        let [low, high] = u16::to_le_bytes(steps.ok_or(Error::UnexpectedReply)?);
        *place = [
            low,
            high,
            low,
            high,
            marker,
            checksum(&[low, high, low, high, marker]),
        ];
        Ok(())
    }

    fn describe(&self, found: Found) -> Settings {
        let Found { model, layout, .. } = found;
        let mut settings = self.describe_all(found);
        settings.own_name = layout.names_model.then_some(model.name);
        settings.identity = found.identity();
        settings.retain(|setting| !(layout.hides)(setting));
        settings
    }

    fn describe_all(&self, found: Found) -> Settings {
        let Found { model, layout, .. } = found;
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
            (Setting::LiftOff, address::LIFT_OFF, &|height| {
                Input::choice(height.into(), &Choice::list(layout.lift_offs))
            }),
            (Setting::Debounce, address::DEBOUNCE, &|time| {
                if !layout.debounce_choices.is_empty() {
                    return Input::choice(time.into(), &Choice::list(layout.debounce_choices));
                }
                let longest = layout.longest_debounce.into();
                Input::range(time.into(), 0..=longest, 1, Unit::Milliseconds)
            }),
            (Setting::SleepTime, layout.sleep[0], &|time| {
                let longest = u32::from(layout.longest_sleep) * SLEEP_STEP;
                let seconds = u32::from(time) * SLEEP_STEP;
                if !layout.sleep_choices.is_empty() {
                    return Input::choice(seconds, &Choice::list(layout.sleep_choices));
                }
                Input::range(
                    seconds,
                    SLEEP_STEP..=longest,
                    SLEEP_STEP,
                    Unit::SecondsOrOff,
                )
            }),
        ];
        let mut settings = Settings::new(Storage::Device, Origin::Device);
        for (setting, at, describe) in pairs {
            if let Some(value) = self.pair(at) {
                settings = settings.with(setting, describe(value));
            }
        }
        for &(setting, at) in layout.toggles {
            if let Some(on) = self.pair(at) {
                settings = settings.with(setting, Input::Toggle(on != 0));
            }
        }
        let rate = self.pair(address::RATE);
        if let Some(hertz) = rate.and_then(|code| mouse::rate_from_code(&RATE_CODES, code)) {
            let rate = mouse::polling_rate(hertz, found.highest_rate);
            settings = settings.with(Setting::PollingRate, rate);
        }
        settings = self.describe_stages(settings, found);
        settings = self.describe_buttons(settings, model);
        match self.look().filter(|_| model.main_lighting) {
            Some(look) => EFFECTS.describe(settings, &look),
            None => settings,
        }
    }

    fn describe_stages(&self, mut settings: Settings, found: Found) -> Settings {
        let Found { model, layout, .. } = found;
        for (stage, number) in (0..STAGES).zip(1..=model.dpi_stages) {
            if let Some(dpi) = self.stage(layout.dpi, stage) {
                let (first, step) = match layout.dpi {
                    DpiCode::Se => (200, 50),
                    DpiCode::Om76 => (10, 10),
                    DpiCode::Paw3950 => (50, 50),
                    _ => (DPI_STEP, DPI_STEP),
                };
                let input = mouse::dpi(dpi, first..=model.highest_dpi, step);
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

    fn apply(&mut self, found: Found, before: &Settings, after: &Settings) -> Result<(), Error> {
        let Found { model, layout, .. } = found;
        let changes = after.changed_from(before);
        for &setting in &changes {
            let number = after.number(setting).unwrap_or_default();
            let mut toggles = layout.toggles.iter();
            if let Some(&(_, at)) = toggles.find(|(toggle, _)| *toggle == setting) {
                self.set_pair(at, (after.is_on(setting) == Some(true)).into());
                continue;
            }
            match setting {
                Setting::DpiStageCount => self.set_pair(address::STAGE_COUNT, number),
                Setting::ActiveDpiStage => self.set_pair(address::ACTIVE_STAGE, number - 1),
                Setting::LiftOff => self.set_pair(address::LIFT_OFF, number),
                Setting::Debounce => self.set_pair(address::DEBOUNCE, number),
                Setting::SleepTime => {
                    for &at in layout.sleep {
                        self.set_pair(at, number / SLEEP_STEP);
                    }
                }
                Setting::PollingRate => {
                    let code = mouse::rate_code(&RATE_CODES, number);
                    self.set_pair(address::RATE, code.ok_or(Error::UnexpectedReply)?.into());
                }
                Setting::DpiStage(stage) => {
                    self.set_stage(layout.dpi, usize::from(stage) - 1, number)?;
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

    fn store_changes(&self, layout: &Layout, old: &Self, link: &mut Link) -> Result<(), Error> {
        // Najpierw klawisz, potem przycisk, żeby nie wskazał starej treści.
        for (slot, bytes) in &self.combinations {
            if old.combinations.get(slot) != Some(bytes) {
                link.write(combination_address(*slot), bytes)?;
            }
        }
        for (at, (new, old)) in (address::FINE_DPI..)
            .step_by(FINE_RECORD)
            .zip(self.fine_stages.iter().zip(&old.fine_stages))
        {
            if new != old {
                link.write(at, new)?;
            }
        }
        for (at, length) in fields(layout) {
            let field = at..at + length;
            if self.main[field.clone()] != old.main[field.clone()] {
                link.write(at as u16, &self.main[field])?;
            }
        }
        Ok(())
    }
}

/// Pola, które umiemy zmienić. Reszty pamięci zapis nigdy nie dotyka.
fn fields(layout: &Layout) -> impl Iterator<Item = (usize, usize)> {
    let pairs = [
        address::RATE,
        address::STAGE_COUNT,
        address::ACTIVE_STAGE,
        address::LIFT_OFF,
        address::DEBOUNCE,
    ];
    let records = (0..STAGES)
        .flat_map(|stage| [stage_address(stage), stage_colour_address(stage)])
        .chain((0..BUTTONS as u8).map(button_address));
    pairs
        .into_iter()
        .chain(layout.sleep.iter().copied())
        .chain(layout.toggles.iter().map(|(_, at)| *at))
        .map(|at| (at, PAIR))
        .chain(records.map(|at| (at, RECORD)))
        .chain([(address::LIGHTING, LIGHTING)])
}

fn combination_address(slot: u8) -> u16 {
    address::COMBINATIONS + address::COMBINATION_STEP * u16::from(slot)
}

/// Zapis w zwykłym rekordzie. `One` trzyma poziomy gdzie indziej.
impl DpiCode {
    /// Od tej wartości `Ten` liczy kroki po 50 DPI.
    const LONG_STEPS: u32 = 10_050;

    // The first gap is at 7. After it, three reserved codes repeat every 20.
    fn se_codes() -> impl Iterator<Item = u8> {
        (1u8..=235).filter(|&v| v <= 6 || v != 7 && !matches!(v % 20, 0 | 6 | 13))
    }
    fn step(self, dpi: u32) -> u32 {
        match self {
            Self::Om76 if dpi > 30000 => 200,
            Self::Om76 | Self::Se if dpi > 10000 => 100,
            Self::Om76 => 10,
            Self::Paw3950 if dpi > 30000 => 100,
            _ => 1,
        }
    }

    fn read(self, [horizontal, _, flags]: [u8; 3]) -> u32 {
        const HIGH_BITS: u8 = 0x0c;
        const LONG: u8 = 0x02;
        const DOUBLED: u8 = 0x01;
        let steps = u32::from(horizontal) | u32::from(flags & HIGH_BITS) << 6;
        let dpi = match self {
            Self::Se => unreachable!(),
            Self::Fifty | Self::One | Self::Scaled | Self::Paw3950 => (steps + 1) * DPI_STEP,
            Self::Om76 if flags & LONG != 0 => steps * 100,
            Self::Om76 => (steps + 1) * 10,
            Self::Ten if flags & LONG != 0 => Self::LONG_STEPS + steps * DPI_STEP,
            Self::Ten => (steps + 1) * 10,
        };
        if flags & DOUBLED != 0 { dpi * 2 } else { dpi }
    }

    fn write(self, dpi: u32) -> [u8; 3] {
        /// Znacznik długich kroków dla obu osi.
        const BOTH_LONG: u8 = 0x22;
        let (steps, flags) = match self {
            Self::Se => unreachable!(),
            Self::Paw3950 if dpi > 30000 => (dpi / 100 - 1, 0x11),
            Self::Fifty | Self::One | Self::Scaled | Self::Paw3950 => (dpi / DPI_STEP - 1, 0),
            Self::Om76 if dpi > 30000 => (dpi / 200, 0x33),
            Self::Om76 if dpi > 10000 => (dpi / 100, 0x22),
            Self::Om76 => (dpi / 10 - 1, 0),
            Self::Ten if dpi >= Self::LONG_STEPS => {
                ((dpi - Self::LONG_STEPS) / DPI_STEP, BOTH_LONG)
            }
            Self::Ten => (dpi / 10 - 1, 0),
        };
        let [.., high, low] = steps.to_be_bytes();
        [low, low, high << 2 | high << 6 | flags]
    }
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
