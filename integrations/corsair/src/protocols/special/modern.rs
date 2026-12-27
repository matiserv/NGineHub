//! Nagłówek kierunkowy. Odbiornik ma osobny kanał do listy sparowanych
//! urządzeń. Nigdy nie zastępujemy nieznanej myszy pierwszym wolnym adresem.
use super::{Error, Kind, Peer, Port, Setting, Value, exchange};
use crate::catalog::CORSAIR;
use std::hash::{BuildHasher, RandomState};

fn request(port: &mut dyn Port, target: u8, channel: u8, data: &[u8]) -> Result<Vec<u8>, Error> {
    let packet = [&[target, 1, channel][..], data].concat();
    let mut reply = exchange(port, &packet)?;
    // Kanał administracyjny ma też odpowiedzi ze skróconym nagłówkiem.
    if channel == 2 && reply.starts_with(&[target, data[0]]) {
        reply.splice(1..1, [0, channel]);
    }
    if reply.len() < 5 || !reply.starts_with(&[target, 0, channel, data[0]]) {
        return Err(Error::UnexpectedReply);
    }
    match reply[4] {
        0 => Ok(reply),
        0x0f => Err(Error::Unavailable),
        _ => Err(Error::NotConfirmed),
    }
}

pub(super) fn command(port: &mut dyn Port, path: u8, data: &[u8]) -> Result<Vec<u8>, Error> {
    request(port, path, 1, data)
}

fn login(port: &mut dyn Port, path: u8) -> Result<(), Error> {
    // Losowy identyfikator jednej sesji USB. Nie jest kluczem ani hasłem.
    let id = (RandomState::new().hash_one(path) as u32).to_le_bytes();
    let reply = command(port, path, &[&[0x1b, 1][..], &id].concat())?;
    if reply.get(5..9) != Some(id.as_slice()) {
        return Err(Error::UnexpectedReply);
    }
    Ok(())
}

fn start(port: &mut dyn Port, path: u8, channel: u8) -> Result<(), Error> {
    let fw = match request(port, path, channel, &[2, 0x13]) {
        Err(Error::Unavailable) => {
            login(port, path)?;
            request(port, path, channel, &[2, 0x13])?
        }
        other => other?,
    };
    let version = fw.get(5..9).ok_or(Error::UnexpectedReply)?;
    if version == [0; 4] || version == [0xff; 4] {
        return Err(Error::OtherModel);
    }
    Ok(())
}

pub(super) fn firmware(port: &mut dyn Port, path: u8) -> Result<(), Error> {
    start(port, path, 1)
}

pub(super) fn battery(port: &mut dyn Port, path: u8) -> Result<u8, Error> {
    let data = command(port, path, &[2, 0x0f])?;
    let raw = data.get(5..7).ok_or(Error::UnexpectedReply)?;
    let v = u16::from_le_bytes([raw[0], raw[1]]);
    if v > 1000 {
        return Err(Error::UnexpectedReply);
    }
    Ok((v / 10) as u8)
}

fn directory(bytes: &[u8], pid: u16) -> Result<Peer, Error> {
    let (&count, mut records) = bytes.split_first().ok_or(Error::UnexpectedReply)?;
    if count > 7 {
        return Err(Error::UnexpectedReply);
    }
    let mut seen = 0u8;
    let mut mouse = None;
    for _ in 0..count {
        let header = records.get(..8).ok_or(Error::UnexpectedReply)?;
        let vid = u16::from_le_bytes([header[0], header[1]]);
        let child = u16::from_le_bytes([header[4], header[5]]);
        let path = if count == 1 { 1 } else { header[6] };
        let end = 8 + usize::from(header[7]);
        let serial = records.get(8..end).ok_or(Error::UnexpectedReply)?;
        records = &records[end..];
        if !(1..=7).contains(&path) || seen & (1 << path) != 0 {
            return Err(Error::Ambiguous);
        }
        seen |= 1 << path;
        if vid != CORSAIR {
            continue;
        }
        let kind = match (pid, child) {
            (0x2b1b, 0x2b1c) => Kind::Nightsword,
            (0x2b1b | 0x2b42, 0x2b43) => Kind::Sabre3,
            _ => continue,
        };
        if mouse.is_some() {
            return Err(Error::Ambiguous);
        }
        mouse = Some(Peer {
            kind,
            pid: child,
            path,
            serial: serial.to_vec(),
        });
    }
    mouse.ok_or(Error::NotPaired)
}

pub(super) fn paired(port: &mut dyn Port, pid: u16) -> Result<Peer, Error> {
    start(port, 0, 2)?;
    // Wstępne zamknięcie może zgłosić brak uchwytu.
    match request(port, 0, 2, &[5, 1, 0x24]) {
        Ok(_) | Err(Error::NotConfirmed) => {}
        Err(e) => return Err(e),
    }
    request(port, 0, 2, &[0x0d, 0, 0x24])?;
    let list = (|| {
        request(port, 0, 2, &[9, 0, 0x24])?;
        let first = request(port, 0, 2, &[8, 0, 0x24])?;
        // Bufor po unifikacji nagłówka ma dwa dodatkowe bajty przed danymi.
        let mut bytes = first.get(5..).ok_or(Error::UnexpectedReply)?.to_vec();
        let pages = *bytes.get(2).ok_or(Error::UnexpectedReply)?;
        if pages > 8 {
            return Err(Error::UnexpectedReply);
        }
        for _ in 1..pages {
            let more = request(port, 0, 2, &[8, 0, 0x24])?;
            bytes.extend_from_slice(&more[5..]);
        }
        directory(bytes.get(4..).ok_or(Error::UnexpectedReply)?, pid)
    })();
    let close = request(port, 0, 2, &[5, 1]);
    let peer = list?;
    close?;
    firmware(port, peer.path)?;
    Ok(peer)
}

pub(super) fn write(
    port: &mut dyn Port,
    peer: &Peer,
    setting: Setting,
    value: Value,
) -> Result<(), Error> {
    let command_bytes = match (setting, value) {
        (Setting::Brightness, Value::Number(n)) if peer.kind == Kind::Clipper && n <= 100 => {
            let [lo, hi] = (n as u16 * 10).to_le_bytes();
            vec![1, 2, 0, lo, hi]
        }
        (Setting::DpiStage(1), Value::Number(n)) if peer.kind != Kind::Clipper => {
            let [lo, hi] = (n as u16).to_le_bytes();
            vec![1, 0x20, 0, lo, hi]
        }
        (setting, Value::Toggle(on)) if peer.kind != Kind::Clipper => {
            let (id, bank) = match setting {
                Setting::AngleSnapping => (7, 0),
                Setting::MotionSync => (0x13, 1),
                Setting::RippleControl => (0x14, 1),
                _ => return Err(Error::NotConfirmed),
            };
            vec![1, id, bank, u8::from(on)]
        }
        _ => return Err(Error::NotConfirmed),
    };
    command(port, peer.path, &command_bytes)?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn one_device_uses_channel_one_even_if_type_differs() {
        let peer = directory(&[1, 0x1c, 0x1b, 0, 0, 0x43, 0x2b, 2, 0], 0x2b42).unwrap();
        assert_eq!((peer.path, peer.kind), (1, Kind::Sabre3));
    }
    #[test]
    fn multi_device_pairing_skips_keyboards_and_checks_bounds() {
        let table = [
            2, 0x1c, 0x1b, 0, 0, 0x0f, 0x2b, 1, 1, 99, 0x1c, 0x1b, 0, 0, 0x1c, 0x2b, 2, 2, 66, 33,
        ];
        for n in 0..table.len() {
            assert!(directory(&table[..n], 0x2b1b).is_err());
        }
        let peer = directory(&table, 0x2b1b).unwrap();
        assert_eq!(
            (peer.path, peer.kind, peer.serial),
            (2, Kind::Nightsword, vec![66, 33])
        );
        assert!(matches!(directory(&table, 0x2b42), Err(Error::NotPaired)));
        let mut wrong = table;
        wrong[10] = 0;
        assert!(matches!(directory(&wrong, 0x2b1b), Err(Error::NotPaired)));
        wrong = table;
        wrong[5] = 0x43;
        assert!(matches!(directory(&wrong, 0x2b1b), Err(Error::Ambiguous)));
        wrong = table;
        wrong[16] = 1;
        assert!(matches!(directory(&wrong, 0x2b1b), Err(Error::Ambiguous)));
    }
}
