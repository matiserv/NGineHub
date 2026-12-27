//! Główny monitor: który to jest, czy wolno go czytać i ile nitów ma biel.
use windows::Win32::Devices::Display::*;
use windows::Win32::Foundation::{ERROR_SUCCESS, POINT};
use windows::Win32::Graphics::Gdi::{HMONITOR, MONITOR_DEFAULTTOPRIMARY, MonitorFromPoint};
use windows::Win32::System::StationsAndDesktops::{
    CloseDesktop, DESKTOP_CONTROL_FLAGS, DESKTOP_READOBJECTS, OpenInputDesktop,
};
use windows::Win32::UI::HiDpi::{
    DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2, SetThreadDpiAwarenessContext,
};

/// Silniki są programami konsolowymi i nie znają skalowania. Dotyczy to tylko
/// bieżącego wątku. `DuplicateOutput1` odmawia programom bez tej zgody.
pub(super) fn use_real_pixels() {
    // SAFETY: zwykłe ustawienie wątku, bez wskaźników.
    unsafe { SetThreadDpiAwarenessContext(DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2) };
}

pub(super) fn primary() -> HMONITOR {
    // SAFETY: zwykły odczyt. Główny monitor zawsze zaczyna się w punkcie 0, 0.
    unsafe { MonitorFromPoint(POINT::default(), MONITOR_DEFAULTTOPRIMARY) }
}

/// Ekranu blokady i pytania UAC nie wolno czytać nikomu poza systemem.
/// Sprawdzenie jest dużo tańsze niż nieudane tworzenie urządzenia D3D.
pub(super) fn is_readable() -> bool {
    // SAFETY: otwarty pulpit od razu zamykamy.
    unsafe {
        OpenInputDesktop(DESKTOP_CONTROL_FLAGS(0), false, DESKTOP_READOBJECTS)
            .map(|desktop| CloseDesktop(desktop))
            .is_ok()
    }
}

/// Biel zwykłych okien na monitorze o nazwie w stylu `\\.\DISPLAY1`.
pub(super) fn white_nits(device: &[u16; 32]) -> Option<f32> {
    let target = targets()?
        .into_iter()
        .find(|path| source_name(path).as_ref() == Some(device))?
        .targetInfo;
    let mut white = DISPLAYCONFIG_SDR_WHITE_LEVEL {
        header: DISPLAYCONFIG_DEVICE_INFO_HEADER {
            r#type: DISPLAYCONFIG_DEVICE_INFO_GET_SDR_WHITE_LEVEL,
            size: size_of::<DISPLAYCONFIG_SDR_WHITE_LEVEL>() as u32,
            adapterId: target.adapterId,
            id: target.id,
        },
        ..Default::default()
    };
    // SAFETY: nagłówek jest pierwszym polem struktury o podanym rozmiarze.
    let status = unsafe { DisplayConfigGetDeviceInfo((&raw mut white).cast()) };
    // 1000 oznacza 80 nitów.
    (status == 0 && white.SDRWhiteLevel > 0).then_some(white.SDRWhiteLevel as f32 * 0.08)
}

fn targets() -> Option<Vec<DISPLAYCONFIG_PATH_INFO>> {
    let (mut paths, mut modes) = (0, 0);
    // SAFETY: obie tablice mają długości, które podajemy w wywołaniu.
    unsafe {
        if GetDisplayConfigBufferSizes(QDC_ONLY_ACTIVE_PATHS, &mut paths, &mut modes)
            != ERROR_SUCCESS
        {
            return None;
        }
        let mut path = vec![DISPLAYCONFIG_PATH_INFO::default(); paths as usize];
        let mut mode = vec![DISPLAYCONFIG_MODE_INFO::default(); modes as usize];
        let status = QueryDisplayConfig(
            QDC_ONLY_ACTIVE_PATHS,
            &mut paths,
            path.as_mut_ptr(),
            &mut modes,
            mode.as_mut_ptr(),
            None,
        );
        path.truncate(paths as usize);
        (status == ERROR_SUCCESS).then_some(path)
    }
}

fn source_name(path: &DISPLAYCONFIG_PATH_INFO) -> Option<[u16; 32]> {
    let mut name = DISPLAYCONFIG_SOURCE_DEVICE_NAME {
        header: DISPLAYCONFIG_DEVICE_INFO_HEADER {
            r#type: DISPLAYCONFIG_DEVICE_INFO_GET_SOURCE_NAME,
            size: size_of::<DISPLAYCONFIG_SOURCE_DEVICE_NAME>() as u32,
            adapterId: path.sourceInfo.adapterId,
            id: path.sourceInfo.id,
        },
        ..Default::default()
    };
    // SAFETY: jak wyżej.
    (unsafe { DisplayConfigGetDeviceInfo((&raw mut name).cast()) } == 0)
        .then_some(name.viewGdiDeviceName)
}
