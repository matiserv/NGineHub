//! Sprzęt zgłoszony przez system, bez otwierania interfejsów HID i RGB.
//! Producent podsystemu GPU pochodzi z VBIOS, który można zmienić.

use std::sync::OnceLock;

mod bluetooth;
#[cfg(target_os = "linux")]
mod linux;
pub use bluetooth::{bluetooth_battery, bluetooth_descriptions, instance_for_hid, is_bluetooth};
#[cfg(target_os = "linux")]
use linux::base_board;
#[cfg(target_os = "linux")]
pub use linux::{adapters, usb_descriptions, usb_instance_for_hid, usb_instances, usb_node};
#[cfg(target_os = "linux")]
pub(crate) use linux::{usb_interface_for_hid, usb_model_for_hid};

/// Jedna migawka na przebieg wykrywania we wszystkich integracjach.
/// Każde źródło odczytujemy dopiero na pierwsze żądanie.
#[derive(Default)]
pub struct HardwareSnapshot {
    usb: OnceLock<Vec<UsbInstance>>,
    usb_descriptions: OnceLock<Vec<UsbDescription>>,
    bluetooth: OnceLock<Vec<UsbDescription>>,
    gpus: OnceLock<Vec<Adapter>>,
    board: OnceLock<Option<(String, String)>>,
}

impl HardwareSnapshot {
    pub fn usb(&self) -> &[UsbInstance] {
        self.usb.get_or_init(usb_instances)
    }

    /// Nazwy produktów są potrzebne tylko tam, gdzie wiele marek dzieli
    /// jeden identyfikator USB.
    pub fn usb_descriptions(&self) -> &[UsbDescription] {
        self.usb_descriptions.get_or_init(usb_descriptions)
    }

    /// Urządzenia HID połączone przez Bluetooth, z kluczem w `usb.id`.
    pub fn bluetooth(&self) -> &[UsbDescription] {
        self.bluetooth.get_or_init(bluetooth_descriptions)
    }

    pub fn gpus(&self) -> &[Adapter] {
        self.gpus.get_or_init(adapters)
    }

    pub fn base_board(&self) -> Option<(&str, &str)> {
        self.board
            .get_or_init(base_board)
            .as_ref()
            .map(|(vendor, model)| (vendor.as_str(), model.as_str()))
    }
}

#[cfg(windows)]
fn base_board() -> Option<(String, String)> {
    use windows::core::w;
    Some((
        bios_value(w!("BaseBoardManufacturer"))?,
        bios_value(w!("BaseBoardProduct"))?,
    ))
}

#[cfg(not(any(windows, target_os = "linux")))]
fn base_board() -> Option<(String, String)> {
    None
}

/// Wersja systemu do raportu, np. `Windows 11 25H2 26200.1234`.
#[cfg(windows)]
pub fn system() -> String {
    use windows::Win32::System::Registry::{HKEY_LOCAL_MACHINE, RRF_RT_REG_DWORD, RegGetValueW};
    use windows::core::w;
    let place = w!(r"SOFTWARE\Microsoft\Windows NT\CurrentVersion");
    let text = |key| registry_text(place, key).unwrap_or_default();
    let build = text(w!("CurrentBuildNumber"));
    // Nazwa produktu w rejestrze to „Windows 10” także w Windows 11.
    let name = match build.parse::<u32>() {
        Ok(22_000..) => "Windows 11",
        _ => "Windows 10",
    };
    let mut patch = 0u32;
    let mut bytes = size_of_val(&patch) as u32;
    // SAFETY: bufor ma rozmiar podany w bajtach i żyje do końca wywołania.
    let _ = unsafe {
        RegGetValueW(
            HKEY_LOCAL_MACHINE,
            place,
            w!("UBR"),
            RRF_RT_REG_DWORD,
            None,
            Some((&raw mut patch).cast()),
            Some(&mut bytes),
        )
    };
    format!("{name} {} {build}.{patch}", text(w!("DisplayVersion")))
}

#[cfg(target_os = "linux")]
pub fn system() -> String {
    let file = std::fs::read_to_string("/etc/os-release").unwrap_or_default();
    let mut lines = file.lines();
    let name = lines.find_map(|line| line.strip_prefix("PRETTY_NAME="));
    let session = std::env::var("XDG_SESSION_TYPE").unwrap_or_default();
    let name = name.unwrap_or("Linux").trim_matches('"');
    format!("{name} {session}").trim_end().to_owned()
}

#[cfg(not(any(windows, target_os = "linux")))]
pub fn system() -> String {
    std::env::consts::OS.to_owned()
}

#[cfg(windows)]
fn bios_value(key: windows::core::PCWSTR) -> Option<String> {
    registry_text(windows::core::w!(r"HARDWARE\DESCRIPTION\System\BIOS"), key)
}

#[cfg(windows)]
fn registry_text(place: windows::core::PCWSTR, key: windows::core::PCWSTR) -> Option<String> {
    use windows::Win32::System::Registry::{HKEY_LOCAL_MACHINE, RRF_RT_REG_SZ, RegGetValueW};

    let mut value = [0u16; 256];
    let mut bytes = size_of_val(&value) as u32;
    let status = unsafe {
        RegGetValueW(
            HKEY_LOCAL_MACHINE,
            place,
            key,
            RRF_RT_REG_SZ,
            None,
            Some(value.as_mut_ptr().cast()),
            Some(&mut bytes),
        )
    };
    if status.is_err() {
        return None;
    }
    display_name(&value)
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Adapter {
    pub vendor: u32,
    pub device: u32,
    pub subsystem: u32,
    pub name: String,
}

impl Adapter {
    /// Niskie 16 bitów SUBSYS oznacza dostawcę karty, wysokie jej wariant.
    pub fn subsystem_vendor(&self) -> u16 {
        self.subsystem as u16
    }
}

/// Odczyt na żądanie. Nie otwiera kontrolerów podświetlenia.
#[cfg(windows)]
pub fn adapters() -> Vec<Adapter> {
    use windows::Win32::Graphics::Dxgi::{CreateDXGIFactory1, IDXGIFactory1};

    let mut result = Vec::new();
    // SAFETY: fabryka i interfejsy adapterów żyją do końca odczytu.
    let Ok(factory) = (unsafe { CreateDXGIFactory1::<IDXGIFactory1>() }) else {
        return result;
    };
    for index in 0..64 {
        let Ok(adapter) = (unsafe { factory.EnumAdapters1(index) }) else {
            break;
        };
        let Ok(info) = (unsafe { adapter.GetDesc1() }) else {
            continue;
        };
        if let Some(name) = display_name(&info.Description) {
            result.push(Adapter {
                vendor: info.VendorId,
                device: info.DeviceId,
                subsystem: info.SubSysId,
                name,
            });
        }
    }
    result
}

#[cfg(not(any(windows, target_os = "linux")))]
pub fn adapters() -> Vec<Adapter> {
    Vec::new()
}

/// Jeden fizyczny węzeł USB. Identyfikator nie zawiera jawnego numeru seryjnego.
/// Gdy urządzenie nie zgłasza numeru, zmiana portu może zmienić jego tożsamość.
#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub struct UsbInstance {
    pub vid: u16,
    pub pid: u16,
    pub id: String,
}

/// Urządzenie USB razem z tekstami, które samo podaje systemowi.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct UsbDescription {
    pub usb: UsbInstance,
    pub product: String,
    /// Małymi literami. Pusty, gdy urządzenie nie ma numeru.
    pub serial: String,
}

impl UsbDescription {
    /// Nazwa dla numeru USB, którego używa kilka marek. Podaje to, co widzi
    /// Windows, a model marki tylko ze znakiem zapytania.
    pub fn possibly(&self, model: &str) -> String {
        match self.product.trim() {
            "" => format!("{model}?"),
            product => format!("{product} ({model}?)"),
        }
    }
}

pub fn present_usb_devices() -> Vec<(u16, u16)> {
    let mut models: Vec<_> = usb_instances()
        .into_iter()
        .map(|u| (u.vid, u.pid))
        .collect();
    models.dedup();
    models
}

#[cfg(windows)]
pub fn usb_instances() -> Vec<UsbInstance> {
    parse_usb_list(&present_usb_ids())
}

/// Windows zapamiętuje te teksty przy podłączeniu, więc nie otwieramy urządzeń.
#[cfg(windows)]
pub fn usb_descriptions() -> Vec<UsbDescription> {
    present_usb_ids()
        .split(|&unit| unit == 0)
        .take_while(|id| !id.is_empty())
        .filter_map(|id| {
            let id = String::from_utf16(id).ok()?;
            Some(UsbDescription {
                usb: physical_usb(&id)?,
                product: usb_product(&id)?,
                serial: usb_serial(&id),
            })
        })
        .collect()
}

#[cfg(not(any(windows, target_os = "linux")))]
pub fn usb_descriptions() -> Vec<UsbDescription> {
    Vec::new()
}

/// Bez numeru seryjnego Windows wpisuje w to miejsce położenie gniazda ze
/// znakami "&".
#[cfg(windows)]
fn usb_serial(id: &str) -> String {
    let instance = id.rsplit('\\').next().unwrap_or_default();
    match instance.contains('&') {
        true => String::new(),
        false => instance.to_ascii_lowercase(),
    }
}

/// For an opaque hub key find the original devnode only in the current
/// PnP snapshot. PKEY_Device_InstanceId can also supply a raw devnode.
#[cfg(windows)]
fn container_node(instance: &str, present: impl FnOnce() -> Vec<u16>) -> Option<String> {
    if instance.trim().is_empty() || instance.contains('\0') {
        return None;
    }
    if instance.len() != 32 || !instance.bytes().all(|b| b.is_ascii_hexdigit()) {
        return Some(instance.to_owned());
    }
    let ids = present();
    let mut matched = ids
        .split(|&unit| unit == 0)
        .take_while(|id| !id.is_empty())
        .filter_map(|id| String::from_utf16(id).ok())
        .filter(|id| physical_usb(id).is_some_and(|usb| usb.id.eq_ignore_ascii_case(instance)));
    let node = matched.next()?;
    matched
        .all(|other| other.eq_ignore_ascii_case(&node))
        .then_some(node)
}

/// Stable across USB interfaces (HID, audio, lighting) on one physical unit.
/// Missing, zero and shared root containers must never identify a peripheral.
#[cfg(windows)]
pub fn container_id(instance: &str) -> Option<windows::core::GUID> {
    use windows::Win32::Devices::{DeviceAndDriverInstallation::*, Properties::*};
    use windows::core::{GUID, HSTRING};
    let instance = container_node(instance, present_usb_ids)?;
    let mut node = 0;
    let mut id = GUID::zeroed();
    let mut kind = DEVPROPTYPE::default();
    let mut bytes = size_of::<GUID>() as u32;
    // SAFETY: the target is exactly the advertised size and remains live.
    let ok = unsafe {
        CM_Locate_DevNodeW(
            &mut node,
            &HSTRING::from(instance),
            CM_LOCATE_DEVNODE_NORMAL,
        ) == CR_SUCCESS
            && CM_Get_DevNode_PropertyW(
                node,
                &DEVPKEY_Device_ContainerId,
                &mut kind,
                Some((&raw mut id).cast()),
                &mut bytes,
                0,
            ) == CR_SUCCESS
    };
    (ok && kind == DEVPROP_TYPE_GUID
        && bytes == 16
        && id != GUID::zeroed()
        && id != GUID::from_u128(0x00000000_0000_0000_ffff_ffffffffffff))
    .then_some(id)
}

#[cfg(windows)]
fn usb_product(id: &str) -> Option<String> {
    use windows::Win32::Devices::DeviceAndDriverInstallation::{
        CM_Get_DevNode_PropertyW, CM_LOCATE_DEVNODE_NORMAL, CM_Locate_DevNodeW, CR_SUCCESS,
    };
    use windows::Win32::Devices::Properties::{
        DEVPKEY_Device_BusReportedDeviceDesc, DEVPROP_TYPE_STRING, DEVPROPTYPE,
    };
    use windows::core::HSTRING;

    let mut node = 0;
    let mut text = [0u16; 256];
    let mut bytes = size_of_val(&text) as u32;
    let mut kind = DEVPROPTYPE::default();
    // SAFETY: wszystkie bufory żyją do końca wywołań, a rozmiar jest w bajtach.
    let found = unsafe {
        CM_Locate_DevNodeW(&mut node, &HSTRING::from(id), CM_LOCATE_DEVNODE_NORMAL) == CR_SUCCESS
            && CM_Get_DevNode_PropertyW(
                node,
                &DEVPKEY_Device_BusReportedDeviceDesc,
                &mut kind,
                Some(text.as_mut_ptr().cast()),
                &mut bytes,
                0,
            ) == CR_SUCCESS
    };
    (found && kind == DEVPROP_TYPE_STRING)
        .then(|| display_name(&text))
        .flatten()
}

/// Lista zakończona zerami, dokładnie taka, jaką podaje Windows.
#[cfg(windows)]
pub(crate) fn present_usb_ids() -> Vec<u16> {
    use windows::Win32::Devices::DeviceAndDriverInstallation::{
        CM_GETIDLIST_FILTER_ENUMERATOR, CM_GETIDLIST_FILTER_PRESENT, CM_Get_Device_ID_List_SizeW,
        CM_Get_Device_ID_ListW, CR_BUFFER_SMALL, CR_SUCCESS,
    };
    use windows::core::w;

    let flags = CM_GETIDLIST_FILTER_PRESENT | CM_GETIDLIST_FILTER_ENUMERATOR;
    // Po podłączeniu urządzenia pomiędzy zapytaniami lista może urosnąć.
    for _ in 0..3 {
        let mut len = 0;
        if unsafe { CM_Get_Device_ID_List_SizeW(&mut len, w!("USB"), flags) } != CR_SUCCESS
            || !(2..=1_048_576).contains(&len)
        {
            break;
        }
        let mut ids = vec![0u16; len as usize];
        match unsafe { CM_Get_Device_ID_ListW(w!("USB"), &mut ids, flags) } {
            CR_SUCCESS => return ids,
            CR_BUFFER_SMALL => continue,
            _ => break,
        }
    }
    Vec::new()
}

#[cfg(not(any(windows, target_os = "linux")))]
pub fn usb_instances() -> Vec<UsbInstance> {
    Vec::new()
}

#[cfg(not(any(windows, target_os = "linux")))]
pub fn usb_instance_for_hid(_: &str) -> Option<String> {
    None
}

/// Część identyfikatora sprzętu między nazwą magistrali i numerem instancji,
/// np. VID_1038&PID_183C&MI_01.
pub fn usb_model_id(model: &str) -> Option<(u16, u16)> {
    fn number(field: &str, prefix: &str) -> Option<u16> {
        let digits = field.get(4..)?;
        if !field.get(..4)?.eq_ignore_ascii_case(prefix)
            || digits.len() != 4
            || !digits.bytes().all(|c| c.is_ascii_hexdigit())
        {
            return None;
        }
        u16::from_str_radix(digits, 16).ok()
    }

    let mut fields = model.split('&');
    Some((
        number(fields.next()?, "VID_")?,
        number(fields.next()?, "PID_")?,
    ))
}

/// Stały klucz interfejsu bez ujawniania w konfiguracji pełnej ścieżki
/// zawierającej numer seryjny. Istniejącego klucza USB nie haszujemy ponownie.
pub fn interface_key(path: &str) -> String {
    use sha2::{Digest, Sha256};
    let digest = Sha256::digest(path.to_ascii_lowercase().as_bytes());
    format!(
        "{:032x}",
        u128::from_be_bytes(digest[..16].try_into().unwrap())
    )
}

/// Interfejsy MI_00, MI_01 i LAMPARRAY mają wspólnego rodzica USB. Tylko on
/// stanowi osobny egzemplarz, również gdy kilka urządzeń ma taki sam PID.
#[cfg(windows)]
pub(crate) fn physical_usb(id: &str) -> Option<UsbInstance> {
    let normalized = id.to_ascii_lowercase();
    let (model, instance) = normalized.strip_prefix("usb\\")?.split_once('\\')?;
    if instance.is_empty()
        || model
            .split('&')
            .skip(2)
            .any(|field| field.starts_with("mi_") || field == "lamparray")
    {
        return None;
    }
    let (vid, pid) = usb_model_id(model)?;
    // Logitech G510 changes PID when a headset is plugged in. Keep its
    // original physical port/serial key while retaining the actual PID.
    let id = if (vid, pid) == (0x046d, 0xc22e) {
        interface_key(&normalized.replacen("pid_c22e", "pid_c22d", 1))
    } else {
        interface_key(&normalized)
    };
    Some(UsbInstance { vid, pid, id })
}

#[cfg(windows)]
fn parse_usb_list(ids: &[u16]) -> Vec<UsbInstance> {
    let mut devices: Vec<_> = ids
        .split(|&ch| ch == 0)
        .take_while(|id| !id.is_empty())
        .filter_map(|id| physical_usb(&String::from_utf16(id).ok()?))
        .collect();
    devices.sort_unstable();
    devices.dedup();
    devices
}

/// Węzeł kolekcji HID i jego identyfikator, bez otwierania uchwytu.
#[cfg(windows)]
fn hid_node(path: &str) -> Option<(u32, String)> {
    use windows::Win32::Devices::DeviceAndDriverInstallation::{
        CM_Get_Device_Interface_PropertyW, CM_LOCATE_DEVNODE_NORMAL, CM_Locate_DevNodeW,
        CR_SUCCESS, MAX_DEVICE_ID_LEN,
    };
    use windows::Win32::Devices::Properties::{
        DEVPKEY_Device_InstanceId, DEVPROP_TYPE_STRING, DEVPROPTYPE,
    };
    use windows::core::{HSTRING, PCWSTR};

    if path.is_empty() || path.contains('\0') {
        return None;
    }
    let mut id = [0u16; MAX_DEVICE_ID_LEN as usize];
    let mut bytes = size_of_val(&id) as u32;
    let mut kind = DEVPROPTYPE::default();
    let mut node = 0;
    // SAFETY: rozmiar właściwości podajemy w bajtach. Wskaźnik przekazujemy
    // dalej tylko dla zakończonego zerem identyfikatora typu UTF-16.
    let result = unsafe {
        CM_Get_Device_Interface_PropertyW(
            &HSTRING::from(path),
            &DEVPKEY_Device_InstanceId,
            &mut kind,
            Some(id.as_mut_ptr().cast()),
            &mut bytes,
            0,
        )
    };
    if result != CR_SUCCESS || kind != DEVPROP_TYPE_STRING || !id.contains(&0) {
        return None;
    }
    if unsafe { CM_Locate_DevNodeW(&mut node, PCWSTR(id.as_ptr()), CM_LOCATE_DEVNODE_NORMAL) }
        != CR_SUCCESS
    {
        return None;
    }
    Some((node, display_name(&id)?))
}

#[cfg(windows)]
fn parent_node(node: u32) -> Option<(u32, String)> {
    use windows::Win32::Devices::DeviceAndDriverInstallation::{
        CM_Get_Device_IDW, CM_Get_Parent, CR_SUCCESS, MAX_DEVICE_ID_LEN,
    };
    let mut id = [0u16; MAX_DEVICE_ID_LEN as usize];
    let mut parent = 0;
    // SAFETY: bufor ma największą długość, jaką podaje Windows.
    let found = unsafe {
        CM_Get_Parent(&mut parent, node, 0) == CR_SUCCESS
            && CM_Get_Device_IDW(parent, &mut id, 0) == CR_SUCCESS
    };
    found.then(|| Some((parent, display_name(&id)?)))?
}

/// Powiąż dokładną ścieżkę z hidapi z tym samym węzłem, który widzi skan.
/// Nie otwieramy uchwytu HID. Nie wybieramy zastępczej myszy na podstawie PID.
#[cfg(windows)]
pub fn usb_instance_for_hid(path: &str) -> Option<String> {
    let (mut node, mut id) = hid_node(path)?;
    for _ in 0..8 {
        if let Some(device) = physical_usb(&id) {
            return Some(device.id);
        }
        (node, id) = parent_node(node)?;
    }
    None
}

/// Przytnij stały bufor Windows do faktycznego końca tekstu UTF-16.
pub fn display_name(value: &[u16]) -> Option<String> {
    let len = value
        .iter()
        .position(|&unit| unit == 0)
        .unwrap_or(value.len());
    let name = String::from_utf16(&value[..len]).ok()?;
    let name = name.trim();
    (!name.is_empty() && !name.chars().any(char::is_control)).then(|| name.to_owned())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    #[cfg(windows)]
    fn g510_audio_switch_preserves_only_the_same_port() {
        let keyboard = physical_usb(r"USB\VID_046D&PID_C22D\6&123&0&3").unwrap();
        let audio = physical_usb(r"USB\VID_046D&PID_C22E\6&123&0&3").unwrap();
        let another = physical_usb(r"USB\VID_046D&PID_C22E\6&123&0&4").unwrap();
        assert_eq!(keyboard.id, audio.id);
        assert_ne!(audio.id, another.id);
        assert_ne!(keyboard.pid, audio.pid);
    }
    #[cfg(windows)]
    #[test]
    fn opaque_container_keys_resolve_only_the_exact_physical_instance() {
        let one = r"USB\VID_1038&PID_183C\one";
        let two = r"USB\VID_1038&PID_183C\two";
        let child = r"USB\VID_1038&PID_183C&MI_02\child";
        let present = || {
            format!("{one}\0{child}\0{two}\0\0")
                .encode_utf16()
                .collect()
        };
        let key = physical_usb(two).unwrap().id;
        assert_eq!(
            container_node(&key.to_ascii_uppercase(), present).as_deref(),
            Some(two)
        );
        assert_eq!(container_node(&interface_key(child), present), None);
        assert_eq!(container_node(&key, Vec::new), None);
        assert_eq!(
            container_node(child, || unreachable!()).as_deref(),
            Some(child)
        );
        assert_eq!(container_node("x\0y", || unreachable!()), None);
    }

    #[test]
    #[cfg(windows)]
    fn usb_instances_keep_only_physical_nodes_and_separate_identical_mice() {
        let ids: Vec<_> = concat!(
            "USB\\VID_1038&PID_183C\\test\0",
            "usb\\vid_1038&pid_183c\\TEST\0",
            "usb\\vid_1038&pid_183c&mi_01\\child\0",
            "usb\\vid_1038&pid_183c\\second\0",
            "USB\\VID_048D&PID_5702\\board\0",
            "USB\\VID_1038&PID_183C0\\bad\0",
            "USB\\ROOT_HUB30\\VID_1234&PID_1234\0",
            "HID\\VID_1234&PID_1234\\other\0",
            "USB\\VID_+123&PID_0000\\invalid\0\0"
        )
        .encode_utf16()
        .collect();
        let devices = parse_usb_list(&ids);
        assert_eq!(devices.len(), 3);
        assert_eq!(devices[0].vid, 0x048d);
        assert_eq!(devices[1].pid, 0x183c);
        assert_eq!(devices[2].pid, 0x183c);
        assert_ne!(devices[1].id, devices[2].id);
        assert!(devices.iter().all(|d| d.id.len() == 32));
        assert!(usb_instance_for_hid("").is_none());
    }

    #[test]
    #[cfg(windows)]
    fn g502_lighting_and_hid_collections_are_not_separate_mice() {
        let nodes = concat!(
            "USB\\VID_046D&PID_C08B\\mouse-a\0",
            "USB\\VID_046D&PID_C08B&MI_00\\interface-a\0",
            "USB\\VID_046D&PID_C08B&MI_01\\interface-b\0",
            "HID\\VID_046D&PID_C08B&MI_00\\mouse\0",
            "HID\\VID_046D&PID_C08B&MI_01&COL01\\keyboard\0",
            "HID\\VID_046D&PID_C08B&MI_01&COL02\\hid2\0",
            "HID\\VID_046D&PID_C08B&MI_01&COL03\\hid3\0",
            "HID\\VID_046D&PID_C08B&MI_01&COL04\\hid4\0",
            "HID\\VID_046D&PID_C08B&MI_01&COL05\\hid5\0",
            "USB\\VID_046D&PID_C08B&LAMPARRAY\\lighting-a\0",
        );
        let scan = |ids: &str| parse_usb_list(&ids.encode_utf16().chain([0]).collect::<Vec<_>>());
        let mouse = physical_usb(r"USB\VID_046D&PID_C08B\mouse-a").unwrap();
        assert_eq!(scan(nodes).as_slice(), std::slice::from_ref(&mouse));
        let second =
            "USB\\VID_046D&PID_C08B\\mouse-b\0usb\\vid_046d&pid_c08b&lamparray\\lighting-b\0";
        let pair = scan(&format!("{nodes}{second}"));
        assert_eq!(pair.len(), 2);
        assert!(pair.contains(&mouse));
        assert!(scan("USB\\VID_046D&PID_C08B&LAMPARRAY\\lighting-a\0").is_empty());
    }

    #[test]
    #[cfg(windows)]
    fn a_port_position_is_not_mistaken_for_a_serial_number() {
        assert_eq!(usb_serial(r"USB\VID_1234&PID_0001\6&1A2B&0&3"), "");
        let vial = usb_serial(r"USB\VID_1234&PID_0001\vial:F64C2B3C");
        assert_eq!(vial, "vial:f64c2b3c");
    }

    #[test]
    #[ignore = "Odczyt nazw podłączonych urządzeń z Windows"]
    fn connected_devices_report_their_names() {
        let known = usb_instances();
        let described = usb_descriptions();
        assert!(!described.is_empty());
        assert!(described.iter().all(|d| known.contains(&d.usb)));
        for device in described {
            let usb = &device.usb;
            eprintln!("{:04X}:{:04X} {}", usb.vid, usb.pid, device.product);
        }
    }

    #[test]
    fn reads_only_the_name_inside_the_windows_buffer() {
        assert_eq!(display_name(&[65, 66, 0, 67]).as_deref(), Some("AB"));
        assert_eq!(display_name(&[0; 128]), None);
        assert_eq!(display_name(&[65, 10, 66]), None);
        assert_eq!(display_name(&[0xd800]), None);
    }
}
