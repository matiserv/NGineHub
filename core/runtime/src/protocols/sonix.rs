//! Klawiatury na platformie SONiX z konfiguratorem w przeglądarce.
//! Opis bajtów i źródła są w docs/protocols/sonix.md.
//!
//! Ten sam identyfikator USB nosi nawet kilkadziesiąt marek. Model wybiera więc
//! dokładna nazwa USB, a zapis poprzedza poprawna odpowiedź klawiatury.

mod functions;
mod keymap;
mod layout;
mod link;
mod live;
mod macros;
mod radio;
mod settings;

use std::sync::{Mutex, MutexGuard};

use crate::device::{Connection, Error, Setting, Settings};
use crate::hid::{self, HidDevice};
use crate::lights::{Output, Shape};
pub use layout::Layout;
use link::{Info, Keyboard, Port};

/// Strony HID, na których konfigurator producenta szuka tych klawiatur.
const USAGE_PAGES: [u16; 6] = [0xff68, 0xff80, 0xff60, 0xff00, 0xff01, 0xff1b];

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Link {
    Cable,
    /// Odbiornik 2,4 GHz. Klawiatura może za nim spać.
    Receiver,
}

#[derive(Clone, Copy, Debug)]
pub struct Model {
    pub name: &'static str,
    pub vid: u16,
    pub pid: u16,
    /// Dokładne nazwy produktu USB, pod którymi występuje ten model.
    pub usb_names: &'static [&'static str],
    pub layout: Layout,
    pub link: Link,
    /// Największy punkt zadziałania przełączników magnetycznych, w setnych
    /// częściach milimetra. `None` oznacza zwykłe przełączniki.
    pub magnetic: Option<u32>,
    pub white_only: bool,
    /// Najwyższy stopień jasności i tempa efektu.
    pub light_levels: u32,
    /// Regulowane opóźnienie styków, w stopniach od 1 do 5.
    pub key_delay: bool,
    /// Makra w pamięci klawiatury.
    pub macros: bool,
    /// Mod-Tap i Toggle, a z przełącznikami magnetycznymi także DKS.
    pub key_functions: bool,
}

impl Model {
    /// Cechy większości klawiatur. Katalog marki podaje tylko różnice.
    pub const KEYBOARD: Self = Self {
        name: "",
        vid: 0x0c45,
        pid: 0,
        usb_names: &[],
        layout: Layout::PERCENT_65,
        link: Link::Cable,
        magnetic: None,
        white_only: false,
        light_levels: 5,
        key_delay: false,
        macros: false,
        key_functions: false,
    };

    /// Biała klawiatura nie pokaże koloru.
    pub fn takes_live_colours(&self) -> bool {
        !self.white_only
    }

    pub fn find(
        models: &'static [Self],
        vid: u16,
        pid: u16,
        usb_name: &str,
    ) -> Option<&'static Self> {
        models.iter().find(|model| {
            model.vid == vid && model.pid == pid && model.usb_names.contains(&usb_name)
        })
    }
}

/// Pytanie i odpowiedź tworzą parę, także przy dwóch otwartych panelach
/// i podczas animacji. Uśpiona klawiatura za odbiornikiem nie zatrzymuje tej
/// na kablu, bo mają osobne kolejki.
fn turn(link: Link) -> MutexGuard<'static, ()> {
    static CABLE: Mutex<()> = Mutex::new(());
    static RECEIVER: Mutex<()> = Mutex::new(());
    let bus = match link {
        Link::Cable => &CABLE,
        Link::Receiver => &RECEIVER,
    };
    bus.lock().unwrap_or_else(|poisoned| poisoned.into_inner())
}

/// Jeden egzemplarz klawiatury wskazany kluczem USB.
pub struct SonixKeyboard {
    model: &'static Model,
    instance: String,
}

impl SonixKeyboard {
    pub fn new(model: &'static Model, instance: String) -> Self {
        Self { model, instance }
    }

    fn talk<T>(
        &self,
        action: impl FnOnce(&mut Keyboard<HidPort>, Info) -> Result<T, Error>,
    ) -> Result<T, Error> {
        let _turn = turn(self.model.link);
        let (mut keyboard, info) = self.open(Keyboard::identify)?;
        action(&mut keyboard, info)
    }

    /// Otwiera klawiaturę do wysyłania kolorów na żywo. Kolejność stref klatki
    /// podaje `Layout::shape`. Samo otwarcie niczego nie zmienia. Za odbiornikiem
    /// klawiatura może spać, więc tam pierwsze pytanie idzie dopiero z klatką.
    pub fn live(&self) -> Result<Box<dyn Output>, Error> {
        if !self.model.takes_live_colours() {
            return Err(Error::Unavailable);
        }
        if self.model.link == Link::Receiver {
            let keyboard = Self::new(self.model, self.instance.clone());
            let open = move || keyboard.open(Keyboard::identify_quickly);
            return Ok(Box::new(radio::Radio::new(open, self.model.layout)));
        }
        let _turn = turn(Link::Cable);
        let (keyboard, _) = self.open(Keyboard::identify)?;
        Ok(Box::new(live::Live::new(keyboard, self.model.layout)))
    }

    /// Otwiera pierwszą kolekcję, która odpowie na pytanie o urządzenie.
    fn open(
        &self,
        identify: impl Fn(&mut Keyboard<HidPort>) -> Result<Info, Error>,
    ) -> Result<(Keyboard<HidPort>, Info), Error> {
        let collections =
            hid::instance_collections(self.model.vid, self.model.pid, &self.instance)?;
        let mut failure = Error::Unavailable;
        for page in USAGE_PAGES {
            for info in collections.iter().filter(|c| c.usage_page() == page) {
                let Some(device) = info
                    .path()
                    .to_str()
                    .ok()
                    .and_then(|p| hid::open_instance_path(p, &self.instance).ok())
                else {
                    continue;
                };
                let mut keyboard = Keyboard::new(HidPort(device));
                match identify(&mut keyboard) {
                    Ok(info) => return Ok((keyboard, info)),
                    Err(error) => failure = error,
                }
            }
        }
        Err(failure)
    }

    fn read_all(&self, keyboard: &mut Keyboard<HidPort>, info: Info) -> Result<Settings, Error> {
        let memory = settings::Memory::read(self.model, keyboard)?;
        Ok(memory.describe(self.model, info))
    }
}

impl Connection for SonixKeyboard {
    fn keyboard_shape(&self) -> Option<Shape> {
        Some(self.model.layout.shape())
    }

    fn read(&self) -> Result<Settings, Error> {
        self.talk(|keyboard, info| self.read_all(keyboard, info))
    }

    fn write(&self, before: &Settings, after: &Settings) -> Result<Settings, Error> {
        self.talk(|keyboard, info| settings::save(self.model, keyboard, info, before, after))
    }

    fn reshape_from(&self, stored: &Settings, changed: Setting, draft: Settings) -> Settings {
        settings::reshape(self.model, stored, changed, draft)
    }

    fn select_profile(&self, number: u8) -> Result<Settings, Error> {
        self.talk(|keyboard, info| {
            if !(1..=info.profiles).contains(&number) {
                return Err(Error::UnexpectedReply);
            }
            keyboard.select_profile(number)?;
            let info = keyboard.identify()?;
            self.read_all(keyboard, info)
        })
    }

    fn restore_factory(&self) -> Result<Settings, Error> {
        self.talk(|keyboard, _| {
            keyboard.restore_factory()?;
            let info = keyboard.identify()?;
            self.read_all(keyboard, info)
        })
    }
}

struct HidPort(HidDevice);

impl Port for HidPort {
    fn send(&mut self, packet: &[u8]) -> Result<(), Error> {
        // Raport bez numeru zaczyna się w hidapi od dodatkowego zera.
        let report = [&[0], packet].concat();
        hid::send(&self.0, &report, false).map_err(|_| Error::Unavailable)
    }

    fn receive(&mut self, wait_ms: i32) -> Result<Option<Vec<u8>>, Error> {
        let mut report = [0; 64];
        let length = self
            .0
            .read_timeout(&mut report, wait_ms)
            .map_err(|_| Error::Unavailable)?;
        Ok((length > 0).then(|| report[..length].to_vec()))
    }
}
