//! Rozpoznanie nieznanej klawiatury QMK i jej klawisze. Zanim odpowie
//! poprawną wersją protokołu, dostaje wyłącznie pytania.

use super::port::{
    GET_ENCODER, GET_KEYBOARD_VALUE, GET_KEYCODE, GET_KEYMAP, GET_LIGHTING, GET_VERSION,
    LAYER_COUNT, LAYOUT_OPTIONS, MACRO_COUNT, MACRO_SIZE, Port, SET_ENCODER, SET_KEYCODE, VIAL,
    is_harmless, request, vial,
};
use super::{Firmware, Wire, vial_effects, vial_rgb};
use crate::device::Error;

const LED_COUNT: u8 = 0x43;
const LED_INFO: u8 = 0x44;
/// Dioda poza klawiszami, na przykład pod obudową.
const NO_KEY: u8 = 0xff;

/// Wersja firmware'u. Po zmianie trzeba poznać klawiaturę od nowa.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Identity {
    pub via: u16,
    pub vial: Option<Vial>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Vial {
    pub protocol: u32,
    /// Numer nadany przez autora układu, wspólny dla wszystkich sztuk.
    uid: [u8; 8],
    definition_size: u32,
}

/// Interfejsu FF60 używają też urządzenia bez QMK, dlatego odpowiedź musi mieć
/// dokładnie kształt z protokołu.
pub fn identify(port: &mut dyn Port, has_vial_mark: bool) -> Result<Identity, Error> {
    let vial = if has_vial_mark {
        Some(identify_vial(port)?)
    } else {
        None
    };
    let reply = port.exchange(request(&[GET_VERSION]))?;
    let version = u16::from_be_bytes([reply[1], reply[2]]);
    let known = (9..=13).contains(&version) && reply[3..].iter().all(|byte| *byte == 0);
    if !known {
        return Err(Error::OtherModel);
    }
    Ok(Identity { via: version, vial })
}

/// Keychron Link identifies the paired keyboard in the extended version
/// reply. A generic VIA version from a shared receiver gives us no identity.
pub fn identify_k3(port: &mut dyn Port, receiver: bool) -> Result<Identity, Error> {
    let response = port.exchange(request(&[GET_VERSION]))?;
    let known = response[..3] == [GET_VERSION, 0, 12]
        && (response[3..7] == [0x34, 0x34, 0x0a, 0x30]
            || (!receiver && response[3..].iter().all(|&b| b == 0)));
    if !known {
        return Err(Error::OtherModel);
    }
    Ok(Identity {
        via: 12,
        vial: None,
    })
}

/// VIA definitions are user-supplied. Keep the same size bound as Vial.
pub fn local_definition(vid: u16, pid: u16) -> Option<Vec<u8>> {
    use std::io::Read;
    let file = ngine_platform::data_dir()
        .ok()?
        .join("via")
        .join(format!("{vid:04x}-{pid:04x}.json"));
    let mut buffer = vec![];
    std::fs::File::open(file)
        .ok()?
        .take(1_048_577)
        .read_to_end(&mut buffer)
        .ok()?;
    (buffer.len() <= 1_048_576).then_some(buffer)
}

pub fn macro_capacity(port: &mut dyn Port) -> Result<(u8, u16), Error> {
    let count = port.exchange(request(&[MACRO_COUNT]))?[1];
    if !(1..=32).contains(&count) {
        return Err(Error::Unavailable);
    }
    let reply = port.exchange(request(&[MACRO_SIZE]))?;
    let bytes = u16::from_be_bytes([reply[1], reply[2]]);
    if bytes < u16::from(count) {
        return Err(Error::UnexpectedReply);
    }
    Ok((count, bytes))
}

pub fn encoder(port: &mut dyn Port, layer: u8, number: u8, clockwise: bool) -> Result<u16, Error> {
    let reply = port.exchange(request(&[GET_ENCODER, layer, number, u8::from(clockwise)]))?;
    Ok(u16::from_be_bytes([reply[4], reply[5]]))
}

pub fn write_encoder(
    port: &mut dyn Port,
    layer: u8,
    number: u8,
    clockwise: bool,
    code: u16,
) -> Result<(), Error> {
    if !is_harmless(code) {
        return Err(Error::Unavailable);
    }
    let [hi, lo] = code.to_be_bytes();
    port.exchange(request(&[
        SET_ENCODER,
        layer,
        number,
        u8::from(clockwise),
        hi,
        lo,
    ]))?;
    if encoder(port, layer, number, clockwise)? != code {
        return Err(Error::NotConfirmed);
    }
    Ok(())
}

fn identify_vial(port: &mut dyn Port) -> Result<Vial, Error> {
    const NEWEST: u32 = 6;
    let reply = port.exchange(request(&[VIAL, vial::IDENTITY]))?;
    let protocol = u32::from_le_bytes([reply[0], reply[1], reply[2], reply[3]]);
    let uid: [u8; 8] = reply[4..12].try_into().unwrap();
    if protocol > NEWEST || uid == [0; 8] {
        return Err(Error::OtherModel);
    }
    // Podczas odblokowywania klawiatura odsyła resztę pytań bez odpowiedzi.
    let reply = port.exchange(request(&[VIAL, vial::UNLOCK_STATUS]))?;
    if reply[1] == 1 {
        return Err(Error::Unavailable);
    }
    let reply = port.exchange(request(&[VIAL, vial::DEFINITION_SIZE]))?;
    Ok(Vial {
        protocol,
        uid,
        definition_size: u32::from_le_bytes([reply[0], reply[1], reply[2], reply[3]]),
    })
}

/// Podświetlenie, które zgłasza firmware. `None`, gdy klawiatura go nie ma.
pub fn lighting(port: &mut dyn Port, identity: Identity) -> Result<Option<Firmware>, Error> {
    if identity.vial.is_some() {
        match Firmware::Vial.brightest(port) {
            Ok(_) => return Ok(Some(Firmware::Vial)),
            Err(Error::UnexpectedReply) => {}
            Err(error) => return Err(error),
        }
    }
    Ok(Wire::find(port, identity.via)?.map(Firmware::Other))
}

/// Czy firmware przyjmuje osobny kolor każdej diody.
pub fn has_direct_colours(port: &mut dyn Port) -> Result<bool, Error> {
    Ok(vial_effects(port)?.contains(&vial_rgb::DIRECT))
}

/// Spakowany opis klawiatury, który Vial nosi w pamięci.
pub fn definition(port: &mut dyn Port, vial: Vial) -> Result<Vec<u8>, Error> {
    // Opis zajmuje część pamięci programu, w praktyce kilka kilobajtów.
    const LARGEST: u32 = 32 * 1024;
    if !(1..=LARGEST).contains(&vial.definition_size) {
        return Err(Error::UnexpectedReply);
    }
    let size = vial.definition_size as usize;
    let mut bytes = Vec::with_capacity(size);
    let mut page = 0u16;
    while bytes.len() < size {
        let [low, high] = page.to_le_bytes();
        let reply = port.exchange(request(&[VIAL, vial::DEFINITION, low, high]))?;
        bytes.extend(reply);
        page += 1;
    }
    bytes.truncate(size);
    Ok(bytes)
}

/// Wybrany wariant układu, np. ISO albo dzielona spacja. Bity opisuje definicja.
pub fn layout_options(port: &mut dyn Port) -> Result<u32, Error> {
    let reply = port.exchange(request(&[GET_KEYBOARD_VALUE, LAYOUT_OPTIONS]))?;
    Ok(u32::from_be_bytes([reply[2], reply[3], reply[4], reply[5]]))
}

pub fn layer_count(port: &mut dyn Port) -> Result<u8, Error> {
    let reply = port.exchange(request(&[LAYER_COUNT]))?;
    match reply[1] {
        count @ 1..=32 => Ok(count),
        _ => Err(Error::UnexpectedReply),
    }
}

/// Kody całej warstwy, wiersz po wierszu.
pub fn read_layer(
    port: &mut dyn Port,
    (rows, columns): (u8, u8),
    layer: u8,
) -> Result<Vec<u16>, Error> {
    const LONGEST: usize = 28;
    let size = usize::from(rows) * usize::from(columns) * 2;
    let start = usize::from(layer) * size;
    let mut bytes = Vec::with_capacity(size);
    while bytes.len() < size {
        let length = (size - bytes.len()).min(LONGEST);
        let offset = u16::try_from(start + bytes.len()).map_err(|_| Error::UnexpectedReply)?;
        let [high, low] = offset.to_be_bytes();
        let reply = port.exchange(request(&[GET_KEYMAP, high, low, length as u8]))?;
        bytes.extend(&reply[4..4 + length]);
    }
    let codes = bytes.as_chunks().0;
    Ok(codes.iter().map(|code| u16::from_be_bytes(*code)).collect())
}

pub fn read_key(port: &mut dyn Port, layer: u8, row: u8, column: u8) -> Result<u16, Error> {
    let reply = port.exchange(request(&[GET_KEYCODE, layer, row, column]))?;
    Ok(u16::from_be_bytes([reply[4], reply[5]]))
}

/// Firmware zapisuje klawisz od razu na stałe.
pub fn write_key(
    port: &mut dyn Port,
    (layer, row, column): (u8, u8, u8),
    code: u16,
) -> Result<(), Error> {
    if !is_harmless(code) {
        return Err(Error::Unavailable);
    }
    let [high, low] = code.to_be_bytes();
    port.exchange(request(&[SET_KEYCODE, layer, row, column, high, low]))?;
    match read_key(port, layer, row, column)? == code {
        true => Ok(()),
        false => Err(Error::NotConfirmed),
    }
}

/// Dioda w kolejności firmware'u.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Lamp {
    /// Od 0 do 224 w poziomie i do 64 w pionie.
    pub x: u8,
    pub y: u8,
    /// Wiersz i kolumna klawisza nad diodą.
    pub key: Option<(u8, u8)>,
}

pub(super) fn lamp_count(port: &mut dyn Port) -> Result<u16, Error> {
    let reply = port.exchange(request(&[GET_LIGHTING, LED_COUNT]))?;
    // Opis diody firmware wybiera tylko młodszym bajtem numeru.
    match u16::from_le_bytes([reply[2], reply[3]]) {
        count @ 1..=256 => Ok(count),
        _ => Err(Error::UnexpectedReply),
    }
}

pub fn lamps(port: &mut dyn Port) -> Result<Vec<Lamp>, Error> {
    let count = lamp_count(port)?;
    (0..count)
        .map(|led| {
            let reply = port.exchange(request(&[GET_LIGHTING, LED_INFO, led as u8, 0]))?;
            let [x, y, _, row, column] = [2, 3, 4, 5, 6].map(|offset| reply[offset]);
            let key = (row != NO_KEY).then_some((row, column));
            Ok(Lamp { x, y, key })
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::protocols::qmk::port::{REPORT, Report};

    /// Odpowiada według listy: początek pytania i bajty odpowiedzi.
    struct Script(Vec<(Vec<u8>, Vec<u8>)>);

    impl Port for Script {
        fn exchange(&mut self, request: Report) -> Result<Report, Error> {
            let mut reply = request;
            if let Some((_, bytes)) = self.0.iter().find(|(start, _)| request.starts_with(start)) {
                reply[..bytes.len()].copy_from_slice(bytes);
            }
            Ok(reply)
        }
    }

    fn script(replies: &[(&[u8], &[u8])]) -> Script {
        let owned = |(start, reply): &(&[u8], &[u8])| (start.to_vec(), reply.to_vec());
        Script(replies.iter().map(owned).collect())
    }

    const UID: [u8; 12] = [6, 0, 0, 0, 1, 2, 3, 4, 5, 6, 7, 8];

    #[test]
    fn only_a_known_protocol_version_is_accepted() {
        let mut keyboard = script(&[(&[1], &[1, 0, 12])]);
        let identity = identify(&mut keyboard, false).unwrap();
        assert_eq!((identity.via, identity.vial), (12, None));
        // Echo, nieznana wersja i obcy protokół z danymi za wersją.
        for reply in [&[1, 0, 0][..], &[1, 0, 40], &[1, 0, 12, 7]] {
            let mut other = script(&[(&[1], reply)]);
            assert_eq!(identify(&mut other, false), Err(Error::OtherModel));
        }
    }

    #[test]
    fn a_vial_keyboard_that_is_being_unlocked_is_left_alone() {
        let keyboard = |unlocking| {
            script(&[
                (&[0xfe, 0], &UID),
                (&[0xfe, 5], &[0, unlocking]),
                (&[0xfe, 1], &[40, 0, 0, 0]),
                (&[1], &[1, 0, 9]),
            ])
        };
        let vial = identify(&mut keyboard(0), true).unwrap().vial.unwrap();
        assert_eq!((vial.protocol, vial.definition_size), (6, 40));
        assert_eq!(definition(&mut keyboard(0), vial).unwrap().len(), 40);
        let busy = identify(&mut keyboard(1), true);
        assert_eq!(busy, Err(Error::Unavailable));
    }

    #[test]
    fn an_impossible_definition_size_is_rejected() {
        for definition_size in [0, 1 << 20, u32::MAX] {
            let vial = Vial {
                protocol: 6,
                uid: [1; 8],
                definition_size,
            };
            let read = definition(&mut script(&[]), vial);
            assert_eq!(read, Err(Error::UnexpectedReply));
        }
    }

    #[test]
    fn a_layer_is_read_in_portions_from_its_own_place() {
        /// Każdy bajt pamięci ma wartość swojego adresu.
        struct Memory(Vec<(u16, u8)>);
        impl Port for Memory {
            fn exchange(&mut self, request: Report) -> Result<Report, Error> {
                let mut reply = request;
                let offset = u16::from_be_bytes([request[1], request[2]]);
                self.0.push((offset, request[3]));
                for (byte, address) in reply[4..REPORT].iter_mut().zip(offset..) {
                    *byte = address as u8;
                }
                Ok(reply)
            }
        }
        let mut memory = Memory(Vec::new());
        let codes = read_layer(&mut memory, (5, 4), 1).unwrap();
        assert_eq!(memory.0, [(40, 28), (68, 12)]);
        assert_eq!((codes.len(), codes[0], codes[19]), (20, 0x2829, 0x4e4f));
        // Warstwa poza zasięgiem szesnastobitowego adresu.
        assert!(read_layer(&mut memory, (64, 64), 31).is_err());
    }

    #[test]
    fn a_key_must_read_back_the_same_and_be_harmless() {
        let place = (0, 1, 2);
        let mut keyboard = script(&[(&[4, 0, 1, 2], &[4, 0, 1, 2, 0, 5])]);
        assert_eq!(write_key(&mut keyboard, place, 5), Ok(()));
        let ignored = write_key(&mut keyboard, place, 6);
        assert_eq!(ignored, Err(Error::NotConfirmed));
        let bootloader = write_key(&mut keyboard, place, 0x7c00);
        assert_eq!(bootloader, Err(Error::Unavailable));
    }
}
