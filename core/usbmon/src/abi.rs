//! Binarne ABI usbmon. Jądro nie udostępnia tych definicji w nagłówkach, więc
//! układ struktur pochodzi z dokumentacji, a zgodność pilnuje kompilator.
//!
//! Numer `ioctl` zawiera rozmiar struktury, a ten zależy od długości wskaźnika.
//! Program 32-bitowy na 64-bitowym jądrze musi więc podać rozmiar 32-bitowy
//! i wtedy odpowiada mu warstwa zgodności jądra.

use std::ffi::c_int;
use std::mem::{offset_of, size_of};

/// Inne rodziny procesorów (MIPS, PowerPC, SPARC, Alpha) inaczej kodują
/// kierunek i rozmiar w numerze `ioctl`.
#[cfg(not(any(
    target_arch = "x86",
    target_arch = "x86_64",
    target_arch = "arm",
    target_arch = "aarch64",
    target_arch = "riscv64",
    target_arch = "loongarch64"
)))]
compile_error!("Numery ioctl usbmon sprawdzono tylko dla x86, ARM, RISC-V i LoongArch.");

/// `struct usbmon_packet`. Każde pole przyjmuje dowolne bity.
#[repr(C)]
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Packet {
    /// Adres URB w pamięci jądra. Poza tym programem go nie pokazujemy.
    pub id: u64,
    /// `S` żądanie, `C` zakończenie, `E` żądanie odrzucone.
    pub kind: u8,
    pub transfer: u8,
    /// Najstarszy bit oznacza kierunek do komputera.
    pub endpoint: u8,
    pub address: u8,
    pub bus: u16,
    /// Zero, gdy `setup` zawiera prawdziwe żądanie.
    pub setup_flag: u8,
    /// Zero, gdy za nagłówkiem mogą być dane.
    pub data_flag: u8,
    pub seconds: i64,
    pub micros: i32,
    pub status: i32,
    /// Długość z żądania albo faktycznie przesłana.
    pub length: u32,
    /// Ile z tego zatrzymało jądro.
    pub captured: u32,
    pub setup: [u8; 8],
    pub interval: i32,
    pub start_frame: i32,
    pub flags: u32,
    pub descriptors: u32,
}

pub const PACKET: usize = 64;
const _: () = {
    assert!(size_of::<Packet>() == PACKET);
    assert!(offset_of!(Packet, kind) == 8);
    assert!(offset_of!(Packet, transfer) == 9);
    assert!(offset_of!(Packet, endpoint) == 10);
    assert!(offset_of!(Packet, address) == 11);
    assert!(offset_of!(Packet, bus) == 12);
    assert!(offset_of!(Packet, setup_flag) == 14);
    assert!(offset_of!(Packet, data_flag) == 15);
    assert!(offset_of!(Packet, seconds) == 16);
    assert!(offset_of!(Packet, micros) == 24);
    assert!(offset_of!(Packet, status) == 28);
    assert!(offset_of!(Packet, length) == 32);
    assert!(offset_of!(Packet, captured) == 36);
    assert!(offset_of!(Packet, setup) == 40);
    assert!(offset_of!(Packet, interval) == 48);
    assert!(offset_of!(Packet, start_frame) == 52);
    assert!(offset_of!(Packet, flags) == 56);
    assert!(offset_of!(Packet, descriptors) == 60);
};

impl Packet {
    pub fn from_bytes(bytes: &[u8; PACKET]) -> Self {
        // SAFETY: rozmiary są równe, a struktura składa się z samych liczb.
        unsafe { std::mem::transmute(*bytes) }
    }

    pub fn to_bytes(&self) -> [u8; PACKET] {
        // SAFETY: jak wyżej. Suma pól to 64 bajty, więc nie ma między nimi
        // niezapisanych przerw.
        unsafe { std::mem::transmute(*self) }
    }
}

/// Numeracja usbmon, inna niż w opisie endpointu.
pub mod transfer {
    pub const ISOCHRONOUS: u8 = 0;
    pub const INTERRUPT: u8 = 1;
    pub const CONTROL: u8 = 2;
    pub const BULK: u8 = 3;
}

pub const TO_COMPUTER: u8 = 0x80;

/// `struct mon_bin_get`
#[repr(C)]
#[derive(Debug)]
pub struct Get {
    pub header: *mut Packet,
    pub data: *mut u8,
    /// `size_t`
    pub room: usize,
}

/// `struct mon_bin_mfetch`. Do odbierania wielu zdarzeń naraz przez `mmap`.
/// Dziś nieużywane, patrz `Source`.
#[repr(C)]
#[derive(Debug)]
pub struct Fetch {
    pub offsets: *mut u32,
    pub fetch: u32,
    pub flush: u32,
}

/// `struct mon_bin_stats`
#[repr(C)]
#[derive(Clone, Copy, Debug, Default)]
pub struct Stats {
    /// Zdarzenia czekające w buforze.
    pub queued: u32,
    /// Zgubione od poprzedniego pytania.
    pub dropped: u32,
}

/// Te same struktury widziane przez program 32-bitowy.
#[repr(C)]
struct Get32 {
    header: u32,
    data: u32,
    room: u32,
}

#[repr(C)]
struct Fetch32 {
    offsets: u32,
    fetch: u32,
    flush: u32,
}

const _: () = {
    assert!(size_of::<Get32>() == 12 && size_of::<Fetch32>() == 12);
    assert!(size_of::<Stats>() == 8);
    assert!(offset_of!(Stats, queued) == 0 && offset_of!(Stats, dropped) == 4);
    let pointer = size_of::<usize>();
    assert!(size_of::<Get>() == 3 * pointer);
    assert!(offset_of!(Get, data) == pointer && offset_of!(Get, room) == 2 * pointer);
    assert!(size_of::<Fetch>() == pointer + 8);
    assert!(offset_of!(Fetch, fetch) == pointer && offset_of!(Fetch, flush) == pointer + 4);
};

const MAGIC: u32 = 0x92;
const NONE: u32 = 0;
const WRITE: u32 = 1;
const READ: u32 = 2;

/// `_IOC` z `asm-generic/ioctl.h`: 8 bitów numeru, 8 rodziny, 14 rozmiaru, 2
/// kierunku.
const fn code(direction: u32, number: u32, size: usize) -> u32 {
    assert!(size < 1 << 14 && number < 1 << 8);
    direction << 30 | (size as u32) << 16 | MAGIC << 8 | number
}

pub const STATS: u32 = code(READ, 3, size_of::<Stats>());
pub const SET_RING: u32 = code(NONE, 4, 0);
pub const RING: u32 = code(NONE, 5, 0);
pub const FETCH: u32 = code(READ | WRITE, 7, size_of::<Fetch>());
/// Zwraca cały nagłówek. Starsze `MON_IOCX_GET` podaje tylko 48 bajtów.
pub const GET: u32 = code(WRITE, 10, size_of::<Get>());

/// Znane wartości dla obu długości wskaźnika. Pilnują obliczeń powyżej.
const _: () = {
    assert!(STATS == 0x8008_9203);
    assert!(SET_RING == 0x9204 && RING == 0x9205);
    assert!(code(WRITE, 10, size_of::<Get32>()) == 0x400c_920a);
    assert!(code(READ | WRITE, 7, size_of::<Fetch32>()) == 0xc00c_9207);
    #[cfg(target_pointer_width = "64")]
    assert!(GET == 0x4018_920a && FETCH == 0xc010_9207);
    #[cfg(target_pointer_width = "32")]
    assert!(GET == 0x400c_920a && FETCH == 0xc00c_9207);
};

/// Woła `ioctl` i zamienia -1 na błąd.
///
/// # Safety
/// `argument` musi odpowiadać `request`: wskaźnik do właściwej struktury albo
/// liczba.
pub unsafe fn call(fd: c_int, request: u32, argument: usize) -> std::io::Result<c_int> {
    loop {
        // glibc przyjmuje `unsigned long`, a musl `int`. Liczą się te same 32
        // bity, więc zamiana typu niczego nie gubi.
        // SAFETY: warunek na argument spełnia wywołujący.
        let result = unsafe { libc::ioctl(fd, request as _, argument) };
        if result >= 0 {
            return Ok(result);
        }
        let error = std::io::Error::last_os_error();
        if error.kind() != std::io::ErrorKind::Interrupted {
            return Err(error);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn packet_survives_a_round_trip_with_fields_at_kernel_offsets() {
        let mut bytes = [0; PACKET];
        for (index, byte) in bytes.iter_mut().enumerate() {
            *byte = index as u8;
        }
        let packet = Packet::from_bytes(&bytes);
        assert_eq!(packet.to_bytes(), bytes);
        assert_eq!((packet.kind, packet.transfer), (8, 9));
        assert_eq!((packet.endpoint, packet.address), (10, 11));
        assert_eq!(packet.bus, u16::from_ne_bytes([12, 13]));
        assert_eq!(packet.captured, u32::from_ne_bytes([36, 37, 38, 39]));
        assert_eq!(packet.setup, [40, 41, 42, 43, 44, 45, 46, 47]);
        assert_eq!(packet.descriptors, u32::from_ne_bytes([60, 61, 62, 63]));
    }

    /// Kompilator C na tym komputerze musi policzyć te same numery z makr
    /// jądra. Bez `cc` test niczego nie sprawdza i mówi o tym.
    #[test]
    fn ioctl_numbers_match_the_kernel_macros() {
        let folder = tempfile::tempdir().unwrap();
        let source = folder.path().join("numbers.c");
        let program = folder.path().join("numbers");
        std::fs::write(
            &source,
            r#"
#include <linux/ioctl.h>
#include <linux/types.h>
#include <stddef.h>
#include <stdio.h>
struct stats { __u32 queued, dropped; };
struct get { void *hdr; void *data; size_t alloc; };
struct fetch { __u32 *offvec; __u32 nfetch, nflush; };
struct get32 { __u32 hdr, data, alloc; };
struct fetch32 { __u32 offvec, nfetch, nflush; };
int main(void) {
    printf("%u %u %u %u %u %u %u\n",
        (unsigned)_IOR(0x92, 3, struct stats), (unsigned)_IO(0x92, 4), (unsigned)_IO(0x92, 5),
        (unsigned)_IOWR(0x92, 7, struct fetch), (unsigned)_IOW(0x92, 10, struct get),
        (unsigned)_IOWR(0x92, 7, struct fetch32), (unsigned)_IOW(0x92, 10, struct get32));
    return 0;
}
"#,
        )
        .unwrap();
        let built = std::process::Command::new("cc")
            .arg("-o")
            .arg(&program)
            .arg(&source)
            .status();
        if !built.is_ok_and(|status| status.success()) {
            eprintln!("pominięto: brak kompilatora C albo nagłówków jądra");
            return;
        }
        let output = std::process::Command::new(&program).output().unwrap();
        let expected = format!(
            "{STATS} {SET_RING} {RING} {FETCH} {GET} {} {}\n",
            code(READ | WRITE, 7, size_of::<Fetch32>()),
            code(WRITE, 10, size_of::<Get32>()),
        );
        assert_eq!(String::from_utf8(output.stdout).unwrap(), expected);
    }
}
