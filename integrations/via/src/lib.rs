//! QmkNGine: klawiatury z QMK, które rozmawiają przez VIA albo Vial. Modelu nie
//! ma na żadnej liście, więc klawiatura sama mówi, co potrafi.

mod art;
mod axes;
mod board;
mod feature;
mod keychron;
mod native;
mod radio;
mod rates;
mod standard;

use std::collections::BTreeSet;
use std::sync::{Arc, Mutex, PoisonError};

use ngine_core::{
    adapters::{HardwareSnapshot, UsbDescription},
    layout::{Element, split_link},
    lit, pairs,
    protocols::qmk::{self, presence},
    t,
};
use ngine_ui::{
    DetectedDevice, DeviceKind, DirectLights, Integration, RgbSupport,
    catalogue::{Listed, Support},
    device_panel::Device,
    icons::Icon,
    service,
};

use board::{Board, Knowledge};

pub const INTEGRATION: Integration = Integration {
    catalogue,
    id: "via",
    name: "QmkNGine",
    vendor: "QMK, VIA, Vial",
    icon: Icon::Keyboard,
    accent: 0x5fb3ff,
    description: || t!("via.summary"),
    devices: &[DeviceKind::Keyboard],
    detect: |scan| {
        let keyboards = keyboards(scan);
        ngine_core::analog::register(
            INTEGRATION.id,
            keyboards.iter().filter_map(|board| {
                if board.radio.is_some() || board.stock.is_some() {
                    return None;
                }
                let source = keychron::axes::source(&board.board)
                    .or_else(|| native::mad_axes(&board.board))?;
                Some((board.board.usb.id.clone(), source))
            }),
        );
        keyboards.iter().map(Found::detected).collect()
    },
    controls: Some(|_| connected().into_iter().map(|p| p.device).collect()),
    mount: |tab, _, cx| service::probe_panel(&INTEGRATION, connected, tab, cx),
    startup: None,
    rgb: Some(RgbSupport::Direct(open_lights)),
    input_profiles: cfg!(windows),
    game_events: false,
    sound: None,
    settings: None,
    batteries: None,
    artwork: art::ALL,
    background: None,
    isolated: || false,
};

/// Klawiatury innych integracji. Mają już swoją stronę w hubie.
const OWNERS: [&Integration; 4] = [
    // ATK A87 Ultra ma tę samą stronę FF60 co QMK.
    &aim::INTEGRATION,
    &nubi::INTEGRATION,
    &dark::INTEGRATION,
    &genesis::INTEGRATION,
];

/// Marki, z którymi rozmawiają własne integracje, także gdy interfejs o tym
/// samym numerze znaczy u nich coś innego.
const OTHER_BRANDS: [u16; 14] = [
    0x03f0, 0x046d, 0x0951, 0x0b05, 0x0db0, 0x1038, 0x1044, 0x10f5, 0x1462, 0x1532, 0x1b1c, 0x1e7d,
    0x2516, 0x31e3,
];

pub fn usb_models() -> impl Iterator<Item = ngine_ui::catalogue::UsbModel> {
    use ngine_ui::catalogue::{Qualifier, UsbModel};
    native::IDS
        .iter()
        .map(|&(vid, pid, _, name)| {
            let usb = UsbModel::new(vid, pid);
            name.map_or(usb, |text| usb.matching(Qualifier::Product(text)))
        })
        .chain([
            UsbModel::new(0x7470, 0x0002),
            UsbModel::new(0x3434, 0x0a30),
            UsbModel::new(0x3434, 0xd030),
            UsbModel::new(0x3434, 0xd028),
            UsbModel::new(0x3434, 0x1260),
        ])
        .chain(keychron::models().map(|(pid, _)| UsbModel::new(0x3434, pid)))
        .chain(feature::models().map(|(vid, pid, _)| UsbModel::new(vid, pid)))
}

const KEYCHRON: u16 = 0x3434;
const K3_MAX: &str = "Keychron K3 Max ANSI RGB";
const Q6_ULTRA: &str = "Keychron Q6 Ultra 8K";

pub fn catalogue() -> Vec<Listed> {
    let device = |name: &str| Listed::unchecked(DeviceKind::Keyboard, name, true);
    let mut list = vec![
        device("Vial"),
        device("VIA"),
        device("Anvil Native").usb(0x7470, 0x0002),
    ];
    for pid in [0x0a30, 0xd030] {
        list.push(device(K3_MAX).usb(0x3434, pid));
    }
    for pid in [0x1260, 0xd028] {
        list.push(Listed::new(DeviceKind::Keyboard, Q6_ULTRA, Support::Checked).usb(0x3434, pid));
    }
    list.extend(native::models().map(|(vid, pid, name)| device(name).usb(vid, pid)));
    list.extend(keychron::models().map(|(pid, model)| device(model.name).usb(0x3434, pid)));
    list.extend(feature::models().map(|(vid, pid, name)| device(name).usb(vid, pid)));
    list
}

fn keychron_name(pid: u16) -> Option<&'static str> {
    match pid {
        0x0a30 => Some(K3_MAX),
        0x1260 => Some(Q6_ULTRA),
        _ => keychron::model(pid).map(|model| model.name),
    }
}

/// Hub po tym dopisku poznaje, że to ta sama klawiatura co na kablu.
fn over_radio(model: &str) -> String {
    format!("{model} (2.4 GHz)")
}

struct Found {
    board: Board,
    name: String,
    stock: Option<feature::Device>,
    /// Tylko dla odbiornika Keychron.
    radio: Option<pairs::Radio>,
    /// Kiedyś okazało się, że ma diody.
    is_lit: bool,
}

impl Found {
    fn new(device: &UsbDescription) -> Self {
        let name = match device.product.trim() {
            "" => "QMK",
            product => product,
        };
        let board = Board {
            usb: device.usb.clone(),
            has_vial_mark: device.serial.contains(qmk::SERIAL_MARK),
        };
        // The firmware product string can be just "QMK" or "GMMK".
        // Use the catalogue label without changing the selected protocol.
        let name = match (device.usb.vid, device.usb.pid) {
            (0x372e, 0x106c) => "AULA 8K",
            (0x3554, 0xfa09) => "AULA 2.4 GHz",
            (0x320f, _) => feature::Device::for_usb(&device.usb).map_or(name, |d| d.title()),
            (KEYCHRON, pid) if let Some(name) = keychron_name(pid) => name,
            // A shared receiver alone does not identify a keyboard.
            // The non-Vial probe validates 3434:0a30 in identify_k3.
            (0x3434, 0xd030)
                if !board.has_vial_mark && matches!(board.knowledge(), Knowledge::Profile(_)) =>
            {
                K3_MAX
            }
            _ => native::title(&device.usb).unwrap_or(name),
        };
        let behind = match board.knowledge() {
            Knowledge::Profile(profile) => profile.behind,
            _ => None,
        };
        // Nowsze odbiorniki same mówią, jaka klawiatura się przez nie łączy.
        let name = match behind {
            Some((KEYCHRON, pid)) => keychron_name(pid).map(over_radio),
            _ => None,
        }
        .unwrap_or_else(|| name.into());
        Self {
            stock: None,
            is_lit: false,
            radio: qmk::is_receiver(device.usb.vid, device.usb.pid).then(pairs::Radio::default),
            board,
            name,
        }
    }

    /// Klawiatura, która może się łączyć przez odbiornik tej samej marki.
    fn is_wired_keychron(&self) -> bool {
        self.radio.is_none() && self.board.usb.vid == KEYCHRON
    }

    fn unit(&self) -> pairs::Unit<'_> {
        pairs::Unit {
            id: &self.board.usb.id,
            model: &self.name,
        }
    }

    fn lit_unit(&self) -> lit::Unit<'_> {
        // Inne klawiatury QMK miewają nazwy wspólne dla wielu modeli.
        let is_model = self.board.usb.vid == KEYCHRON;
        lit::Unit {
            id: &self.board.usb.id,
            model: is_model.then(|| split_link(&self.name).0),
            has_lights: match self.board.knowledge() {
                Knowledge::Profile(profile) => Some(profile.shape.is_some()),
                _ => None,
            },
        }
    }

    fn note(&self) -> String {
        let is_unpaired = self.radio.as_ref().is_some_and(|r| r.model.is_none());
        if is_unpaired && !matches!(self.board.knowledge(), Knowledge::Profile(_)) {
            return t!("via.receiver.unpaired").into();
        }
        String::new()
    }

    fn detected(&self) -> DetectedDevice {
        // Do rozmowy wiadomo tylko, że Vial zwykle ma diody RGB, i to, co
        // zapamiętaliśmy z poprzednich uruchomień.
        let shared_rgb = match self.board.knowledge() {
            Knowledge::Profile(profile) => profile.shape.is_some(),
            Knowledge::Nothing => self.board.has_vial_mark || self.is_lit,
            Knowledge::NotQmk => false,
        };
        DetectedDevice {
            kind: DeviceKind::Keyboard,
            name: self.name.clone(),
            instance: Some(self.board.usb.id.clone()),
            shared_rgb: self.stock.is_none() && shared_rgb,
        }
    }

    fn device(self) -> Device {
        let note = self.note();
        if let Some(stock) = self.stock {
            return Device {
                lights: None,
                note: String::new(),
                kind: DeviceKind::Keyboard,
                name: self.name,
                instance: self.board.usb.id.clone(),
                connection: Some(Arc::new(stock)),
            };
        }
        let lights = match self.board.knowledge() {
            Knowledge::Profile(profile) => profile.shape.clone().map(Into::into),
            _ => None,
        };
        Device {
            lights,
            note,
            kind: DeviceKind::Keyboard,
            name: self.name,
            instance: self.board.usb.id.clone(),
            connection: Some(Arc::new(self.board)),
        }
    }
}

/// Opisy Windows, bez otwierania urządzeń.
fn keyboards(scan: &HardwareSnapshot) -> Vec<Found> {
    let raw_hid = presence::raw_hid_instances();
    let mut found = choose(scan.usb_descriptions(), &raw_hid, &owned(scan));
    name_receivers(&mut found, |radios, cables| {
        pairs::settle(Element::Keyboard, radios, cables)
    });
    let units: Vec<_> = found.iter().map(Found::lit_unit).collect();
    let known = lit::settle(&units);
    for (found, is_lit) in found.iter_mut().zip(known) {
        found.is_lit = is_lit;
    }
    found
}

/// Odbiornik przedstawia się tylko własną nazwą, więc model klawiatury bierzemy
/// z zapamiętanej pary. Dopisek o łączu pozwala hubowi zostawić samą klawiaturę
/// na kablu.
fn name_receivers(
    found: &mut [Found],
    settle: impl FnOnce(&[&str], &[pairs::Unit]) -> Vec<pairs::Radio>,
) {
    let radios: Vec<_> = found.iter().filter(|f| f.radio.is_some()).collect();
    let radios: Vec<_> = radios.iter().map(|f| f.board.usb.id.as_str()).collect();
    let cables = found.iter().filter(|f| f.is_wired_keychron());
    let cables: Vec<_> = cables.map(Found::unit).collect();
    let known = settle(&radios, &cables);
    let receivers = found.iter_mut().filter(|f| f.radio.is_some());
    for (receiver, radio) in receivers.zip(known) {
        if let Some(model) = &radio.model {
            receiver.name = over_radio(model);
        }
        receiver.radio = Some(radio);
    }
}

fn choose(devices: &[UsbDescription], raw_hid: &[String], owned: &BTreeSet<String>) -> Vec<Found> {
    devices
        .iter()
        .filter(|device| {
            (native::matches(device)
                || (native::title(&device.usb).is_none() && raw_hid.contains(&device.usb.id))
                || feature::Device::for_usb(&device.usb).is_some())
                && !owned.contains(&device.usb.id)
                && !OTHER_BRANDS.contains(&device.usb.vid)
        })
        .map(|device| {
            let mut found = Found::new(device);
            if !found.board.has_vial_mark
                && !raw_hid.contains(&device.usb.id)
                && let Some(stock) = feature::Device::for_usb(&device.usb)
            {
                found.name = stock.title().into();
                found.stock = Some(stock);
            }
            found
        })
        .filter(|found| {
            let is_other = matches!(found.board.knowledge(), Knowledge::NotQmk);
            // Nowszy Vial, którego jeszcze nie znamy, zostaje na liście.
            found.stock.is_some() || !is_other || found.board.has_vial_mark
        })
        .collect()
}

fn owned(scan: &HardwareSnapshot) -> BTreeSet<String> {
    OWNERS
        .iter()
        .flat_map(|owner| (owner.detect)(scan))
        .filter_map(|device| device.instance)
        .collect()
}

/// The host de-duplicates these initial reads and refreshes the panel.
fn connected() -> Vec<service::Probe> {
    let found = keyboards(&HardwareSnapshot::default());
    let mut check = PairCheck::find(&found);
    found
        .into_iter()
        // Klawiatura na kablu ma już swoją stronę.
        .filter(|found| found.radio.as_ref().is_none_or(|radio| !radio.is_idle))
        .map(|found| {
            let is_new = found.stock.is_none()
                && native::title(&found.board.usb).is_none()
                && matches!(found.board.knowledge(), Knowledge::Nothing);
            let board = is_new.then(|| found.board.clone());
            let check = check.take_if(|check| check.cable.usb.id == found.board.usb.id);
            let initialize = (board.is_some() || check.is_some()).then(|| {
                Box::new(move || {
                    if let Some(board) = board {
                        let _ = board.profile();
                    }
                    if let Some(check) = check {
                        check.run();
                    }
                }) as Box<dyn FnOnce() + Send>
            });
            service::Probe {
                device: found.device(),
                initialize,
            }
        })
        .collect()
}

/// Jedno pytanie do odbiornika, gdy jedyna klawiatura jest na kablu. Nowsze
/// odbiorniki same mówią, z czym je sparowano. Przy pozostałych cisza potwierdza
/// parę, a odpowiedź znaczy, że łączy się przez nie inna klawiatura.
struct PairCheck {
    radio: Board,
    cable: Board,
    model: String,
}

/// Pary zapytane od uruchomienia programu.
static ASKED: Mutex<BTreeSet<(String, String)>> = Mutex::new(BTreeSet::new());

impl PairCheck {
    fn find(found: &[Found]) -> Option<Self> {
        let mut radios = found.iter().filter(|f| f.radio.is_some());
        let mut cables = found.iter().filter(|f| f.is_wired_keychron());
        let (radio, cable) = (radios.next()?, cables.next()?);
        if radios.next().is_some() || cables.next().is_some() {
            return None;
        }
        // Milczący odbiornik blokuje rozmowę na pół sekundy, więc raz wystarczy.
        let check = Self {
            radio: radio.board.clone(),
            cable: cable.board.clone(),
            model: cable.name.clone(),
        };
        let mut asked = ASKED.lock().unwrap_or_else(PoisonError::into_inner);
        asked.insert(check.ids()).then_some(check)
    }

    fn ids(&self) -> (String, String) {
        (self.radio.usb.id.clone(), self.cable.usb.id.clone())
    }

    fn run(self) {
        let radio = &self.radio.usb.id;
        let cable = pairs::Unit {
            id: &self.cable.usb.id,
            model: &self.model,
        };
        match self.radio.is_paired_with(&self.cable.usb) {
            Some(true) => return pairs::confirmed(Element::Keyboard, radio, cable),
            Some(false) => return pairs::answered(radio, &self.model),
            None => {}
        }
        // Tuż po przełączeniu klawiatury na odbiornik system pokazuje jeszcze
        // kabel. Bez jej odpowiedzi na kablu nie ma więc wniosku.
        match (self.radio.answers(), self.cable.answers()) {
            (Some(true), Some(true)) => pairs::answered(radio, &self.model),
            (Some(false), Some(true)) => pairs::silent(Element::Keyboard, radio, cable),
            _ => {
                let mut asked = ASKED.lock().unwrap_or_else(PoisonError::into_inner);
                asked.remove(&self.ids());
            }
        }
    }
}

fn open_lights(instance: &str) -> Option<DirectLights> {
    let found = keyboards(&HardwareSnapshot::default());
    let found = found.iter().find(|found| found.board.usb.id == instance)?;
    if found.stock.is_some() {
        return None;
    }
    let (shape, output) = found.board.open_lights()?;
    Some(DirectLights {
        element: Element::Keyboard,
        shape,
        output,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use ngine_core::adapters::UsbInstance;

    fn usb(product: &str, serial: &str) -> UsbDescription {
        UsbDescription {
            usb: UsbInstance {
                vid: 0x4b42,
                pid: 0x6067,
                id: format!("test {product} {serial}"),
            },
            product: product.into(),
            serial: serial.into(),
        }
    }

    #[test]
    fn glorious_qmk_keeps_the_via_route_and_stock_never_auto_probes() {
        let mut candidate = usb("GMMK", "");
        candidate.usb.vid = 0x320f;
        candidate.usb.pid = 0x5044;
        let raw = [candidate.usb.id.clone()];
        let devices = [candidate];
        let stock = choose(&devices, &[], &BTreeSet::new());
        assert!(stock[0].stock.is_some());
        assert!(!stock[0].detected().shared_rgb);
        let qmk = choose(&devices, &raw, &BTreeSet::new());
        assert!(qmk[0].stock.is_none());
        assert_eq!(qmk[0].name, "Glorious GMMK Pro");
        assert_eq!(qmk[0].name, stock[0].name);
    }

    #[test]
    fn known_wired_boards_keep_their_catalogue_titles_on_generic_firmware() {
        for (vid, pid, title) in [
            (0x3434, 0x0a30, K3_MAX),
            (0x3434, 0x0b10, "Keychron Q1 HE"),
            (0x3434, 0x0e40, "Keychron K4 HE"),
            (0x3434, 0xd030, "Receiver"),
            (0x3434, 0xffff, "Receiver"),
            (0x320f, 0x5045, "Glorious GMMK 2 65%"),
            (0x320f, 0x504b, "Glorious GMMK 2 96%"),
        ] {
            let mut candidate = usb("Receiver", "");
            candidate.usb.vid = vid;
            candidate.usb.pid = pid;
            let found = Found::new(&candidate);
            assert_eq!(found.detected().name, title);
            let shown = found.device();
            assert_eq!(shown.name, title);
            assert_eq!(shown.instance, candidate.usb.id);
        }
    }

    fn keychron(pid: u16, product: &str) -> Found {
        let mut device = usb(product, "");
        (device.usb.vid, device.usb.pid) = (KEYCHRON, pid);
        Found::new(&device)
    }

    #[test]
    fn a_receiver_is_named_after_its_keyboard() {
        let mut found = vec![
            keychron(0xd028, "Keychron Ultra-Link 8K"),
            keychron(0x1260, "Keychron Q6 Ultra 8K"),
            Found::new(&usb("KBD67", "vial:f64c2b3c")),
        ];
        assert_eq!(found[0].note(), t!("via.receiver.unpaired"));
        let receiver = found[0].board.usb.id.clone();
        name_receivers(&mut found, |radios, cables| {
            assert_eq!(radios, [receiver.as_str()]);
            let models: Vec<_> = cables.iter().map(|cable| cable.model).collect();
            assert_eq!(models, ["Keychron Q6 Ultra 8K"]);
            vec![pairs::Radio {
                model: Some(cables[0].model.into()),
                is_idle: true,
            }]
        });
        assert_eq!(found[0].name, "Keychron Q6 Ultra 8K (2.4 GHz)");
        assert!(found[0].note().is_empty() && found[1].note().is_empty());
        assert_eq!(split_link(&found[0].name).0, found[1].name);
        // Diody poznane na kablu działają też za odbiornikiem.
        let models: Vec<_> = found.iter().map(|found| found.lit_unit().model).collect();
        assert_eq!(models, [Some(Q6_ULTRA), Some(Q6_ULTRA), None]);
    }

    #[test]
    fn a_receiver_is_asked_once_and_only_beside_one_keyboard() {
        let receiver = || keychron(0xd028, "asked once");
        let cable = |name| keychron(0x1260, name);
        assert!(PairCheck::find(&[receiver()]).is_none());
        assert!(PairCheck::find(&[receiver(), cable("a"), cable("b")]).is_none());
        let pair = [receiver(), cable("a")];
        let check = PairCheck::find(&pair).unwrap();
        assert_eq!(check.model, Q6_ULTRA);
        assert_eq!(check.cable.usb.id, pair[1].board.usb.id);
        assert!(PairCheck::find(&pair).is_none());
    }

    /// Wynik zależy od podłączonego sprzętu. Plik z parami trafia do katalogu
    /// ze zmiennej LOCALAPPDATA.
    #[test]
    #[ignore = "Rozmawia z podłączoną klawiaturą Keychron"]
    fn physical_receiver_and_cable() {
        let show = |title: &str| {
            for found in keyboards(&HardwareSnapshot::default()) {
                eprintln!("{title}: {} {:?}", found.name, found.radio);
            }
        };
        show("skan");
        for probe in connected() {
            eprintln!("strona: {} | {}", probe.device.name, probe.device.note);
            if let Some(initialize) = probe.initialize {
                initialize();
            }
        }
        show("po rozmowie");
        for found in keyboards(&HardwareSnapshot::default()) {
            let board = &found.board;
            eprintln!("odpowiada: {} {:?}", found.name, board.answers());
            eprintln!("odpytywanie: {:?}", board.rates());
        }
    }

    #[test]
    #[ignore = "Zmienia na chwilę odpytywanie podłączonej klawiatury Keychron"]
    fn physical_polling_rate_changes_and_returns() {
        use ngine_core::device::{Connection, Value};
        let found = keyboards(&HardwareSnapshot::default());
        let mut tried = 0;
        for found in found.iter().filter(|f| f.board.answers() == Some(true)) {
            let board = &found.board;
            for setting in rates::SETTINGS {
                let before = board.read().unwrap();
                let Some(now) = before.number(setting) else {
                    continue;
                };
                let other = if now == 500 { 1000 } else { 500 };
                let mut after = before.clone();
                assert!(after.set(setting, Value::Number(other)));
                let changed = board.write(&before, &after);
                // Najpierw wraca stara wartość, dopiero potem ocena.
                let current = board.read().unwrap();
                let back = board.write(&current, &before);
                eprintln!("{} {setting:?}: {now} -> {other} -> {now}", found.name);
                assert_eq!(changed.unwrap().number(setting), Some(other));
                assert_eq!(back.unwrap().number(setting), Some(now));
                tried += 1;
            }
        }
        assert!(tried > 0, "żadna klawiatura nie odpowiada");
    }

    #[test]
    fn before_the_first_talk_only_vial_is_offered_shared_lights() {
        let vial = Found::new(&usb("KBD67", "vial:f64c2b3c"));
        assert!(vial.detected().shared_rgb);
        let via = Found::new(&usb(" ", ""));
        assert!(!via.detected().shared_rgb);
        assert_eq!(via.name, "QMK");
        let seen = Found {
            is_lit: true,
            ..Found::new(&usb(" ", ""))
        };
        assert!(seen.detected().shared_rgb);
        assert!(via.device().lights.is_none());
    }

    #[test]
    fn keyboards_of_other_integrations_are_left_to_them() {
        let mut brand = usb("Razer", "");
        brand.usb.vid = 0x1532;
        let devices = [usb("Mine", ""), usb("Nubi", ""), usb("Mouse", ""), brand];
        let id = |n: usize| devices[n].usb.id.clone();
        let raw_hid = [id(0), id(1), id(3)];
        let found = choose(&devices, &raw_hid, &BTreeSet::from([id(1)]));
        let names: Vec<_> = found.iter().map(|found| found.name.as_str()).collect();
        assert_eq!(names, ["Mine"]);
    }

    #[test]
    fn shared_lights_and_the_page_use_the_same_name() {
        let device = usb("KBD67", "vial:f64c2b3c");
        let detected = Found::new(&device).detected();
        let shown = Found::new(&device).device();
        assert_eq!(
            (detected.name, detected.instance),
            (shown.name, Some(shown.instance))
        );
    }
}
