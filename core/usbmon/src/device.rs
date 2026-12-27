//! Urządzenie USB widziane przez sysfs. Niczego nie otwieramy i o nic nie
//! pytamy samego urządzenia: wszystkie wartości jądro ma już w pamięci.
//!
//! Adres USB po odłączeniu może dostać ktoś inny, a dwa takie same urządzenia
//! mają te same numery VID i PID. Tożsamością połączenia jest więc otwarty
//! katalog urządzenia. Jądro usuwa go przy odłączeniu, a dla następnego
//! urządzenia w tym samym gnieździe tworzy nowy.

use std::ffi::CStr;
use std::fs::{self, File};
use std::io::{self, Read};
use std::os::fd::{AsRawFd, FromRawFd, OwnedFd};
use std::path::{Path, PathBuf};

use crate::reports::{self, Inputs, Reports};

pub const DEVICES: &str = "/sys/bus/usb/devices";
pub const HIDRAW: &str = "/sys/class/hidraw";
/// Tyle adresów ma magistrala USB.
pub const LAST_ADDRESS: u8 = 127;
const HID: u8 = 3;
const VENDOR: u8 = 0xff;

/// Zostaje przy przejściu przez wiersz poleceń: do porównania, nie do
/// szukania.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Model {
    pub vid: u16,
    pub pid: u16,
    pub revision: u16,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Endpoint {
    pub address: u8,
    /// 0 sterujący, 1 izochroniczny, 2 zbiorczy, 3 przerwaniowy.
    pub transfer: u8,
}

#[derive(Debug, Default)]
pub struct Interface {
    pub number: u8,
    pub class: u8,
    pub subclass: u8,
    pub protocol: u8,
    pub endpoints: Vec<Endpoint>,
    /// Opis raportów HID. Pusty, gdy interfejsu nie obsługuje sterownik HID.
    pub descriptor: Vec<u8>,
    /// `None`, gdy opisu nie ma, nie jest cały albo go nie rozumiemy.
    pub reports: Option<Reports>,
    /// Urządzenia za odbiornikiem, które jądro pokazuje osobno.
    pub behind: Vec<String>,
}

impl Interface {
    fn is_boot(&self) -> bool {
        self.class == HID && self.subclass == 1 && matches!(self.protocol, 1 | 2)
    }

    pub fn inputs(&self) -> Inputs {
        let reports = self.reports.as_ref();
        reports.map_or(Inputs::LengthOnly, |reports| reports.inputs(self.is_boot()))
    }

    /// Zapis do pamięci masowej, drukarki albo karty SIM to dane użytkownika,
    /// a do klucza FIDO część logowania.
    pub fn takes_commands(&self) -> bool {
        match self.class {
            // Parser odrzuca m.in. każdą kolekcję klucza FIDO.
            HID => self.reports.is_some(),
            VENDOR => true,
            _ => false,
        }
    }
}

#[derive(Debug)]
pub struct Device {
    folder: File,
    /// Droga przez huby, np. `1-3.2`. Zarazem nazwa katalogu.
    pub port: String,
    pub bus: u16,
    pub address: u8,
    pub model: Model,
    pub interfaces: Vec<Interface>,
    /// Opis urządzenia i działającej konfiguracji, takie jak na kablu. Puste,
    /// gdy jądro ich nie podało.
    pub identity: Vec<u8>,
    pub configuration: Vec<u8>,
}

impl Device {
    /// `devices` to `/sys/bus/usb/devices`, a w testach drzewo na niby.
    pub fn open(devices: &Path, port: &str) -> io::Result<Self> {
        if !is_port(port) {
            return Err(io::ErrorKind::InvalidInput.into());
        }
        let path = devices.join(port);
        let folder = File::open(&path)?;
        let gone = || io::Error::from(io::ErrorKind::NotFound);
        let hex = |name: &str| number(&path, name, 16).ok_or_else(gone);
        let decimal = |name: &str| number(&path, name, 10).ok_or_else(gone);
        let address = decimal("devnum")?;
        let descriptors = fs::read(path.join("descriptors")).unwrap_or_default();
        let active = number(&path, "bConfigurationValue", 10);
        let active = active.and_then(|value| u8::try_from(value).ok());
        let device = Self {
            port: port.to_owned(),
            bus: decimal("busnum")?,
            address: u8::try_from(address)
                .ok()
                .filter(|address| (1..=LAST_ADDRESS).contains(address))
                .ok_or_else(gone)?,
            model: Model {
                vid: hex("idVendor")?,
                pid: hex("idProduct")?,
                revision: hex("bcdDevice")?,
            },
            interfaces: interfaces(&path, port, &descriptors)?,
            identity: match descriptors.get(..18) {
                Some(identity) if identity[..2] == [18, 1] => identity.to_vec(),
                _ => Vec::new(),
            },
            configuration: active
                .and_then(|value| configuration(&descriptors, value))
                .unwrap_or_default()
                .to_vec(),
            folder,
        };
        // Magistrala jest też początkiem nazwy gniazda.
        let named = port.split('-').next().and_then(|bus| bus.parse().ok());
        if named != Some(device.bus) {
            return Err(io::ErrorKind::InvalidData.into());
        }
        // Dopóki pierwszy katalog żyje, ta sama ścieżka nie mogła wskazać
        // innego urządzenia. Wszystko powyżej dotyczy więc jego.
        if !device.is_here() {
            return Err(gone());
        }
        Ok(device)
    }

    /// Kosztuje kilka mikrosekund i nie dotyka urządzenia.
    pub fn is_here(&self) -> bool {
        read_at(&self.folder, c"devnum")
            .is_some_and(|text| parse(&text, 10) == Some(u16::from(self.address)))
    }

    pub fn interface(&self, number: u8) -> Option<&Interface> {
        self.interfaces
            .iter()
            .find(|interface| interface.number == number)
    }
}

/// `1-2`, `10-1.4.3`, ale nie `usb1`, `1-2:1.0` ani nic ze ścieżką.
pub fn is_port(name: &str) -> bool {
    let plain = |part: &str| {
        (1..=3).contains(&part.len())
            && !part.starts_with('0')
            && part.bytes().all(|digit| digit.is_ascii_digit())
    };
    // Specyfikacja pozwala na siedem poziomów razem z hubem głównym.
    name.split_once('-').is_some_and(|(bus, ports)| {
        plain(bus) && ports.split('.').count() <= 7 && ports.split('.').all(plain)
    })
}

/// Gniazdo urządzenia, do którego należy `hidrawN`. Urządzenie za odbiornikiem
/// ma własny węzeł HID pod węzłem odbiornika, a adres USB wspólny z nim.
pub fn port_of_hidraw(class: &Path, name: &str) -> Option<String> {
    let index = name.strip_prefix("hidraw")?;
    if index.is_empty() || !index.bytes().all(|digit| digit.is_ascii_digit()) {
        return None;
    }
    let node = class.join(name).join("device").canonicalize().ok()?;
    let text = |path: &Path| Some(path.file_name()?.to_str()?.to_owned());
    let mut path = node.as_path();
    // Wolno minąć tylko węzły HID. Myszy Bluetooth leży w sysfs pod adapterem
    // USB, ale nie jest urządzeniem USB.
    for _ in 0..3 {
        if !is_hid_node(&text(path)?) {
            break;
        }
        path = path.parent()?;
    }
    let port = text(path.parent()?)?;
    let own = text(path)?.strip_prefix(port.as_str())?.starts_with(':');
    (own && is_port(&port)).then_some(port)
}

/// `0003:046D:C52B.0004`
fn is_hid_node(name: &str) -> bool {
    let hex = |part: &str| {
        (4..=8).contains(&part.len()) && part.bytes().all(|digit| digit.is_ascii_hexdigit())
    };
    let mut parts = name.split([':', '.']);
    let shape = name.matches(':').count() == 2 && name.matches('.').count() == 1;
    shape && parts.all(hex)
}

fn parse(text: &str, radix: u32) -> Option<u16> {
    let text = text.trim();
    // `from_str_radix` przyjmuje też znak plus.
    let plain = text.bytes().all(|digit| digit.is_ascii_hexdigit());
    plain.then(|| u16::from_str_radix(text, radix).ok())?
}

fn number(folder: &Path, name: &str, radix: u32) -> Option<u16> {
    parse(&fs::read_to_string(folder.join(name)).ok()?, radix)
}

fn read_at(folder: &File, name: &CStr) -> Option<String> {
    let flags = libc::O_RDONLY | libc::O_CLOEXEC | libc::O_NOFOLLOW;
    // SAFETY: katalog jest otwarty, a nazwa kończy się zerem. Nowy deskryptor
    // od razu ma jednego właściciela.
    let file = unsafe {
        let fd = libc::openat(folder.as_raw_fd(), name.as_ptr(), flags);
        if fd < 0 {
            return None;
        }
        File::from(OwnedFd::from_raw_fd(fd))
    };
    let mut text = String::new();
    file.take(64).read_to_string(&mut text).ok()?;
    Some(text)
}

fn children(folder: &Path) -> io::Result<Vec<(String, PathBuf)>> {
    let mut found = Vec::new();
    for entry in fs::read_dir(folder)? {
        let entry = entry?;
        if let Ok(name) = entry.file_name().into_string() {
            found.push((name, entry.path()));
        }
    }
    found.sort_unstable();
    Ok(found)
}

/// Nazwa `1-2:1.0` to gniazdo, konfiguracja i interfejs. Katalogi istnieją
/// tylko dla konfiguracji, która działa, i dla wybranego wariantu interfejsu.
fn interfaces(folder: &Path, port: &str, descriptors: &[u8]) -> io::Result<Vec<Interface>> {
    let mut found = Vec::new();
    for (name, path) in children(folder)? {
        let own = name
            .strip_prefix(port)
            .and_then(|rest| rest.strip_prefix(':'));
        let Some((configuration, _)) = own.and_then(|rest| rest.split_once('.')) else {
            continue;
        };
        let configuration = configuration.parse().ok();
        found.extend(interface(&path, configuration, descriptors));
    }
    found.sort_unstable_by_key(|interface| interface.number);
    Ok(found)
}

fn interface(folder: &Path, configuration: Option<u8>, descriptors: &[u8]) -> Option<Interface> {
    let field = |name| u8::try_from(number(folder, name, 16)?).ok();
    let mut interface = Interface {
        number: field("bInterfaceNumber")?,
        class: field("bInterfaceClass")?,
        subclass: field("bInterfaceSubClass")?,
        protocol: field("bInterfaceProtocol")?,
        ..Interface::default()
    };
    // Ten numer jądro zapisuje dziesiętnie, ze spacją na początku.
    let alternate = u8::try_from(number(folder, "bAlternateSetting", 10)?).ok()?;
    for (name, path) in children(folder).ok()? {
        if name.starts_with("ep_") {
            let field = |name| u8::try_from(number(&path, name, 16)?).ok();
            if let (Some(address), Some(attributes)) =
                (field("bEndpointAddress"), field("bmAttributes"))
            {
                interface.endpoints.push(Endpoint {
                    address,
                    transfer: attributes & 3,
                });
            }
        } else if is_hid_node(&name) {
            interface.descriptor = descriptor(&path).unwrap_or_default();
            interface.behind = behind(&path);
        }
    }
    // Sterownik jądra bywa mądrzejszy od urządzenia i poprawia jego opis.
    // Poprawiony nie opisuje już tego, co płynie kablem.
    let declared = configuration.and_then(|configuration| {
        declared_length(descriptors, configuration, interface.number, alternate)
    });
    if declared == Some(interface.descriptor.len()) {
        interface.reports = Reports::parse(&interface.descriptor);
    }
    Some(interface)
}

/// Cały opis albo nic.
fn descriptor(node: &Path) -> Option<Vec<u8>> {
    let file = File::open(node.join("report_descriptor")).ok()?;
    let mut data = Vec::new();
    let limit = reports::LONGEST as u64 + 1;
    file.take(limit).read_to_end(&mut data).ok()?;
    (data.len() <= reports::LONGEST).then_some(data)
}

fn behind(node: &Path) -> Vec<String> {
    let names = children(node).unwrap_or_default().into_iter();
    names
        .filter(|(name, _)| is_hid_node(name))
        .filter_map(|(_, path)| {
            let text = fs::read_to_string(path.join("uevent")).ok()?;
            let name = text
                .lines()
                .find_map(|line| line.strip_prefix("HID_NAME="))?;
            let name = name.trim();
            (!name.is_empty() && !name.chars().any(char::is_control)).then(|| name.to_owned())
        })
        .collect()
}

/// Plik `descriptors` to opis urządzenia, a po nim wszystkie konfiguracje.
fn configuration(descriptors: &[u8], value: u8) -> Option<&[u8]> {
    let mut rest = descriptors.get(18..)?;
    while let [_, 2, low, high, _, own, ..] = *rest {
        let length = usize::from(u16::from_le_bytes([low, high])).max(9);
        let (one, next) = rest.split_at_checked(length)?;
        if own == value {
            return Some(one);
        }
        rest = next;
    }
    None
}

/// Długość opisu raportów z deskryptora HID, którą podało samo urządzenie.
fn declared_length(
    descriptors: &[u8],
    configuration: u8,
    interface: u8,
    alternate: u8,
) -> Option<usize> {
    const CONFIGURATION: u8 = 2;
    const INTERFACE: u8 = 4;
    const HID_CLASS: u8 = 0x21;
    const REPORT: u8 = 0x22;
    let mut rest = descriptors;
    let (mut active, mut own) = (false, false);
    while let [length, kind, ..] = *rest {
        let (item, tail) = rest.split_at_checked(usize::from(length).max(2))?;
        match (kind, item) {
            (CONFIGURATION, [_, _, _, _, _, value, ..]) => {
                active = *value == configuration;
                own = false;
            }
            (INTERFACE, [_, _, number, setting, ..]) => {
                own = active && (*number, *setting) == (interface, alternate);
            }
            (HID_CLASS, [_, _, _, _, _, _, REPORT, low, high, ..]) if own => {
                return Some(usize::from(u16::from_le_bytes([*low, *high])));
            }
            _ => {}
        }
        rest = tail;
    }
    None
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;
    use crate::reports::tests::{BOOT_KEYBOARD, MIXED, SINGLE};
    use std::os::unix::fs::symlink;

    /// Interfejs na niby: numer, klasa z podklasą i protokołem, opis HID,
    /// endpointy z atrybutami.
    pub type Fake<'a> = (u8, [u8; 3], &'a [u8], &'a [(u8, u8)]);

    pub const COMPOSITE: &[Fake] = &[
        (0, [3, 1, 1], BOOT_KEYBOARD, &[(0x81, 3)]),
        (1, [3, 0, 0], MIXED, &[(0x82, 3)]),
        (2, [3, 0, 0], SINGLE, &[(0x83, 3), (0x04, 3)]),
        (3, [1, 2, 0], &[], &[(0x85, 5)]),
        (4, [8, 6, 80], &[], &[(0x86, 2), (0x07, 2)]),
    ];

    pub fn plug(devices: &Path, port: &str, address: u8, model: (u16, u16), parts: &[Fake]) {
        let folder = devices.join(port);
        fs::create_dir_all(&folder).unwrap();
        let write = |folder: &Path, name: &str, text: String| {
            fs::write(folder.join(name), text + "\n").unwrap();
        };
        let bus = port.split('-').next().unwrap();
        write(&folder, "busnum", bus.into());
        write(&folder, "devnum", address.to_string());
        write(&folder, "idVendor", format!("{:04x}", model.0));
        write(&folder, "idProduct", format!("{:04x}", model.1));
        write(&folder, "bcdDevice", "0110".into());
        write(&folder, "bConfigurationValue", "1".into());
        let mut raw = vec![0; 18];
        raw[..2].copy_from_slice(&[18, 1]);
        raw[8..10].copy_from_slice(&model.0.to_le_bytes());
        raw[10..12].copy_from_slice(&model.1.to_le_bytes());
        raw[17] = 1;
        raw.extend([9, 2, 0, 0, 5, 1, 0, 0x80, 50]);
        for &(number, class, descriptor, endpoints) in parts {
            let inside = folder.join(format!("{port}:1.{number}"));
            fs::create_dir(&inside).unwrap();
            write(&inside, "bInterfaceNumber", format!("{number:02x}"));
            write(&inside, "bAlternateSetting", " 0".into());
            write(&inside, "bInterfaceClass", format!("{:02x}", class[0]));
            write(&inside, "bInterfaceSubClass", format!("{:02x}", class[1]));
            write(&inside, "bInterfaceProtocol", format!("{:02x}", class[2]));
            raw.extend([9, 4, number, 0, 0, class[0], class[1], class[2], 0]);
            if !descriptor.is_empty() {
                let length = (descriptor.len() as u16).to_le_bytes();
                raw.extend([9, 0x21, 0x11, 1, 0, 1, 0x22, length[0], length[1]]);
                let node =
                    inside.join(format!("0003:{:04X}:{:04X}.{number:04X}", model.0, model.1));
                fs::create_dir(&node).unwrap();
                fs::write(node.join("report_descriptor"), descriptor).unwrap();
            }
            for &(address, attributes) in endpoints {
                let end = inside.join(format!("ep_{address:02x}"));
                fs::create_dir(&end).unwrap();
                write(&end, "bEndpointAddress", format!("{address:02x}"));
                write(&end, "bmAttributes", format!("{attributes:02x}"));
                raw.extend([7, 5, address, attributes, 64, 0, 1]);
            }
        }
        let length = (raw.len() as u16 - 18).to_le_bytes();
        raw[20..22].copy_from_slice(&length);
        fs::write(folder.join("descriptors"), raw).unwrap();
    }

    #[test]
    fn a_composite_device_is_described_without_touching_it() {
        let sys = tempfile::tempdir().unwrap();
        plug(sys.path(), "1-2.4", 9, (0x046d, 0xc08b), COMPOSITE);
        let device = Device::open(sys.path(), "1-2.4").unwrap();
        assert_eq!((device.bus, device.address), (1, 9));
        let model = Model {
            vid: 0x046d,
            pid: 0xc08b,
            revision: 0x0110,
        };
        assert_eq!(device.model, model);
        let numbers: Vec<_> = device.interfaces.iter().map(|i| i.number).collect();
        assert_eq!(numbers, [0, 1, 2, 3, 4]);
        let inputs = |number| device.interface(number).unwrap().inputs();
        assert_eq!(inputs(0), Inputs::LengthOnly);
        assert_eq!(inputs(1), Inputs::Numbered(vec![(0x10, 7), (0x11, 20)]));
        assert_eq!(inputs(2), Inputs::Single(32));
        assert_eq!(inputs(3), Inputs::LengthOnly);
        assert_eq!(
            device.interface(2).unwrap().endpoints,
            [
                Endpoint {
                    address: 0x04,
                    transfer: 3
                },
                Endpoint {
                    address: 0x83,
                    transfer: 3
                }
            ]
        );
        assert_eq!(device.interface(3).unwrap().endpoints[0].transfer, 1);
        let commands: Vec<_> = device
            .interfaces
            .iter()
            .map(|i| i.takes_commands())
            .collect();
        assert_eq!(commands, [true, true, true, false, false]);
    }

    #[test]
    fn identical_twins_stay_apart_and_a_new_device_never_inherits_the_address() {
        let sys = tempfile::tempdir().unwrap();
        let model = (0x1532, 0x0084);
        plug(sys.path(), "3-1", 5, model, COMPOSITE);
        plug(sys.path(), "3-2", 6, model, COMPOSITE);
        let first = Device::open(sys.path(), "3-1").unwrap();
        let second = Device::open(sys.path(), "3-2").unwrap();
        assert_eq!(first.model, second.model);
        assert_ne!(first.address, second.address);
        assert!(first.is_here() && second.is_here());
        // Ten sam model wraca w to samo gniazdo pod tym samym adresem.
        fs::remove_dir_all(sys.path().join("3-1")).unwrap();
        assert!(!first.is_here());
        plug(sys.path(), "3-1", 5, model, COMPOSITE);
        assert!(!first.is_here() && second.is_here());
        let again = Device::open(sys.path(), "3-1").unwrap();
        fs::write(sys.path().join("3-1/devnum"), "8\n").unwrap();
        assert!(!again.is_here());
    }

    #[test]
    fn a_security_key_or_incomplete_report_never_takes_commands() {
        for descriptor in [
            &[
                0x06, 0xd0, 0xf1, 9, 1, 0xa1, 1, 9, 0x21, 0x75, 8, 0x95, 0x40, 0x91, 2, 0xc0,
            ][..],
            &[0x06, 0xd0, 0xf1, 9],
            &[],
        ] {
            let sys = tempfile::tempdir().unwrap();
            plug(
                sys.path(),
                "1-2",
                9,
                (1, 2),
                &[(0, [3, 0, 0], descriptor, &[(0x81, 3), (2, 3)])],
            );
            let device = Device::open(sys.path(), "1-2").unwrap();
            assert!(!device.interface(0).unwrap().takes_commands());
        }
    }

    #[test]
    fn a_report_descriptor_of_unexpected_length_gives_no_permission() {
        let sys = tempfile::tempdir().unwrap();
        plug(sys.path(), "1-1", 2, (1, 2), COMPOSITE);
        let node = sys.path().join("1-1/1-1:1.2/0003:0001:0002.0002");
        // Sterownik uzupełnił opis albo odczyt się urwał.
        fs::write(node.join("report_descriptor"), &MIXED[MIXED.len() - 54..]).unwrap();
        let device = Device::open(sys.path(), "1-1").unwrap();
        assert_eq!(device.interface(2).unwrap().inputs(), Inputs::LengthOnly);
        assert!(!device.interface(2).unwrap().descriptor.is_empty());
        fs::remove_dir_all(&node).unwrap();
        let device = Device::open(sys.path(), "1-1").unwrap();
        assert_eq!(device.interface(2).unwrap().inputs(), Inputs::LengthOnly);
        fs::remove_file(sys.path().join("1-1/descriptors")).unwrap();
        let device = Device::open(sys.path(), "1-1").unwrap();
        assert_eq!(device.interface(1).unwrap().inputs(), Inputs::LengthOnly);
    }

    #[test]
    fn a_receiver_lists_the_devices_behind_it_and_shares_one_address() {
        let sys = tempfile::tempdir().unwrap();
        let devices = sys.path().join("devices");
        plug(&devices, "1-4", 3, (0x046d, 0xc52b), COMPOSITE);
        let node = devices.join("1-4/1-4:1.2/0003:046D:C52B.0002");
        for (id, name) in [("4069.0008", "MX Master 2S"), ("408A.0009", "MX Keys")] {
            let child = node.join(format!("0003:046D:{id}"));
            fs::create_dir(&child).unwrap();
            fs::write(child.join("uevent"), format!("DRIVER=x\nHID_NAME={name}\n")).unwrap();
        }
        let device = Device::open(&devices, "1-4").unwrap();
        let receiver = device.interface(2).unwrap();
        assert_eq!(receiver.behind, ["MX Master 2S", "MX Keys"]);
        let class = sys.path().join("class");
        let link = |number: u8, target: &Path| {
            let folder = class.join(format!("hidraw{number}"));
            fs::create_dir_all(&folder).unwrap();
            symlink(target, folder.join("device")).unwrap();
        };
        link(0, &node);
        link(1, &node.join("0003:046D:4069.0008"));
        // Mysz Bluetooth za adapterem w innym interfejsie.
        let other = devices.join("1-4/1-4:1.4/bluetooth/hci0/hci0:71/0005:046D:B023.000A");
        fs::create_dir_all(&other).unwrap();
        link(2, &other);
        let port = |name| port_of_hidraw(&class, name);
        assert_eq!(port("hidraw0").as_deref(), Some("1-4"));
        assert_eq!(port("hidraw1").as_deref(), Some("1-4"));
        assert_eq!(port("hidraw2"), None);
        assert_eq!(port("hidraw3"), None);
        assert_eq!(port("hidraw0/../hidraw1"), None);
    }

    #[test]
    fn only_real_port_names_are_accepted() {
        for good in ["1-1", "12-3", "1-2.3.4", "2-1.1.1.1.1.1.1"] {
            assert!(is_port(good), "{good}");
        }
        for bad in [
            "",
            "usb1",
            "1-",
            "-1",
            "1-0",
            "01-1",
            "1-2:1.0",
            "1-2/..",
            "../1-2",
            "1-2.",
            "1-+2",
            "1-2 ",
            "1-1000",
            "2-1.1.1.1.1.1.1.1",
        ] {
            assert!(!is_port(bad), "{bad}");
        }
    }

    #[test]
    fn damaged_sysfs_values_are_an_error_and_not_a_guess() {
        let sys = tempfile::tempdir().unwrap();
        for (name, text) in [
            ("devnum", "0"),
            ("devnum", "128"),
            ("devnum", "+5"),
            ("busnum", "2"),
            ("idVendor", "zzzz"),
            ("bcdDevice", "12345"),
        ] {
            plug(sys.path(), "1-1", 2, (1, 2), &[]);
            assert!(Device::open(sys.path(), "1-1").is_ok());
            fs::write(sys.path().join("1-1").join(name), text).unwrap();
            assert!(Device::open(sys.path(), "1-1").is_err(), "{name} {text}");
            fs::remove_dir_all(sys.path().join("1-1")).unwrap();
        }
        assert!(Device::open(sys.path(), "1-1").is_err());
    }

    #[test]
    fn only_the_active_configuration_is_taken() {
        let one = |value| [9, 2, 11, 0, 0, value, 0, 0, 0, 2, 0x55];
        let all = [&[0; 18][..], &one(1), &one(3)].concat();
        assert_eq!(configuration(&all, 3), Some(&one(3)[..]));
        assert_eq!(configuration(&all, 2), None);
        assert_eq!(configuration(&all[..all.len() - 1], 3), None);
        assert_eq!(configuration(&[0; 5], 1), None);
        let endless = [&[0; 18][..], &[0, 2, 0, 0, 0, 7, 0, 0, 0]].concat();
        assert_eq!(configuration(&endless, 1), None);
    }

    #[test]
    fn hostile_descriptor_lengths_end_the_search() {
        assert_eq!(declared_length(&[], 1, 0, 0), None);
        assert_eq!(declared_length(&[0, 0, 0, 0], 1, 0, 0), None);
        assert_eq!(declared_length(&[200, 2, 0], 1, 0, 0), None);
        let good = [
            9, 2, 0, 0, 1, 1, 0, 0, 0, 9, 4, 0, 0, 0, 3, 0, 0, 0, 9, 0x21, 0, 0, 0, 1, 0x22, 34, 1,
        ];
        assert_eq!(declared_length(&good, 1, 0, 0), Some(290));
        assert_eq!(declared_length(&good, 2, 0, 0), None);
        assert_eq!(declared_length(&good, 1, 1, 0), None);
        assert_eq!(declared_length(&good[..26], 1, 0, 0), None);
    }
}
