//! Wired layouts are identified by their matrix size. Never guess a sensor
//! for duplicate or remapped usages. Resolve the real base when opening.
use ngine_core::{analog::Keys, device::Error, keys::KEYS};

pub(super) fn candidates(matrix: (u8, u8)) -> Vec<u8> {
    KEYS.iter()
        .filter(|k| match matrix {
            (6, 5) => k.is_numpad(),
            (_, cols) if cols < 19 => !k.is_numpad(),
            _ => true,
        })
        .map(|k| k.hid)
        .filter(|k| (4..=0xe7).contains(k))
        .collect()
}

pub(super) fn positions(base: &[u16], keys: Keys) -> Result<[Option<u8>; 10], Error> {
    let mut positions = [None; 10];
    for (i, key) in keys.into_iter().enumerate() {
        if key == 0 {
            continue;
        }
        let mut candidates = base
            .iter()
            .enumerate()
            .filter(|(_, usage)| **usage == u16::from(key));
        let (idx, _) = candidates.next().ok_or(Error::OtherModel)?;
        if candidates.next().is_some() {
            return Err(Error::Ambiguous);
        }
        positions[i] = Some(u8::try_from(idx).map_err(|_| Error::OtherModel)?);
    }
    if positions.iter().all(Option::is_none) {
        return Err(Error::Unavailable);
    }
    Ok(positions)
}
