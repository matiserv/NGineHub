//! USBPcap: czy jest, który kontroler ma urządzenie i pod jakim adresem.
//! Wszystkie odczyty działają bez uprawnień administratora. Adres podaje
//! sterownik huba z własnej pamięci, więc urządzenie nie dostaje żądań.
//!
//! Zachowanie sterownika i USBPcapCMD opisujemy według źródeł z gałęzi master,
//! a `cmd.c` także według wydania 1.5.4.0 (https://github.com/desowin/usbpcap).

use std::fs::{File, OpenOptions};
use std::io;
use std::os::windows::fs::OpenOptionsExt;
use std::os::windows::io::{AsRawHandle, FromRawHandle, OwnedHandle};
use std::path::{Path, PathBuf};

use windows::Win32::Devices::DeviceAndDriverInstallation::{
    CM_Get_Child, CM_Get_DevNode_PropertyW, CM_Get_Device_IDW, CM_Get_Parent, CM_Get_Sibling,
    CM_LOCATE_DEVNODE_NORMAL, CM_Locate_DevNodeW, CR_SUCCESS, MAX_DEVICE_ID_LEN,
};
use windows::Win32::Devices::Properties::{
    DEVPKEY_Device_Address, DEVPKEY_Device_CompatibleIds, DEVPKEY_Device_Driver, DEVPROPTYPE,
};
use windows::Win32::Devices::Usb::{
    DeviceConnected, GUID_DEVINTERFACE_USB_HUB, IOCTL_USB_GET_NODE_CONNECTION_DRIVERKEY_NAME,
    IOCTL_USB_GET_NODE_CONNECTION_INFORMATION_EX, USB_NODE_CONNECTION_INFORMATION_EX,
    USB_PIPE_INFO,
};
use windows::Win32::Foundation::{DEVPROPKEY, HANDLE};
use windows::Win32::Security::{
    CreateRestrictedToken, GetTokenInformation, ImpersonateLoggedOnUser, LUA_TOKEN,
    TOKEN_DUPLICATE, TOKEN_ELEVATION, TOKEN_IMPERSONATE, TOKEN_QUERY, TokenElevation,
};
use windows::Win32::Storage::FileSystem::{
    DELETE, FILE_APPEND_DATA, FILE_DELETE_CHILD, FILE_FLAG_BACKUP_SEMANTICS,
    FILE_FLAG_OPEN_REPARSE_POINT, FILE_WRITE_DATA, QueryDosDeviceW, WRITE_DAC, WRITE_OWNER,
};
use windows::Win32::System::Com::CoTaskMemFree;
use windows::Win32::System::IO::DeviceIoControl;
use windows::Win32::System::Registry::{HKEY_LOCAL_MACHINE, RRF_RT_REG_MULTI_SZ, RegGetValueW};
use windows::Win32::System::Threading::{GetCurrentProcess, OpenProcessToken};
use windows::Win32::UI::Shell::{FOLDERID_ProgramFiles, KF_FLAG_DEFAULT, SHGetKnownFolderPath};
use windows::core::{HSTRING, PCWSTR, w};

use super::{Availability, Details, Interface, Place, Prompt};
use crate::adapters;

mod describe;
mod writer;

/// Sterownik instaluje wyłącznie użytkownik.
pub(super) const WEBSITE: Option<&str> = Some("https://desowin.org/usbpcap/");
const FILE_SHARE_READ_AND_WRITE: u32 = 3;
const FILE_SHARE_ALL: u32 = 7;
/// `CTL_CODE(FILE_DEVICE_UNKNOWN, 0x803, METHOD_BUFFERED, FILE_ANY_ACCESS)`
/// z `USBPcap.h`. Jedyne pytanie, na które sterownik odpowiada każdemu.
const IOCTL_USBPCAP_GET_HUB_SYMLINK: u32 = 0x0022_200C;
const REPARSE_POINT: u32 = 0x400;

pub(super) fn availability() -> Availability {
    let Some(program) = program() else {
        return Availability::Missing;
    };
    if !is_safe_from_others(&program) {
        return Availability::Untrusted;
    }
    match controls().is_empty() {
        false => Availability::Ready,
        true if is_filter_registered() => Availability::Inactive,
        // Same pliki, bez sterownika. Restart nic by tu nie zmienił.
        true => Availability::Missing,
    }
}

pub(super) fn prompt() -> Prompt {
    match is_elevated() {
        true => Prompt::None,
        false => Prompt::Permission,
    }
}

/// Wystarcza strona sterownika albo restart. Poleceń nie podpowiadamy.
pub(super) fn advice(_: Option<&Place>) -> Option<String> {
    None
}

/// Instalator nie pozwala wybrać innego folderu. Kopia z Wiresharka albo
/// z katalogu użytkownika się nie liczy.
fn program() -> Option<PathBuf> {
    use std::os::windows::fs::MetadataExt;
    let folder = program_files()?.join("USBPcap");
    let program = folder.join("USBPcapCMD.exe");
    let ordinary = |path: &Path| {
        let data = std::fs::symlink_metadata(path).ok()?;
        (data.file_attributes() & REPARSE_POINT == 0).then_some(data)
    };
    (ordinary(&folder)?.is_dir() && ordinary(&program)?.is_file()).then_some(program)
}

/// Z systemu, bo zmienną środowiskową może ustawić dowolny program.
fn program_files() -> Option<PathBuf> {
    // SAFETY: tekst zwalniamy raz, po skopiowaniu.
    unsafe {
        let text = SHGetKnownFolderPath(&FOLDERID_ProgramFiles, KF_FLAG_DEFAULT, None).ok()?;
        let path = text.to_string().ok().map(PathBuf::from);
        CoTaskMemFree(Some(text.0.cast()));
        path
    }
}

/// Uruchomiony przez nas program dostaje nasze prawa. Gdy sami mamy uprawnienia
/// administratora, wolno nam wszystko, więc pytamy jak zwykłe konto.
fn is_safe_from_others(program: &Path) -> bool {
    match is_elevated() {
        true => as_ordinary_user(|| is_protected(program)).unwrap_or(false),
        false => is_protected(program),
    }
}

/// Wykonuje pracę bez uprawnień administratora. Osobny wątek nie zostawi ich
/// odebranych reszcie programu.
fn as_ordinary_user<T: Send>(work: impl FnOnce() -> T + Send) -> Option<T> {
    let limited = || {
        let rights = TOKEN_DUPLICATE | TOKEN_IMPERSONATE | TOKEN_QUERY;
        // SAFETY: oba tokeny zamyka OwnedHandle, a wątek zaraz się kończy.
        unsafe {
            let mut token = HANDLE::default();
            OpenProcessToken(GetCurrentProcess(), rights, &mut token)?;
            let own = OwnedHandle::from_raw_handle(token.0);
            let own = HANDLE(own.as_raw_handle());
            let mut token = HANDLE::default();
            CreateRestrictedToken(own, LUA_TOKEN, None, None, None, &mut token)?;
            let plain = OwnedHandle::from_raw_handle(token.0);
            ImpersonateLoggedOnUser(HANDLE(plain.as_raw_handle()))
        }
    };
    let work = move || {
        if let Err(error) = limited() {
            crate::trace::error("usb-capture", format_args!("no ordinary rights: {error}"));
            return None;
        }
        Some(work())
    };
    std::thread::scope(|scope| scope.spawn(work).join().ok()?)
}

/// Czy zwykły program użytkownika nie może podmienić pliku ani dołożyć obok
/// biblioteki DLL. Pytamy system o każde prawo osobno. Samo otwarcie niczego
/// nie zmienia.
fn is_protected(program: &Path) -> bool {
    let denied = |path: &Path, right: u32| {
        let result = OpenOptions::new()
            .access_mode(right)
            .share_mode(FILE_SHARE_ALL)
            .custom_flags((FILE_FLAG_BACKUP_SEMANTICS | FILE_FLAG_OPEN_REPARSE_POINT).0)
            .open(path);
        result.is_err_and(|error| error.kind() == io::ErrorKind::PermissionDenied)
    };
    let rights = [
        FILE_WRITE_DATA,
        FILE_APPEND_DATA,
        DELETE,
        WRITE_DAC,
        WRITE_OWNER,
    ];
    let sealed = |path: &Path| rights.iter().all(|right| denied(path, right.0));
    program
        .parent()
        .is_some_and(|folder| sealed(folder) && denied(folder, FILE_DELETE_CHILD.0))
        && sealed(program)
}

/// Przy wyłączonym UAC każdy program administratora ma pełne prawa.
fn is_elevated() -> bool {
    let mut token = HANDLE::default();
    let mut elevation = TOKEN_ELEVATION::default();
    let mut length = 0;
    // SAFETY: token zamyka OwnedHandle, a bufor ma podany rozmiar.
    unsafe {
        if OpenProcessToken(GetCurrentProcess(), TOKEN_QUERY, &mut token).is_err() {
            return false;
        }
        let token = OwnedHandle::from_raw_handle(token.0);
        GetTokenInformation(
            HANDLE(token.as_raw_handle()),
            TokenElevation,
            Some((&raw mut elevation).cast()),
            size_of::<TOKEN_ELEVATION>() as u32,
            &mut length,
        )
        .is_ok()
            && elevation.TokenIsElevated != 0
    }
}

/// Filtr klasy USB zacznie działać dopiero przy następnym starcie kontrolera.
fn is_filter_registered() -> bool {
    let mut value = [0u16; 1024];
    let mut bytes = size_of_val(&value) as u32;
    // SAFETY: bufor ma rozmiar podany w bajtach i żyje do końca wywołania.
    let result = unsafe {
        RegGetValueW(
            HKEY_LOCAL_MACHINE,
            w!(r"SYSTEM\CurrentControlSet\Control\Class\{36FC9E60-C465-11CF-8056-444553540000}"),
            w!("UpperFilters"),
            RRF_RT_REG_MULTI_SZ,
            None,
            Some(value.as_mut_ptr().cast()),
            Some(&mut bytes),
        )
    };
    result.is_ok() && texts(&value).any(|name| name.eq_ignore_ascii_case("USBPcap"))
}

/// Lista tekstów zakończona pustym.
fn texts(list: &[u16]) -> impl Iterator<Item = String> {
    list.split(|&unit| unit == 0)
        .take_while(|text| !text.is_empty())
        .filter_map(|text| String::from_utf16(text).ok())
}

/// Numery kontrolerów, które obsługuje działający sterownik. Po restarcie
/// kontrolera numer rośnie, więc nie wolno zakładać kolejnych od jedynki.
fn controls() -> Vec<u16> {
    let mut names = vec![0u16; 64 << 10];
    for _ in 0..4 {
        // SAFETY: system zapisuje najwyżej tyle znaków, ile ma bufor.
        if unsafe { QueryDosDeviceW(PCWSTR::null(), Some(&mut names)) } != 0 {
            return control_numbers(&names);
        }
        names = vec![0; names.len() * 2];
    }
    Vec::new()
}

/// Do wiersza poleceń trafia później sam numer, a nie cudzy tekst.
fn control_numbers(names: &[u16]) -> Vec<u16> {
    let mut numbers: Vec<u16> = texts(names)
        .filter_map(|name| {
            let digits = name.strip_prefix("USBPcap")?;
            let plain = digits.bytes().all(|digit| digit.is_ascii_digit());
            (plain && !digits.starts_with('0')).then(|| digits.parse().ok())?
        })
        .collect();
    numbers.sort_unstable();
    numbers.dedup();
    numbers
}

/// Bez praw odczytu sterownik nie bierze nas za nagrywającego, więc nie
/// przeszkadzamy trwającemu nagraniu.
fn open_quietly(path: &str) -> Option<File> {
    OpenOptions::new()
        .access_mode(0)
        .share_mode(FILE_SHARE_READ_AND_WRITE)
        .open(path)
        .ok()
}

fn hub_of(control: u16) -> Option<String> {
    let file = open_quietly(&format!(r"\\.\USBPcap{control}"))?;
    let mut path = [0u16; 1024];
    // SAFETY: sterownik zapisuje najwyżej tyle bajtów, ile ma bufor.
    unsafe {
        DeviceIoControl(
            HANDLE(file.as_raw_handle()),
            IOCTL_USBPCAP_GET_HUB_SYMLINK,
            None,
            0,
            Some(path.as_mut_ptr().cast()),
            size_of_val(&path) as u32,
            Some(&mut 0),
            None,
        )
        .ok()?;
    }
    adapters::display_name(&path)
}

/// Czy ścieżka interfejsu, np. `\\?\usb#root_hub30#4&1…#{…}` albo ta sama
/// z przedrostkiem `\??\`, należy do węzła `USB\ROOT_HUB30\4&1…`.
fn leads_to(path: &str, id: &str) -> bool {
    let Some(name) = path.get(4..) else {
        return false;
    };
    let id = id.replace('\\', "#");
    name.get(..id.len())
        .is_some_and(|start| start.eq_ignore_ascii_case(&id))
        && name[id.len()..].starts_with('#')
}

/// Miejsce w drzewie urządzeń: hub, do którego wpięto urządzenie, i port.
#[derive(Clone)]
pub(super) struct Seat {
    hub: String,
    port: u32,
    device: Device,
}

impl std::fmt::Debug for Seat {
    /// Ścieżka huba bywa niepowtarzalna, więc nie trafia do dziennika.
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "Seat {{ port: {} }}", self.port)
    }
}

/// Węzeł urządzenia i jego identyfikator w Windows.
fn node_of(instance: &str) -> Option<(u32, String)> {
    let id = texts(&adapters::present_usb_ids())
        .find(|id| adapters::physical_usb(id).is_some_and(|usb| usb.id == instance))?;
    Some((locate(&id)?, id))
}

pub(super) fn find(instance: &str) -> Option<Place> {
    let (node, id) = node_of(instance)?;
    let usb = adapters::physical_usb(&id)?;
    let hub = parent(node)?;
    let hubs = crate::hid::interface_paths(&GUID_DEVINTERFACE_USB_HUB)?;
    let path_of = |id: &str| hubs.iter().find(|path| leads_to(path, id)).cloned();
    let path = path_of(&id_of(hub)?)?;
    let port = number(node, &DEVPKEY_Device_Address)?;
    let file = open_quietly(&path)?;
    // Numer portu pochodzi z innego miejsca niż adres. Klucz sterownika
    // potwierdza, że w tym porcie jest dokładnie ten egzemplarz.
    let key = property(node, &DEVPKEY_Device_Driver).and_then(|text| texts(&text).next());
    if key.is_none() || driver_key(&file, port) != key {
        return None;
    }
    let answer = ask(&file, port)?;
    let connection = Connection::of(&answer)?;
    if (connection.vid, connection.pid) != (usb.vid, usb.pid) {
        return None;
    }
    let root = root_hub(hub)?;
    let sees = |control: &u16| hub_of(*control).is_some_and(|path| leads_to(&path, &root));
    let functions = functions(node, &id);
    let interfaces = interfaces(node, &functions);
    let device = Device::of(&answer);
    Some(Place {
        instance: usb.id,
        vid: usb.vid,
        pid: usb.pid,
        bus: controls().into_iter().find(sees),
        address: connection.address,
        details: Details {
            revision: Some(connection.revision),
            endpoints: describe::endpoints(&interfaces, functions.len(), &device.pipes),
            ..Details::default()
        },
        interfaces,
        seat: Seat {
            hub: path,
            port,
            device,
        },
    })
}

/// Tylko przed oddaniem urządzenia i przed nagraniem, bo hidapi otwiera
/// kolekcje i pyta przy tym urządzenie o nazwy.
pub(super) fn describe(place: &mut Place) {
    place.details.report_descriptors = describe::reports(place);
}

fn locate(id: &str) -> Option<u32> {
    let mut node = 0;
    // SAFETY: identyfikator żyje do końca wywołania. Nieobecny węzeł to błąd.
    let result =
        unsafe { CM_Locate_DevNodeW(&mut node, &HSTRING::from(id), CM_LOCATE_DEVNODE_NORMAL) };
    (result == CR_SUCCESS).then_some(node)
}

fn parent(node: u32) -> Option<u32> {
    let mut parent = 0;
    // SAFETY: wynik zapisujemy do zmiennej lokalnej.
    (unsafe { CM_Get_Parent(&mut parent, node, 0) } == CR_SUCCESS).then_some(parent)
}

fn id_of(node: u32) -> Option<String> {
    let mut id = [0u16; MAX_DEVICE_ID_LEN as usize];
    // SAFETY: bufor ma największą długość identyfikatora.
    let result = unsafe { CM_Get_Device_IDW(node, &mut id, 0) };
    (result == CR_SUCCESS)
        .then(|| adapters::display_name(&id))
        .flatten()
}

/// Ostatni hub w górę drzewa, który sam jest jeszcze urządzeniem USB.
fn root_hub(mut hub: u32) -> Option<String> {
    let is_usb = |id: &String| {
        id.get(..4)
            .is_some_and(|bus| bus.eq_ignore_ascii_case("USB\\"))
    };
    let mut root = id_of(hub).filter(is_usb)?;
    // Specyfikacja USB pozwala na pięć hubów pod głównym.
    for _ in 0..8 {
        hub = parent(hub)?;
        match id_of(hub).filter(is_usb) {
            Some(id) => root = id,
            None => return Some(root),
        }
    }
    None
}

/// Tekst albo lista tekstów, zawsze z dwoma zerami na końcu.
fn property(node: u32, key: &DEVPROPKEY) -> Option<Vec<u16>> {
    let mut value = vec![0u16; 2048];
    let mut bytes = (value.len() as u32 - 2) * 2;
    let mut kind = DEVPROPTYPE::default();
    // SAFETY: rozmiar w bajtach nie obejmuje dwóch ostatnich zer bufora.
    let result = unsafe {
        CM_Get_DevNode_PropertyW(
            node,
            key,
            &mut kind,
            Some(value.as_mut_ptr().cast()),
            &mut bytes,
            0,
        )
    };
    (result == CR_SUCCESS).then_some(value)
}

fn number(node: u32, key: &DEVPROPKEY) -> Option<u32> {
    let value = property(node, key)?;
    Some(u32::from(value[0]) | u32::from(value[1]) << 16)
}

fn children(node: u32) -> Vec<u32> {
    let mut found = Vec::new();
    let mut child = 0;
    // SAFETY: wyniki zapisujemy do zmiennych lokalnych.
    let mut more = unsafe { CM_Get_Child(&mut child, node, 0) } == CR_SUCCESS;
    while more && found.len() < 64 {
        found.push(child);
        let mut next = 0;
        // SAFETY: jak wyżej.
        more = unsafe { CM_Get_Sibling(&mut next, child, 0) } == CR_SUCCESS;
        child = next;
    }
    found
}

/// Urządzenie złożone ma osobny węzeł na każdy interfejs albo grupę
/// interfejsów. Lista jest pusta, gdy urządzenie jest proste.
fn functions(node: u32, id: &str) -> Vec<(u8, u32)> {
    let model = id.split('\\').nth(1).unwrap_or_default();
    let children = children(node).into_iter();
    children
        .filter_map(|child| Some((interface_number(&id_of(child)?, model)?, child)))
        .collect()
}

/// Funkcja o nieznanej klasie zostaje na liście z klasą zero. Bez niej wyglądałoby
/// na to, że znamy wszystkich właścicieli punktów końcowych.
fn interfaces(node: u32, functions: &[(u8, u32)]) -> Vec<Interface> {
    let unknown = |number| Interface {
        number,
        class: 0,
        subclass: 0,
        protocol: 0,
    };
    let mut found: Vec<_> = match functions {
        [] => class_of(node, 0).into_iter().collect(),
        all => {
            let class = |&(n, node): &(u8, u32)| class_of(node, n).unwrap_or(unknown(n));
            all.iter().map(class).collect()
        }
    };
    found.sort_unstable();
    found
}

/// `USB\VID_1038&PID_183C&MI_01\…` dla modelu `VID_1038&PID_183C` to 1.
fn interface_number(id: &str, model: &str) -> Option<u8> {
    let hardware = id.split('\\').nth(1)?;
    let start = hardware.get(..model.len())?;
    let digits = hardware.get(model.len()..)?.to_ascii_uppercase();
    let digits = digits.strip_prefix("&MI_")?.get(..2)?.to_owned();
    (start.eq_ignore_ascii_case(model)).then(|| u8::from_str_radix(&digits, 16).ok())?
}

fn class_of(node: u32, number: u8) -> Option<Interface> {
    let ids = property(node, &DEVPKEY_Device_CompatibleIds)?;
    texts(&ids).find_map(|id| interface_class(&id, number))
}

/// Najdokładniejszy z wpisów, np. `USB\Class_03&SubClass_01&Prot_02`.
fn interface_class(id: &str, number: u8) -> Option<Interface> {
    let id = id.to_ascii_lowercase();
    let mut fields = id.strip_prefix("usb\\")?.split('&');
    let mut field = |name: &str| {
        let digits = fields.next()?.strip_prefix(name)?;
        u8::from_str_radix(digits, 16).ok()
    };
    Some(Interface {
        number,
        class: field("class_")?,
        subclass: field("subclass_")?,
        protocol: field("prot_")?,
    })
}

#[derive(Debug, PartialEq, Eq)]
struct Connection {
    vid: u16,
    pid: u16,
    revision: u16,
    address: u16,
}

impl Connection {
    fn of(answer: &Answer) -> Option<Self> {
        let info = &answer.info;
        let (status, address) = (info.ConnectionStatus, info.DeviceAddress);
        let device = info.DeviceDescriptor;
        // Filtr USBPcap zna adresy od 1 do 127. Zero to urządzenie bez adresu.
        (status == DeviceConnected && (1..=127).contains(&address)).then_some(Self {
            vid: device.idVendor,
            pid: device.idProduct,
            revision: device.bcdDevice,
            address,
        })
    }
}

/// Opisy, które sterownik huba pamięta od podłączenia.
#[derive(Clone, Default)]
struct Device {
    identity: [u8; 18],
    /// Numer czynnej konfiguracji.
    configuration: u8,
    /// Otwarte punkty końcowe. Puste, gdy lista się nie zmieściła.
    pipes: Vec<describe::Pipe>,
}

impl Device {
    fn of(answer: &Answer) -> Self {
        let size = size_of::<USB_PIPE_INFO>();
        let start = std::mem::offset_of!(USB_NODE_CONNECTION_INFORMATION_EX, PipeList);
        let bytes = answer.bytes();
        let count = answer.info.NumberOfOpenPipes as usize;
        let all = count
            .checked_mul(size)
            .and_then(|length| bytes[start..].get(..length));
        let all = all.unwrap_or_default().chunks_exact(size);
        Self {
            identity: *bytes[4..].first_chunk().expect("identity"),
            configuration: answer.info.CurrentConfigurationValue,
            pipes: all.filter_map(|pipe| pipe.first_chunk().copied()).collect(),
        }
    }
}

/// Za strukturą sterownik dopisuje otwarte potoki, najwyżej 30.
#[repr(C)]
struct Answer {
    info: USB_NODE_CONNECTION_INFORMATION_EX,
    pipes: [u8; 32 * size_of::<USB_PIPE_INFO>()],
}

impl Answer {
    fn bytes(&self) -> &[u8] {
        // SAFETY: obie części mają wyrównanie 1, więc nie ma między nimi
        // niezapisanych bajtów, a wszystkie zaczynają jako zera.
        unsafe { std::slice::from_raw_parts((&raw const *self).cast(), size_of::<Self>()) }
    }
}

fn connection(hub: &File, port: u32) -> Option<Connection> {
    Connection::of(&ask(hub, port)?)
}

/// To samo pytanie, którym USBPcap ustala adres na potrzeby swojego filtra.
/// Odpowiada sterownik huba. Nie jest to żądanie opisu, które trafiłoby do
/// urządzenia.
fn ask(hub: &File, port: u32) -> Option<Answer> {
    let mut answer = Answer {
        info: USB_NODE_CONNECTION_INFORMATION_EX::default(),
        pipes: [0; _],
    };
    answer.info.ConnectionIndex = port;
    let size = size_of::<Answer>() as u32;
    let data = (&raw mut answer).cast();
    // SAFETY: pytanie i odpowiedź używają tego samego bufora o podanym rozmiarze.
    unsafe {
        DeviceIoControl(
            HANDLE(hub.as_raw_handle()),
            IOCTL_USB_GET_NODE_CONNECTION_INFORMATION_EX,
            Some(data),
            size,
            Some(data),
            size,
            Some(&mut 0),
            None,
        )
        .ok()?;
    }
    Some(answer)
}

fn driver_key(hub: &File, port: u32) -> Option<String> {
    #[repr(C)]
    struct Answer {
        port: u32,
        length: u32,
        name: [u16; 256],
    }
    let mut answer = Answer {
        port,
        length: 0,
        name: [0; 256],
    };
    let size = size_of::<Answer>() as u32;
    let data = (&raw mut answer).cast();
    // SAFETY: pytanie i odpowiedź używają tego samego bufora o podanym rozmiarze.
    unsafe {
        DeviceIoControl(
            HANDLE(hub.as_raw_handle()),
            IOCTL_USB_GET_NODE_CONNECTION_DRIVERKEY_NAME,
            Some(data),
            size,
            Some(data),
            size,
            Some(&mut 0),
            None,
        )
        .ok()?;
    }
    adapters::display_name(&answer.name)
}

/// Pilnuje, że pod nagrywanym adresem jest nadal to samo urządzenie.
pub(super) struct Watch {
    hub: File,
    port: u32,
    expected: Connection,
}

impl Watch {
    pub fn new(place: &Place) -> Option<Self> {
        let watch = Self {
            hub: open_quietly(&place.seat.hub)?,
            port: place.seat.port,
            expected: Connection {
                vid: place.vid,
                pid: place.pid,
                revision: place.details.revision?,
                address: place.address,
            },
        };
        watch.is_here().then_some(watch)
    }

    pub fn is_here(&self) -> bool {
        connection(&self.hub, self.port).as_ref() == Some(&self.expected)
    }
}

/// Uruchamia USBPcapCMD bez podniesionych uprawnień. O zgodę prosi on sam, bo
/// jego druga kopia musi otworzyć sterownik. NGineHub zostaje bez uprawnień.
pub(super) fn writer(place: &Place, bus: u16) -> io::Result<writer::Worker> {
    let program = program().ok_or(io::ErrorKind::NotFound)?;
    let mut worker = writer::Worker::start(&program, |pipe| arguments(bus, place.address, pipe))?;
    worker.introduction = Some(describe::Introduction::new(place, bus));
    Ok(worker)
}

/// Bez `--inject-descriptors`: ta opcja wysyła żądania do urządzeń. Bez
/// `--capture-from-new-devices`: podłączone później się nie liczą.
fn arguments(bus: u16, address: u16, pipe: &str) -> String {
    format!(r"--extcap-interface \\.\USBPcap{bus} --capture --fifo {pipe} --devices {address}")
}

#[cfg(test)]
mod tests {
    use super::*;

    fn list(items: &[&str]) -> Vec<u16> {
        let text: String = items.iter().map(|item| format!("{item}\0")).collect();
        text.encode_utf16().chain([0]).collect()
    }

    #[test]
    fn only_plain_controller_numbers_reach_the_command_line() {
        let names = list(&[
            "USBPcap3",
            "COM1",
            "USBPcap12",
            "USBPcap3",
            "USBPcap",
            "USBPcap0",
            "USBPcap+1",
            "USBPcap1 -A",
            "USBPcap99999",
            "usbpcap4",
        ]);
        assert_eq!(control_numbers(&names), [3, 12]);
        assert!(control_numbers(&[0, 0]).is_empty());
        assert!(control_numbers(&[]).is_empty());
    }

    #[test]
    fn the_capture_covers_one_address_and_asks_devices_for_nothing() {
        assert_eq!(
            arguments(3, 7, r"\\.\pipe\x"),
            r"--extcap-interface \\.\USBPcap3 --capture --fifo \\.\pipe\x --devices 7"
        );
    }

    #[test]
    fn a_hub_path_matches_only_its_own_node() {
        let id = r"USB\ROOT_HUB30\4&1A2B&0&0";
        let guid = "{f18a0e88-c30c-11d0-8815-00a0c906bed8}";
        for start in [r"\\?\", r"\??\"] {
            assert!(leads_to(
                &format!("{start}usb#root_hub30#4&1a2b&0&0#{guid}"),
                id
            ));
            assert!(!leads_to(
                &format!("{start}USB#ROOT_HUB30#4&1A2B&0&01#{guid}"),
                id
            ));
        }
        for path in ["", r"\\?\", r"\\?\USB#ROOT_HUB30", "ąęśćżźółń"] {
            assert!(!leads_to(path, id));
        }
    }

    #[test]
    fn interfaces_are_read_from_system_identifiers() {
        let model = "VID_1038&PID_183C";
        let number = |id| interface_number(id, model);
        assert_eq!(number(r"USB\VID_1038&PID_183C&MI_01\7&1&0&0001"), Some(1));
        assert_eq!(number(r"usb\vid_1038&pid_183c&mi_0a\7"), Some(10));
        assert_eq!(number(r"USB\VID_1038&PID_183C&LAMPARRAY\7"), None);
        assert_eq!(number(r"HID\VID_1038&PID_183D&MI_01\7"), None);
        assert_eq!(number("USB"), None);
        let class = |id| interface_class(id, 2);
        let keyboard = Interface {
            number: 2,
            class: 3,
            subclass: 1,
            protocol: 1,
        };
        assert_eq!(class(r"USB\Class_03&SubClass_01&Prot_01"), Some(keyboard));
        assert_eq!(class(r"USB\Class_03&SubClass_01"), None);
        assert_eq!(class(r"USB\COMPOSITE"), None);
        assert_eq!(class(r"USB\Class_+3&SubClass_01&Prot_01"), Some(keyboard));
    }

    #[test]
    fn a_program_that_anyone_can_replace_is_not_trusted() {
        let folder = tempfile::tempdir().unwrap();
        let file = folder.path().join("USBPcapCMD.exe");
        std::fs::write(&file, b"").unwrap();
        let system = std::env::var_os("SystemRoot").unwrap();
        let system = Path::new(&system).join("System32/cmd.exe");
        // Z uprawnieniami administratora i bez nich odpowiedź jest ta sama.
        assert!(is_safe_from_others(&system));
        assert!(!is_safe_from_others(&file));
        assert!(!is_safe_from_others(&folder.path().join("missing.exe")));
        let ordinary = |path: &Path| as_ordinary_user(|| is_protected(path));
        assert_eq!(ordinary(&system), Some(true));
        assert_eq!(ordinary(&file), Some(false));
        // Pozostałe wątki zachowują swoje prawa.
        std::fs::write(&file, b"still ours").unwrap();
    }

    #[test]
    #[ignore = "Odczyt stanu USBPcap na tym komputerze"]
    fn this_computer_reports_the_state_of_usbpcap() {
        eprintln!("{:?}, kontrolery: {:?}", availability(), controls());
        eprintln!("program: {:?}", program());
    }

    /// Żadne urządzenie nie dostaje tu żądania: odpowiada sterownik huba.
    #[test]
    #[ignore = "Odczyt adresów podłączonych urządzeń z Windows"]
    fn connected_devices_have_an_address_and_interfaces() {
        let devices = adapters::usb_instances();
        let mut found = 0;
        for device in &devices {
            let place = find(&device.id);
            found += usize::from(place.is_some());
            match place {
                Some(place) => {
                    let watch = Watch::new(&place).unwrap();
                    let start = std::time::Instant::now();
                    assert!((0..1000).all(|_| watch.is_here()));
                    let took = start.elapsed() / 1000;
                    let Place {
                        address,
                        bus,
                        interfaces,
                        ..
                    } = &place;
                    eprintln!(
                        "{:04X}:{:04X} bus {bus:?} address {address} check {took:?}",
                        device.vid, device.pid
                    );
                    for interface in interfaces {
                        eprintln!("  {interface:?}");
                    }
                    let mut place = place.clone();
                    describe(&mut place);
                    let device = &place.seat.device;
                    let ends: Vec<_> = device.pipes.iter().map(|pipe| (pipe[2], pipe[3])).collect();
                    eprintln!("  pipes {ends:02X?}");
                    for end in &place.details.endpoints {
                        eprintln!("  {end:?}");
                    }
                    for (number, report) in &place.details.report_descriptors {
                        let found = crate::privacy::collections(report).unwrap();
                        let inputs = crate::privacy::spot(Some(*number), Some(&found)).inputs;
                        let (count, length) = (found.len(), report.len());
                        eprintln!("  if{number}: {count} collections, {length} bytes, {inputs:?}");
                        // Z tego wynika, które punkty da się przypisać po raportach.
                        for one in crate::usb_record::sizes(report).unwrap() {
                            let (way, id, bytes) = (one.way, one.id, one.bits.div_ceil(8));
                            eprintln!("    {}: {way:?} {id:02X}, {bytes} bytes", one.collection);
                        }
                    }
                }
                None => eprintln!("{:04X}:{:04X} not found", device.vid, device.pid),
            }
        }
        assert!(found > 0, "{} devices", devices.len());
    }
}
