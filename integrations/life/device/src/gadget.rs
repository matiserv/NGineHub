//! Odczyt i ustawianie urządzeń HID++. Zmiany działają do odłączenia
//! urządzenia. Na stałe zapisują tylko `onboard` i `store_light`, na wyraźne
//! życzenie.
//! Parowania ani aktualizacji nie dotykamy.

use std::collections::BTreeMap;

use anyhow::{Context, Result, bail, ensure};
use lifengine_core::catalog::Product;
use lifengine_core::config::{PRESSABLE, Rgb};
use lifengine_core::gadget::{
    Battery, BatteryLevel, Button, Dial, Effect, Equalizer, Gadget, GadgetSettings, Kind, Light,
    Span, is_complete, values,
};
use lifengine_core::lamps;
use lifengine_core::onboard::{RATES, Shape, as_stored, read_light};
use ngine_core::live::Frame;
use ngine_core::trace;

mod onboard;
mod shift;

pub use onboard::Sector;
pub use shift::DpiShift;

/// Rozmowa z jednym urządzeniem: miejsce funkcji, jej numer i parametry.
pub trait Talk {
    /// This concerns lighting only. Profile queries, audio and input stay usable.
    fn lighting_paused(&self) -> bool {
        false
    }
    fn call(&self, index: u8, function: u8, parameters: &[u8]) -> Result<[u8; 16]>;
    /// To samo w krótkim pakiecie, najwyżej z trzema parametrami.
    fn call_short(&self, index: u8, function: u8, parameters: &[u8]) -> Result<[u8; 16]> {
        self.call(index, function, parameters)
    }
    /// Czy urządzenie jest za odbiornikiem bezprzewodowym.
    fn wireless(&self) -> bool;
}

/// Odmowa z numerem błędu HID++ 2.0.
#[derive(Debug)]
pub struct Refused(pub u8);

impl Refused {
    pub const INVALID_ARGUMENT: u8 = 2;
}

impl std::fmt::Display for Refused {
    fn fmt(&self, f: &mut std::fmt::Formatter) -> std::fmt::Result {
        let code = self.0;
        f.write_str(&ngine_core::t!("life.error.rejected"))
    }
}

impl std::error::Error for Refused {}

/// Brak odpowiedzi na pierwsze pytanie. Za odbiornikiem to zwykły stan: mysz
/// śpi albo miejsce jest puste.
#[derive(Debug)]
pub struct NoReply;

impl std::fmt::Display for NoReply {
    fn fmt(&self, f: &mut std::fmt::Formatter) -> std::fmt::Result {
        f.write_str(ngine_core::t!("life.error.no_reply"))
    }
}

mod feature {
    pub const FIRMWARE: u16 = 0x0003;
    pub const NAME: u16 = 0x0005;
    pub const BATTERY: u16 = 0x1000;
    pub const BATTERY_VOLTAGE: u16 = 0x1001;
    pub const BATTERY_UNIFIED: u16 = 0x1004;
    pub const BATTERY_HEADSET: u16 = 0x1f20;
    pub const DPI: u16 = 0x2201;
    pub const DPI_EXTENDED: u16 = 0x2202;
    pub const CONTROLS: u16 = 0x1b04;
    pub const G_KEYS: u16 = 0x8010;
    pub const M_KEYS: u16 = 0x8020;
    pub const BRIGHTNESS: u16 = 0x8040;
    pub const RATE: u16 = 0x8060;
    pub const RATE_EXTENDED: u16 = 0x8061;
    pub const LIGHTS: u16 = 0x8070;
    pub const LIGHTS_NEW: u16 = 0x8071;
    pub const KEY_LIGHTS: u16 = 0x8080;
    pub const KEY_LIGHTS_NEW: u16 = 0x8081;
    pub const ONBOARD: u16 = 0x8100;
    pub const MOUSE_SPY: u16 = 0x8110;
    pub const FORCE: u16 = 0x8123;
    pub const ROTATION: u16 = 0x8138;
    pub const SIDETONE: u16 = 0x8300;
    pub const EQUALIZER: u16 = 0x8310;
    /// Funkcje wewnętrzne i ukryte. Tych nie używamy.
    pub const PRIVATE: u8 = 0x60;
}

/// Miejsce i wersja funkcji w tym urządzeniu.
#[derive(Clone, Copy, Debug)]
struct Feature {
    index: u8,
    version: u8,
}

/// Strefa świateł: numery efektów w kolejności, w jakiej zna je strefa.
struct Zone {
    number: u8,
    effects: Vec<u16>,
}

/// Skąd dowiadujemy się o przyciskach.
enum Buttons {
    /// Klawisze G, przejmowane wszystkie naraz.
    Keys(Feature),
    /// Mysz do gier i przyciski, które jej miejsca wysyłają zwykle.
    Spy(Feature, [u8; 16]),
    /// Mysz, której przyciski mają stałe numery.
    Controls(Feature, Vec<(u8, u16)>),
}

/// Światła osobnych klawiszy.
struct Lamps {
    feature: Feature,
    /// Nowsza funkcja ma własne numery stref, a starsza numery z HID.
    is_new: bool,
    list: Vec<Lamp>,
}

struct Lamp {
    /// Rodzaj lampy, tylko w starszej funkcji.
    kind: u16,
    number: u8,
    /// Klawisz, z którego lampa bierze kolor.
    source: u8,
}

/// Światła, które teraz pokazujemy.
#[derive(Clone, PartialEq)]
enum Shown {
    /// Efekt, który urządzenie liczy samo.
    Effect(Light),
    /// Klatka z programu: kolor każdej lampy albo strefy po kolei.
    Frame(Vec<Rgb>),
}

/// Wynik pokazania klatki. Tylko Sent oznacza rzeczywisty zapis kolorów.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum FrameStatus {
    NotShown,
    Unchanged,
    Sent,
}

pub struct Session<T> {
    talk: T,
    pub gadget: Gadget,
    lights: Option<(Feature, bool)>,
    zones: Vec<Zone>,
    lamps: Option<Lamps>,
    buttons: Option<Buttons>,
    banks: Option<Feature>,
    onboard: Option<Feature>,
    /// Układ profili, gdy go znamy.
    shape: Option<Shape>,
    /// Co ustawiliśmy i co trzeba oddać na koniec.
    host: bool,
    claimed: bool,
    shown: Option<Shown>,
    /// Efekt producenta, który wraca, gdy program nie wysyła klatek.
    base: Option<Light>,
    /// Kolejne nieudane klatki i czy czekamy z następną.
    refusals: u8,
    paused: bool,
    /// Przyciski, które trafiają do nas, bit na przycisk.
    taken: u32,
    /// Czułość z ustawień, którą już wysłaliśmy. Przyciski DPI mogły ją potem
    /// zmienić.
    dpi: Option<u16>,
    /// Zapalony klawisz M.
    bank: Option<u8>,
}

const ONBOARD_MODE: u8 = 1;
const HOST_MODE: u8 = 2;

/// Miejsce zapisu efektu. Obie funkcje mają je w dwunastym bajcie, ale te
/// same liczby znaczą w nich co innego.
mod persistence {
    pub const LIGHTS_RAM: u8 = 0;
    pub const LIGHTS_RAM_AND_EEPROM: u8 = 1;
    pub const LIGHTS_NEW_RAM: u8 = 1;
    pub const LIGHTS_NEW_RAM_AND_EEPROM: u8 = 3;
}
/// Po tylu odmowach z rzędu przestajemy wysyłać klatki do zmiany ustawień.
const MOST_REFUSALS: u8 = 3;
/// Więcej stref ani efektów żadne znane urządzenie nie ma.
const MOST: u8 = 16;

fn ping(talk: &impl Talk) -> Result<()> {
    let [major, _, echo, ..] = talk.call(0, 1, &[0, 0, 0x5a])?;
    ensure!(
        major >= 2 && echo == 0x5a,
        ngine_core::t!("life.error.bad_hidpp")
    );
    Ok(())
}

impl<T: Talk> Session<T> {
    fn identify_only(talk: T, product: u16) -> Result<Self> {
        ping(&talk).context(NoReply)?;
        let mut session = Self {
            talk,
            gadget: Gadget::default(),
            lights: None,
            zones: Vec::new(),
            lamps: None,
            buttons: None,
            banks: None,
            onboard: None,
            shape: None,
            host: false,
            claimed: false,
            shown: None,
            base: None,
            refusals: 0,
            paused: false,
            taken: 0,
            dpi: None,
            bank: None,
        };
        session.identify(product)?;
        Ok(session)
    }

    fn rgb_device(&self) -> bool {
        matches!(
            self.gadget.kind,
            Kind::Mouse | Kind::Keyboard | Kind::Headset | Kind::Speaker
        )
    }

    /// Odczytuje wyłącznie identyfikację, strefy i światła klawiszy.
    /// Nie pyta o przyciski, tryb profili, pamięć, osie ani sprzężenie zwrotne.
    pub fn open_lights(talk: T, product: u16) -> Result<Self> {
        let mut session = Self::identify_only(talk, product)?;
        if session.rgb_device() {
            session.attempt("lights", Self::read_lights);
            session.attempt("key lights", |s| s.read_lamps(product));
        }
        Ok(session)
    }

    /// Pełna sesja jest potrzebna dopiero do obsługi panelu i profili gier.
    pub fn open(talk: T, product: u16) -> Result<Self> {
        let mut session = Self::identify_only(talk, product)?;
        session.onboard = session.find(feature::ONBOARD)?;
        session.attempt("buttons", Self::read_buttons);
        session.attempt("M keys", Self::read_banks);
        session.attempt("lights", Self::read_lights);
        session.attempt("stored light", Self::read_light_storage);
        session.attempt("key lights", |s| s.read_lamps(product));
        session.attempt("onboard memory", Self::read_onboard);
        session.refresh();
        Ok(session)
    }

    /// Jedna funkcja z błędem nie może zabrać pozostałych. W oknie jej po prostu
    /// nie ma, więc powód zostaje w dzienniku.
    fn attempt<V: Default>(&mut self, what: &str, read: impl FnOnce(&mut Self) -> Result<V>) -> V {
        read(self).unwrap_or_else(|error| {
            self.complain(what, &error);
            V::default()
        })
    }

    /// Identyfikator zawiera numer egzemplarza, dlatego podajemy samą nazwę.
    pub fn complain(&self, what: &str, error: &anyhow::Error) {
        let name = &self.gadget.name;
        trace::error("logingine", format_args!("{name}: {what}: {error:#}"));
    }

    pub fn note(&self, text: impl std::fmt::Display) {
        trace::note("logingine", format_args!("{}: {text}", self.gadget.name));
    }

    fn call(&self, feature: Feature, function: u8, parameters: &[u8]) -> Result<[u8; 16]> {
        self.talk.call(feature.index, function, parameters)
    }

    fn find(&self, id: u16) -> Result<Option<Feature>> {
        let [index, flags, version, ..] = self.talk.call(0, 0, &id.to_be_bytes())?;
        let usable = index != 0 && flags & feature::PRIVATE == 0;
        Ok(usable.then_some(Feature { index, version }))
    }

    fn identify(&mut self, product: u16) -> Result<()> {
        let mut id = format!("{product:04X}");
        if let Some(firmware) = self.find(feature::FIRMWARE)? {
            let about = self.call(firmware, 0, &[])?;
            let unit = u32::from_be_bytes([about[1], about[2], about[3], about[4]]);
            id = format!("{product:04X}-{unit:08X}");
            // Starsza wersja funkcji zostawia tu same zera.
            let model = &about[7..13];
            if model.iter().any(|byte| *byte != 0) {
                self.gadget.model = model.iter().map(|byte| format!("{byte:02X}")).collect();
            }
            for part in 0..about[0].min(8) {
                let data = self.call(firmware, 1, &[part])?;
                // Zero to główny program, reszta to moduły startowe.
                if data[0] & 0x0f == 0 {
                    let letters = String::from_utf8_lossy(&data[1..4]).trim().to_string();
                    let text = format!("{letters} {:02x}.{:02x}", data[4], data[5]);
                    self.gadget.firmware = text.trim().into();
                }
            }
        }
        self.gadget.id = id;
        if let Some(name) = self.find(feature::NAME)? {
            let length = usize::from(self.call(name, 0, &[])?[0].min(64));
            let mut text = Vec::new();
            while text.len() < length {
                text.extend(self.call(name, 1, &[text.len() as u8])?);
            }
            text.truncate(length);
            let text = String::from_utf8_lossy(&text);
            self.gadget.name = text.trim_matches(['\0', ' ']).into();
            self.gadget.kind = Kind::of(self.call(name, 2, &[])?[0]);
        }
        // Ta sama nazwa co na liście huba, zanim silnik zdąży odpowiedzieć.
        // Numer odbiornika nie jest w katalogu, bo nie mówi, co za nim stoi.
        if let Some(known) = Product::find(product) {
            self.gadget.name = known.name.into();
            self.gadget.kind = known.kind;
        } else if self.gadget.kind == Kind::Keyboard
            && let Some(name) = lifengine_core::catalog::paired_keyboard(&self.gadget.model)
        {
            self.gadget.name = name.into();
        } else if self.gadget.name.is_empty() {
            self.gadget.name = format!("Logitech {product:04X}");
        }
        Ok(())
    }

    /// Bieżące wartości. Działa też jako sprawdzenie, czy urządzenie odpowiada.
    pub fn refresh(&mut self) {
        if self.gadget.kind == Kind::Keyboard {
            self.gadget.media_first = self.attempt("Fn", |s| Ok(s.fn_mode()?.map(|(_, _, on)| on)));
            self.gadget.game_mode = self.attempt("game mode", |s| {
                let (Some(disable), Some(controls)) = (s.find(0x4523)?, s.find(0x1b10)?) else {
                    return Ok(None);
                };
                if s.call(controls, 0, &[])?[0] != 128 {
                    return Ok(None);
                }
                Ok(Some(s.call(disable, 1, &[])?[0] & 1 != 0))
            });
        }
        self.gadget.battery = self.attempt("battery", |s| s.battery());
        self.gadget.dpi = self.attempt("DPI", |s| s.read_dpi());
        self.gadget.rate = self.attempt("rate", |s| s.read_rate());
        self.gadget.brightness = self.attempt("brightness", |s| s.read_brightness());
        self.gadget.rotation = self.attempt("rotation", |s| s.read_rotation());
        self.gadget.sidetone = self.attempt("sidetone", |s| s.read_sidetone());
        self.gadget.sleep = self.attempt("sleep", |s| s.read_sleep());
        self.gadget.equalizer = self.attempt("equalizer", |s| s.read_equalizer());
    }

    /// Profile i zapisany efekt. Mógł je zmienić przycisk albo inny program.
    pub fn refresh_memory(&mut self) -> Result<()> {
        if let Err(error) = self.read_onboard() {
            // Stary spis nie jest podstawą do planowania kolejnego zapisu.
            self.gadget.onboard = None;
            self.shape = None;
            self.complain("onboard memory", &error);
            return Err(error);
        }
        self.gadget.stored_light = self.read_stored_light()?;
        Ok(())
    }

    pub fn alive(&self) -> bool {
        if ping(&self.talk).is_err() {
            return false;
        }
        // Pod tym samym numerem w odbiorniku mogło obudzić się inne
        // urządzenie. Sam poprawny ping nie potwierdza jego tożsamości.
        let old = self.gadget.id.split('~').next().unwrap_or_default();
        if self.talk.wireless() && old.contains('-') {
            let Ok(Some(firmware)) = self.find(feature::FIRMWARE) else {
                return false;
            };
            let Ok(data) = self.call(firmware, 0, &[]) else {
                return false;
            };
            let unit = u32::from_be_bytes([data[1], data[2], data[3], data[4]]);
            let model = &data[7..13];
            let fresh = if model.iter().any(|byte| *byte != 0) {
                model
                    .iter()
                    .map(|byte| format!("{byte:02X}"))
                    .collect::<String>()
            } else {
                String::new()
            };
            return old.ends_with(&format!("-{unit:08X}")) && self.gadget.model == fresh;
        }
        true
    }

    pub fn battery(&self) -> Result<Option<Battery>> {
        if let Some(unified) = self.find(feature::BATTERY_UNIFIED)? {
            let knows_percent = self.call(unified, 0, &[])?[1] & 2 != 0;
            let [percent, level, status, ..] = self.call(unified, 1, &[])?;
            let level = match level {
                _ if knows_percent => None,
                _ if level & 8 != 0 => Some(BatteryLevel::Full),
                _ if level & 4 != 0 => Some(BatteryLevel::Good),
                _ if level & 2 != 0 => Some(BatteryLevel::Low),
                _ if level & 1 != 0 => Some(BatteryLevel::Critical),
                _ => None,
            };
            return Ok(Some(Battery {
                percent: (knows_percent && percent <= 100).then_some(percent),
                level,
                millivolts: None,
                // W 1004 stan 3 oznacza koniec ładowania, 4 błąd.
                charging: matches!(status, 1 | 2),
            }));
        }
        if let Some(simple) = self.find(feature::BATTERY)? {
            let [percent, _, status, ..] = self.call(simple, 0, &[])?;
            return Ok(Some(Battery {
                percent: match status {
                    0 if percent <= 100 => Some(percent),
                    3 => Some(100),
                    _ => None,
                },
                // W starszej 1000 stan 4 oznacza wolne ładowanie.
                charging: matches!(status, 1 | 2 | 4),
                ..Battery::default()
            }));
        }
        if let Some(voltage) = self.find(feature::BATTERY_VOLTAGE)? {
            let [high, low, flags, ..] = self.call(voltage, 0, &[])?;
            return Ok(Some(Battery {
                millivolts: Some(u16::from_be_bytes([high, low])),
                charging: flags & 0x87 == 0x80,
                ..Battery::default()
            }));
        }
        if let Some(headset) = self.find(feature::BATTERY_HEADSET)? {
            let [high, low, flags, ..] = self.call(headset, 0, &[])?;
            // Bez pierwszego bitu słuchawki są wyłączone.
            return Ok((flags & 1 != 0).then(|| Battery {
                millivolts: Some(u16::from_be_bytes([high, low])),
                charging: flags & 7 == 3,
                ..Battery::default()
            }));
        }
        Ok(None)
    }

    /// G602 liczy czujniki od jedynki, a na liście czułości podaje najpierw
    /// zakres, bez zwykłego znacznika kroku. Jej światła też są nietypowe.
    fn is_g602(&self) -> bool {
        self.gadget.name.contains("G602")
    }

    fn sensor(&self) -> u8 {
        self.is_g602().into()
    }

    fn read_dpi(&self) -> Result<Option<Dial>> {
        if let Some(new) = self.find(feature::DPI_EXTENDED)? {
            let mut list = Vec::new();
            for page in 0..12 {
                list.extend(&self.call(new, 2, &[0, 0, page])?[3..]);
                if is_complete(&list) {
                    break;
                }
            }
            let now = self.call(new, 5, &[0])?;
            return Ok(dial(values(&list), u16::from_be_bytes([now[1], now[2]])));
        }
        let Some(old) = self.find(feature::DPI)? else {
            return Ok(None);
        };
        let mut list = self.call(old, 1, &[self.sensor()])?;
        let list = if self.is_g602() {
            list[2] |= 0xe0;
            values(&list)
        } else {
            values(&list[1..])
        };
        let now = self.call(old, 2, &[self.sensor()])?;
        Ok(dial(list, u16::from_be_bytes([now[1], now[2]])))
    }

    fn write_dpi(&self, dpi: u16) -> Result<()> {
        let [high, low] = dpi.to_be_bytes();
        if let Some(new) = self.find(feature::DPI_EXTENDED)? {
            let abilities = self.call(new, 1, &[0])?[2];
            let now = self.call(new, 5, &[0])?;
            // Pola, których urządzenie nie zna, muszą być zerowe.
            let y = if abilities & 1 != 0 {
                [high, low]
            } else {
                [0, 0]
            };
            let lift = if abilities & 2 != 0 { now[9] } else { 0 };
            self.call(new, 6, &[0, high, low, y[0], y[1], lift])?;
        } else if let Some(old) = self.find(feature::DPI)? {
            self.call(old, 3, &[self.sensor(), high, low])?;
        }
        Ok(())
    }

    /// Częstotliwości, które mysz zapowiada dla odbiornika albo kabla.
    fn link_rates(&self, cable: bool) -> Result<Vec<u16>> {
        let known = |hz: &u16| RATES.contains(hz);
        let Some(feature) = self.find(feature::RATE_EXTENDED)? else {
            let options = self.read_rate()?.map(|dial| dial.options);
            return Ok(options
                .unwrap_or_default()
                .into_iter()
                .filter(known)
                .collect());
        };
        let [high, low, ..] = self.call(feature, 0, &[(!cable).into()])?;
        let mask = u16::from_be_bytes([high, low]);
        let rates = (0..).zip(RATES).filter(|(n, _)| mask >> n & 1 == 1);
        Ok(rates.map(|(_, hz)| hz).collect())
    }

    fn read_rate(&self) -> Result<Option<Dial>> {
        if let Some(new) = self.find(feature::RATE_EXTENDED)? {
            let mask = self.call(new, 1, &[])?[1];
            let options = (0..7)
                .filter(|n| mask >> n & 1 == 1)
                .map(|n| 125 << n)
                .collect();
            let now = self.call(new, 2, &[self.talk.wireless().into()])?[0];
            return Ok(dial(options, 125 << now.min(6)));
        }
        let Some(old) = self.find(feature::RATE)? else {
            return Ok(None);
        };
        let mask = self.call(old, 0, &[])?[0];
        let options = (0..8)
            .rev()
            .filter(|n| mask >> n & 1 == 1)
            .map(|n| 1000 / (n + 1));
        let now = u16::from(self.call(old, 1, &[])?[0].max(1));
        Ok(dial(options.collect(), 1000 / now))
    }

    fn write_rate(&self, rate: u16) -> Result<()> {
        if let Some(new) = self.find(feature::RATE_EXTENDED)? {
            let number = (rate / 125).max(1).ilog2() as u8;
            self.call(new, 3, &[number])?;
        } else if let Some(old) = self.find(feature::RATE)? {
            self.call(old, 2, &[(1000 / rate.max(1)) as u8])?;
        }
        Ok(())
    }

    fn read_brightness(&mut self) -> Result<Option<Span>> {
        let Some(feature) = self.find(feature::BRIGHTNESS)? else {
            return Ok(None);
        };
        let about = self.call(feature, 0, &[])?;
        let now = self.call(feature, 1, &[])?;
        let word = |a, b| u16::from_be_bytes([a, b]);
        let (high, low) = (word(about[0], about[1]), word(about[4], about[5]));
        const FORGOTTEN: u8 = 0x10;
        self.gadget.keeps_brightness = about[3] & FORGOTTEN == 0;
        Ok((high > low).then_some(Span {
            low,
            high,
            value: word(now[0], now[1]),
        }))
    }

    /// Kierownice z siłą przez HID++. Ich zakres ma jedną z dwóch funkcji.
    fn rotation(&self) -> Result<Option<(Feature, [u8; 2], Span)>> {
        if let Some(new) = self.find(feature::ROTATION)? {
            return Ok(Some((
                new,
                [1, 2],
                Span {
                    low: 90,
                    high: 2700,
                    value: 0,
                },
            )));
        }
        let old = self.find(feature::FORCE)?;
        Ok(old.map(|old| {
            (
                old,
                [5, 6],
                Span {
                    low: 180,
                    high: 900,
                    value: 0,
                },
            )
        }))
    }

    fn read_rotation(&self) -> Result<Option<Span>> {
        let Some((feature, [get, _], span)) = self.rotation()? else {
            return Ok(None);
        };
        let now = self.call(feature, get, &[])?;
        Ok(Some(Span {
            value: u16::from_be_bytes([now[0], now[1]]),
            ..span
        }))
    }

    fn read_sidetone(&self) -> Result<Option<u8>> {
        let Some(feature) = self.find(feature::SIDETONE)? else {
            return Ok(None);
        };
        Ok(Some(self.call(feature, 0, &[])?[0].min(100)))
    }

    /// Od drugiej wersji funkcja baterii słuchawek ma też czas do wyłączenia.
    fn sleep(&self) -> Result<Option<Feature>> {
        Ok(self
            .find(feature::BATTERY_HEADSET)?
            .filter(|feature| feature.version >= 2))
    }

    fn read_sleep(&self) -> Result<Option<u8>> {
        let Some(feature) = self.sleep()? else {
            return Ok(None);
        };
        Ok(Some(self.call(feature, 1, &[])?[0]))
    }

    /// Tylko wersja, która umie zmieniać korektor bez zapisu w pamięci stałej.
    fn equalizer(&self) -> Result<Option<Feature>> {
        Ok(self
            .find(feature::EQUALIZER)?
            .filter(|feature| feature.version >= 2))
    }

    fn read_equalizer(&self) -> Result<Option<Equalizer>> {
        let Some(feature) = self.equalizer()? else {
            return Ok(None);
        };
        let [count, limit, _, low, high, ..] = self.call(feature, 0, &[])?;
        // Pakiet zmiany ma miejsce na 15 pasm.
        let count = usize::from(count.min(15));
        let (low, high) = match (low as i8, high as i8) {
            (0, 0) if limit <= i8::MAX as u8 => (-(limit as i8), limit as i8),
            known => known,
        };
        let mut bands = Vec::new();
        while bands.len() < count {
            let data = self.call(feature, 1, &[bands.len() as u8])?;
            bands.extend(
                data[1..15]
                    .chunks(2)
                    .map(|b| u16::from_be_bytes([b[0], b[1]])),
            );
        }
        bands.truncate(count);
        let gains = self.call(feature, 2, &[1])?[..count]
            .iter()
            .map(|g| *g as i8)
            .collect();
        Ok((count > 0 && low < high).then_some(Equalizer {
            bands,
            low,
            high,
            gains,
        }))
    }

    fn read_lights(&mut self) -> Result<()> {
        let new = self.find(feature::LIGHTS_NEW)?;
        let old = self.find(feature::LIGHTS)?.filter(|_| !self.is_g602());
        let Some((feature, is_new)) = new.map(|f| (f, true)).or(old.map(|f| (f, false))) else {
            return Ok(());
        };
        let about = |zone: u8, effect: u8| -> Result<[u8; 16]> {
            match (is_new, effect) {
                (true, _) => self.call(feature, 0, &[zone, effect, 0]),
                (false, 0xff) => self.call(feature, 1, &[zone]),
                (false, _) => self.call(feature, 2, &[zone, effect]),
            }
        };
        let zones = if is_new {
            about(0xff, 0xff)?[2]
        } else {
            self.call(feature, 0, &[])?[0]
        };
        let mut found = Vec::new();
        let mut places = Vec::new();
        for number in 0..zones.min(MOST) {
            let zone = about(number, 0xff)?;
            let at = if is_new { 2 } else { 1 };
            places.push(u16::from_be_bytes([zone[at], zone[at + 1]]));
            let count = zone[at + 2].min(MOST);
            let mut effects = Vec::new();
            for effect in 0..count {
                let data = about(number, effect)?;
                effects.push(u16::from_be_bytes([data[2], data[3]]));
            }
            found.push(Zone { number, effects });
        }
        let known = |effect: &Effect| {
            !found.is_empty()
                && found
                    .iter()
                    .all(|zone| zone.effects.contains(&effect.code()))
        };
        self.gadget.effects = Effect::ALL.into_iter().filter(known).collect();
        self.gadget.zones = places;
        let supported = if is_new { 1..=4 } else { 1..=5 };
        self.gadget.volatile_rgb = self.rgb_device() && supported.contains(&feature.version);
        self.lights = Some((feature, is_new));
        self.zones = found;
        Ok(())
    }

    /// Profil myszy przy każdym wczytaniu ustawia własne światła, więc efekt
    /// strefy zapisujemy tylko w urządzeniach, które profili nie mają.
    fn read_light_storage(&mut self) -> Result<()> {
        let Some((feature, is_new)) = self.lights.filter(|_| self.onboard.is_none()) else {
            return Ok(());
        };
        let mut stores = !self.gadget.effects.is_empty();
        if is_new {
            for zone in &self.zones {
                stores &= self.call(feature, 0, &[zone.number, 0xff, 0])?[6] == 1;
            }
        } else {
            stores &= feature.version >= 2;
        }
        self.gadget.stores_light = stores;
        self.gadget.stored_light = self.read_stored_light()?;
        Ok(())
    }

    /// Zapisany efekt, o ile urządzenie umie go oddać i jest taki sam wszędzie.
    fn read_stored_light(&self) -> Result<Option<Light>> {
        const EEPROM: u8 = 1;
        let Some((feature, false)) = self.lights.filter(|_| self.gadget.stores_light) else {
            return Ok(None);
        };
        let readable = self.call(feature, 0, &[])?[4] & 1 != 0;
        if feature.version < 3 || !readable {
            return Ok(None);
        }
        let mut stored = None;
        for zone in &self.zones {
            let mut data = self.call(feature, 14, &[zone.number, EEPROM])?;
            let Some(effect) = zone.effects.get(usize::from(data[1])) else {
                return Ok(None);
            };
            data[1] = (*effect).try_into().unwrap_or(u8::MAX);
            let light = read_light(&data[1..12]);
            if light.is_none() || stored.is_some_and(|other| light != Some(other)) {
                return Ok(None);
            }
            stored = light;
        }
        Ok(stored)
    }

    /// Zapisuje efekt na stałe. Urządzenie pokazuje go potem samo, więc
    /// oddajemy mu światła, jeśli wcześniej je przejęliśmy.
    pub fn store_light(&mut self, light: Light) -> Result<()> {
        ensure!(
            !self.talk().lighting_paused(),
            ngine_core::t!("hub.rgb.paused")
        );
        ensure!(
            self.gadget.stores_light,
            ngine_core::t!("life.error.lights")
        );
        let Some((_, is_new)) = self.lights else {
            return Ok(());
        };
        self.shown = None;
        // Starsza funkcja nie zapisuje nic, dopóki światłami steruje program,
        // a nowsza przyjmuje efekt tylko wtedy.
        self.claim_lights(is_new)?;
        let place = if is_new {
            persistence::LIGHTS_NEW_RAM_AND_EEPROM
        } else {
            persistence::LIGHTS_RAM_AND_EEPROM
        };
        let written = self.send_light(light, place);
        self.claim_lights(false)?;
        written?;
        self.gadget.stored_light = self.read_stored_light()?;
        ensure!(
            self.gadget
                .stored_light
                .is_none_or(|stored| stored == as_stored(light)),
            ngine_core::t!("life.error.verify")
        );
        Ok(())
    }

    /// Przejmuje światła od urządzenia albo mu je oddaje.
    fn claim_lights(&mut self, on: bool) -> Result<()> {
        match self.lights {
            Some((feature, true)) => {
                self.call(feature, 5, &[1, on.into(), 0])?;
            }
            Some((feature, false)) if feature.version >= 1 => {
                self.call(feature, 8, &[on.into(), on.into()])?;
            }
            _ => {}
        }
        self.claimed = on;
        Ok(())
    }

    /// Miejsce zapisu, które znika po odłączeniu.
    fn volatile(is_new: bool) -> u8 {
        if is_new {
            persistence::LIGHTS_NEW_RAM
        } else {
            persistence::LIGHTS_RAM
        }
    }

    /// Ten sam efekt dla każdej strefy, w miejscu z `persistence`.
    fn send_light(&self, light: Light, place: u8) -> Result<()> {
        for zone in &self.zones {
            self.send_zone(zone, light, place)?;
        }
        Ok(())
    }

    fn send_zone(&self, zone: &Zone, light: Light, place: u8) -> Result<()> {
        let Some((feature, is_new)) = self.lights else {
            return Ok(());
        };
        let code = light.effect.code();
        let Some(effect) = zone.effects.iter().position(|e| *e == code) else {
            bail!("{}", ngine_core::t!("life.error.zone", zone.number));
        };
        let mut packet = [0; 13];
        packet[..2].copy_from_slice(&[zone.number, effect as u8]);
        packet[2..12].copy_from_slice(&light.parameters());
        packet[12] = place;
        self.call(feature, if is_new { 1 } else { 3 }, &packet)?;
        Ok(())
    }

    /// Potrzebne są kolory stref albo klawiszy i funkcja pozwalająca oddać
    /// wyłącznie światła, bez zmiany profilu urządzenia.
    pub fn can_sync(&self) -> bool {
        !self.paused && self.gadget.software_rgb()
    }

    /// Po odmowie daje światłom kolejną szansę, ale nie bez końca.
    pub fn retry_lights(&mut self) {
        self.paused &= self.refusals >= MOST_REFUSALS;
    }

    /// Pokazuje klatkę, a `None` oddaje światła urządzeniu. Zwraca, czy
    /// urządzenie świeci teraz klatką.
    pub fn show_frame(&mut self, frame: Option<&Frame>) -> bool {
        self.show_frame_status(frame) != FrameStatus::NotShown
    }

    /// Po wznowieniu urządzenie mogło utracić wyłącznie stan ulotny.
    pub fn resume_lights(&mut self) {
        if self.shown.take().is_some() {
            self.claimed = false;
        }
    }

    pub fn show_frame_status(&mut self, frame: Option<&Frame>) -> FrameStatus {
        if self.talk().lighting_paused() {
            self.shown = None;
            self.claimed = false;
            return FrameStatus::NotShown;
        }
        if self.paused {
            return FrameStatus::NotShown;
        }
        let frame = frame.filter(|_| self.can_sync());
        let result = match frame {
            Some(frame) => self.send_frame(frame),
            None => self.show_base().map(|()| FrameStatus::NotShown),
        };
        self.gadget.refuses_colors = result.is_err();
        match result {
            Ok(status) => {
                self.refusals = 0;
                status
            }
            Err(error) => {
                self.complain("light frame", &error);
                // Część raportów mogła już dotrzeć, więc oddajemy wszystkie strefy.
                self.shown = None;
                let _ = self.show_base();
                self.refusals += 1;
                self.paused = true;
                FrameStatus::NotShown
            }
        }
    }

    fn shows_frame(&self) -> bool {
        matches!(self.shown, Some(Shown::Frame(_)))
    }

    /// Efekt producenta, a bez niego światła wracają do urządzenia.
    fn show_base(&mut self) -> Result<()> {
        if self.lights.is_some() && self.talk().lighting_paused() {
            self.shown = None;
            self.claimed = false;
            return Ok(());
        }
        let Some(light) = self.base else {
            if self.claimed {
                self.claim_lights(false)?;
            }
            self.shown = None;
            return Ok(());
        };
        let wanted = Some(Shown::Effect(light));
        if let Some((_, is_new)) = self.lights.filter(|_| self.shown != wanted) {
            self.hold_lights()?;
            self.send_light(light, Self::volatile(is_new))?;
            self.shown = wanted;
        }
        Ok(())
    }

    /// Przejmuje światła, jeśli jeszcze należą do urządzenia.
    fn hold_lights(&mut self) -> Result<()> {
        if self.claimed {
            Ok(())
        } else {
            self.claim_lights(true)
        }
    }

    /// Wysyła tylko to, co zmieniło się od poprzedniej klatki.
    fn send_frame(&mut self, frame: &Frame) -> Result<FrameStatus> {
        let lamps = self.lamps.as_ref().filter(|_| self.gadget.has_key_lights());
        let colors: Vec<Rgb> = match lamps {
            Some(lamps) => {
                let color = |lamp: &Lamp| frame.key(lamp.source).unwrap_or_default();
                lamps.list.iter().map(color).collect()
            }
            None => frame.zones.iter().copied().take(self.zones.len()).collect(),
        };
        let before = match &self.shown {
            Some(Shown::Frame(before)) => &before[..],
            _ => &[],
        };
        let changed: Vec<(usize, Rgb)> = colors
            .iter()
            .copied()
            .enumerate()
            .filter(|(place, color)| before.get(*place) != Some(color))
            .collect();
        if changed.is_empty() {
            return Ok(if self.shows_frame() {
                FrameStatus::Unchanged
            } else {
                FrameStatus::NotShown
            });
        }
        self.hold_lights()?;
        if self.gadget.has_key_lights() {
            self.send_lamps(&changed)?;
        } else if let Some((_, is_new)) = self.lights {
            for (place, color) in changed {
                let light = Light {
                    color,
                    ..Light::default()
                };
                self.send_zone(&self.zones[place], light, Self::volatile(is_new))?;
            }
        } else {
            return Ok(FrameStatus::NotShown);
        }
        self.shown = Some(Shown::Frame(colors));
        Ok(FrameStatus::Sent)
    }

    /// Kolory lamp o podanych miejscach na liście, na koniec pokazane naraz.
    fn send_lamps(&self, changed: &[(usize, Rgb)]) -> Result<()> {
        let Some(lamps) = &self.lamps else {
            return Ok(());
        };
        let feature = lamps.feature;
        if lamps.is_new {
            let mut same: BTreeMap<Rgb, Vec<u8>> = BTreeMap::new();
            for (place, color) in changed {
                let zones = same.entry(*color).or_default();
                zones.push(lamps.list[*place].number);
            }
            // Pakiet mieści 13 stref w jednym kolorze albo 4 w różnych.
            let mut single = Vec::new();
            for (Rgb(r, g, b), zones) in same {
                if zones.len() <= 4 {
                    single.extend(zones.into_iter().map(|zone| [zone, r, g, b]));
                    continue;
                }
                for part in zones.chunks(13) {
                    // Wolne miejsca zajmuje powtórzona strefa, bo pusty
                    // numer mógłby znaczyć wszystkie naraz.
                    let mut packet = [part[0]; 16];
                    packet[..3].copy_from_slice(&[r, g, b]);
                    packet[3..3 + part.len()].copy_from_slice(part);
                    self.call(feature, 6, &packet)?;
                }
            }
            for part in single.chunks(4) {
                let mut packet = [part[0]; 4];
                packet[..part.len()].copy_from_slice(part);
                self.call(feature, 1, packet.as_flattened())?;
            }
            // Same zera to pokazanie bez zapisu w pamięci.
            self.call(feature, 7, &[0; 5])?;
            return Ok(());
        }
        for kind in lamps::GROUPS {
            let ours: Vec<_> = changed
                .iter()
                .map(|(place, color)| (&lamps.list[*place], *color))
                .filter(|(lamp, _)| lamp.kind == kind)
                .collect();
            for part in ours.chunks(14) {
                let mut packet = vec![0; 60];
                packet[..2].copy_from_slice(&kind.to_be_bytes());
                packet[3] = part.len() as u8;
                for (place, (lamp, Rgb(r, g, b))) in packet[4..].chunks_mut(4).zip(part) {
                    place.copy_from_slice(&[lamp.number, *r, *g, *b]);
                }
                self.call(feature, 3, &packet)?;
            }
        }
        self.call(feature, 5, &[])?;
        Ok(())
    }

    fn read_lamps(&mut self, product: u16) -> Result<()> {
        // Mysz numeruje tą funkcją swoje diody, a nie klawisze.
        if self.gadget.kind != Kind::Keyboard {
            return Ok(());
        }
        if let Some(new) = self.find(feature::KEY_LIGHTS_NEW)? {
            let mut zones = Vec::new();
            for page in 0..3u8 {
                let map = &self.call(new, 0, &[0, page, 0])?[2..];
                let on = (0..112u16).filter(|n| map[usize::from(n / 8)] >> (n % 8) & 1 == 1);
                // Zero i 255 to nie są strefy.
                zones.extend(
                    on.map(|n| u16::from(page) * 112 + n)
                        .filter(|z| (1..255).contains(z)),
                );
            }
            let name = |zone: u8| lamps::all().find(|lamp| lamps::zone(*lamp) == Some(zone));
            let list = zones.into_iter().map(|zone| {
                let zone = zone as u8;
                Lamp {
                    kind: 0,
                    number: zone,
                    source: lamps::source(name(zone).unwrap_or(lamps::UNKNOWN)),
                }
            });
            let list: Vec<Lamp> = list.collect();
            let has = |lamp: &lamps::Lamp| {
                lamps::zone(*lamp).is_some_and(|zone| list.iter().any(|l| l.number == zone))
            };
            self.gadget.lamps = lamps::all().filter(has).collect();
            self.lamps = Some(Lamps {
                feature: new,
                is_new: true,
                list,
            });
        } else if let Some(old) = self.find(feature::KEY_LIGHTS)? {
            let word = |data: [u8; 16]| u16::from_be_bytes([data[0], data[1]]);
            let kinds = word(self.call(old, 0, &[])?);
            for kind in lamps::GROUPS.into_iter().filter(|kind| kinds & kind != 0) {
                let count = usize::from(word(self.call(old, 1, &kind.to_be_bytes())?));
                let mut list: Vec<_> = lamps::all()
                    .filter(|l| lamps::group(*l).0 == kind)
                    .collect();
                match kind {
                    // G PRO (C339) podaje 105 miejsc, choć lista HID z 8080
                    // przeskakuje z 52 na 64 (hex), omijając blok numeryczny.
                    1 if count < 95 || product == 0xc339 => {
                        list.retain(|lamp| !lamps::is_keypad(*lamp))
                    }
                    1 => {}
                    4 | 0x10 => list.truncate(count),
                    // Których brakuje, urządzenie nie mówi.
                    _ if count < list.len() => list.clear(),
                    _ => {}
                }
                self.gadget.lamps.extend(list);
            }
            let list = self.gadget.lamps.iter().map(|lamp| {
                let (kind, number) = lamps::group(*lamp);
                Lamp {
                    kind,
                    number,
                    source: lamps::source(*lamp),
                }
            });
            self.lamps = Some(Lamps {
                feature: old,
                is_new: false,
                list: list.collect(),
            });
        }
        Ok(())
    }

    /// Doprowadza urządzenie do ustawień użytkownika. Klatki z programu nie
    /// należą do tych ustawień, więc trwają bez mignięcia.
    pub fn apply(&mut self, wanted: &GadgetSettings) {
        (self.refusals, self.paused) = (0, false);
        let result = if wanted.managed {
            self.set(wanted)
        } else {
            self.give_back()
        };
        if let Err(error) = &result {
            self.complain("settings", error);
        }
        self.gadget.error = result.err().map(|error| format!("{error:#}"));
    }

    fn fn_mode(&self) -> Result<Option<(Feature, bool, bool)>> {
        for id in [0x40a0, 0x40a2, 0x40a3] {
            if let Some(feature) = self.find(id)? {
                let host = id == 0x40a3;
                let data = self.call(feature, 0, if host { &[0xff, 0, 0] } else { &[] })?;
                let state = data[usize::from(host)];
                anyhow::ensure!(!host || state <= 1, "invalid host Fn state");
                return Ok(Some((feature, host, state & 1 != 0)));
            }
        }
        Ok(None)
    }

    fn set(&mut self, wanted: &GadgetSettings) -> Result<()> {
        if self.gadget.kind == Kind::Keyboard
            && let (Some(state), Some(current)) = (wanted.media_first, self.gadget.media_first)
            && state != current
        {
            let (feature, host, active) = self.fn_mode()?.context("Fn unavailable")?;
            if active != state {
                let byte = u8::from(state);
                if host {
                    self.call(feature, 1, &[0xff, byte, 0])?;
                } else {
                    self.call(feature, 1, &[byte])?;
                }
            }
            self.gadget.media_first = self.fn_mode()?.map(|(_, _, actual)| actual);
            anyhow::ensure!(
                self.gadget.media_first == Some(state),
                "Fn change not confirmed"
            );
        }

        let buttons = self.wanted_buttons(wanted);
        let clicks = buttons != 0 && !matches!(self.buttons, Some(Buttons::Keys(_)));
        if clicks || wanted.light.is_some() || wanted.dpi.is_some() || wanted.rate.is_some() {
            self.take_over()?;
        }
        let wanted = &self.with_profile(wanted);
        if let (Some(dpi), Some(dial)) = (wanted.dpi, &self.gadget.dpi)
            && self.dpi != Some(dpi)
            && dial.options.contains(&dpi)
        {
            if dpi != dial.value {
                self.write_dpi(dpi)
                    .context(ngine_core::t!("life.error.dpi"))?;
                self.gadget.dpi = self.read_dpi()?;
            }
            self.dpi = Some(dpi);
        }
        if let (Some(rate), Some(dial)) = (wanted.rate, &self.gadget.rate)
            && rate != dial.value
            && dial.options.contains(&rate)
        {
            self.write_rate(rate)
                .context(ngine_core::t!("life.error.rate"))?;
            self.gadget.rate = self.read_rate()?;
        }
        if let (Some(value), Some(span)) = (wanted.brightness, self.gadget.brightness)
            && value != span.value
            && let Some(feature) = self.find(feature::BRIGHTNESS)?
        {
            let value = value.clamp(span.low, span.high);
            self.call(feature, 2, &value.to_be_bytes())
                .context(ngine_core::t!("life.error.brightness"))?;
            self.gadget.brightness = Some(Span { value, ..span });
        }
        if let (Some(value), Some(span)) = (wanted.rotation, self.gadget.rotation)
            && value != span.value
            && let Some((feature, [_, set], _)) = self.rotation()?
        {
            let value = value.clamp(span.low, span.high);
            let [high, low] = value.to_be_bytes();
            self.call(feature, set, &[high, low, 0])
                .context(ngine_core::t!("life.error.rotation"))?;
            self.gadget.rotation = Some(Span { value, ..span });
        }
        if let (Some(value), Some(now)) = (wanted.sidetone, self.gadget.sidetone)
            && value != now
            && let Some(feature) = self.find(feature::SIDETONE)?
        {
            self.call(feature, 1, &[value.min(100)])
                .context(ngine_core::t!("life.error.sidetone"))?;
            // Niektóre słuchawki jeszcze chwilę podają starą wartość.
            self.gadget.sidetone = Some(value.min(100));
        }
        if let (Some(value), Some(now)) = (wanted.sleep, self.gadget.sleep)
            && value != now
            && let Some(feature) = self.sleep()?
        {
            self.call(feature, 2, &[value])
                .context(ngine_core::t!("life.error.sleep"))?;
            self.gadget.sleep = Some(value);
        }
        self.set_equalizer(wanted)
            .context(ngine_core::t!("life.error.eq"))?;
        self.base = wanted.light;
        if !self.shows_frame() {
            self.show_base()
                .context(ngine_core::t!("life.error.lights"))?;
        }
        self.take_buttons(buttons)
            .context(ngine_core::t!("life.error.take_buttons"))?;
        self.light_bank(self.gadget.bank)
            .context(ngine_core::t!("life.error.bank"))
    }

    /// Pod kontrolą programu mysz nie korzysta ze swojego profilu. Czego
    /// program nie zmienia, to bierzemy z niego sami.
    fn with_profile(&self, wanted: &GadgetSettings) -> GadgetSettings {
        let mut wanted = wanted.clone();
        let onboard = self.gadget.onboard.as_ref().filter(|_| self.host);
        let Some((onboard, profile)) = onboard.and_then(|o| Some((o, o.current()?))) else {
            return wanted;
        };
        let level = profile.dpi.get(usize::from(profile.usual)).copied();
        wanted.dpi = wanted.dpi.or(level.filter(|dpi| *dpi != 0));
        wanted.rate = wanted.rate.or(Some(onboard.rate(profile)));
        let known = |light: &Light| self.gadget.effects.contains(&light.effect);
        wanted.light = wanted.light.or(profile.light.filter(known));
        wanted
    }

    /// Zmiana czułości przyciskiem, do najbliższej wartości, którą mysz zna.
    pub fn change_dpi(&mut self, dpi: u16) -> Result<()> {
        let Some(dial) = &self.gadget.dpi else {
            return Ok(());
        };
        let near = dial
            .options
            .iter()
            .min_by_key(|option| option.abs_diff(dpi));
        let Some(near) = near.copied().filter(|near| *near != dial.value) else {
            return Ok(());
        };
        self.take_over()?;
        self.write_dpi(near)?;
        self.gadget.dpi = self.read_dpi()?;
        Ok(())
    }

    fn set_equalizer(&mut self, wanted: &GadgetSettings) -> Result<()> {
        let (Some(gains), Some(now)) = (&wanted.equalizer, &self.gadget.equalizer) else {
            return Ok(());
        };
        if *gains == now.gains || gains.len() != now.gains.len() {
            return Ok(());
        }
        let gains: Vec<i8> = gains
            .iter()
            .map(|g| (*g).clamp(now.low, now.high))
            .collect();
        // Zero na początku to zmiana bez zapisu w pamięci.
        let packet: Vec<u8> = [0]
            .into_iter()
            .chain(gains.iter().map(|g| *g as u8))
            .collect();
        let feature = self
            .equalizer()?
            .context(ngine_core::t!("life.error.no_eq"))?;
        self.call(feature, 3, &packet)?;
        if let Some(now) = &mut self.gadget.equalizer {
            now.gains = gains;
        }
        Ok(())
    }

    /// Od tej chwili urządzenie słucha programu, a nie profilu w swojej pamięci.
    fn take_over(&mut self) -> Result<()> {
        if let Some(onboard) = self.onboard.filter(|_| !self.host) {
            self.call(onboard, 1, &[HOST_MODE])
                .context(ngine_core::t!("life.error.take_device"))?;
            self.host = true;
            self.note("switched to software mode");
        }
        Ok(())
    }

    fn read_buttons(&mut self) -> Result<()> {
        let is_mouse = self.gadget.kind == Kind::Mouse;
        if let Some(keys) = self.find(feature::G_KEYS)? {
            let count = self.call(keys, 0, &[])?[0].min(PRESSABLE as u8);
            let button = |number| Button {
                number,
                name: format!("G{}", number + 1),
            };
            self.gadget.buttons = (0..count).map(button).collect();
            self.buttons = Some(Buttons::Keys(keys));
        } else if let Some(spy) = self.find(feature::MOUSE_SPY)?.filter(|_| is_mouse) {
            let count = self.call(spy, 0, &[])?[0].min(16);
            let mut usual = self.call(spy, 3, &[])?;
            usual[usize::from(count)..].fill(0);
            self.gadget.buttons = (0..count)
                // Bez lewego przycisku nie dałoby się już niczego kliknąć.
                .filter(|slot| usual[usize::from(*slot)] != 1)
                .map(|slot| Button {
                    number: slot,
                    name: click_name(usual[usize::from(slot)], slot),
                })
                .collect();
            self.buttons = Some(Buttons::Spy(spy, usual));
        } else if let Some(controls) = self.find(feature::CONTROLS)?.filter(|_| is_mouse) {
            let mut list = Vec::new();
            for number in 0..self.call(controls, 0, &[])?[0].min(PRESSABLE as u8) {
                let about = self.call(controls, 1, &[number])?;
                let id = u16::from_be_bytes([about[0], about[1]]);
                // Piąty bit: przycisk umie zgłaszać się programowi.
                if about[4] & 0x20 != 0 && id != LEFT_CONTROL {
                    self.gadget.buttons.push(Button {
                        number,
                        name: control_name(id),
                    });
                    list.push((number, id));
                }
            }
            self.buttons = Some(Buttons::Controls(controls, list));
        }
        Ok(())
    }

    /// Przyciski z przypisaniem w którymkolwiek zestawie.
    fn wanted_buttons(&self, wanted: &GadgetSettings) -> u32 {
        let known = |number: u8| self.gadget.buttons.iter().any(|b| b.number == number);
        let numbers = wanted
            .bindings()
            .map(|b| b.button)
            .filter(|number| known(*number));
        numbers.fold(0, |mask, number| mask | 1 << number)
    }

    /// Wybrane przyciski trafiają do nas zamiast do systemu.
    fn take_buttons(&mut self, wanted: u32) -> Result<()> {
        if wanted == self.taken {
            return Ok(());
        }
        let turns = (wanted == 0) != (self.taken == 0);
        match &self.buttons {
            None => return Ok(()),
            Some(Buttons::Keys(keys)) => {
                if turns {
                    self.call(*keys, 2, &[(wanted != 0).into()])?;
                }
            }
            Some(Buttons::Spy(spy, usual)) => {
                let mut mapping = *usual;
                for (slot, button) in mapping.iter_mut().enumerate() {
                    if wanted >> slot & 1 == 1 {
                        *button = 0;
                    }
                }
                let result = self.call(*spy, 4, &mapping).and_then(|_| {
                    let function = if wanted != 0 { 1 } else { 2 };
                    if turns {
                        self.call(*spy, function, &[]).map(drop)
                    } else {
                        Ok(())
                    }
                });
                if result.is_err() {
                    // Lepsza zwykła mysz niż przyciski, które nic nie robią.
                    let _ = self.call(*spy, 4, usual);
                    self.taken = 0;
                    return result;
                }
            }
            Some(Buttons::Controls(controls, list)) => {
                for (number, id) in list {
                    let on = wanted >> number & 1 == 1;
                    if on != (self.taken >> number & 1 == 1) {
                        let [high, low] = id.to_be_bytes();
                        // Górny bit pary mówi, że dolny ma się zmienić.
                        self.call(*controls, 3, &[high, low, 2 | u8::from(on), 0, 0])?;
                        // Jeśli kolejny przycisk odmówi, wciąż musimy oddać poprzedni.
                        self.taken ^= 1 << number;
                    }
                }
            }
        }
        self.taken = wanted;
        Ok(())
    }

    fn read_banks(&mut self) -> Result<()> {
        self.banks = self.find(feature::M_KEYS)?;
        if let Some(banks) = self.banks {
            self.gadget.banks = self.call(banks, 0, &[])?[0].min(3);
        }
        Ok(())
    }

    fn light_bank(&mut self, bank: u8) -> Result<()> {
        if let Some(banks) = self.banks.filter(|_| self.bank != Some(bank)) {
            self.call(banks, 1, &[1 << bank])?;
            self.bank = Some(bank);
        }
        Ok(())
    }

    /// Przełącza zestaw przypisań i jego światło.
    pub fn choose_bank(&mut self, bank: u8) {
        self.gadget.bank = bank;
        // Bez światła zestaw i tak działa.
        self.light_bank(bank).unwrap_or_default();
    }

    /// Klawisz M z pakietu od urządzenia.
    pub fn bank(&self, packet: &[u8]) -> Option<u8> {
        let banks = self.banks.filter(|_| self.taken != 0)?;
        let mask = *packet.get(4)?;
        let ours = packet[2..4] == [banks.index, 0] && mask != 0;
        Some(mask.trailing_zeros() as u8).filter(|bank| ours && *bank < self.gadget.banks)
    }

    /// Oddaje urządzeniu wszystko, co od niego przejęliśmy.
    pub fn release(&mut self) -> Result<()> {
        // Zapomniana klatka nie wstrzyma oddania świateł.
        self.shown = None;
        self.give_back()
    }

    /// Oddaje wszystko poza światłami, które zajmuje klatka z programu.
    fn give_back(&mut self) -> Result<()> {
        self.take_buttons(0)?;
        self.base = None;
        if !self.shows_frame() {
            self.show_base()?;
        }
        self.dpi = None;
        if let Some(onboard) = self.onboard.filter(|_| self.host) {
            if matches!(self.gadget.kind, Kind::Mouse | Kind::Other)
                && self.lacks_directory(onboard)?
            {
                // Zostaje pod kontrolą programu, bo w swoim trybie nie
                // miałaby przycisków. Wracają tylko wartości z profilu.
                self.restore_values()?;
                self.note("stays in software mode, its memory has no profile directory");
            } else {
                self.call(onboard, 1, &[ONBOARD_MODE])?;
                self.note("given back to onboard mode");
            }
            self.host = false;
            // Wczytany profil mógł zmienić światła, więc klatka idzie od nowa.
            self.shown = None;
            self.refresh();
        }
        Ok(())
    }

    fn restore_values(&mut self) -> Result<()> {
        let usual = self.with_profile(&GadgetSettings::default());
        let offered = |value: Option<u16>, dial: &Option<Dial>| {
            value.filter(|value| {
                dial.as_ref()
                    .is_some_and(|dial| dial.value != *value && dial.options.contains(value))
            })
        };
        if let Some(dpi) = offered(usual.dpi, &self.gadget.dpi) {
            self.write_dpi(dpi)?;
        }
        if let Some(rate) = offered(usual.rate, &self.gadget.rate) {
            self.write_rate(rate)?;
        }
        Ok(())
    }

    /// Przejęte przyciski z pakietu od urządzenia, bit na przycisk.
    pub fn pressed(&self, packet: &[u8]) -> Option<u32> {
        let (Buttons::Keys(feature) | Buttons::Spy(feature, _) | Buttons::Controls(feature, _)) =
            self.buttons.as_ref().filter(|_| self.taken != 0)?;
        // Zdarzenie zero, wysłane przez urządzenie samo z siebie.
        if packet.get(2..4)? != [feature.index, 0] {
            return None;
        }
        let data = &packet[4..];
        Some(match self.buttons.as_ref()? {
            Buttons::Keys(_) => u32::from_le_bytes(*data.first_chunk()?),
            Buttons::Spy(..) => u32::from(u16::from_be_bytes(*data.first_chunk()?)) & self.taken,
            Buttons::Controls(_, list) => {
                let ids = data.first_chunk::<8>()?.as_chunks::<2>().0;
                let held: Vec<u16> = ids.iter().map(|id| u16::from_be_bytes(*id)).collect();
                let ours = list.iter().filter(|(_, id)| held.contains(id));
                ours.fold(0, |mask, (number, _)| mask | 1 << number) & self.taken
            }
        })
    }

    /// Czy jakieś przyciski trafiają teraz do nas.
    pub fn diverts(&self) -> bool {
        self.taken != 0
    }

    pub fn talk(&self) -> &T {
        &self.talk
    }
}

const LEFT_CONTROL: u16 = 0x50;

/// Nazwa miejsca w myszy według przycisku, który zwykle wysyła.
fn click_name(button: u8, slot: u8) -> String {
    match button {
        0 => ngine_core::t!("life.button.extra", slot + 1),
        2 => ngine_core::t!("life.button.right").into(),
        3 => ngine_core::t!("life.button.middle").into(),
        4 => ngine_core::t!("life.button.back").into(),
        5 => ngine_core::t!("life.button.forward").into(),
        other => ngine_core::t!("life.button.number"),
    }
}

fn control_name(id: u16) -> String {
    match id {
        0x51 => ngine_core::t!("life.button.right").into(),
        0x52 => ngine_core::t!("life.button.middle").into(),
        0x53 | 0x54 => ngine_core::t!("life.button.back").into(),
        0x56 | 0x57 => ngine_core::t!("life.button.forward").into(),
        0x5a | 0x5b => ngine_core::t!("life.memory.scroll_left").into(),
        0x5c | 0x5d => ngine_core::t!("life.memory.scroll_right").into(),
        0xc3 => ngine_core::t!("life.button.thumb").into(),
        0xc4 => ngine_core::t!("life.button.mode").into(),
        0xed | 0xfd => "DPI".into(),
        other => ngine_core::t!("life.button.code"),
    }
}

fn dial(options: Vec<u16>, value: u16) -> Option<Dial> {
    (!options.is_empty()).then_some(Dial { options, value })
}

#[cfg(test)]
mod tests {
    mod captures;

    use super::*;
    use lifengine_core::config::{Action, Binding, Rgb};
    use std::cell::RefCell;
    use std::collections::HashMap;

    /// Numer funkcji HID++ i początek wywołania prowadzą do odpowiedzi.
    type Answers = HashMap<(u16, Vec<u8>), Vec<u8>>;

    /// Udawane urządzenie: odpowiedzi z góry i zapis tego, co do niego doszło.
    #[derive(Default)]
    struct Fake {
        other_owner: std::cell::Cell<bool>,
        follow_dpi: bool,
        features: Vec<(u16, u8)>,
        answers: RefCell<Answers>,
        log: RefCell<Vec<(u16, u8, Vec<u8>)>>,
        wireless: bool,
    }

    impl Fake {
        fn feature(mut self, id: u16, version: u8) -> Self {
            self.features.push((id, version));
            self
        }

        /// Odpowiedź na funkcję o podanym numerze i początku parametrów.
        fn answer(self, id: u16, call: &[u8], data: &[u8]) -> Self {
            self.answers
                .borrow_mut()
                .insert((id, call.to_vec()), data.to_vec());
            self
        }

        fn sent(&self, id: u16, function: u8) -> Vec<Vec<u8>> {
            let log = self.log.borrow();
            log.iter()
                .filter(|l| (l.0, l.1) == (id, function))
                .map(|l| l.2.clone())
                .collect()
        }
    }

    impl Talk for Fake {
        fn lighting_paused(&self) -> bool {
            self.other_owner.get()
        }
        fn call(&self, index: u8, function: u8, parameters: &[u8]) -> Result<[u8; 16]> {
            let mut data = [0; 16];
            if index == 0 {
                if function == 1 {
                    data[..3].copy_from_slice(&[2, 0, parameters[2]]);
                }
                if function == 0 {
                    let id = u16::from_be_bytes([parameters[0], parameters[1]]);
                    if let Some(n) = self.features.iter().position(|f| f.0 == id) {
                        data[..3].copy_from_slice(&[n as u8 + 1, 0, self.features[n].1]);
                    }
                }
                return Ok(data);
            }
            let id = self.features[usize::from(index) - 1].0;
            self.log
                .borrow_mut()
                .push((id, function, parameters.to_vec()));
            if self.follow_dpi && (id, function) == (feature::DPI, 3) {
                self.answers
                    .borrow_mut()
                    .insert((id, vec![2]), parameters.to_vec());
            }
            let answers = self.answers.borrow();
            let mut call = vec![function];
            call.extend(parameters);
            while !call.is_empty() {
                if let Some(answer) = answers.get(&(id, call.clone())) {
                    data[..answer.len()].copy_from_slice(answer);
                    break;
                }
                call.pop();
            }
            Ok(data)
        }

        fn wireless(&self) -> bool {
            self.wireless
        }
    }

    /// Klatka w jednym kolorze dla dwóch stref.
    fn zones(color: Rgb) -> Frame {
        Frame {
            zones: vec![color; 2],
            ..Default::default()
        }
    }

    fn mouse() -> Fake {
        Fake::default()
            .feature(0x0003, 0)
            .answer(0x0003, &[0], &[1, 1, 2, 3, 4])
            .answer(0x0003, &[1], &[0, b'M', b'P', b'M', 0x18, 0x02])
            .feature(0x0005, 0)
            .answer(0x0005, &[0], &[18])
            .answer(0x0005, &[1, 0], b"G502 LIGHTSPEED ")
            .answer(0x0005, &[1, 16], b"X1")
            .answer(0x0005, &[2], &[3])
            .feature(0x1004, 0)
            .answer(0x1004, &[0], &[0x0f, 2])
            .answer(0x1004, &[1], &[64, 4, 1])
            .feature(0x2201, 0)
            .answer(0x2201, &[1], &[0, 0, 100, 0xe0, 50, 0x03, 0x20])
            .answer(0x2201, &[2], &[0, 0x01, 0x90])
            .feature(0x8060, 0)
            .answer(0x8060, &[0], &[0b1000_1011])
            .answer(0x8060, &[1], &[1])
            .feature(0x8070, 4)
            .answer(0x8070, &[0], &[2])
            .answer(0x8070, &[1, 0], &[0, 0, 1, 3])
            .answer(0x8070, &[1, 1], &[1, 0, 2, 3])
            .answer(0x8070, &[2, 0, 0], &[0, 0, 0, 0])
            .answer(0x8070, &[2, 0, 1], &[0, 1, 0, 1])
            .answer(0x8070, &[2, 0, 2], &[0, 2, 0, 0x0a])
            .answer(0x8070, &[2, 1, 0], &[1, 0, 0, 0])
            .answer(0x8070, &[2, 1, 1], &[1, 1, 0, 0x0a])
            .answer(0x8070, &[2, 1, 2], &[1, 2, 0, 1])
            .feature(0x8100, 0)
    }

    fn managed_mouse() -> Session<Fake> {
        let mut talk = mouse().answer(feature::ONBOARD, &[2], &[HOST_MODE]).answer(
            feature::ONBOARD,
            &[4],
            &[0, 1],
        );
        talk.follow_dpi = true;
        let mut session = Session::open(talk, 0xc08b).unwrap();
        assert!(!session.supports_dpi_shift());
        session.host = true;
        session.gadget.dpi_shift = session.supports_dpi_shift();
        session.talk.log.borrow_mut().clear();
        session
    }

    #[test]
    fn dpi_shift_uses_live_g502_sensor_and_leaves_persistent_settings_untouched() {
        let session = managed_mouse();
        let before = session.gadget.clone();
        session
            .talk
            .answers
            .borrow_mut()
            .insert((feature::DPI, vec![2]), vec![0, 2, 88]);
        let hold = session.begin_shift(216, || true).unwrap().unwrap();
        assert_eq!(session.gadget, before);
        session.end_shift(hold).unwrap();
        assert_eq!(
            session.talk.sent(feature::DPI, 3),
            [vec![0, 0, 200], vec![0, 2, 88]]
        );
        assert!(session.talk.log.borrow().iter().all(|(feature, call, _)| {
            matches!(
                (*feature, *call),
                (feature::DPI, 2 | 3) | (feature::ONBOARD, 2 | 4)
            )
        }));
    }

    #[test]
    fn dpi_shift_never_reverts_another_profile_or_a_hardware_change() {
        for (feature, call, value) in [
            (feature::ONBOARD, 4, vec![0, 2]),
            (feature::DPI, 2, vec![0, 2, 88]),
        ] {
            let session = managed_mouse();
            let hold = session.begin_shift(250, || true).unwrap().unwrap();
            session
                .talk
                .answers
                .borrow_mut()
                .insert((feature, vec![call]), value);
            session.end_shift(hold).unwrap();
            assert_eq!(session.talk.sent(feature::DPI, 3), [vec![0, 0, 250]]);
        }
    }

    #[test]
    fn dpi_shift_aborts_when_released_during_read_and_excludes_receivers() {
        let mut session = managed_mouse();
        let first = std::cell::Cell::new(true);
        assert!(
            session
                .begin_shift(200, || first.replace(false))
                .unwrap()
                .is_none()
        );
        assert!(session.talk.sent(feature::DPI, 3).is_empty());
        session.talk.wireless = true;
        assert!(!session.supports_dpi_shift());
        session.talk.wireless = false;
        session.talk.features.push((feature::DPI_EXTENDED, 0));
        assert!(!session.supports_dpi_shift());
    }

    #[test]
    fn a_newer_device_gives_its_model_number_with_the_unit_number() {
        let about = [1, 1, 2, 3, 4, 0, 6, 0x40, 0x99, 0xc0, 0x95, 0, 0, 0];
        let talk = mouse().answer(0x0003, &[0], &about);
        let session = Session::open(talk, 0xc547).unwrap();
        assert_eq!(session.gadget.model, "4099C0950000");
        // Sama odpowiedź na jedno pytanie, bez dodatkowych.
        assert_eq!(session.talk.sent(0x0003, 0).len(), 1);
    }

    #[test]
    fn a_mouse_is_described_by_what_it_reports() {
        let session = Session::open(mouse(), 0xc08b).unwrap();
        let gadget = &session.gadget;
        assert_eq!(
            (&*gadget.id, &*gadget.name),
            ("C08B-01020304", "Logitech G502 HERO")
        );
        assert_eq!(gadget.model, "");
        assert_eq!(gadget.zones, [1, 2]);
        assert_eq!((gadget.kind, &*gadget.firmware), (Kind::Mouse, "MPM 18.02"));
        let battery = Battery {
            percent: Some(64),
            charging: true,
            ..Battery::default()
        };
        assert_eq!(gadget.battery, Some(battery));
        let dpi = gadget.dpi.as_ref().unwrap();
        assert_eq!(
            (dpi.value, dpi.options.len(), dpi.options[1]),
            (400, 15, 150)
        );
        let rate = gadget.rate.as_ref().unwrap();
        assert_eq!(
            (rate.value, &*rate.options),
            (1000, &[125, 250, 500, 1000][..])
        );
        assert_eq!(
            gadget.effects,
            [Effect::Off, Effect::Solid, Effect::Breathe]
        );
        assert!(
            gadget.sidetone.is_none() && gadget.equalizer.is_none() && gadget.buttons.is_empty()
        );
        // Samo patrzenie niczego nie zmienia.
        let fake = session.talk();
        for (id, function) in [
            (0x2201, 3),
            (0x8060, 2),
            (0x8070, 3),
            (0x8070, 8),
            (0x8100, 1),
            (0x8100, 3),
            (0x8100, 6),
        ] {
            assert!(fake.sent(id, function).is_empty(), "{id:04x}");
        }
    }

    #[test]
    fn charging_depends_on_the_protocol_and_levels_are_not_percentages() {
        let battery = |fake| Session::open(fake, 0xc08b).unwrap().gadget.battery.unwrap();
        let old = Fake::default().feature(0x1000, 0);
        assert!(battery(old.answer(0x1000, &[0], &[0, 0, 4])).charging);
        let new = Fake::default().feature(0x1004, 0);
        let low = battery(new.answer(0x1004, &[1], &[0, 2, 4]));
        assert_eq!(
            low,
            Battery {
                level: Some(BatteryLevel::Low),
                ..Battery::default()
            }
        );
        let full = Fake::default().feature(0x1000, 0);
        let full = battery(full.answer(0x1000, &[0], &[0, 0, 3]));
        assert_eq!(
            full,
            Battery {
                percent: Some(100),
                ..Battery::default()
            }
        );
        let voltage = Fake::default().feature(0x1001, 0);
        assert!(!battery(voltage.answer(0x1001, &[0], &[15, 0, 0x81])).charging);
    }

    #[test]
    fn a_malformed_equalizer_range_does_not_break_other_features() {
        let fake = mouse()
            .feature(0x8310, 2)
            .answer(0x8310, &[0], &[3, 128, 0, 0, 0]);
        let session = Session::open(fake, 0xc08b).unwrap();
        assert!(session.gadget.equalizer.is_none());
        assert!(session.gadget.dpi.is_some());
    }

    #[test]
    fn settings_are_sent_once_and_given_back() {
        let talk = mouse().answer(0x8100, &[0], &[1, 3, 1, 3, 1, 6, 8, 0, 255]);
        let mut session = Session::open(talk, 0xc08b).unwrap();
        let light = Light {
            color: Rgb(255, 0, 0),
            ..Light::default()
        };
        let mut wanted = GadgetSettings {
            managed: true,
            dpi: Some(800),
            rate: Some(500),
            light: Some(light),
            ..Default::default()
        };
        session.apply(&wanted);
        assert_eq!(session.gadget.error, None);
        let fake = session.talk();
        assert_eq!(fake.sent(0x8100, 1), [[HOST_MODE]]);
        assert_eq!(fake.sent(0x2201, 3), [[0, 0x03, 0x20]]);
        assert_eq!(fake.sent(0x8060, 2), [[2]]);
        // Każda strefa ma własną kolejność efektów, a ostatni bajt nie zapisuje.
        let lights = fake.sent(0x8070, 3);
        assert_eq!(lights[0], [0, 1, 255, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0]);
        assert_eq!(lights[1], [1, 2, 255, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0]);
        session.apply(&wanted);
        assert_eq!(session.talk().sent(0x8070, 3).len(), 2);

        wanted.managed = false;
        session.apply(&wanted);
        assert_eq!(
            session.talk().sent(0x8100, 1),
            [[HOST_MODE], [ONBOARD_MODE]]
        );
        assert_eq!(session.talk().sent(0x8070, 8), [[1, 1], [0, 0]]);
    }

    #[test]
    fn a_zero_unit_does_not_hide_a_replacement_model() {
        let mut fake = mouse().answer(0x0003, &[0], &[1, 0, 0, 0, 0, 0, 0, 0x40, 0x90]);
        fake.wireless = true;
        let mut session = Session::open(fake, 0xc543).unwrap();
        session.gadget.bind("receiver", 1, 1);
        assert!(session.alive());
        session
            .talk()
            .answers
            .borrow_mut()
            .insert((0x0003, vec![0]), vec![1, 0, 0, 0, 0, 0, 0, 0x40, 0x91]);
        assert!(!session.alive());
    }

    #[test]
    fn a_different_mouse_in_the_same_receiver_slot_is_a_new_session() {
        let mut fake = mouse();
        fake.wireless = true;
        let mut session = Session::open_lights(fake, 0xc543).unwrap();
        // Numer odbiornika nie mówi, co za nim stoi, więc pyta urządzenie.
        assert_eq!(session.gadget.name, "G502 LIGHTSPEED X1");
        session.gadget.bind("receiver", 1, 1);
        assert!(session.alive());
        session
            .talk()
            .answers
            .borrow_mut()
            .insert((0x0003, vec![0]), vec![1, 1, 2, 3, 5]);
        assert!(!session.alive());
    }

    #[test]
    fn rgb_only_needs_no_management_and_never_switches_profiles_or_buttons() {
        for wireless in [false, true] {
            let mut device = mouse().feature(0x8110, 0).feature(0x8010, 0);
            device.wireless = wireless;
            let mut session = Session::open_lights(device, 0xc08b).unwrap();
            assert!(session.can_sync());
            assert!(!session.host && !session.diverts());
            assert!(
                session
                    .talk()
                    .log
                    .borrow()
                    .iter()
                    .all(|(feature, _, _)| matches!(feature, 0x0003 | 0x0005 | 0x8070))
            );
            session.talk().log.borrow_mut().clear();
            assert!(session.show_frame(Some(&zones(Rgb(10, 20, 30)))));
            assert!(session.show_frame(Some(&zones(Rgb(10, 20, 30)))));
            assert!(!session.show_frame(None));
            assert!(!session.show_frame(None));
            let fake = session.talk();
            assert_eq!(fake.sent(0x8070, 8), [[1, 1], [0, 0]]);
            let sent = fake.sent(0x8070, 3);
            assert_eq!(sent.len(), 2);
            assert!(sent.iter().all(|packet| packet[12] == 0));
            assert_eq!(fake.log.borrow().len(), 4);
            assert!(!session.host && !session.diverts() && session.shown.is_none());
        }
    }

    #[test]
    fn rgb_only_does_not_open_wheel_features() {
        let device = mouse().answer(0x0005, &[2], &[10]).feature(0x8123, 0);
        let mut session = Session::open_lights(device, 0xc266).unwrap();
        assert_eq!(session.gadget.kind, Kind::Wheel);
        assert!(!session.can_sync());
        session.show_frame(Some(&zones(Rgb(10, 20, 30))));
        assert!(
            session
                .talk()
                .log
                .borrow()
                .iter()
                .all(|(feature, _, _)| matches!(feature, 0x0003 | 0x0005))
        );
    }

    #[test]
    fn a_frame_restores_the_imposed_effect_and_only_writes_changed_zones() {
        let mut session = Session::open(mouse(), 0xc08b).unwrap();
        let settings = GadgetSettings {
            managed: true,
            light: Some(Light::default()),
            ..Default::default()
        };
        session.apply(&settings);
        assert!(session.can_sync());
        session.talk().log.borrow_mut().clear();
        session.show_frame(Some(&zones(Rgb(10, 20, 30))));
        let mut half = zones(Rgb(10, 20, 30));
        session.show_frame(Some(&half));
        // Nowe ustawienia nie przerywają klatek, a zmieniona jest jedna strefa.
        session.apply(&settings);
        half.zones[1] = Rgb(1, 2, 3);
        session.show_frame(Some(&half));
        assert_eq!(
            session.talk().sent(0x8070, 3)[2..],
            [[1, 2, 1, 2, 3, 0, 0, 0, 0, 0, 0, 0, 0]]
        );
        session.talk().log.borrow_mut().remove(2);
        session.show_frame(None);
        session.show_frame(None);
        let sent = session.talk().sent(0x8070, 3);
        assert_eq!(sent.len(), 4);
        assert_eq!(sent[0][..5], [0, 1, 10, 20, 30]);
        assert_eq!(sent[1][..5], [1, 2, 10, 20, 30]);
        assert_eq!(sent[2][..5], [0, 1, 255, 255, 255]);
        assert_eq!(sent[3][..5], [1, 2, 255, 255, 255]);
        assert!(sent.iter().all(|packet| packet[12] == 0));
        // Brak dodatkowych poleceń, w szczególności do profili 0x8100.
        assert_eq!(session.talk().log.borrow().len(), sent.len());
        session.gadget.effects.clear();
        assert!(!session.can_sync());
    }

    #[test]
    fn openrgb_pauses_hidpp_frames_and_release_without_counting_a_refusal() {
        let mut session = Session::open(mouse(), 0xc08b).unwrap();
        let colours = zones(Rgb(5, 6, 7));
        assert_eq!(session.show_frame_status(Some(&colours)), FrameStatus::Sent);
        session.talk().log.borrow_mut().clear();
        session.talk().other_owner.set(true);
        assert_eq!(
            session.show_frame_status(Some(&colours)),
            FrameStatus::NotShown
        );
        session.show_base().unwrap();
        assert!(session.talk().log.borrow().is_empty());
        session.talk().other_owner.set(false);
        assert_eq!(session.show_frame_status(Some(&colours)), FrameStatus::Sent);
    }

    #[test]
    fn resume_reclaims_volatile_colours_once_without_writing_a_profile() {
        let mut session = Session::open(mouse(), 0xc08b).unwrap();
        let colours = zones(Rgb(5, 6, 7));
        session.talk().log.borrow_mut().clear();
        for _ in 0..2 {
            assert_eq!(session.show_frame_status(Some(&colours)), FrameStatus::Sent);
            assert_eq!(
                session.show_frame_status(Some(&colours)),
                FrameStatus::Unchanged
            );
            session.resume_lights();
        }
        let sent = session.talk().sent(0x8070, 3);
        assert_eq!(sent.len(), 4);
        assert_eq!(sent[..2], sent[2..]);
        assert!(sent.iter().all(|packet| packet[12] == 0));
        assert!(
            session
                .talk()
                .log
                .borrow()
                .iter()
                .all(|(feature, _, _)| *feature == 0x8070)
        );
    }

    #[test]
    fn resume_reclaims_the_volatile_base_effect_once_without_a_frame() {
        let mut session = Session::open(mouse(), 0xc08b).unwrap();
        session.apply(&GadgetSettings {
            managed: true,
            light: Some(RED),
            ..Default::default()
        });
        assert!(session.gadget.error.is_none());
        assert_eq!(session.base, Some(RED));
        session.talk().log.borrow_mut().clear();
        session.resume_lights();
        for _ in 0..2 {
            assert_eq!(session.show_frame_status(None), FrameStatus::NotShown);
        }
        assert_eq!(session.talk().sent(0x8070, 8).len(), 1);
        let sent = session.talk().sent(0x8070, 3);
        assert_eq!(sent.len(), 2);
        assert!(sent.iter().all(|packet| packet[12] == 0));
        assert!(
            session
                .talk()
                .log
                .borrow()
                .iter()
                .all(|(feature, _, _)| *feature == 0x8070)
        );
    }

    #[test]
    fn unknown_lighting_revision_never_receives_software_frames() {
        let mut fake = mouse();
        let (_, version) = fake.features.iter_mut().find(|f| f.0 == 0x8070).unwrap();
        *version = 6;
        let mut session = Session::open_lights(fake, 0xc08b).unwrap();
        assert!(session.gadget.effects.contains(&Effect::Solid));
        assert!(!session.gadget.software_rgb());
        session.talk().log.borrow_mut().clear();
        session.show_frame(Some(&zones(Rgb(10, 20, 30))));
        session.show_frame(None);
        assert!(session.talk().log.borrow().is_empty());
    }

    #[test]
    fn refused_frames_stop_after_a_few_tries_and_a_new_setting_starts_over() {
        let mut session = Session::open(mouse(), 0xc08b).unwrap();
        let frame = zones(Rgb(1, 2, 3));
        // Strefa bez stałego koloru odmawia każdej klatce.
        session.zones[1].effects.clear();
        for _ in 0..5 {
            assert!(!session.show_frame(Some(&frame)));
            assert!(!session.can_sync() && !session.claimed);
            session.retry_lights();
        }
        assert_eq!(session.talk().sent(0x8070, 3).len(), 3);
        assert!(session.gadget.refuses_colors);
        session.zones[1].effects = vec![1];
        session.apply(&GadgetSettings::default());
        assert!(session.show_frame(Some(&frame)));
        assert!(!session.gadget.refuses_colors);
    }

    #[test]
    fn newer_sync_uses_volatile_persistence_and_releases_to_firmware() {
        let fake = Fake::default()
            .feature(0x0005, 0)
            .answer(0x0005, &[2], &[0])
            .feature(0x8071, 1)
            .answer(0x8071, &[0, 0xff, 0xff], &[0xff, 0xff, 1])
            .answer(0x8071, &[0, 0, 0xff], &[0, 0xff, 0, 1, 1])
            .answer(0x8071, &[0, 0, 0], &[0, 0, 0, 1]);
        let mut session = Session::open_lights(fake, 0xc33e).unwrap();
        assert_eq!(session.gadget.zones, [1]);
        assert!(session.can_sync());
        session.talk().log.borrow_mut().clear();
        session.show_frame(Some(&zones(Rgb(4, 5, 6))));
        session.show_frame(None);
        let sent = session.talk().sent(0x8071, 1);
        assert_eq!(sent.len(), 1);
        assert_eq!(sent[0][..5], [0, 0, 4, 5, 6]);
        assert_eq!(sent[0][12], 1);
        assert_eq!(session.talk().sent(0x8071, 5), [[1, 1, 0], [1, 0, 0]]);
        assert_eq!(session.talk().log.borrow().len(), 3);
    }

    #[test]
    fn values_the_device_does_not_list_are_never_sent() {
        let mut session = Session::open(mouse(), 0xc08b).unwrap();
        let wanted = GadgetSettings {
            managed: true,
            dpi: Some(12345),
            rate: Some(8000),
            sidetone: Some(50),
            brightness: Some(9),
            ..Default::default()
        };
        session.apply(&wanted);
        assert!(session.talk().sent(0x2201, 3).is_empty());
        assert!(session.talk().sent(0x8060, 2).is_empty());
    }

    #[test]
    fn a_keyboard_uses_the_newer_lights_and_its_g_keys() {
        let fake = Fake::default()
            .feature(0x8010, 0)
            .answer(0x8010, &[0], &[5])
            .feature(0x8040, 0)
            .answer(0x8040, &[0], &[0, 100, 0, 0, 0, 5])
            .answer(0x8040, &[1], &[0, 60])
            .feature(0x8071, 1)
            .answer(0x8071, &[0, 0xff, 0xff], &[0xff, 0xff, 1])
            .answer(0x8071, &[0, 0, 0xff], &[0, 0xff, 0, 1, 1])
            .answer(0x8071, &[0, 0, 0], &[0, 0, 0, 1]);
        let mut session = Session::open(fake, 0xc33e).unwrap();
        assert_eq!(session.gadget.name, "Logitech G915");
        assert_eq!(
            session.gadget.brightness,
            Some(Span {
                low: 5,
                high: 100,
                value: 60
            })
        );
        assert_eq!(
            (session.gadget.buttons.len(), &*session.gadget.effects),
            (5, &[Effect::Solid][..])
        );
        let key = Binding {
            button: 0,
            shifted: false,
            action: Action::Shift,
        };
        let wanted = GadgetSettings {
            managed: true,
            light: Some(Light::default()),
            brightness: Some(1),
            keys: vec![key],
            ..Default::default()
        };
        assert_eq!(session.pressed(&[0x11, 0xff, 1, 0, 0b10, 0, 0, 0]), None);
        session.apply(&wanted);
        assert_eq!(session.gadget.error, None);
        assert_eq!(session.talk().sent(0x8071, 1)[0][12], 1);
        assert_eq!(session.talk().sent(0x8071, 5), [[1, 1, 0]]);
        assert_eq!(session.talk().sent(0x8040, 2), [[0, 5]]);
        assert_eq!(session.pressed(&[0x11, 0xff, 1, 0, 0b10, 0, 0, 0]), Some(2));
        assert_eq!(session.pressed(&[0x11, 0xff, 2, 0, 0b10, 0, 0, 0]), None);
        assert_eq!(session.pressed(&[0x11, 0xff]), None);
    }

    #[test]
    fn a_mouse_button_goes_silent_only_while_it_has_an_action() {
        let fake = mouse()
            .feature(0x8110, 0)
            .answer(0x8110, &[0], &[6])
            .answer(0x8110, &[3], &[1, 2, 3, 4, 5, 0, 9, 9]);
        let mut session = Session::open(fake, 0xc08b).unwrap();
        let names: Vec<_> = session
            .gadget
            .buttons
            .iter()
            .map(|b| (b.number, &*b.name))
            .collect();
        let extra = ngine_core::t!("life.button.extra", 6);
        let usual = [
            (1, ngine_core::t!("life.button.right")),
            (2, ngine_core::t!("life.button.middle")),
            (3, ngine_core::t!("life.button.back")),
            (4, ngine_core::t!("life.button.forward")),
            (5, extra.as_str()),
        ];
        assert_eq!(names, usual);
        let mut wanted = GadgetSettings {
            managed: true,
            ..Default::default()
        };
        wanted.bind(0, 3, false, Some(Action::Shift));
        // Lewego przycisku nie da się zabrać nawet z popsutych ustawień.
        wanted.bind(0, 0, false, Some(Action::Shift));
        session.apply(&wanted);
        assert_eq!(session.gadget.error, None);
        let zeros = [0; 10];
        let mapping = |first: [u8; 6]| [&first[..], &zeros].concat();
        assert_eq!(
            session.talk().sent(0x8110, 4),
            [mapping([1, 2, 3, 0, 5, 0])]
        );
        assert_eq!(session.talk().sent(0x8100, 1), [[HOST_MODE]]);
        // Miejsce szóste to funkcja szpiega w udawanej myszy.
        let index = session.talk().features.len() as u8;
        assert_eq!(
            session.pressed(&[0x11, 0xff, index, 0, 0, 0b1001, 0, 0]),
            Some(0b1000)
        );
        session.apply(&GadgetSettings::default());
        assert_eq!(
            session.talk().sent(0x8110, 4)[1],
            mapping([1, 2, 3, 4, 5, 0])
        );
        assert_eq!(session.talk().sent(0x8110, 2).len(), 1);
        assert_eq!(
            session.pressed(&[0x11, 0xff, index, 0, 0, 0b1001, 0, 0]),
            None
        );
    }

    #[test]
    fn a_mouse_with_numbered_controls_reports_them_one_by_one() {
        let fake = Fake::default()
            .feature(0x0005, 0)
            .answer(0x0005, &[2], &[3])
            .feature(0x1b04, 4)
            .answer(0x1b04, &[0], &[3])
            .answer(0x1b04, &[1, 0], &[0, 0x50, 0, 0x38, 0x31])
            .answer(0x1b04, &[1, 1], &[0, 0x53, 0, 0x3c, 0x31])
            .answer(0x1b04, &[1, 2], &[0, 0xc3, 0, 0x9c, 0x31]);
        let mut session = Session::open(fake, 0xc08b).unwrap();
        assert_eq!(session.gadget.buttons.len(), 2);
        let mut wanted = GadgetSettings {
            managed: true,
            ..Default::default()
        };
        wanted.bind(0, 2, false, Some(Action::Shift));
        session.apply(&wanted);
        assert_eq!(session.talk().sent(0x1b04, 3), [[0, 0xc3, 3, 0, 0]]);
        let packet = [0x11, 0xff, 2, 0, 0, 0x53, 0, 0xc3, 0, 0, 0, 0];
        assert_eq!(session.pressed(&packet), Some(0b100));
        session.release().unwrap();
        assert_eq!(session.talk().sent(0x1b04, 3)[1], [0, 0xc3, 2, 0, 0]);
    }

    #[test]
    fn m_keys_choose_a_bank_and_light_it() {
        let fake = Fake::default()
            .feature(0x8010, 0)
            .answer(0x8010, &[0], &[5])
            .feature(0x8020, 0)
            .answer(0x8020, &[0], &[3]);
        let mut session = Session::open(fake, 0xc33e).unwrap();
        assert_eq!(session.gadget.banks, 3);
        let mut wanted = GadgetSettings {
            managed: true,
            ..Default::default()
        };
        wanted.bind(2, 0, false, Some(Action::Shift));
        session.apply(&wanted);
        assert_eq!(session.bank(&[0x11, 0xff, 2, 0, 0b100, 0, 0]), Some(2));
        assert_eq!(session.bank(&[0x11, 0xff, 2, 0, 0, 0, 0]), None);
        assert_eq!(session.bank(&[0x11, 0xff, 1, 0, 0b100, 0, 0]), None);
        session.choose_bank(2);
        assert_eq!(session.talk().sent(0x8020, 1), [[1], [4]]);
    }

    /// Klawiatura z jedną strefą, której światła można przejąć i oddać.
    fn keyboard() -> Fake {
        Fake::default()
            .feature(0x8071, 1)
            .answer(0x8071, &[0, 0xff, 0xff], &[0xff, 0xff, 1])
            .answer(0x8071, &[0, 0, 0xff], &[0, 0xff, 0, 1, 1])
            .answer(0x8071, &[0, 0, 0], &[0, 0, 0, 1])
    }

    #[test]
    fn fn_state_is_scoped_to_the_current_host_and_requires_confirmation() {
        for id in [0x40a0, 0x40a2, 0x40a3] {
            let fake = keyboard()
                .feature(id, 0)
                .feature(0x4523, 0)
                .feature(0x1b10, 0)
                .answer(0x1b10, &[0], &[128])
                .answer(0x4523, &[1], &[1]);
            let mut session = Session::open(fake, 0xc352).unwrap();
            assert_eq!(session.gadget.media_first, Some(false));
            assert_eq!(session.gadget.game_mode, Some(true));
            let wanted = GadgetSettings {
                managed: true,
                media_first: Some(true),
                ..Default::default()
            };
            assert!(session.set(&wanted).is_err());
            assert_eq!(
                session.talk.sent(id, 1),
                [if id == 0x40a3 {
                    vec![0xff, 1, 0]
                } else {
                    vec![1]
                }]
            );
            assert!(session.talk.sent(0x4523, 0).is_empty());
            session
                .talk
                .answers
                .borrow_mut()
                .insert((id, vec![0]), vec![1, 1]);
            assert!(session.set(&wanted).is_ok());
            assert_eq!(session.gadget.media_first, Some(true));
        }
    }

    /// Każdy klawisz ma jeden kolor, poza wymienionymi.
    fn keys(base: Rgb, other: &[(u8, Rgb)]) -> Frame {
        let color = |hid| {
            let own = other.iter().find(|(key, _)| *key == hid);
            own.map_or(base, |(_, color)| *color)
        };
        let keys = ngine_core::keys::KEYS.iter();
        Frame {
            keys: keys.map(|key| (key.hid, color(key.hid))).collect(),
            ..Default::default()
        }
    }

    #[test]
    fn every_zone_of_a_newer_keyboard_gets_its_color() {
        let fake = keyboard()
            .feature(0x8081, 0)
            // Strefy 1–23 i logo.
            .answer(0x8081, &[0, 0, 0], &[0, 0, 0xfe, 0xff, 0xff])
            .answer(
                0x8081,
                &[0, 0, 1],
                &[0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 4],
            );
        // Tak samo widzi ją tryb samych świateł.
        let mut session = Session::open_lights(fake, 0xc33e).unwrap();
        assert_eq!(
            (session.gadget.lamps.len(), session.gadget.lamps[0]),
            (24, 4)
        );
        let blue = Rgb(0, 0, 9);
        // Logo bierze kolor z Escape.
        let frame = keys(blue, &[(41, Rgb(9, 0, 0))]);
        assert!(session.show_frame(Some(&frame)));
        assert!(session.show_frame(Some(&frame)));
        let sent = session.talk().sent(0x8081, 6);
        assert_eq!(
            sent,
            [
                [0, 0, 9, 1, 2, 3, 4, 5, 6, 7, 8, 9, 10, 11, 12, 13],
                [0, 0, 9, 14, 15, 16, 17, 18, 19, 20, 21, 22, 23, 14, 14, 14]
            ]
        );
        let single = |zone| [zone, 9, 0, 0].repeat(4);
        assert_eq!(session.talk().sent(0x8081, 1), [single(210)]);
        assert_eq!(session.talk().sent(0x8081, 7), [[0; 5]]);
        // Potem idą już tylko klawisze, które się zmieniły.
        let frame = keys(blue, &[(41, Rgb(9, 0, 0)), (4, Rgb(1, 2, 3))]);
        session.show_frame(Some(&frame));
        let sent = session.talk().sent(0x8081, 1);
        assert_eq!(sent[1], [1, 1, 2, 3].repeat(4));
        assert_eq!(session.talk().sent(0x8081, 6).len(), 2);
        session.show_frame(None);
        assert_eq!(session.talk().sent(0x8071, 5), [[1, 1, 0], [1, 0, 0]]);
    }

    #[test]
    fn an_older_keyboard_gets_long_packets_by_kind() {
        let fake = keyboard()
            .feature(0x8080, 0)
            .answer(0x8080, &[0], &[0, 0x51])
            .answer(0x8080, &[1, 0, 1], &[0, 87])
            .answer(0x8080, &[1, 0, 0x10], &[0, 1])
            .answer(0x8080, &[1, 0, 0x40], &[0, 2]);
        let mut session = Session::open(fake, 0xc33a).unwrap();
        // Bez cyfr po prawej i bez lamp, o których nie wiadomo, które są.
        assert_eq!(session.gadget.lamps.len(), 106 - 17 + 1);
        session.show_frame(Some(&keys(Rgb(1, 2, 3), &[])));
        assert_eq!(session.gadget.error, None);
        let sent = session.talk().sent(0x8080, 3);
        assert!(sent.iter().all(|packet| packet.len() == 60));
        assert_eq!(sent[0][..12], [0, 1, 0, 14, 4, 1, 2, 3, 5, 1, 2, 3]);
        assert_eq!(sent.last().unwrap()[..9], [0, 0x10, 0, 1, 1, 1, 2, 3, 0]);
        assert_eq!(session.talk().sent(0x8080, 5).len(), 1);
    }

    #[test]
    fn a_headset_gets_sidetone_and_equalizer_without_saving() {
        let fake = Fake::default()
            .feature(0x8300, 0)
            .answer(0x8300, &[0], &[20])
            .feature(0x8310, 2)
            .answer(0x8310, &[0], &[3, 12, 0, 0, 0])
            .answer(0x8310, &[1], &[0, 0, 80, 0, 240, 0x02, 0xd0])
            .answer(0x8310, &[2, 1], &[0, 0xfe, 3]);
        let mut session = Session::open(fake, 0x0ab5).unwrap();
        let equalizer = session.gadget.equalizer.clone().unwrap();
        assert_eq!((equalizer.low, equalizer.high), (-12, 12));
        assert_eq!(
            (&*equalizer.bands, &*equalizer.gains),
            (&[80, 240, 720][..], &[0, -2, 3][..])
        );
        session.apply(&GadgetSettings {
            managed: true,
            sidetone: Some(70),
            equalizer: Some(vec![1, -20, 0]),
            ..Default::default()
        });
        assert_eq!(session.talk().sent(0x8300, 1), [[70]]);
        assert_eq!(session.talk().sent(0x8310, 3), [[0, 1, 0xf4, 0]]);
    }

    #[test]
    fn a_headset_reads_and_changes_its_auto_off_time() {
        let fake = |version| {
            Fake::default()
                .feature(0x1f20, version)
                .answer(0x1f20, &[1], &[30])
        };
        assert_eq!(Session::open(fake(1), 0x0ac4).unwrap().gadget.sleep, None);
        let mut session = Session::open(fake(2), 0x0ac4).unwrap();
        assert_eq!(session.gadget.sleep, Some(30));
        session.apply(&GadgetSettings {
            managed: true,
            sleep: Some(5),
            ..Default::default()
        });
        assert_eq!(session.talk().sent(0x1f20, 2), [[5]]);
    }

    #[test]
    fn g602_uses_its_own_sensor_number_and_dpi_list() {
        let fake = Fake::default()
            .feature(0x0005, 0)
            .answer(0x0005, &[0], &[4])
            .answer(0x0005, &[1, 0], b"G602")
            .answer(0x0005, &[2], &[3])
            .feature(0x2201, 0)
            .answer(0x2201, &[1, 1], &[0, 250, 0, 50, 0x09, 0xc4])
            .answer(0x2201, &[2, 1], &[1, 0x03, 0x20])
            .feature(0x8070, 2)
            .answer(0x8070, &[0], &[1]);
        let mut session = Session::open(fake, 0xc537).unwrap();
        let dpi = session.gadget.dpi.clone().unwrap();
        assert_eq!((dpi.value, dpi.options[0], dpi.options[1]), (800, 250, 300));
        assert_eq!(dpi.options.last(), Some(&2500));
        assert!(session.gadget.zones.is_empty());
        session.apply(&GadgetSettings {
            managed: true,
            dpi: Some(400),
            ..Default::default()
        });
        assert_eq!(session.talk().sent(0x2201, 3), [[1, 0x01, 0x90]]);
    }

    const RED: Light = Light {
        effect: Effect::Solid,
        color: Rgb(255, 0, 0),
        period: 4000,
        level: 100,
    };

    #[test]
    fn older_lights_are_saved_after_the_program_gives_them_back() {
        let mut fake = mouse()
            .answer(0x8070, &[0], &[2, 0, 0, 0, 1])
            .answer(0x8070, &[14, 0, 1], &[0, 1, 255, 0, 0])
            .answer(0x8070, &[14, 1, 1], &[1, 2, 255, 0, 0]);
        fake.features.retain(|(id, _)| *id != 0x8100);
        let mut session = Session::open(fake, 0xc336).unwrap();
        assert!(session.gadget.stores_light);
        assert_eq!(session.gadget.stored_light, Some(RED));
        assert!(session.talk().sent(0x8070, 3).is_empty());
        session.store_light(RED).unwrap();
        let fake = session.talk();
        assert_eq!(fake.sent(0x8070, 8), [[0, 0], [0, 0]]);
        let places: Vec<_> = fake.sent(0x8070, 3).iter().map(|p| p[12]).collect();
        assert_eq!(places, [1, 1]);
        // Urządzenie nadal pamięta czerwony, więc inny kolor to błąd zapisu.
        let blue = Light {
            color: Rgb(0, 0, 255),
            ..RED
        };
        assert!(session.store_light(blue).is_err());
    }

    #[test]
    fn newer_lights_are_saved_only_where_the_zone_can_keep_them() {
        let keyboard = |persistent| {
            Fake::default()
                .feature(0x0005, 0)
                .answer(0x0005, &[2], &[0])
                .feature(0x8071, 1)
                .answer(0x8071, &[0, 0xff, 0xff], &[0xff, 0xff, 1])
                .answer(0x8071, &[0, 0, 0xff], &[0, 0xff, 0, 1, 1, 0, persistent])
                .answer(0x8071, &[0, 0, 0], &[0, 0, 0, 1])
        };
        let mut session = Session::open(keyboard(0), 0xc33e).unwrap();
        assert!(session.store_light(RED).is_err());
        assert!(session.talk().sent(0x8071, 1).is_empty());
        let mut session = Session::open(keyboard(1), 0xc33e).unwrap();
        session.store_light(RED).unwrap();
        let fake = session.talk();
        assert_eq!(fake.sent(0x8071, 5), [[1, 1, 0], [1, 0, 0]]);
        assert_eq!(fake.sent(0x8071, 1)[0][12], 3);
    }

    #[test]
    fn a_device_with_profiles_never_gets_a_saved_zone_effect() {
        let mut session = Session::open(mouse(), 0xc08b).unwrap();
        assert!(!session.gadget.stores_light);
        assert!(session.store_light(RED).is_err());
        assert!(session.talk().sent(0x8070, 3).is_empty());
    }

    #[test]
    fn the_program_repeats_the_profile_when_it_takes_a_mouse_over() {
        let fake = mouse()
            .feature(0x8110, 0)
            .answer(0x8110, &[0], &[6])
            .answer(0x8110, &[3], &[1, 2, 3, 4, 5, 0]);
        let mut session = Session::open(fake, 0xc08b).unwrap();
        session.gadget.onboard = Some(lifengine_core::onboard::Onboard {
            profiles: vec![lifengine_core::onboard::Stored {
                on: true,
                rate: 500,
                dpi: [800, 0, 0, 0, 0],
                light: Some(RED),
                ..Default::default()
            }],
            ..Default::default()
        });
        let mut wanted = GadgetSettings {
            managed: true,
            ..Default::default()
        };
        // Bez przejętych przycisków mysz działa sama i niczego nie wysyłamy.
        session.apply(&wanted);
        assert!(session.talk().sent(0x2201, 3).is_empty());
        wanted.bind(0, 3, false, Some(Action::Shift));
        session.apply(&wanted);
        assert_eq!(session.talk().sent(0x2201, 3), [[0, 0x03, 0x20]]);
        assert_eq!(session.talk().sent(0x8060, 2), [[2]]);
        assert_eq!(session.talk().sent(0x8070, 3).len(), 2);
    }
}
