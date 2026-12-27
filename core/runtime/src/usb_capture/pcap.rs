//! Ramka formatu pcap: nagłówek pliku i pakietu. Rodzaj danych podaje sam
//! strumień, więc żaden system nie udaje drugiego.

pub(super) const FILE_HEADER: usize = 24;
pub(super) const RECORD_HEADER: usize = 16;
/// USBPcap: każdy pakiet zaczyna się nagłówkiem z `USBPcap.h`.
pub(super) const LINK_USBPCAP: u32 = 249;
/// usbmon: 64 bajty `struct mon_bin_hdr`, a po nich dane.
pub(super) const LINK_USBMON: u32 = 220;
/// Pakiet dłuższy od każdego, jaki zapisze USBPcap (65 535 bajtów) albo usbmon
/// z domyślnym buforem. Taka liczba oznacza uszkodzone dane.
pub(super) const LONGEST: usize = 256 << 10;

/// Czasy w mikrosekundach, liczby w kolejności bajtów tego komputera.
pub(super) fn file_header(link: u32) -> [u8; FILE_HEADER] {
    let mut header = [0; FILE_HEADER];
    header[..4].copy_from_slice(&0xa1b2_c3d4u32.to_ne_bytes());
    header[4..6].copy_from_slice(&2u16.to_ne_bytes());
    header[6..8].copy_from_slice(&4u16.to_ne_bytes());
    header[16..20].copy_from_slice(&(LONGEST as u32).to_ne_bytes());
    header[20..].copy_from_slice(&link.to_ne_bytes());
    header
}

/// `kept` to liczba bajtów w strumieniu, a `whole` przed przycięciem.
/// Poza testami tylko dla opisów, które Windows dopisuje sam. Gotowe pakiety
/// zapisuje w obu systemach program z prawami.
#[cfg(any(windows, test))]
pub(super) fn record_header(
    seconds: u32,
    micros: u32,
    kept: u32,
    whole: u32,
) -> [u8; RECORD_HEADER] {
    let mut header = [0; RECORD_HEADER];
    let fields = [seconds, micros, kept, whole];
    for (field, value) in header.as_chunks_mut().0.iter_mut().zip(fields) {
        *field = value.to_ne_bytes();
    }
    header
}

/// Chwila z nagłówka pakietu, w mikrosekundach.
pub(super) fn moment(record: &[u8]) -> Option<super::Moment> {
    let number = |at| {
        let bytes = record.get(at..)?.first_chunk()?;
        Some(super::Moment::from(u32::from_ne_bytes(*bytes)))
    };
    Some(number(0)? * 1_000_000 + number(4)?)
}
