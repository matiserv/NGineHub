//! Jeden pakiet USB, niezależnie od programu, który go nagrał. Układ
//! nagłówków: https://desowin.org/usbpcap/captureformat.html i
//! https://docs.kernel.org/usb/usbmon.html.

use super::frames::{Frame, Order, Tool, part};
use crate::trace::Moment;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Transfer {
    Isochronous,
    Interrupt,
    Control,
    Bulk,
}

impl Transfer {
    fn of(code: u8) -> Option<Self> {
        let all = [
            Self::Isochronous,
            Self::Interrupt,
            Self::Control,
            Self::Bulk,
        ];
        all.get(usize::from(code)).copied()
    }

    pub fn name(self) -> &'static str {
        match self {
            Self::Isochronous => "isochronous",
            Self::Interrupt => "interrupt",
            Self::Control => "control",
            Self::Bulk => "bulk",
        }
    }
}

/// Magistrala i adres. Po ponownym podłączeniu urządzenie dostaje inny adres,
/// a stary może przejść na inny sprzęt.
pub(super) type Address = (u16, u16);

#[derive(Clone, Copy, Debug)]
pub(super) struct Packet<'a> {
    pub at: Moment,
    pub address: Address,
    /// Łączy zlecenie z jego zakończeniem.
    pub id: u64,
    /// Najwyższy bit oznacza kierunek do komputera.
    pub endpoint: u8,
    pub transfer: Transfer,
    /// Koniec zlecenia, a nie jego początek.
    pub is_end: bool,
    /// Osiem bajtów, od których zaczyna się każde zlecenie kontrolne.
    pub setup: Option<[u8; 8]>,
    pub data: &'a [u8],
    /// Prawdziwa długość danych. Nagranie mogło uciąć dalszy ciąg.
    pub length: usize,
    /// Kod błędu, taki jak podał system.
    pub error: Option<Fault>,
    /// Opis urządzenia dopisany przez USBPcap na początku nagrania.
    pub is_injected: bool,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Fault {
    Windows(u32),
    Linux(i32),
}

impl std::fmt::Display for Fault {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Windows(code) => write!(f, "USB status {code:08X}"),
            Self::Linux(code) => write!(f, "USB status {code}"),
        }
    }
}

pub(super) fn parse<'a>(frame: &Frame<'a>) -> Option<Packet<'a>> {
    match frame.tool {
        Tool::UsbPcap => usbpcap(frame),
        Tool::Usbmon(header) => usbmon(frame, header),
    }
}

/// Windows zapisuje nagłówek zawsze od najmłodszego bajtu.
fn usbpcap<'a>(frame: &Frame<'a>) -> Option<Packet<'a>> {
    const CONTROL_HEADER: usize = 28;
    let (head, order) = (frame.data, Order::Little);
    let header = usize::from(order.u16(head, 0)?);
    if header < 27 {
        return None;
    }
    let mut data = head.get(header..)?;
    let transfer = Transfer::of(*head.get(22)?)?;
    let mut length = order.u32(head, 23)? as usize;
    data = &data[..length.min(data.len())];
    let is_end = head[16] & 1 != 0;
    let mut setup = None;
    let is_start = head.get(27) == Some(&0);
    if transfer == Transfer::Control && header >= CONTROL_HEADER && is_start && !is_end {
        setup = Some(part(data, 0)?);
        data = &data[8..];
        length -= 8;
    }
    let id = order.u64(head, 2)?;
    let status = order.u32(head, 10)?;
    Some(Packet {
        at: frame.at,
        address: (order.u16(head, 17)?, order.u16(head, 19)?),
        id,
        endpoint: head[21],
        transfer,
        is_end,
        setup,
        data,
        length,
        error: (is_end && status != 0).then_some(Fault::Windows(status)),
        is_injected: id == 0,
    })
}

/// Linux zapisuje nagłówek w kolejności bajtów swojego procesora.
fn usbmon<'a>(frame: &Frame<'a>, header: usize) -> Option<Packet<'a>> {
    let (head, order) = (frame.data, frame.order);
    let data = head.get(header..)?;
    let transfer = Transfer::of(head[9])?;
    let is_end = match head[8] {
        b'S' => false,
        b'C' | b'E' => true,
        _ => return None,
    };
    let captured = order.u32(head, 36)? as usize;
    let has_data = head[15] == 0;
    let data = if has_data {
        &data[..captured.min(data.len())]
    } else {
        &[]
    };
    // Dane jadą z początkiem zapisu albo z końcem odczytu. Mogło ich nie być
    // w nagraniu, a wtedy zostaje sama długość. W pozostałych pakietach to pole
    // mówi tylko, ile program chciał przesłać.
    let has_length = has_data || is_end == (head[10] & 0x80 != 0);
    let status = i32::from_ne_bytes(order.u32(head, 28)?.to_ne_bytes());
    let has_setup = transfer == Transfer::Control && !is_end && head[14] == 0;
    Some(Packet {
        at: frame.at,
        address: (order.u16(head, 12)?, head[11].into()),
        id: order.u64(head, 0)?,
        endpoint: head[10],
        transfer,
        is_end,
        setup: if has_setup { part(head, 40) } else { None },
        data,
        length: if has_length {
            (order.u32(head, 32)? as usize).max(data.len())
        } else {
            0
        },
        error: (is_end && (status != 0 || head[8] == b'E')).then_some(Fault::Linux(status)),
        is_injected: false,
    })
}
