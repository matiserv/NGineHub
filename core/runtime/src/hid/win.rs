use std::ffi::c_void;
use std::sync::Arc;
use windows::Win32::Devices::DeviceAndDriverInstallation::{
    CM_GET_DEVICE_INTERFACE_LIST_PRESENT, CM_Get_Device_Interface_List_SizeW,
    CM_Get_Device_Interface_ListW, CM_NOTIFY_ACTION, CM_NOTIFY_ACTION_DEVICEINTERFACEREMOVAL,
    CM_NOTIFY_EVENT_DATA, CM_NOTIFY_EVENT_DATA_0_0, CM_NOTIFY_FILTER, CM_NOTIFY_FILTER_0,
    CM_NOTIFY_FILTER_0_0, CM_NOTIFY_FILTER_TYPE_DEVICEINTERFACE, CM_Register_Notification,
    CM_Unregister_Notification, CR_BUFFER_SMALL, CR_SUCCESS, HCMNOTIFICATION,
};
use windows::Win32::Devices::HumanInterfaceDevice::{
    GUID_DEVINTERFACE_HID, HIDP_BUTTON_CAPS, HIDP_CAPS, HIDP_REPORT_TYPE, HIDP_STATUS_SUCCESS,
    HIDP_VALUE_CAPS, HidD_FreePreparsedData, HidD_GetPreparsedData, HidP_Feature,
    HidP_GetButtonCaps, HidP_GetCaps, HidP_GetValueCaps, HidP_Input, HidP_Output,
    PHIDP_PREPARSED_DATA,
};
use windows::core::GUID;

use super::Shape;
use crate::privacy::{self, Collection, Spot};

/// None oznacza błąd systemowy. Pusta lista oznacza odłączenie sprzętu.
pub fn interface_paths(class: &GUID) -> Option<Vec<String>> {
    let flags = CM_GET_DEVICE_INTERFACE_LIST_PRESENT;
    for _ in 0..3 {
        let mut len = 0;
        if unsafe { CM_Get_Device_Interface_List_SizeW(&mut len, class, None, flags) } != CR_SUCCESS
            || !(1..=4_194_304).contains(&len)
        {
            return None;
        }
        let mut data = vec![0u16; len as usize];
        match unsafe { CM_Get_Device_Interface_ListW(class, None, &mut data, flags) } {
            CR_SUCCESS => {
                return Some(
                    data.split(|&v| v == 0)
                        .take_while(|path| !path.is_empty())
                        .filter_map(|path| String::from_utf16(path).ok())
                        .collect(),
                );
            }
            CR_BUFFER_SMALL => continue,
            _ => return None,
        }
    }
    None
}

pub fn paths() -> Option<Vec<String>> {
    interface_paths(&GUID_DEVINTERFACE_HID)
}

/// Czyta opis kolekcji z systemu. Uchwyt bez praw dostępu niczego nie wysyła
/// i nie przeszkadza innym programom.
fn described<T>(path: &str, read: impl FnOnce(&HIDP_CAPS, PHIDP_PREPARSED_DATA) -> T) -> Option<T> {
    use std::os::windows::io::{AsRawHandle, FromRawHandle, OwnedHandle};
    use windows::Win32::Foundation::HANDLE;
    use windows::Win32::Storage::FileSystem::{
        CreateFileW, FILE_FLAGS_AND_ATTRIBUTES, FILE_SHARE_READ, FILE_SHARE_WRITE, OPEN_EXISTING,
    };
    use windows::core::HSTRING;
    // SAFETY: uchwyt zamyka OwnedHandle, a opis zwalniamy raz, po ostatnim użyciu.
    unsafe {
        let share = FILE_SHARE_READ | FILE_SHARE_WRITE;
        let plain = FILE_FLAGS_AND_ATTRIBUTES(0);
        let path = HSTRING::from(path);
        let file = CreateFileW(&path, 0, share, None, OPEN_EXISTING, plain, None).ok()?;
        let file = OwnedHandle::from_raw_handle(file.0);
        let mut description = PHIDP_PREPARSED_DATA::default();
        if !HidD_GetPreparsedData(HANDLE(file.as_raw_handle()), &mut description) {
            return None;
        }
        let mut caps = HIDP_CAPS::default();
        let known = HidP_GetCaps(description, &mut caps) == HIDP_STATUS_SUCCESS;
        let found = known.then(|| read(&caps, description));
        HidD_FreePreparsedData(description);
        found
    }
}

type Counts = (HIDP_REPORT_TYPE, u16, u16);

/// windows-native dopełnia krótkie raporty i obcina zbyt długie do tego rozmiaru.
pub(super) fn output_length(path: &str) -> Option<usize> {
    described(path, |caps, _| usize::from(caps.OutputReportByteLength))
}

pub(super) fn feature_length(path: &str) -> Option<usize> {
    described(path, |caps, _| usize::from(caps.FeatureReportByteLength))
}

fn counts(caps: &HIDP_CAPS) -> [Counts; 3] {
    [
        (
            HidP_Input,
            caps.NumberInputButtonCaps,
            caps.NumberInputValueCaps,
        ),
        (
            HidP_Output,
            caps.NumberOutputButtonCaps,
            caps.NumberOutputValueCaps,
        ),
        (
            HidP_Feature,
            caps.NumberFeatureButtonCaps,
            caps.NumberFeatureValueCaps,
        ),
    ]
}

pub(super) fn shape(path: &str) -> Option<Shape> {
    described(path, |caps, description| Shape {
        input: caps.InputReportByteLength,
        output: caps.OutputReportByteLength,
        feature: caps.FeatureReportByteLength,
        reports: ['i', 'o', 'f']
            .into_iter()
            .zip(counts(caps))
            .flat_map(|(mark, counts)| {
                // SAFETY: opis żyje do końca `described`.
                let fields = unsafe { fields(counts, description) };
                let mut ids: Vec<_> = fields.into_iter().map(|(id, _)| id).collect();
                ids.sort_unstable();
                ids.dedup();
                ids.into_iter().map(move |id| (mark, id))
            })
            .collect(),
    })
}

/// Windows ma osobną ścieżkę dla każdej kolekcji. Kolekcja producenta też może
/// mieć w raporcie przyciski albo ruch.
pub(crate) fn spot(path: &str) -> Spot {
    let collection = described(path, |caps, description| {
        let [input, output, feature] = counts(caps).map(|counts| {
            // SAFETY: opis żyje do końca `described`.
            unsafe { fields(counts, description) }
        });
        let all = [&input, &output, &feature].into_iter().flatten();
        let reports = all.map(|(id, _)| *id).collect();
        let usage = (caps.UsagePage, caps.Usage);
        Collection::new(usage, reports, input.iter().copied())
    });
    privacy::spot(
        interface_in(path),
        collection.as_ref().map(std::slice::from_ref),
    )
}

/// Część ścieżki z modelem, np. `vid_046d&pid_c08b&mi_01&col02`.
fn hardware(path: &str) -> Option<&str> {
    path.split('#').nth(1)
}

pub(crate) fn model(path: &str) -> Option<(u16, u16)> {
    crate::adapters::usb_model_id(hardware(path)?)
}

fn interface_in(path: &str) -> Option<u8> {
    let mut fields = hardware(path)?.split('&');
    let is_interface = |field: &&str| {
        let start = field.get(..3);
        start.is_some_and(|start| start.eq_ignore_ascii_case("mi_"))
    };
    u8::from_str_radix(fields.find(is_interface)?.get(3..)?, 16).ok()
}

/// Ścieżka należy na stałe do jednego egzemplarza, więc numer z listy hidapi
/// zawsze jest jego.
pub(super) fn serial(_: &str) -> Option<String> {
    None
}

/// Opis raportów jednej kolekcji. Windows nie udostępnia oryginału, więc hidapi
/// odtwarza go z danych systemu. Bez `open_path`, bo dziennik jest dla rozmów,
/// a tu niczego nie wysyłamy.
pub(super) fn descriptor(path: &str) -> Option<Vec<u8>> {
    let watched = super::lent::Watched::new(path, None).ok()?;
    // Otwarcie w hidapi pyta urządzenie o nazwę i numer.
    let _held = watched.enter().ok()?;
    let path = std::ffi::CString::new(path).ok()?;
    crate::trace::tolerating(|| {
        let device = super::with_api(false, |api| api.open_path(&path)).ok()?;
        let mut data = [0; super::MAX_REPORT_DESCRIPTOR_SIZE];
        let length = device.get_report_descriptor(&mut data).ok()?;
        data.get(..length).map(<[u8]>::to_vec)
    })
}

/// Numery raportów jednego rodzaju i strony HID ich pól.
///
/// # Safety
/// Opis pochodzi z `HidD_GetPreparsedData` i nie został jeszcze zwolniony.
unsafe fn fields(
    (kind, buttons, values): Counts,
    description: PHIDP_PREPARSED_DATA,
) -> Vec<(u8, u16)> {
    let mut all = Vec::new();
    // SAFETY: długości buforów podajemy tak, jak zwrócił je system.
    unsafe {
        let mut found = vec![HIDP_BUTTON_CAPS::default(); buttons.into()];
        let mut count = buttons;
        if count > 0
            && HidP_GetButtonCaps(kind, found.as_mut_ptr(), &mut count, description)
                == HIDP_STATUS_SUCCESS
        {
            let found = found.iter().take(count.into());
            all.extend(found.map(|caps| (caps.ReportID, caps.UsagePage)));
        }
        let mut found = vec![HIDP_VALUE_CAPS::default(); values.into()];
        let mut count = values;
        if count > 0
            && HidP_GetValueCaps(kind, found.as_mut_ptr(), &mut count, description)
                == HIDP_STATUS_SUCCESS
        {
            let found = found.iter().take(count.into());
            all.extend(found.map(|caps| (caps.ReportID, caps.UsagePage)));
        }
    }
    all
}

pub struct Watch {
    handle: HCMNOTIFICATION,
    context: Arc<Callback>,
}

impl Drop for Watch {
    fn drop(&mut self) {
        // Po pomyślnym wyrejestrowaniu żaden callback nie użyje już context.
        // Przy błędzie zachowujemy jedną referencję na potrzeby Windows.
        let status = unsafe { CM_Unregister_Notification(self.handle) };
        if status != CR_SUCCESS {
            std::mem::forget(self.context.clone());
            crate::trace::error(
                "hid",
                format_args!("notifications not released: {status:?}"),
            );
        }
    }
}

type Callback = Box<dyn Fn(Option<String>) + Send + Sync>;

/// Windows przekazuje zamkniętą ścieżkę przy odłączeniu, None przy ponownym skanie.
/// Callback powinien jedynie powiadomić wątek roboczy.
pub fn watch(notify: impl Fn(Option<String>) + Send + Sync + 'static) -> Option<Watch> {
    unsafe extern "system" fn changed(
        _: HCMNOTIFICATION,
        context: *const c_void,
        action: CM_NOTIFY_ACTION,
        event: *const CM_NOTIFY_EVENT_DATA,
        bytes: u32,
    ) -> u32 {
        // SAFETY: kontekst żyje do zakończenia CM_Unregister_Notification.
        let callback = unsafe { &*context.cast::<Callback>() };
        let removed = if action == CM_NOTIFY_ACTION_DEVICEINTERFACEREMOVAL && !event.is_null() {
            // SAFETY: Windows określa długość zmiennej części przez EventDataSize.
            let data = unsafe { std::slice::from_raw_parts(event.cast::<u8>(), bytes as usize) };
            removed_path(data)
        } else {
            None
        };
        let _ = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| callback(removed)));
        0
    }
    let filter = CM_NOTIFY_FILTER {
        cbSize: size_of::<CM_NOTIFY_FILTER>() as u32,
        FilterType: CM_NOTIFY_FILTER_TYPE_DEVICEINTERFACE,
        u: CM_NOTIFY_FILTER_0 {
            DeviceInterface: CM_NOTIFY_FILTER_0_0 {
                ClassGuid: GUID_DEVINTERFACE_HID,
            },
        },
        ..Default::default()
    };
    let context: Arc<Callback> = Arc::new(Box::new(notify));
    let mut handle = HCMNOTIFICATION::default();
    let status = unsafe {
        CM_Register_Notification(
            &filter,
            Some(Arc::as_ptr(&context).cast()),
            Some(changed),
            &mut handle,
        )
    };
    if status != CR_SUCCESS {
        crate::trace::error("hid", format_args!("no device notifications: {status:?}"));
        return None;
    }
    Some(Watch { handle, context })
}

// SymbolicLink jest tablicą o zmiennym rozmiarze. Nie zakładamy,
// że za jej buforem znajduje się jeszcze jeden znak kończący.
const PATH_OFFSET: usize = std::mem::offset_of!(CM_NOTIFY_EVENT_DATA, u)
    + std::mem::offset_of!(CM_NOTIFY_EVENT_DATA_0_0, SymbolicLink);

fn removed_path(data: &[u8]) -> Option<String> {
    let path: Vec<u16> = data
        .get(PATH_OFFSET..)?
        .as_chunks::<2>()
        .0
        .iter()
        .map(|pair| u16::from_le_bytes([pair[0], pair[1]]))
        .collect();
    let end = path.iter().position(|&n| n == 0)?;
    if end == 0 {
        return None;
    }
    String::from_utf16(&path[..end]).ok()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    #[ignore = "Odczyt opisów HID z systemu bez wysyłania raportów"]
    fn physical_collections_have_lengths_and_report_numbers() {
        let found = crate::hid::survey();
        for item in &found {
            eprintln!("{item:04x?}");
        }
        assert!(found.iter().any(|item| item.shape.input > 0));
    }
    #[test]
    fn removal_reads_only_the_reported_symbolic_link() {
        let mut data = vec![0; PATH_OFFSET];
        assert!(removed_path(&data[..4]).is_none());
        data.extend("hid#device#2".encode_utf16().flat_map(u16::to_le_bytes));
        assert!(removed_path(&data).is_none());
        data.extend([0, 0, 1, 0]);
        assert_eq!(removed_path(&data).as_deref(), Some("hid#device#2"));
    }
}
